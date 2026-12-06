//! One open project: what is selected, and how changes reach the workspace.
//!
//! Drawing code never changes the project. It reads a snapshot and collects
//! [`Action`]s; these are applied once the frame is drawn. Every change goes
//! through the workspace, so it is saved, undoable and shows up in a browser
//! preview at once.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use tables_core::{Op, Page, Project, Section, Seo, Upload};
use tables_server::{Changes, PreviewServer, Shared, Workspace, WorkspaceError};
use tables_site::seo::{self, Finding};

/// A field of a section: one of its own, or one inside an item of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldPath {
    Top(String),
    Item(String, usize, String),
}

impl FieldPath {
    pub fn top(key: &str) -> Self {
        FieldPath::Top(key.to_string())
    }

    pub fn item(list: &str, index: usize, key: &str) -> Self {
        FieldPath::Item(list.to_string(), index, key.to_string())
    }

    /// A name for ids and for merging keystrokes into one undo step.
    pub fn name(&self) -> String {
        match self {
            FieldPath::Top(key) => key.clone(),
            FieldPath::Item(list, index, key) => format!("{list}.{index}.{key}"),
        }
    }

    /// The value at this path, if the section has one.
    pub fn get<'a>(&self, section: &'a Section) -> Option<&'a Value> {
        match self {
            FieldPath::Top(key) => section.fields.get(key),
            FieldPath::Item(list, index, key) => section.list(list).get(*index)?.get(key),
        }
    }

    /// The fields to send in an update that sets this path to `value`. A
    /// null value removes the field.
    pub fn patch(&self, section: &Section, value: Value) -> Map<String, Value> {
        let mut fields = Map::new();
        match self {
            FieldPath::Top(key) => {
                fields.insert(key.clone(), value);
            }
            FieldPath::Item(list, index, key) => {
                let mut items = section.list(list).to_vec();
                if let Some(Value::Object(item)) = items.get_mut(*index) {
                    if value.is_null() {
                        item.remove(key);
                    } else {
                        item.insert(key.clone(), value);
                    }
                }
                fields.insert(list.clone(), Value::Array(items));
            }
        }
        fields
    }
}

/// The width the page is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Desktop,
    Tablet,
    Phone,
}

impl Device {
    pub const ALL: [Device; 3] = [Device::Desktop, Device::Tablet, Device::Phone];

    pub fn label(self) -> &'static str {
        match self {
            Device::Desktop => "Desktop",
            Device::Tablet => "Tablet",
            Device::Phone => "Phone",
        }
    }

    /// Width and height of the screen, in the site's own pixels.
    pub fn screen(self) -> (f32, f32) {
        match self {
            Device::Desktop => (1280.0, 800.0),
            Device::Tablet => (768.0, 1024.0),
            Device::Phone => (390.0, 780.0),
        }
    }

    /// Whether the site's small-screen rules apply (`max-width: 900px`).
    pub fn is_small(self) -> bool {
        self.screen().0 <= 900.0
    }
}

/// What the middle of the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// A page on the canvas.
    Page,
    Blog,
    Files,
    Tables,
    Settings,
    History,
    Review,
}

impl View {
    /// The views about the site as a whole, in the order they are listed.
    pub const SITE: [(View, &'static str); 6] = [
        (View::Blog, "Blog"),
        (View::Files, "Files"),
        (View::Tables, "Data tables"),
        (View::Settings, "Site settings"),
        (View::History, "History"),
        (View::Review, "Review and publish"),
    ];
}

/// What the user asked for during a frame.
#[derive(Debug, Clone)]
pub enum Action {
    SelectPage(String),
    SetView(View),
    SelectArticle(String),
    SelectTable(String),
    /// Brings back the state before a change in the history.
    Restore(String),
    AddUpload(PathBuf),
    DeleteUpload(String),
    OpenOutputFolder,
    /// Selects a section, or none.
    Select(Option<String>),
    /// Selects a section and starts typing in one of its fields.
    Edit(String, FieldPath),
    StopEditing,
    /// A change of its own in the undo history.
    Apply(Op),
    /// A change that merges with the previous one of the same key: typing.
    Type(Op, String),
    Undo,
    Redo,
    /// Writes the finished site to its folder on this computer.
    Publish,
    /// Writes the finished site and sends it to Vercel. The window starts
    /// the upload; see `App::deploy`.
    Deploy,
    /// Opens the project or the software settings.
    OpenSettings(bool),
    Discard,
    OpenPreview,
    SetLanguage(String),
    SetDevice(Device),
    /// Copies a file into the uploads and puts its address where it was
    /// asked for.
    Upload(PathBuf, UploadTarget),
    Notify(String),
}

/// Where the address of an uploaded file goes.
#[derive(Debug, Clone)]
pub enum UploadTarget {
    Field(String, FieldPath),
    /// The sharing image of the open page.
    PageImage,
    /// The cover image of an article.
    ArticleImage(String),
    SiteLogo,
}

/// Where the image loaders find an address: uploads are read from disk.
pub fn upload_uri(uploads: &Path, src: &str) -> Option<String> {
    let name = src
        .strip_prefix("/uploads/")
        .or_else(|| src.strip_prefix("uploads/"))?;
    let name = tables_server::workspace::safe_file_name(name)?;
    Some(format!("file://{}", uploads.join(name).display()))
}

/// A message in the status line.
pub struct Status {
    pub text: String,
    pub error: bool,
    pub since: Instant,
}

/// What the interface draws from, refreshed after every change.
pub struct Snapshot {
    pub project: Project,
    pub can_undo: bool,
    pub can_redo: bool,
    pub unpublished: bool,
    pub ever_published: bool,
    pub findings: Vec<Finding>,
    pub changes: Changes,
    pub history: Vec<HistoryLine>,
    pub uploads: Vec<Upload>,
}

/// One change in the history, without the state it can bring back.
pub struct HistoryLine {
    pub id: String,
    pub label: String,
    pub title: String,
    pub timestamp: u64,
}

impl Snapshot {
    fn take(workspace: &Workspace) -> Self {
        let project = workspace.project().clone();
        let findings = seo::audit(&project);
        Snapshot {
            findings,
            changes: workspace.changes(),
            history: workspace
                .history()
                .entries
                .iter()
                .rev()
                .map(|entry| HistoryLine {
                    id: entry.id.clone(),
                    label: entry.label.clone(),
                    title: entry.title.clone(),
                    timestamp: entry.timestamp,
                })
                .collect(),
            uploads: workspace.uploads().unwrap_or_default(),
            can_undo: workspace.can_undo(),
            can_redo: workspace.can_redo(),
            unpublished: workspace.has_unpublished_changes(),
            ever_published: workspace.published_at().is_some(),
            project,
        }
    }
}

pub struct Editor {
    pub shared: Shared,
    pub snap: Snapshot,
    pub path: PathBuf,
    pub uploads_dir: PathBuf,
    pub out_dir: PathBuf,
    pub view: View,
    pub article: Option<String>,
    pub table: Option<String>,
    pub page: Option<String>,
    pub lang: String,
    pub selected: Option<String>,
    pub editing: Option<(String, FieldPath)>,
    /// Set for one frame after typing starts, to move the keyboard there.
    pub focus_editing: bool,
    /// Set for one frame to scroll the selected section into view.
    pub reveal: bool,
    pub device: Device,
    pub status: Option<Status>,
    /// Whether there is a Vercel token to publish with. Set by the window.
    pub can_deploy: bool,
    /// Whether a deployment is on its way. Set by the window.
    pub deploying: bool,
    runtime: tokio::runtime::Runtime,
    preview_url: Option<String>,
}

impl Drop for Editor {
    /// Closing a project brings its file up to date at once, whatever else
    /// still holds the workspace.
    fn drop(&mut self) {
        let _ = self.shared.lock().flush();
    }
}

impl Editor {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let workspace = Workspace::open(path, None)?;
        let snap = Snapshot::take(&workspace);
        let uploads_dir = workspace.uploads_dir();
        let out_dir = workspace.out_dir().to_path_buf();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let page = tables_site::routes::home_page(&snap.project)
            .or(snap.project.pages.first())
            .map(|page| page.id.clone());
        let lang = snap.project.settings.default_language().to_string();
        let mut editor = Editor {
            shared: Shared::new(workspace),
            snap,
            path: path.to_path_buf(),
            uploads_dir,
            out_dir,
            view: View::Page,
            article: None,
            table: None,
            page,
            lang,
            selected: None,
            editing: None,
            focus_editing: false,
            reveal: false,
            device: Device::Desktop,
            status: None,
            can_deploy: false,
            deploying: false,
            runtime,
            preview_url: None,
        };
        editor.refresh();
        Ok(editor)
    }

    pub fn refresh(&mut self) {
        self.snap = Snapshot::take(&self.shared.lock());
        let project = &self.snap.project;
        if self
            .page
            .as_deref()
            .and_then(|id| project.page(id))
            .is_none()
        {
            self.page = project.pages.first().map(|page| page.id.clone());
            self.selected = None;
        }
        if self
            .article
            .as_deref()
            .is_none_or(|id| !project.blog_articles.iter().any(|a| a.id == id))
        {
            self.article = project.blog_articles.first().map(|a| a.id.clone());
        }
        if self
            .table
            .as_deref()
            .is_none_or(|key| !project.tables.contains_key(key))
        {
            self.table = project.tables.keys().next().cloned();
        }
        if let Some(selected) = &self.selected {
            let found = self.current_page().is_some_and(|page| {
                page.sections_in(&self.lang)
                    .iter()
                    .any(|s| &s.id == selected)
            });
            if !found {
                self.selected = None;
            }
        }
        if self.selected.is_none()
            || self.editing.as_ref().map(|(id, _)| id) != self.selected.as_ref()
        {
            self.editing = None;
        }
    }

    pub fn current_page(&self) -> Option<&Page> {
        self.snap.project.page(self.page.as_deref()?)
    }

    pub fn selected_section(&self) -> Option<&Section> {
        let id = self.selected.as_deref()?;
        self.current_page()?
            .sections_in(&self.lang)
            .iter()
            .find(|section| section.id == id)
    }

    /// The search engine data of a page in the language being edited.
    pub fn page_seo(&self, page: &Page) -> Seo {
        match self.op_lang() {
            None => page.seo.clone(),
            Some(lang) => page
                .translations
                .get(&lang)
                .and_then(|translation| translation.seo.clone())
                .unwrap_or_default(),
        }
    }

    /// The operation that stores search engine data for the language being
    /// edited.
    pub fn seo_op(&self, page: &Page, seo: Seo) -> Op {
        match self.op_lang() {
            None => {
                let mut patch = Map::new();
                patch.insert(
                    "seo".into(),
                    serde_json::to_value(&seo).unwrap_or(Value::Null),
                );
                Op::UpdatePage {
                    id: page.id.clone(),
                    patch,
                }
            }
            Some(lang) => Op::SetPageTranslation {
                page: page.id.clone(),
                lang,
                title: None,
                seo: Some(seo),
                copy_sections: false,
            },
        }
    }

    /// The language to name in an operation: none for the site's own.
    pub fn op_lang(&self) -> Option<String> {
        (self.lang != self.snap.project.settings.default_language()).then(|| self.lang.clone())
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: false,
            since: Instant::now(),
        });
    }

    pub fn fail(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: true,
            since: Instant::now(),
        });
    }

    /// The status message, until it has been shown long enough.
    pub fn current_status(&self) -> Option<&Status> {
        self.status.as_ref().filter(|status| {
            status.since.elapsed() < Duration::from_secs(if status.error { 12 } else { 5 })
        })
    }

    /// The address of the page being edited in the browser preview.
    fn preview_address(&self, base: &str) -> String {
        let path = self
            .current_page()
            .map(|page| tables_site::routes::page_path(&self.snap.project, page, &self.lang))
            .unwrap_or_else(|| "/".into());
        format!("{}{}", base.trim_end_matches('/'), path)
    }

    /// Starts the preview server on first use and returns where it listens.
    pub fn preview_url(&mut self) -> anyhow::Result<String> {
        if let Some(url) = &self.preview_url {
            return Ok(url.clone());
        }
        let shared = self.shared.clone();
        let server = self.runtime.block_on(PreviewServer::bind(
            shared,
            std::net::Ipv4Addr::LOCALHOST.into(),
            0,
        ))?;
        let url = server.url.clone();
        self.runtime.spawn(async move {
            let _ = server.run(std::future::pending()).await;
        });
        self.preview_url = Some(url.clone());
        Ok(url)
    }

    pub fn apply(&mut self, action: Action) {
        match action {
            Action::SetView(view) => {
                self.view = view;
                self.editing = None;
            }
            Action::SelectArticle(id) => self.article = Some(id),
            Action::SelectTable(key) => self.table = Some(key),
            Action::Restore(id) => {
                match self.shared.change(|workspace| workspace.restore(&id)) {
                    Ok(label) => self.notify(format!("Brought back: {label}")),
                    Err(error) => self.fail(error.to_string()),
                }
                self.refresh();
            }
            Action::AddUpload(file) => {
                match self.upload(&file) {
                    Ok(url) => self.notify(format!("Added {url}")),
                    Err(error) => self.fail(error),
                }
                self.refresh();
            }
            Action::DeleteUpload(name) => {
                match self
                    .shared
                    .change(|workspace| workspace.delete_upload(&name))
                {
                    Ok(()) => self.notify(format!("Deleted {name}")),
                    Err(error) => self.fail(error.to_string()),
                }
                self.refresh();
            }
            Action::OpenOutputFolder => {
                if let Err(error) = open::that(&self.out_dir) {
                    self.fail(format!("{}: {error}", self.out_dir.display()));
                }
            }
            Action::SelectPage(id) => {
                self.view = View::Page;
                if self.page.as_deref() != Some(id.as_str()) {
                    self.page = Some(id);
                    self.selected = None;
                    self.editing = None;
                }
            }
            Action::Select(section) => {
                if self.selected != section {
                    self.editing = None;
                }
                self.selected = section;
            }
            Action::Edit(section, path) => {
                let target = Some((section.clone(), path));
                if self.editing != target {
                    self.editing = target;
                    self.focus_editing = true;
                }
                self.selected = Some(section);
            }
            Action::StopEditing => self.editing = None,
            Action::Apply(op) => self.run(|workspace| workspace.apply(op), true),
            Action::Type(op, key) => {
                self.run(|workspace| workspace.apply_merging(op, &key), false);
            }
            Action::Undo => self.run_plain(Workspace::undo, "Undone."),
            Action::Redo => self.run_plain(Workspace::redo, "Redone."),
            Action::Discard => {
                self.run_plain(Workspace::discard, "Back to the published version.");
            }
            Action::Publish => {
                let result = self.shared.change(Workspace::publish);
                match result {
                    Ok(report) => self.notify(format!(
                        "Published {} files to {}.",
                        report.files + report.uploads,
                        report.folder
                    )),
                    Err(error) => self.fail(error.to_string()),
                }
                self.refresh();
            }
            // The window's own; it takes them before they get here.
            Action::Deploy | Action::OpenSettings(_) => {}
            Action::OpenPreview => match self.preview_url() {
                Ok(base) => {
                    let address = self.preview_address(&base);
                    match open::that(&address) {
                        Ok(()) => self.notify(format!("Preview opened at {address}")),
                        Err(error) => self.fail(format!(
                            "The browser did not open ({error}). The preview is at {address}"
                        )),
                    }
                }
                Err(error) => self.fail(format!("The preview could not start: {error}")),
            },
            Action::SetLanguage(lang) => {
                self.lang = lang;
                self.selected = None;
                self.editing = None;
            }
            Action::SetDevice(device) => self.device = device,
            Action::Upload(file, target) => match self.upload(&file) {
                Ok(url) => {
                    let op = match target {
                        UploadTarget::Field(id, path) => self
                            .current_page()
                            .and_then(|page| {
                                let sections = page.sections_in(&self.lang);
                                sections.iter().find(|section| section.id == id)
                            })
                            .map(|section| Op::UpdateSection {
                                page: self.page.clone().unwrap_or_default(),
                                lang: self.op_lang(),
                                section: id.clone(),
                                fields: path.patch(section, Value::String(url)),
                            }),
                        UploadTarget::ArticleImage(id) => Some(Op::UpdateArticle {
                            id,
                            patch: Map::from_iter([("image".to_string(), Value::String(url))]),
                        }),
                        UploadTarget::SiteLogo => Some(Op::UpdateSettings {
                            patch: Map::from_iter([("siteLogo".to_string(), Value::String(url))]),
                        }),
                        UploadTarget::PageImage => self.current_page().map(|page| {
                            let mut seo = self.page_seo(page);
                            seo.image = url;
                            self.seo_op(page, seo)
                        }),
                    };
                    if let Some(op) = op {
                        self.run(|workspace| workspace.apply(op), true);
                    }
                }
                Err(error) => self.fail(error),
            },
            Action::Notify(text) => self.notify(text),
        }
    }

    fn run(
        &mut self,
        change: impl FnOnce(&mut Workspace) -> Result<tables_core::Applied, WorkspaceError>,
        follow: bool,
    ) {
        match self.shared.change(change) {
            Ok(applied) => {
                self.refresh();
                if !follow {
                    return;
                }
                // Follow what was made: a new page opens, a new section is
                // selected.
                if let Some(created) = applied.created {
                    if self
                        .snap
                        .project
                        .blog_articles
                        .iter()
                        .any(|a| a.id == created)
                    {
                        self.article = Some(created.clone());
                    }
                    if self.snap.project.page(&created).is_some() {
                        self.page = Some(created);
                        self.selected = None;
                    } else if self
                        .current_page()
                        .is_some_and(|p| p.sections_in(&self.lang).iter().any(|s| s.id == created))
                    {
                        self.selected = Some(created);
                        self.reveal = true;
                    }
                    self.editing = None;
                }
                self.notify(applied.label);
            }
            Err(error) => {
                self.fail(error.to_string());
                self.refresh();
            }
        }
    }

    fn run_plain(
        &mut self,
        change: impl FnOnce(&mut Workspace) -> Result<(), WorkspaceError>,
        done: &str,
    ) {
        match self.shared.change(change) {
            Ok(()) => self.notify(done),
            Err(error) => self.fail(error.to_string()),
        }
        self.refresh();
    }

    /// Copies a file into the project's uploads and returns its address.
    pub fn upload(&mut self, file: &Path) -> Result<String, String> {
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("The file has no usable name.")?;
        let bytes = std::fs::read(file).map_err(|error| format!("{name}: {error}"))?;
        let upload = self
            .shared
            .change(|workspace| workspace.add_upload(name, &bytes))
            .map_err(|error| error.to_string())?;
        Ok(upload.url)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use tables_core::ProjectFile;

    /// A project with one section of every kind, in a folder of its own.
    pub fn demo() -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.tables");
        let mut project = Project::starter("Demo");
        project.pages.push(Page::new("About us", "about"));
        for schema in tables_site::schema::schemas() {
            let mut section = Section::new(schema.kind);
            section.fields = schema.starter.clone();
            project.pages[0].sections.push(section);
        }
        ProjectFile::new("demo", project).save(&path).unwrap();
        let editor = Editor::open(&path).unwrap();
        (dir, editor)
    }

    #[test]
    fn opening_selects_the_home_page() {
        let (_dir, editor) = demo();
        assert_eq!(editor.current_page().unwrap().title, "Home");
        assert!(editor.selected.is_none());
        assert_eq!(editor.op_lang(), None);
    }

    #[test]
    fn a_new_section_is_selected_and_typing_is_one_undo_step() {
        let (_dir, mut editor) = demo();
        let page = editor.page.clone().unwrap();
        editor.apply(Action::Apply(Op::AddSection {
            page: page.clone(),
            lang: None,
            kind: "RichText".into(),
            fields: Map::new(),
            index: Some(0),
        }));
        let section = editor.selected_section().unwrap().clone();
        assert_eq!(section.kind, "RichText");

        for text in ["H", "He", "Hey"] {
            let path = FieldPath::top("heading");
            editor.apply(Action::Type(
                Op::UpdateSection {
                    page: page.clone(),
                    lang: None,
                    section: section.id.clone(),
                    fields: path.patch(&section, json!(text)),
                },
                format!("{}:{}", section.id, path.name()),
            ));
        }
        assert_eq!(editor.selected_section().unwrap().text("heading"), "Hey");
        editor.apply(Action::Undo);
        assert_eq!(editor.selected_section().unwrap().text("heading"), "");
        editor.apply(Action::Undo);
        assert!(editor.selected.is_none(), "the section itself is undone");
    }

    #[test]
    fn list_items_are_patched_in_place() {
        let (_dir, editor) = demo();
        let boxes = editor
            .current_page()
            .unwrap()
            .sections
            .iter()
            .find(|s| s.kind == "Boxes")
            .unwrap();
        let path = FieldPath::item("boxes", 1, "heading");
        assert_eq!(path.get(boxes), Some(&json!("Second")));
        let fields = path.patch(boxes, json!("Changed"));
        assert_eq!(fields["boxes"][1]["heading"], "Changed");
        assert_eq!(fields["boxes"][0]["heading"], "First");
        let cleared = path.patch(boxes, Value::Null);
        assert!(cleared["boxes"][1].get("heading").is_none());
    }

    #[test]
    fn deleting_the_open_page_moves_to_another() {
        let (_dir, mut editor) = demo();
        let home = editor.page.clone().unwrap();
        editor.apply(Action::Apply(Op::DeletePage { id: home.clone() }));
        assert_eq!(editor.current_page().unwrap().title, "About us");
        editor.apply(Action::Undo);
        assert!(editor.snap.project.page(&home).is_some());
    }

    #[test]
    fn mistakes_are_reported_not_fatal() {
        let (_dir, mut editor) = demo();
        editor.apply(Action::Apply(Op::DeletePage { id: "nope".into() }));
        assert!(editor.current_status().unwrap().error);
    }

    #[test]
    fn the_preview_serves_the_draft() {
        let (_dir, mut editor) = demo();
        let url = editor.preview_url().unwrap();
        assert!(url.starts_with("http://127.0.0.1:"));
        assert_eq!(editor.preview_url().unwrap(), url, "started once");
        assert!(editor.preview_address(&url).ends_with('/'));
    }
}
