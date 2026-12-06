//! A project open for editing.
//!
//! A [`Workspace`] is the project file plus what the editor keeps around it:
//! the last published state, the history, undo and redo, the uploads folder
//! and the current preview. It touches the file system and nothing else, so
//! it can be tested without a server.
//!
//! A `.tables` file holds all of that in one zip archive (see
//! [`tables_core::package`]). While the project is open the archive is
//! unpacked into a working folder in the user's cache, edits are saved there
//! at once, and the archive is written again a moment later, so that typing
//! does not rewrite every uploaded file on each key. A working folder that
//! is ahead of its archive (after a crash) is picked up again on the next
//! open. Only the published site is written beside the file:
//!
//! ```text
//! site.tables                the project, its uploads and its history
//! dist/                      the published site (or wherever --out points)
//! ```
//!
//! A project of the earlier versions stays as it is, beside `site.json.cms`:
//!
//! ```text
//! site.json.cms              the project being edited (the draft)
//! uploads/                   uploaded files, served at /uploads/
//! .tables/site/published.json  the project as last published
//! .tables/site/history.json    earlier states of pages and articles
//! ```
//!
//! [`convert`] turns such a project into a `.tables` file.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tables_core::mime::guess_mime_type;
use tables_core::model::{now_millis, Millis};
use tables_core::package::{self, Source};
use tables_core::{apply, Applied, History, Op, Project, ProjectFile, Upload, PROJECT_EXTENSION};
use tables_site::{BuildOptions, Mode, Site};

/// How many steps of undo are kept for a session.
const UNDO_LIMIT: usize = 50;
/// The file inside the output folder that lists what a publish wrote.
const MANIFEST: &str = ".tables-manifest.json";

/// What can go wrong while editing.
#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    /// The request itself is wrong; nothing was changed.
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Core(#[from] tables_core::Error),
    #[error("{context}: {source}")]
    Io {
        context: String,
        source: std::io::Error,
    },
}

impl WorkspaceError {
    /// Whether the caller, not the disk, is at fault.
    pub fn is_invalid(&self) -> bool {
        matches!(
            self,
            WorkspaceError::Invalid(_) | WorkspaceError::Core(tables_core::Error::Invalid(_))
        )
    }
}

type Result<T> = std::result::Result<T, WorkspaceError>;

fn io(context: impl Into<String>) -> impl FnOnce(std::io::Error) -> WorkspaceError {
    let context = context.into();
    move |source| WorkspaceError::Io { context, source }
}

/// The published snapshot as stored.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Published {
    published_at: Millis,
    project: Project,
}

/// What differs between the draft and the published site.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// Whether the project has ever been published.
    pub published: bool,
    /// One line per difference: "Page Home changed", "Article Post added".
    pub items: Vec<String>,
}

/// The outcome of a publish.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishReport {
    pub folder: String,
    pub files: usize,
    pub uploads: usize,
    pub removed: usize,
}

/// The least time between two writes of the archive while edits keep coming.
const PACK_EVERY: Duration = Duration::from_secs(2);
/// How long after the last edit the archive is brought up to date.
const PACK_WHEN_IDLE: Duration = Duration::from_millis(800);
/// Marks a working folder that is ahead of its archive.
const DIRTY: &str = ".dirty";
/// Held locked by the workspace that owns a working folder.
const LOCK: &str = "lock";

/// Where an open project keeps its files.
enum Store {
    /// The earlier form: the JSON file with its folders beside it.
    Loose,
    /// A `.tables` archive, unpacked into a working folder.
    Packed(Work),
}

/// The working folder of an open `.tables` file.
struct Work {
    dir: PathBuf,
    /// Kept open and locked for as long as the folder is in use.
    lock: Option<File>,
    /// Whether the folder holds changes the archive does not.
    dirty: bool,
    changed_at: Instant,
    packed_at: Option<Instant>,
}

/// A project open for editing.
pub struct Workspace {
    path: PathBuf,
    store: Store,
    out_dir: PathBuf,
    file: ProjectFile,
    published: Option<Published>,
    history: History,
    undo: Vec<Project>,
    redo: Vec<Project>,
    revision: u64,
    preview: Arc<Site>,
    /// The key and time of the last edit made by [`Workspace::apply_merging`].
    last_merge: Option<(String, std::time::Instant)>,
}

/// How long after an edit a following edit to the same thing still counts as
/// part of it.
const MERGE_WINDOW: std::time::Duration = std::time::Duration::from_secs(2);

impl Workspace {
    /// Opens a project file for editing. `out_dir` is where a publish writes
    /// the site; `dist` beside the project file when left out.
    pub fn open(path: &Path, out_dir: Option<&Path>) -> Result<Self> {
        let (store, file) = if package::is_package(path) {
            let work = Work::open(path)?;
            let name = tables_core::project_file::name_from_path(path);
            match ProjectFile::load_json(&work.dir.join(package::PROJECT), &name) {
                Ok(file) => (Store::Packed(work), file),
                Err(error) => {
                    let missing = !work.dir.join(package::PROJECT).exists();
                    work.discard();
                    // Reading the archive itself names the file in the error.
                    return Err(if missing {
                        ProjectFile::load(path).err().unwrap_or(error).into()
                    } else {
                        error.into()
                    });
                }
            }
        } else {
            (Store::Loose, ProjectFile::load(path)?)
        };
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let out_dir = out_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| dir.join("dist"));
        let mut workspace = Workspace {
            path: path.to_path_buf(),
            store,
            out_dir,
            preview: Arc::new(Site::default()),
            file,
            published: None,
            history: History::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 1,
            last_merge: None,
        };
        workspace.published = read_json(&workspace.sidecar("published.json"));
        workspace.history = read_json(&workspace.sidecar("history.json")).unwrap_or_default();
        workspace.rebuild();
        Ok(workspace)
    }

    fn dir(&self) -> &Path {
        self.path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    }

    fn sidecar(&self, name: &str) -> PathBuf {
        match &self.store {
            Store::Packed(work) => work.dir.join(name),
            Store::Loose => {
                let stem = tables_core::project_file::name_from_path(&self.path);
                self.dir().join(".tables").join(stem).join(name)
            }
        }
    }

    /// The folder uploaded files are kept in while the project is open. For
    /// a `.tables` file this is its working folder, not a folder beside it.
    pub fn uploads_dir(&self) -> PathBuf {
        match &self.store {
            Store::Packed(work) => work.dir.join("uploads"),
            Store::Loose => self.dir().join("uploads"),
        }
    }

    /// Whether the project is one `.tables` file, not the earlier form.
    pub fn is_packed(&self) -> bool {
        matches!(self.store, Store::Packed(_))
    }

    /// Whether this open picked up changes a crash had left unwritten.
    pub fn has_unwritten_changes(&self) -> bool {
        matches!(&self.store, Store::Packed(work) if work.dirty)
    }

    /// Notes that the working folder changed, and writes the archive unless
    /// it was written a moment ago.
    fn touch(&mut self) -> Result<()> {
        let Store::Packed(work) = &mut self.store else {
            return Ok(());
        };
        if !work.dirty {
            fs::write(work.dir.join(DIRTY), b"").map_err(io("cannot mark the working folder"))?;
            work.dirty = true;
        }
        work.changed_at = Instant::now();
        if work.packed_at.is_none_or(|at| at.elapsed() >= PACK_EVERY) {
            self.flush()?;
        }
        Ok(())
    }

    /// Brings the `.tables` file up to date with every change made so far.
    pub fn flush(&mut self) -> Result<()> {
        let Store::Packed(work) = &mut self.store else {
            return Ok(());
        };
        if !work.dirty {
            return Ok(());
        }
        package::write(&self.path, work.entries()?)?;
        work.packed_at = Some(Instant::now());
        work.dirty = false;
        let _ = fs::remove_file(work.dir.join(DIRTY));
        Ok(())
    }

    /// Brings the `.tables` file up to date once the edits have paused.
    /// Called every little while by whoever keeps the workspace open.
    pub fn flush_if_idle(&mut self) -> Result<()> {
        match &self.store {
            Store::Packed(work) if work.dirty && work.changed_at.elapsed() >= PACK_WHEN_IDLE => {
                self.flush()
            }
            _ => Ok(()),
        }
    }

    pub fn project(&self) -> &Project {
        &self.file.data
    }

    pub fn name(&self) -> &str {
        &self.file.name
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn out_dir(&self) -> &Path {
        &self.out_dir
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// A number that goes up with every change to the draft.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The draft as a built site, drafts included.
    pub fn preview(&self) -> Arc<Site> {
        Arc::clone(&self.preview)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn published_at(&self) -> Option<Millis> {
        self.published.as_ref().map(|p| p.published_at)
    }

    fn rebuild(&mut self) {
        let options = BuildOptions {
            mode: Mode::Preview,
            year: None,
        };
        self.preview = Arc::new(tables_site::build(&self.file.data, &options));
    }

    /// Saves the draft and everything that follows from a change to it.
    fn changed(&mut self, before: Project) -> Result<()> {
        self.last_merge = None;
        self.push_undo(before);
        self.commit()
    }

    fn push_undo(&mut self, before: Project) {
        self.undo.push(before);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn commit(&mut self) -> Result<()> {
        self.revision += 1;
        self.rebuild();
        match &self.store {
            Store::Packed(work) => self.file.save_json(&work.dir.join(package::PROJECT))?,
            Store::Loose => self.file.save(&self.path)?,
        }
        write_json(&self.sidecar("history.json"), &self.history)?;
        self.touch()
    }

    /// Applies one edit operation, records it in the history and saves.
    pub fn apply(&mut self, op: Op) -> Result<Applied> {
        let before = self.file.data.clone();
        let applied = apply(&mut self.file.data, op)?;
        self.history
            .record(&before, applied.kind, &applied.target, &applied.label);
        self.changed(before)?;
        Ok(applied)
    }

    /// Applies an edit that is one step of a longer one, such as a keystroke
    /// in a text. Steps with the same `key` that follow each other closely
    /// count as a single change: one undo step and one history entry for the
    /// whole run of typing, not one per letter.
    pub fn apply_merging(&mut self, op: Op, key: &str) -> Result<Applied> {
        let now = std::time::Instant::now();
        let continues = self
            .last_merge
            .as_ref()
            .is_some_and(|(last, at)| last == key && now.duration_since(*at) < MERGE_WINDOW);
        let before = self.file.data.clone();
        let applied = apply(&mut self.file.data, op)?;
        if !continues {
            self.history
                .record(&before, applied.kind, &applied.target, &applied.label);
            self.push_undo(before);
        }
        self.redo.clear();
        self.last_merge = Some((key.to_string(), now));
        self.commit()?;
        Ok(applied)
    }

    /// Takes back the last change of this session.
    pub fn undo(&mut self) -> Result<()> {
        let Some(previous) = self.undo.pop() else {
            return Err(WorkspaceError::Invalid("There is nothing to undo.".into()));
        };
        self.last_merge = None;
        self.redo
            .push(std::mem::replace(&mut self.file.data, previous));
        self.commit()
    }

    /// Reapplies the change the last undo took back.
    pub fn redo(&mut self) -> Result<()> {
        let Some(next) = self.redo.pop() else {
            return Err(WorkspaceError::Invalid("There is nothing to redo.".into()));
        };
        self.undo.push(std::mem::replace(&mut self.file.data, next));
        self.commit()
    }

    /// Puts a page or article back the way a history entry recorded it.
    pub fn restore(&mut self, entry_id: &str) -> Result<String> {
        let before = self.file.data.clone();
        let label = self.history.restore(&mut self.file.data, entry_id)?;
        self.changed(before)?;
        Ok(label)
    }

    /// What differs between the draft and the published site.
    pub fn changes(&self) -> Changes {
        let Some(published) = &self.published else {
            return Changes {
                published: false,
                items: vec!["Nothing is published yet.".into()],
            };
        };
        let (draft, live) = (&self.file.data, &published.project);
        let mut items = Vec::new();
        for page in &draft.pages {
            match live.page(&page.id) {
                None => items.push(format!("Page {} added", page.title)),
                Some(old) if old != page => items.push(format!("Page {} changed", page.title)),
                Some(_) => {}
            }
        }
        for page in &live.pages {
            if draft.page(&page.id).is_none() {
                items.push(format!("Page {} deleted", page.title));
            }
        }
        let order = |project: &Project| -> Vec<String> {
            project
                .pages
                .iter()
                .map(|p| p.id.clone())
                .filter(|id| draft.page(id).is_some() && live.page(id).is_some())
                .collect()
        };
        if order(draft) != order(live) {
            items.push("Page order changed".into());
        }
        for article in &draft.blog_articles {
            match live.blog_articles.iter().find(|a| a.id == article.id) {
                None => items.push(format!("Article {} added", article.title)),
                Some(old) if old != article => {
                    items.push(format!("Article {} changed", article.title))
                }
                Some(_) => {}
            }
        }
        for article in &live.blog_articles {
            if !draft.blog_articles.iter().any(|a| a.id == article.id) {
                items.push(format!("Article {} deleted", article.title));
            }
        }
        if draft.page_groups != live.page_groups {
            items.push("Page groups changed".into());
        }
        if draft.settings != live.settings {
            items.push("Site settings changed".into());
        }
        if draft.extensions != live.extensions {
            items.push("Extensions changed".into());
        }
        if draft.tables != live.tables || draft.acl != live.acl {
            items.push("Data tables changed".into());
        }
        Changes {
            published: true,
            items,
        }
    }

    /// Whether the draft differs from what is published.
    pub fn has_unpublished_changes(&self) -> bool {
        self.published
            .as_ref()
            .is_none_or(|p| p.project != self.file.data)
    }

    /// Publishes the draft: builds the site as visitors get it into the
    /// output folder, with the uploads, and remembers this state as the
    /// published one. Files an earlier publish wrote that are no longer part
    /// of the site are removed; anything else in the folder is left alone.
    ///
    /// This writes to a local folder only. Nothing is sent anywhere.
    pub fn publish(&mut self) -> Result<PublishReport> {
        let problems = self.file.data.validate();
        if !problems.is_empty() {
            return Err(WorkspaceError::Invalid(problems.join(" ")));
        }
        let site = tables_site::build(&self.file.data, &BuildOptions::default());
        let out = self.out_dir.clone();
        site.write_to(&out)
            .map_err(io(format!("cannot write the site to {}", out.display())))?;
        let mut written: BTreeSet<String> = site.files.keys().cloned().collect();

        let mut uploads = 0;
        for upload in self.uploads()? {
            let target = out.join("uploads").join(&upload.name);
            fs::create_dir_all(out.join("uploads"))
                .map_err(io("cannot create the uploads folder"))?;
            fs::copy(self.uploads_dir().join(&upload.name), &target)
                .map_err(io(format!("cannot copy the upload {}", upload.name)))?;
            written.insert(format!("uploads/{}", upload.name));
            uploads += 1;
        }

        let manifest = out.join(MANIFEST);
        let earlier: BTreeSet<String> = read_json(&manifest).unwrap_or_default();
        let mut removed = 0;
        for stale in earlier.difference(&written) {
            // Only plain relative paths from our own manifest are removed.
            if stale
                .split('/')
                .all(|part| !part.is_empty() && part != ".." && part != ".")
                && fs::remove_file(out.join(stale)).is_ok()
            {
                removed += 1;
            }
        }
        write_json(&manifest, &written)?;

        let published = Published {
            published_at: now_millis(),
            project: self.file.data.clone(),
        };
        write_json(&self.sidecar("published.json"), &published)?;
        self.published = Some(published);
        self.touch()?;
        self.flush()?;
        Ok(PublishReport {
            folder: out.display().to_string(),
            files: site.files.len(),
            uploads,
            removed,
        })
    }

    /// Throws the unpublished changes away: the draft goes back to the
    /// published state. The discard can be undone.
    pub fn discard(&mut self) -> Result<()> {
        let Some(published) = &self.published else {
            return Err(WorkspaceError::Invalid(
                "Nothing is published yet, so there is nothing to go back to.".into(),
            ));
        };
        if published.project == self.file.data {
            return Err(WorkspaceError::Invalid(
                "There are no unpublished changes.".into(),
            ));
        }
        let before = std::mem::replace(&mut self.file.data, published.project.clone());
        self.changed(before)
    }

    /// The uploaded files, by name.
    pub fn uploads(&self) -> Result<Vec<Upload>> {
        let dir = self.uploads_dir();
        let mut uploads = Vec::new();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(uploads),
            Err(error) => return Err(io("cannot list the uploads")(error)),
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_string();
            if !metadata.is_file() || name.starts_with('.') {
                continue;
            }
            uploads.push(Upload {
                id: name.clone(),
                url: format!("/uploads/{name}"),
                mime_type: guess_mime_type(Path::new(&name)).to_string(),
                size: metadata.len(),
                name,
                ..Upload::default()
            });
        }
        uploads.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(uploads)
    }

    /// Stores an uploaded file. The name is made safe for a URL, and a
    /// number is added when a file of that name already exists.
    pub fn add_upload(&mut self, name: &str, contents: &[u8]) -> Result<Upload> {
        let safe = safe_file_name(name)
            .ok_or_else(|| WorkspaceError::Invalid("The file needs a name.".into()))?;
        let dir = self.uploads_dir();
        fs::create_dir_all(&dir).map_err(io("cannot create the uploads folder"))?;
        let (stem, extension) = match safe.rsplit_once('.') {
            Some((stem, extension)) => (stem.to_string(), format!(".{extension}")),
            None => (safe.clone(), String::new()),
        };
        let mut file_name = safe;
        let mut n = 2;
        while dir.join(&file_name).exists() {
            file_name = format!("{stem}-{n}{extension}");
            n += 1;
        }
        fs::write(dir.join(&file_name), contents)
            .map_err(io(format!("cannot store {file_name}")))?;
        self.revision += 1;
        self.touch()?;
        Ok(Upload {
            id: file_name.clone(),
            url: format!("/uploads/{file_name}"),
            mime_type: guess_mime_type(Path::new(&file_name)).to_string(),
            size: contents.len() as u64,
            name: file_name,
            ..Upload::default()
        })
    }

    /// Deletes an uploaded file.
    pub fn delete_upload(&mut self, name: &str) -> Result<()> {
        let path = self
            .upload_path(name)
            .ok_or_else(|| WorkspaceError::Invalid(format!("There is no upload named {name}.")))?;
        fs::remove_file(path).map_err(io(format!("cannot delete {name}")))?;
        self.revision += 1;
        self.touch()
    }

    /// The path of an upload, when the name is a plain file name of a file
    /// that exists. Names with folders in them never resolve.
    pub fn upload_path(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) {
            return None;
        }
        let path = self.uploads_dir().join(name);
        path.is_file().then_some(path)
    }
}

impl Drop for Workspace {
    /// Writes what is still unwritten and gives the working folder up. When
    /// the write fails the folder stays, and the next open picks it up.
    fn drop(&mut self) {
        let written = self.flush().is_ok();
        if let Store::Packed(work) = &mut self.store {
            if written {
                work.lock = None;
                let _ = fs::remove_dir_all(&work.dir);
            }
        }
    }
}

/// Counts the working folders this process made, to tell them apart.
static OPENED: AtomicU64 = AtomicU64::new(0);

impl Work {
    /// Where the working folders are kept: the user's cache.
    fn base() -> PathBuf {
        dirs::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("tables-cms")
            .join("open")
    }

    /// The working folder for a `.tables` file. A folder an earlier run left
    /// ahead of the archive is taken over as it is; otherwise the archive is
    /// unpacked into a new one. Folders in use by a running editor are held
    /// locked and are left alone.
    fn open(path: &Path) -> Result<Work> {
        let base = Self::base();
        fs::create_dir_all(&base).map_err(io("cannot create the working folder"))?;
        let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let key = format!("{:016x}-", fnv(full.to_string_lossy().as_bytes()));

        let mut adopted = None;
        for entry in fs::read_dir(&base).into_iter().flatten().flatten() {
            if !entry.file_name().to_string_lossy().starts_with(&key) {
                continue;
            }
            let dir = entry.path();
            let Some(lock) = lock(&dir) else {
                continue;
            };
            let ahead = dir.join(DIRTY).exists() && dir.join(package::PROJECT).is_file();
            if ahead && adopted.is_none() {
                adopted = Some(Work {
                    dir,
                    lock: Some(lock),
                    dirty: true,
                    changed_at: Instant::now(),
                    packed_at: None,
                });
            } else {
                drop(lock);
                let _ = fs::remove_dir_all(&dir);
            }
        }
        if let Some(work) = adopted {
            return Ok(work);
        }

        let n = OPENED.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("{key}{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(io("cannot create the working folder"))?;
        let work = Work {
            lock: lock(&dir),
            dir,
            dirty: false,
            changed_at: Instant::now(),
            packed_at: None,
        };
        if let Err(error) = package::unpack(path, &work.dir) {
            work.discard();
            return Err(error.into());
        }
        Ok(work)
    }

    /// Stops as a crash would: nothing more is written and the lock is let
    /// go, with the working folder left behind.
    #[cfg(test)]
    fn abandon(&mut self) {
        self.lock = None;
        self.dirty = false;
        self.dir = self.dir.join("gone");
    }

    /// Removes the working folder without writing anything back.
    fn discard(mut self) {
        self.lock = None;
        let _ = fs::remove_dir_all(&self.dir);
    }

    /// What goes into the archive: the documents and the uploads.
    fn entries(&self) -> Result<Vec<(String, Source)>> {
        let mut entries = Vec::new();
        for name in [package::PROJECT, package::PUBLISHED, package::HISTORY] {
            let file = self.dir.join(name);
            if file.is_file() {
                entries.push((name.to_string(), Source::File(file)));
            }
        }
        entries.extend(upload_entries(&self.dir.join("uploads"))?);
        Ok(entries)
    }
}

/// Takes the lock of a working folder; `None` when another editor holds it.
fn lock(dir: &Path) -> Option<File> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}

/// The files of an uploads folder as entries of a package, by name.
fn upload_entries(dir: &Path) -> Result<Vec<(String, Source)>> {
    let mut entries = Vec::new();
    let listing = match fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(entries),
        Err(error) => return Err(io("cannot list the uploads")(error)),
    };
    for entry in listing.flatten() {
        let name = format!(
            "{}{}",
            package::UPLOADS,
            entry.file_name().to_string_lossy()
        );
        if package::is_entry(&name) && entry.path().is_file() {
            entries.push((name, Source::File(entry.path())));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// A hash that stays the same from one version of the program to the next.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Turns a project of the earlier form into one `.tables` file: the JSON,
/// the uploads folder beside it, the history and the published state. The
/// earlier files are left as they are. `target` defaults to the same name
/// with the new extension, and a file already there is never overwritten.
pub fn convert(path: &Path, target: Option<&Path>) -> Result<PathBuf> {
    if package::is_package(path) {
        return Err(WorkspaceError::Invalid(format!(
            "{} is a {PROJECT_EXTENSION} file already.",
            path.display()
        )));
    }
    let file = ProjectFile::load(path)?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stem = tables_core::project_file::name_from_path(path);
    let target = target
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dir.join(format!("{stem}{PROJECT_EXTENSION}")));
    if target.exists() {
        return Err(WorkspaceError::Invalid(format!(
            "{} already exists.",
            target.display()
        )));
    }
    let json = file.to_json()?.into_bytes();
    let mut entries = vec![(package::PROJECT.to_string(), Source::Bytes(json))];
    for name in [package::PUBLISHED, package::HISTORY] {
        let sidecar = dir.join(".tables").join(&stem).join(name);
        if sidecar.is_file() {
            entries.push((name.to_string(), Source::File(sidecar)));
        }
    }
    entries.extend(upload_entries(&dir.join("uploads"))?);
    package::write(&target, entries)?;
    Ok(target)
}

/// A file name that is safe on disk and in a URL: the stem as a slug, the
/// extension in lower case.
pub fn safe_file_name(name: &str) -> Option<String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, extension),
        _ => (name, ""),
    };
    let stem = tables_core::slugify(stem);
    let extension: String = extension
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    match (stem.is_empty(), extension.is_empty()) {
        (true, _) => None,
        (false, true) => Some(stem),
        (false, false) => Some(format!("{stem}.{extension}")),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let context = || format!("cannot write {}", path.display());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io(context()))?;
    }
    let text = serde_json::to_string(value).map_err(tables_core::Error::from)?;
    fs::write(path, text).map_err(io(context()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn workspace() -> (TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("site.tables");
        let mut project = Project::starter("Site");
        project.settings.domain = "example.com".into();
        ProjectFile::new("site", project).save(&path).unwrap();
        let workspace = Workspace::open(&path, None).unwrap();
        (dir, workspace)
    }

    fn add_page(workspace: &mut Workspace, title: &str) -> String {
        workspace
            .apply(Op::AddPage {
                title: title.into(),
                slug: None,
                index: None,
            })
            .unwrap()
            .created
            .unwrap()
    }

    #[test]
    fn a_tables_file_holds_the_project_its_uploads_and_its_history() {
        let (dir, mut workspace) = workspace();
        assert!(workspace.is_packed());
        add_page(&mut workspace, "About");
        workspace.add_upload("Photo.JPG", b"jpeg").unwrap();
        workspace.publish().unwrap();
        let uploads = workspace.uploads_dir();
        assert!(uploads.join("photo.jpg").is_file());
        drop(workspace);

        // Nothing but the file and the published site is beside it, and the
        // working folder is gone once the project is closed.
        let mut beside: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        beside.sort();
        assert_eq!(beside, ["dist", "site.tables"]);
        assert!(!uploads.exists());

        let path = dir.path().join("site.tables");
        assert_eq!(
            package::names(&path).unwrap(),
            [
                "history.json",
                "project.json",
                "published.json",
                "uploads/photo.jpg"
            ]
        );
        let again = Workspace::open(&path, None).unwrap();
        assert_eq!(again.project().pages.len(), 2);
        assert_eq!(again.uploads().unwrap()[0].name, "photo.jpg");
        assert!(again.published_at().is_some());
        assert!(!again.has_unpublished_changes());
        assert!(!again.history().entries.is_empty());
    }

    #[test]
    fn edits_made_just_before_a_crash_are_picked_up_again() {
        let (dir, mut workspace) = workspace();
        let path = dir.path().join("site.tables");
        add_page(&mut workspace, "Written at once");
        // The archive was written a moment ago, so this one waits its turn.
        add_page(&mut workspace, "Still in the working folder");
        workspace.add_upload("late.txt", b"late").unwrap();
        assert!(workspace.has_unwritten_changes());
        assert_eq!(ProjectFile::load(&path).unwrap().data.pages.len(), 2);
        if let Store::Packed(work) = &mut workspace.store {
            work.abandon();
        }
        drop(workspace);

        let mut again = Workspace::open(&path, None).unwrap();
        assert_eq!(again.project().pages.len(), 3);
        assert!(again.has_unwritten_changes());
        again.flush().unwrap();
        assert_eq!(ProjectFile::load(&path).unwrap().data.pages.len(), 3);
        assert!(package::read(&path, "uploads/late.txt").unwrap().is_some());
    }

    #[test]
    fn a_pause_in_the_edits_brings_the_file_up_to_date() {
        let (dir, mut workspace) = workspace();
        let path = dir.path().join("site.tables");
        add_page(&mut workspace, "One");
        add_page(&mut workspace, "Two");
        workspace.flush_if_idle().unwrap();
        assert_eq!(ProjectFile::load(&path).unwrap().data.pages.len(), 2);
        std::thread::sleep(PACK_WHEN_IDLE);
        workspace.flush_if_idle().unwrap();
        assert_eq!(ProjectFile::load(&path).unwrap().data.pages.len(), 3);
        assert!(!workspace.has_unwritten_changes());
    }

    #[test]
    fn two_editors_on_one_file_do_not_share_a_working_folder() {
        let (dir, mut first) = workspace();
        let path = dir.path().join("site.tables");
        add_page(&mut first, "One");
        add_page(&mut first, "Two");
        let second = Workspace::open(&path, None).unwrap();
        assert_ne!(first.uploads_dir(), second.uploads_dir());
        assert_eq!(second.project().pages.len(), 2);
        drop(second);
        assert!(first.uploads_dir().is_dir());
    }

    #[test]
    fn a_project_of_the_earlier_form_still_opens_and_converts() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("site.json.cms");
        ProjectFile::new("site", Project::starter("Site"))
            .save(&old)
            .unwrap();
        let mut workspace = Workspace::open(&old, None).unwrap();
        assert!(!workspace.is_packed());
        add_page(&mut workspace, "About");
        workspace.add_upload("logo.svg", b"<svg/>").unwrap();
        workspace.publish().unwrap();
        assert!(dir.path().join("uploads/logo.svg").is_file());
        assert!(dir.path().join(".tables/site/history.json").is_file());
        drop(workspace);

        let new = convert(&old, None).unwrap();
        assert_eq!(new, dir.path().join("site.tables"));
        assert!(old.is_file());
        assert_eq!(
            package::names(&new).unwrap(),
            [
                "history.json",
                "project.json",
                "published.json",
                "uploads/logo.svg"
            ]
        );
        let converted = Workspace::open(&new, None).unwrap();
        assert_eq!(converted.project().pages.len(), 2);
        assert!(converted.upload_path("logo.svg").is_some());
        assert!(!converted.has_unpublished_changes());

        let error = convert(&old, None).unwrap_err().to_string();
        assert!(error.contains("already exists"), "{error}");
        let error = convert(&new, None).unwrap_err().to_string();
        assert!(error.contains("already"), "{error}");
    }

    #[test]
    fn edits_are_saved_and_previewed_at_once() {
        let (dir, mut workspace) = workspace();
        assert_eq!(workspace.revision(), 1);
        add_page(&mut workspace, "About");
        assert_eq!(workspace.revision(), 2);
        assert!(workspace.preview().text("about/index.html").is_some());
        let on_disk = ProjectFile::load(&dir.path().join("site.tables")).unwrap();
        assert_eq!(on_disk.data.pages.len(), 2);

        let reopened = Workspace::open(workspace.path(), None).unwrap();
        assert_eq!(
            reopened.history().entries.len(),
            1,
            "the history survives a restart"
        );
    }

    #[test]
    fn a_refused_edit_changes_nothing() {
        let (_dir, mut workspace) = workspace();
        let error = workspace
            .apply(Op::DeletePage { id: "ghost".into() })
            .unwrap_err();
        assert!(error.is_invalid());
        assert_eq!(workspace.revision(), 1);
        assert!(!workspace.can_undo());
    }

    #[test]
    fn undo_and_redo() {
        let (_dir, mut workspace) = workspace();
        let about = add_page(&mut workspace, "About");
        assert!(workspace.can_undo() && !workspace.can_redo());
        workspace.undo().unwrap();
        assert!(workspace.project().page(&about).is_none());
        assert!(workspace.preview().text("about/index.html").is_none());
        workspace.redo().unwrap();
        assert!(workspace.project().page(&about).is_some());
        assert!(workspace.redo().unwrap_err().is_invalid());
        workspace.undo().unwrap();
        add_page(&mut workspace, "Other");
        assert!(!workspace.can_redo(), "a new edit clears the redo list");
    }

    #[test]
    fn typing_merges_into_one_undo_step() {
        let (_dir, mut workspace) = workspace();
        let home = workspace.project().pages[0].id.clone();
        let title = |text: &str| Op::UpdatePage {
            id: home.clone(),
            patch: json!({"title": text}).as_object().unwrap().clone(),
        };
        for text in ["W", "We", "Wel", "Welcome"] {
            workspace.apply_merging(title(text), "page-title").unwrap();
        }
        assert_eq!(workspace.project().pages[0].title, "Welcome");
        assert_eq!(workspace.history().entries.len(), 1);
        assert_eq!(workspace.revision(), 5, "every step is saved and previewed");
        workspace.undo().unwrap();
        assert_eq!(
            workspace.project().pages[0].title,
            "Home",
            "one undo takes the whole word back"
        );
        assert!(!workspace.can_undo());

        // Another key, or an ordinary edit in between, starts a new step.
        workspace.apply_merging(title("A"), "page-title").unwrap();
        workspace.apply_merging(title("B"), "other").unwrap();
        add_page(&mut workspace, "About");
        workspace.apply_merging(title("C"), "other").unwrap();
        assert_eq!(workspace.history().entries.len(), 5);
    }

    #[test]
    fn publish_writes_the_site_and_tracks_changes() {
        let (dir, mut workspace) = workspace();
        assert!(workspace.has_unpublished_changes());
        assert!(!workspace.changes().published);
        let about = add_page(&mut workspace, "About");
        fs::create_dir_all(workspace.uploads_dir()).unwrap();
        workspace.add_upload("Logo File.PNG", b"png").unwrap();

        let report = workspace.publish().unwrap();
        assert_eq!(report.uploads, 1);
        assert_eq!(report.removed, 0);
        let dist = dir.path().join("dist");
        assert!(dist.join("index.html").is_file());
        assert!(dist.join("about/index.html").is_file());
        assert!(dist.join("uploads/logo-file.png").is_file());
        assert!(dist.join("sitemap.xml").is_file());
        let home = fs::read_to_string(dist.join("index.html")).unwrap();
        assert!(
            home.contains("index, follow"),
            "the published site is indexable"
        );
        assert!(!home.contains("__tables"));
        assert!(!workspace.has_unpublished_changes());
        assert!(workspace.changes().items.is_empty());

        // A file of the user's own in the folder must survive later publishes.
        fs::write(dist.join("CNAME"), "example.com").unwrap();

        workspace.apply(Op::DeletePage { id: about }).unwrap();
        workspace
            .apply(Op::AddArticle {
                title: "Post".into(),
            })
            .unwrap();
        workspace
            .apply(Op::UpdateSettings {
                patch: json!({"siteName": "New"}).as_object().unwrap().clone(),
            })
            .unwrap();
        assert_eq!(
            workspace.changes().items,
            [
                "Page About deleted",
                "Article Post added",
                "Site settings changed"
            ]
        );
        assert!(
            dist.join("about/index.html").is_file(),
            "nothing changes on disk until published"
        );

        let report = workspace.publish().unwrap();
        assert_eq!(report.removed, 1);
        assert!(!dist.join("about/index.html").exists());
        assert!(dist.join("CNAME").is_file());

        let reopened = Workspace::open(workspace.path(), None).unwrap();
        assert!(
            !reopened.has_unpublished_changes(),
            "the published state survives a restart"
        );
        assert!(reopened.published_at().is_some());
    }

    #[test]
    fn publish_refuses_a_broken_project() {
        let dir = tempfile::tempdir().unwrap();
        // Slug problems cannot be made through operations, only by hand.
        let path = dir.path().join("site.tables");
        let mut project = Project::starter("Site");
        project.pages.push(tables_core::Page::new("Twin", "home"));
        ProjectFile::new("site", project).save(&path).unwrap();
        let mut workspace = Workspace::open(&path, None).unwrap();
        assert!(workspace.publish().unwrap_err().is_invalid());
        assert!(!dir.path().join("dist").exists());
    }

    #[test]
    fn discard_goes_back_to_the_published_state() {
        let (_dir, mut workspace) = workspace();
        assert!(
            workspace.discard().unwrap_err().is_invalid(),
            "nothing published yet"
        );
        workspace.publish().unwrap();
        assert!(workspace.discard().unwrap_err().is_invalid(), "no changes");
        let about = add_page(&mut workspace, "About");
        workspace.discard().unwrap();
        assert!(workspace.project().page(&about).is_none());
        assert!(!workspace.has_unpublished_changes());
        workspace.undo().unwrap();
        assert!(
            workspace.project().page(&about).is_some(),
            "a discard can be undone"
        );
    }

    #[test]
    fn restore_from_history() {
        let (_dir, mut workspace) = workspace();
        let home = workspace.project().pages[0].id.clone();
        workspace
            .apply(Op::UpdatePage {
                id: home,
                patch: json!({"title": "Welcome"}).as_object().unwrap().clone(),
            })
            .unwrap();
        let entry = workspace.history().entries[0].id.clone();
        assert_eq!(workspace.restore(&entry).unwrap(), "Restored page Home");
        assert_eq!(workspace.project().pages[0].title, "Home");
        assert!(workspace.can_undo());
    }

    #[test]
    fn uploads() {
        let (_dir, mut workspace) = workspace();
        assert!(workspace.uploads().unwrap().is_empty());
        let first = workspace
            .add_upload("../../Fotka Ľuby.JPG", b"one")
            .unwrap();
        assert_eq!(first.name, "fotka-luby.jpg");
        assert_eq!(first.url, "/uploads/fotka-luby.jpg");
        assert_eq!(first.mime_type, "image/jpeg");
        let second = workspace.add_upload("fotka luby.jpg", b"two!").unwrap();
        assert_eq!(second.name, "fotka-luby-2.jpg");
        assert_eq!(second.size, 4);
        assert_eq!(workspace.uploads().unwrap().len(), 2);
        assert!(workspace.add_upload("...", b"x").unwrap_err().is_invalid());

        assert!(workspace.upload_path("fotka-luby.jpg").is_some());
        assert!(workspace.upload_path("../site.tables").is_none());
        assert!(workspace.upload_path("a/b.jpg").is_none());
        assert!(workspace.upload_path("missing.jpg").is_none());

        workspace.delete_upload("fotka-luby.jpg").unwrap();
        assert!(workspace
            .delete_upload("fotka-luby.jpg")
            .unwrap_err()
            .is_invalid());
        assert!(workspace
            .delete_upload("../site.tables")
            .unwrap_err()
            .is_invalid());
        assert_eq!(workspace.uploads().unwrap().len(), 1);
    }

    #[test]
    fn safe_file_names() {
        assert_eq!(
            safe_file_name("My Photo.JPEG").as_deref(),
            Some("my-photo.jpeg")
        );
        assert_eq!(
            safe_file_name("C:\\x\\a b.tar.gz").as_deref(),
            Some("a-btar.gz")
        );
        assert_eq!(safe_file_name("README").as_deref(), Some("readme"));
        assert_eq!(safe_file_name(".htaccess").as_deref(), Some("htaccess"));
        assert_eq!(safe_file_name("  "), None);
        assert_eq!(safe_file_name("!!!.png"), None);
    }
}
