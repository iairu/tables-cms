//! The window: a bar across the top, pages and section kinds on the left,
//! the page in the middle, the inspector on the right.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{
    self, vec2, Align, Color32, Frame, Key, KeyboardShortcut, Layout, Margin, Modifiers, RichText,
    Sense, Stroke, Ui,
};
use tables_core::{Op, Project, ProjectFile, LEGACY_EXTENSION, PROJECT_EXTENSION};
use tables_site::schema;

use crate::assist::{self, Chat};
use crate::canvas::{self, Canvas};
use crate::editor::{Action, Device, Editor, View};
use crate::inspector::{self, caption, small_button};
use crate::panels;
use crate::prefs::{Prefs, SitePrefs, TokenSource};
use crate::publish::{self, Job};
use crate::theme::{self, body, mono, semi, Mode, PAL};

/// Projects opened lately, newest first.
#[derive(Default)]
struct Recent {
    paths: Vec<PathBuf>,
}

impl Recent {
    fn file() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("tables-cms").join("recent.json"))
    }

    fn load() -> Self {
        let paths = Self::file()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|text| serde_json::from_str::<Vec<PathBuf>>(&text).ok())
            .unwrap_or_default();
        Recent {
            paths: paths.into_iter().filter(|path| path.exists()).collect(),
        }
    }

    fn remember(&mut self, path: &Path) {
        self.paths.retain(|known| known != path);
        self.paths.insert(0, path.to_path_buf());
        self.paths.truncate(8);
        if let Some(file) = Self::file() {
            if let Some(folder) = file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            if let Ok(text) = serde_json::to_string_pretty(&self.paths) {
                let _ = std::fs::write(file, text);
            }
        }
    }
}

/// A picture of the window, taken once it has settled. Used by CI to keep
/// an eye on the interface, and for documentation.
struct Shot {
    path: PathBuf,
    frames: u32,
    since: std::time::Instant,
    asked: bool,
    done: Arc<AtomicBool>,
}

/// What to do on start, besides opening the window.
#[derive(Default)]
pub struct Options {
    pub project: Option<PathBuf>,
    /// Save a picture of the window here and quit.
    pub screenshot: Option<PathBuf>,
    /// Select this section of the first page (counted from 1).
    pub select: Option<usize>,
    /// The address (slug) of the page to open on.
    pub page: Option<String>,
    /// Draw the chrome dark or light, whatever the settings say.
    pub theme: Option<crate::theme::Mode>,
    pub device: Option<Device>,
    pub view: Option<View>,
    /// Do not read or write the list of recent projects.
    pub no_recent: bool,
    /// Show the publishing bar standing still at this share (0 to 100), for
    /// a picture of the window. Nothing is sent anywhere.
    pub publishing: Option<u32>,
    /// Open the software settings (`software`), the project settings
    /// (`project`) or the about box (`about`) for a picture of the window.
    pub dialog: Option<String>,
    /// `sample` fills the assistant pane with a sample conversation;
    /// `hidden` puts the pane away.
    pub assistant: Option<String>,
}

/// A box over the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Software,
    Project,
    About,
}

pub struct App {
    editor: Option<Editor>,
    recent: Recent,
    remember: bool,
    new_name: String,
    new_page: Option<String>,
    problem: Option<String>,
    shot: Option<Shot>,
    prefs: Prefs,
    dialog: Option<Dialog>,
    /// Whether the tokens in the open box are shown as written.
    show_tokens: bool,
    /// The deployment that is running, or the last one until dismissed.
    job: Option<Job>,
    /// The conversation with the assistant about the open site.
    chat: Chat,
}

impl App {
    pub fn new(options: Options) -> Self {
        let mut app = App {
            editor: None,
            recent: if options.no_recent {
                Recent::default()
            } else {
                Recent::load()
            },
            remember: !options.no_recent,
            new_name: String::new(),
            new_page: None,
            problem: None,
            prefs: {
                let mut prefs = if options.no_recent {
                    Prefs::in_memory()
                } else {
                    Prefs::load()
                };
                if let Some(mode) = options.theme {
                    prefs.theme = if mode == Mode::Light { "light" } else { "dark" }.into();
                }
                prefs
            },
            dialog: match options.dialog.as_deref() {
                Some("software") => Some(Dialog::Software),
                Some("project") => Some(Dialog::Project),
                Some("about") => Some(Dialog::About),
                _ => None,
            },
            show_tokens: false,
            job: None,
            chat: if options.assistant.as_deref() == Some("sample") {
                Chat::sample()
            } else {
                Chat::new(options.no_recent)
            },
            shot: options.screenshot.map(|path| Shot {
                path,
                frames: 0,
                since: std::time::Instant::now(),
                asked: false,
                done: Arc::new(AtomicBool::new(false)),
            }),
        };
        if options.assistant.as_deref() == Some("hidden") {
            app.prefs.assistant_hidden = true;
        }
        if let Some(path) = &options.project {
            app.open(path);
        }
        if let Some(editor) = &mut app.editor {
            if let Some(device) = options.device {
                editor.device = device;
            }
            if let Some(view) = options.view {
                editor.view = view;
            }
            if let Some(slug) = &options.page {
                let found = editor
                    .snap
                    .project
                    .pages
                    .iter()
                    .find(|page| &page.slug == slug);
                if let Some(page) = found {
                    editor.page = Some(page.id.clone());
                }
            }
            if let Some(number) = options.select {
                editor.selected = editor
                    .current_page()
                    .and_then(|page| page.sections.get(number.saturating_sub(1)))
                    .map(|section| section.id.clone());
                editor.reveal = true;
            }
            if let Some(share) = options.publishing {
                let project = publish::vercel_project(&editor.snap.project);
                let total = 48_u64 * 1_048_576;
                app.job = Some(Job::still(
                    &project,
                    tables_deploy::Progress::Uploading {
                        done: (share as usize * 214) / 100,
                        total: 214,
                        bytes_done: total * u64::from(share.min(100)) / 100,
                        bytes_total: total,
                    },
                ));
            }
        }
        app
    }

    /// Whether the chrome is dark or light.
    pub fn mode(&self) -> Mode {
        self.prefs.mode()
    }

    /// Opens a project. One of the earlier form (`.json.cms`, with its
    /// uploads in a folder beside it) is first gathered into a `.tables`
    /// file of the same name, and that file is opened; the earlier files are
    /// left as they are.
    pub fn open(&mut self, path: &Path) {
        let mut converted = false;
        let mut path = path.to_path_buf();
        if tables_core::is_legacy_name(&path)
            && path.is_file()
            && !tables_core::package::is_package(&path)
        {
            let stem = tables_core::project_file::name_from_path(&path);
            let target = path.with_file_name(format!("{stem}{PROJECT_EXTENSION}"));
            if !target.exists() {
                if let Err(error) = tables_server::convert(&path, Some(&target)) {
                    self.problem = Some(format!("{}: {error}", path.display()));
                    return;
                }
                converted = true;
                // What was remembered for the site follows it to the new file.
                let remembered = self.prefs.site(&path);
                if !remembered.is_empty() {
                    self.prefs.set_site(&target, remembered);
                    if self.remember {
                        self.prefs.save();
                    }
                }
            }
            path = target;
        }
        let path = path.as_path();
        match Editor::open(path) {
            Ok(mut editor) => {
                if converted {
                    editor.notify(format!(
                        "Gathered into one file, {}. The earlier files are untouched.",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                }
                if self.remember {
                    let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
                    self.recent.remember(&full);
                }
                self.editor = Some(editor);
                self.problem = None;
                if self.chat.lines.is_empty() || !self.chat.offline {
                    self.chat.reset();
                }
            }
            Err(error) => self.problem = Some(format!("{}: {error}", path.display())),
        }
    }

    fn create(&mut self, name: &str, path: &Path) {
        let mut path = path.to_path_buf();
        let stem = tables_core::project_file::name_from_path(&path);
        path.set_file_name(format!("{stem}{PROJECT_EXTENSION}"));
        let mut file = ProjectFile::new(&stem, Project::starter(name));
        match file.save(&path) {
            Ok(()) => self.open(&path),
            Err(error) => self.problem = Some(error.to_string()),
        }
    }

    #[cfg(test)]
    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    #[cfg(test)]
    pub fn editor_mut(&mut self) -> Option<&mut Editor> {
        self.editor.as_mut()
    }

    /// Draws one frame and applies what was asked for in it.
    pub fn frame(&mut self, ui: &mut Ui) {
        resize_edges(ui);
        let deploying = self.job.as_ref().is_some_and(Job::running);
        if let Some(editor) = &mut self.editor {
            editor.can_deploy = self.prefs.credentials(&editor.path).is_some();
            editor.deploying = deploying;
        }
        let Some(editor) = &self.editor else {
            let mut chrome = Chrome::default();
            let mut none = Vec::new();
            bare_title_bar(ui, &mut chrome);
            menu_bar(ui, None, &mut none, &mut chrome);
            if self
                .job
                .as_ref()
                .is_some_and(|job| publish::bar(ui, job).dismiss)
            {
                self.job = None;
            }
            self.dialogs(ui, &mut none, &mut chrome);
            self.assistant(ui, &mut none, &mut chrome);
            self.chrome(ui, chrome);
            self.welcome(ui);
            return;
        };
        let mut chrome = Chrome::default();
        // The preview server and other windows change nothing, but a file
        // dialog can take a while: draw from what the workspace holds now.
        let mut actions: Vec<Action> = Vec::new();
        let mut close = false;

        shortcuts(ui, editor, &mut actions);
        top_bar(ui, editor, &mut actions, &mut close, &mut chrome);
        menu_bar(ui, Some(editor), &mut actions, &mut chrome);
        if self
            .job
            .as_ref()
            .is_some_and(|job| publish::bar(ui, job).dismiss)
        {
            self.job = None;
        }
        status_bar(ui, editor);
        self.dialogs(ui, &mut actions, &mut chrome);
        self.assistant(ui, &mut actions, &mut chrome);
        self.left_panel(ui, &mut actions);
        let Some(editor) = &self.editor else { return };
        if editor.view != View::Page {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(PAL.bg))
                .show(ui, |ui| panels::show(ui, editor, &mut actions));
        } else {
            egui::Panel::right("inspector")
                .default_size(330.0)
                .size_range(280.0..=520.0)
                .frame(panel_frame())
                .show(ui, |ui| inspector::show(ui, editor, &mut actions));
        }
        let on_page = editor.view == View::Page;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(PAL.bg))
            .show(ui, |ui| match editor.current_page().filter(|_| on_page) {
                Some(page) => Canvas::new(
                    &editor.snap.project,
                    page,
                    &editor.lang,
                    editor.op_lang(),
                    &editor.uploads_dir,
                    editor.selected.as_deref(),
                    editor.editing.as_ref(),
                    editor.focus_editing,
                    editor.reveal,
                    editor.device,
                    &mut actions,
                )
                .show(ui),
                None if !on_page => {}
                None => {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("This site has no pages. Add one on the left.")
                                .color(PAL.text_soft),
                        );
                    });
                }
            });

        if let Some(editor) = &mut self.editor {
            if chrome.refresh {
                editor.refresh();
            }
            editor.focus_editing = false;
            editor.reveal = false;
            for action in actions {
                match action {
                    Action::Deploy => chrome.deploy = true,
                    Action::OpenSettings(project) => {
                        chrome.dialog = Some(if project {
                            Dialog::Project
                        } else {
                            Dialog::Software
                        });
                    }
                    other => editor.apply(other),
                }
            }
            if editor.current_status().is_some() {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        if chrome.deploy {
            self.deploy(ui.ctx(), None);
        }
        if close || chrome.close_site {
            self.editor = None;
            self.new_page = None;
            self.chat.reset();
        }
        self.chrome(ui, chrome);
    }

    /// Builds the site and sends it to Vercel, with the site's token or
    /// else the software's. `transport` stands in for Vercel in tests.
    fn deploy(
        &mut self,
        ctx: &egui::Context,
        transport: Option<Box<dyn tables_deploy::Transport + Send>>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        if self.job.as_ref().is_some_and(Job::running) {
            return;
        }
        let Some(credentials) = self.prefs.credentials(&editor.path) else {
            editor.fail("There is no Vercel API token. Add one in Settings to publish.");
            return;
        };
        editor.apply(Action::Publish);
        if editor.current_status().is_some_and(|status| status.error) {
            return;
        }
        let target = tables_deploy::Target {
            project: publish::vercel_project(&editor.snap.project),
            production: true,
        };
        let transport = transport.unwrap_or_else(|| {
            Box::new(tables_deploy::Vercel::new(
                &credentials.token,
                &credentials.team,
            ))
        });
        self.job = Some(Job::start(
            ctx.clone(),
            editor.out_dir.clone(),
            target,
            transport,
            tables_deploy::Patience::default(),
        ));
    }

    /// The assistant pane, on the right edge of the window.
    fn assistant(&mut self, ui: &mut Ui, actions: &mut Vec<Action>, chrome: &mut Chrome) {
        if self.prefs.assistant_hidden {
            // The conversation goes on while the pane is away.
            let ask = self.chat.poll();
            self.assistant_asks(ask, actions, chrome);
            return;
        }
        let context = assist::Context {
            shared: self.editor.as_ref().map(|editor| &editor.shared),
            address: &self.prefs.ollama_address,
            model: &self.prefs.ollama_model,
            can_publish: self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.can_deploy && !editor.deploying),
        };
        let chat = &mut self.chat;
        let ask = egui::Panel::right("assistant")
            .default_size(320.0)
            .size_range(260.0..=520.0)
            .frame(panel_frame())
            .show(ui, |ui| assist::show(ui, chat, &context))
            .inner;
        self.assistant_asks(ask, actions, chrome);
    }

    fn assistant_asks(
        &mut self,
        ask: assist::ChatAsk,
        actions: &mut Vec<Action>,
        chrome: &mut Chrome,
    ) {
        if ask.changed {
            chrome.refresh = true;
        }
        if ask.preview {
            actions.push(Action::OpenPreview);
        }
        if ask.publish {
            actions.push(Action::Deploy);
        }
        if ask.hide {
            chrome.toggle_assistant = true;
        }
        if let Some(model) = ask.model {
            self.prefs.ollama_model = model;
            self.prefs.save();
        }
    }

    /// The box that is open, if any.
    fn dialogs(&mut self, ui: &mut Ui, actions: &mut Vec<Action>, chrome: &mut Chrome) {
        let Some(dialog) = self.dialog else { return };
        let frame = Frame::new()
            .fill(PAL.panel)
            .stroke(Stroke::new(1.0, PAL.line_strong))
            .inner_margin(Margin::same(22));
        let editor = self.editor.as_ref();
        let prefs = &mut self.prefs;
        let show = &mut self.show_tokens;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("dialog"))
            .frame(frame)
            .show(ui.ctx(), |ui| {
                ui.set_width(460.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                match dialog {
                    Dialog::Software => software_settings(ui, prefs, show, chrome),
                    Dialog::Project => project_settings(ui, prefs, show, editor, actions, chrome),
                    Dialog::About => about(ui),
                }
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
        if close || modal.should_close() || chrome.dialog_close {
            if self.dialog == Some(Dialog::Software) {
                self.chat.look_again();
            }
            self.dialog = None;
            self.show_tokens = false;
            self.prefs.save();
        }
    }

    /// Applies what the title bar asked for.
    fn chrome(&mut self, ui: &Ui, chrome: Chrome) {
        if chrome.toggle_theme {
            let next = match self.prefs.mode() {
                Mode::Dark => Mode::Light,
                Mode::Light => Mode::Dark,
            };
            self.prefs.set_mode(next);
            theme::set_mode(ui.ctx(), next);
        }
        if let Some(dialog) = chrome.dialog {
            self.dialog = Some(dialog);
        }
        if chrome.toggle_assistant {
            self.prefs.assistant_hidden = !self.prefs.assistant_hidden;
            self.prefs.save();
        }
        if chrome.open_file {
            let picked = rfd::FileDialog::new()
                .set_title("Open a TABLES CMS project")
                .add_filter("TABLES CMS project", &["tables", "cms", "json"])
                .pick_file();
            if let Some(path) = picked {
                self.open(&path);
            }
        }
        if chrome.quit {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn left_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(editor) = &self.editor else { return };
        let new_page = &mut self.new_page;
        egui::Panel::left("pages")
            .default_size(230.0)
            .size_range(190.0..=360.0)
            .frame(panel_frame())
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        pages_list(ui, editor, new_page, actions);
                        ui.add_space(16.0);
                        caption(ui, "Site");
                        ui.add_space(4.0);
                        for (view, name) in View::SITE {
                            if row(ui, name, "", editor.view == view).clicked() {
                                actions.push(Action::SetView(view));
                            }
                        }
                        if editor.view == View::Page {
                            ui.add_space(16.0);
                            kinds_list(ui, editor, actions);
                        }
                    });
            });
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let mut open: Option<PathBuf> = None;
        let mut create: Option<(String, PathBuf)> = None;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(PAL.bg))
            .show(ui, |ui| {
                let width = 440.0_f32.min(ui.available_width() - 40.0);
                let left = (ui.available_width() - width) / 2.0;
                ui.add_space((ui.available_height() * 0.16).max(24.0));
                ui.horizontal(|ui| {
                    ui.add_space(left);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.label(RichText::new("TABLES CMS").font(semi(26.0)).color(PAL.text));
                        ui.label(
                            RichText::new("Build and edit your websites on this computer.")
                                .font(body(13.5))
                                .color(PAL.text_soft),
                        );
                        ui.add_space(24.0);

                        caption(ui, "Open a site");
                        if ui.button("Open a project file").clicked() {
                            open = rfd::FileDialog::new()
                                .set_title("Open a TABLES CMS project")
                                .add_filter("TABLES CMS project", &["tables", "cms", "json"])
                                .pick_file();
                        }
                        for path in &self.recent.paths {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or_default();
                            let row = ui
                                .add(
                                    egui::Button::new(RichText::new(name).font(semi(12.5)))
                                        .frame(false),
                                )
                                .on_hover_text(path.display().to_string());
                            if row.clicked() {
                                open = Some(path.clone());
                            }
                        }
                        ui.add_space(24.0);

                        caption(ui, "Start a new site");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_name)
                                    .hint_text("Name of the site")
                                    .desired_width(width - 130.0),
                            );
                            let ready = !self.new_name.trim().is_empty();
                            if ui.add_enabled(ready, egui::Button::new("Create")).clicked() {
                                let name = self.new_name.trim().to_string();
                                let file =
                                    format!("{}{PROJECT_EXTENSION}", tables_core::slugify(&name));
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("Where to keep the new site")
                                    .set_file_name(file)
                                    .save_file()
                                {
                                    create = Some((name, path));
                                }
                            }
                        });
                        ui.label(
                            RichText::new(
                                "A site is one project file with an uploads folder beside it.",
                            )
                            .font(body(11.0))
                            .color(PAL.text_faint),
                        );

                        if let Some(problem) = &self.problem {
                            ui.add_space(16.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(problem).font(body(12.5)).color(PAL.danger),
                                )
                                .wrap(),
                            );
                        }
                    });
                });
            });
        if let Some(path) = open {
            self.open(&path);
        }
        if let Some((name, path)) = create {
            self.create(&name, &path);
        }
    }
}

fn panel_frame() -> Frame {
    Frame::new()
        .fill(PAL.panel)
        .inner_margin(Margin::symmetric(12, 10))
}

fn shortcuts(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    // While a field has the keyboard, the keys belong to the field.
    if ui.ctx().memory(|memory| memory.focused().is_some()) {
        return;
    }
    let redo = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    let redo_too = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
    let undo = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
    ui.input_mut(|input| {
        if input.consume_shortcut(&redo) || input.consume_shortcut(&redo_too) {
            actions.push(Action::Redo);
        } else if input.consume_shortcut(&undo) {
            actions.push(Action::Undo);
        }
        if let (Some(section), Some(page)) = (&editor.selected, &editor.page) {
            if input.key_pressed(Key::Delete) {
                actions.push(Action::Apply(Op::DeleteSection {
                    page: page.clone(),
                    lang: editor.op_lang(),
                    section: section.clone(),
                }));
            } else if input.key_pressed(Key::Escape) {
                actions.push(Action::Select(None));
            }
        }
    });
}

/// A row of choices, one of which is on.
fn segments<T: Copy + PartialEq>(ui: &mut Ui, current: T, options: &[(T, &str)]) -> Option<T> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (value, name) in options {
            let on = *value == current;
            let galley = ui.painter().layout_no_wrap(
                (*name).to_string(),
                semi(11.5),
                if on { PAL.accent_text } else { PAL.text_soft },
            );
            let (rect, response) =
                ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
            let fill = if on {
                PAL.accent
            } else if response.hovered() {
                PAL.raised
            } else {
                PAL.panel
            };
            ui.painter().rect_filled(rect, 0.0, fill);
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0, if on { PAL.accent } else { PAL.line }),
                egui::StrokeKind::Inside,
            );
            let colour = if on { PAL.accent_text } else { PAL.text_soft };
            ui.painter()
                .galley(rect.center() - galley.size() / 2.0, galley, colour);
            if response.clicked() && !on {
                chosen = Some(*value);
            }
        }
    });
    chosen
}

/// What the title bar asks of the application.
#[derive(Default)]
struct Chrome {
    toggle_theme: bool,
    dialog: Option<Dialog>,
    open_file: bool,
    close_site: bool,
    quit: bool,
    deploy: bool,
    dialog_close: bool,
    /// The assistant changed the project: read it again.
    refresh: bool,
    toggle_assistant: bool,
}

/// How close to the edge of the window the pointer resizes it.
const RESIZE_EDGE: f32 = 5.0;

/// The window has no frame of its own, so its edges are handled here: the
/// pointer shows which way an edge moves, and a press starts the resize.
fn resize_edges(ui: &Ui) {
    use egui::viewport::ResizeDirection as Direction;
    let ctx = ui.ctx();
    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
    let Some(pointer) = ctx.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    if maximized {
        return;
    }
    let screen = ctx.content_rect();
    let left = pointer.x - screen.left() < RESIZE_EDGE;
    let right = screen.right() - pointer.x < RESIZE_EDGE;
    let top = pointer.y - screen.top() < RESIZE_EDGE;
    let bottom = screen.bottom() - pointer.y < RESIZE_EDGE;
    let (direction, cursor) = match (left, right, top, bottom) {
        (true, _, true, _) => (Direction::NorthWest, egui::CursorIcon::ResizeNorthWest),
        (_, true, true, _) => (Direction::NorthEast, egui::CursorIcon::ResizeNorthEast),
        (true, _, _, true) => (Direction::SouthWest, egui::CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (Direction::SouthEast, egui::CursorIcon::ResizeSouthEast),
        (true, ..) => (Direction::West, egui::CursorIcon::ResizeWest),
        (_, true, ..) => (Direction::East, egui::CursorIcon::ResizeEast),
        (_, _, true, _) => (Direction::North, egui::CursorIcon::ResizeNorth),
        (_, _, _, true) => (Direction::South, egui::CursorIcon::ResizeSouth),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|input| input.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
    }
}

/// Makes the empty parts of a bar move the window; a double click makes it
/// fill the screen or go back. Call it before the bar's own controls, which
/// then stay on top.
fn drag_window(ui: &mut Ui) {
    let rect = ui.max_rect().expand2(vec2(12.0, 0.0));
    let response = ui.interact(
        rect,
        ui.scope_id().with("drag-window"),
        Sense::click_and_drag(),
    );
    if response.double_clicked() {
        let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// Minimise, maximise and close, for a right-to-left row: add them first.
fn window_controls(ui: &mut Ui) {
    let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
    let size = vec2(40.0, ui.available_height().min(46.0));
    let control = |ui: &mut Ui, kind: u8, hint: &str| -> bool {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let response = response.on_hover_text(hint);
        let hot = response.hovered();
        let danger = kind == 2 && hot;
        if hot {
            let fill = if danger { PAL.danger } else { PAL.raised };
            ui.painter().rect_filled(rect, 0.0, fill);
        }
        let colour = if danger {
            Color32::WHITE
        } else {
            PAL.text_soft
        };
        let stroke = Stroke::new(1.2, colour);
        let c = rect.center();
        let r = 5.0;
        match kind {
            0 => {
                ui.painter()
                    .line_segment([c + vec2(-r, 0.5), c + vec2(r, 0.5)], stroke);
            }
            1 if maximized => {
                let back = egui::Rect::from_center_size(
                    c + vec2(1.5, -1.5),
                    vec2(2.0 * r - 2.0, 2.0 * r - 2.0),
                );
                let front = egui::Rect::from_center_size(
                    c + vec2(-1.5, 1.5),
                    vec2(2.0 * r - 2.0, 2.0 * r - 2.0),
                );
                ui.painter()
                    .rect_stroke(back, 0.0, stroke, egui::StrokeKind::Inside);
                ui.painter()
                    .rect_filled(front, 0.0, if hot { PAL.raised } else { PAL.panel });
                ui.painter()
                    .rect_stroke(front, 0.0, stroke, egui::StrokeKind::Inside);
            }
            1 => {
                let square = egui::Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r));
                ui.painter()
                    .rect_stroke(square, 0.0, stroke, egui::StrokeKind::Inside);
            }
            _ => {
                ui.painter()
                    .line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
                ui.painter()
                    .line_segment([c + vec2(-r, r), c + vec2(r, -r)], stroke);
            }
        }
        response.clicked()
    };
    ui.spacing_mut().item_spacing.x = 0.0;
    if control(ui, 2, "Close") {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
    let label = if maximized { "Restore" } else { "Maximise" };
    if control(ui, 1, label) {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    }
    if control(ui, 0, "Minimise") {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
    ui.spacing_mut().item_spacing.x = 8.0;
}

/// The switch between the dark and the light chrome, and the button that
/// shows or hides the assistant.
fn theme_switch(ui: &mut Ui, chrome: &mut Chrome) {
    if ui
        .add(
            egui::Button::new(
                RichText::new("Assistant")
                    .font(body(12.0))
                    .color(PAL.text_soft),
            )
            .frame(false),
        )
        .on_hover_text("Show or hide the assistant")
        .clicked()
    {
        chrome.toggle_assistant = true;
    }
    let (name, hint) = match theme::mode() {
        Mode::Dark => ("Light", "Switch to the light look"),
        Mode::Light => ("Dark", "Switch to the dark look"),
    };
    if ui
        .add(
            egui::Button::new(RichText::new(name).font(body(12.0)).color(PAL.text_soft))
                .frame(false),
        )
        .on_hover_text(hint)
        .clicked()
    {
        chrome.toggle_theme = true;
    }
}

/// The TABLES CMS mark, white on dark and black on light.
fn mark(ui: &mut Ui) {
    ui.add(
        egui::Image::new(theme::icon())
            .fit_to_exact_size(vec2(20.0, 20.0))
            .sense(Sense::hover()),
    );
}

fn title_bar_frame() -> Frame {
    Frame::new().fill(PAL.panel).inner_margin(Margin {
        left: 12,
        right: 0,
        top: 0,
        bottom: 0,
    })
}

/// The title bar of the window while no site is open.
fn bare_title_bar(ui: &mut Ui, chrome: &mut Chrome) {
    egui::Panel::top("bar")
        .exact_size(46.0)
        .frame(title_bar_frame())
        .show(ui, |ui| {
            drag_window(ui);
            ui.horizontal_centered(|ui| {
                mark(ui);
                ui.label(RichText::new("TABLES CMS").font(semi(13.0)).color(PAL.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    window_controls(ui);
                    ui.add_space(4.0);
                    theme_switch(ui, chrome);
                });
            });
        });
}

/// The menu under the header: everything the software does, by name.
fn menu_bar(ui: &mut Ui, editor: Option<&Editor>, actions: &mut Vec<Action>, chrome: &mut Chrome) {
    let item = |ui: &mut Ui, enabled: bool, name: &str, keys: &str| -> bool {
        let mut button = egui::Button::new(RichText::new(name).font(body(12.5)));
        if !keys.is_empty() {
            button = button.shortcut_text(RichText::new(keys).font(mono(10.0)));
        }
        let clicked = ui.add_enabled(enabled, button).clicked();
        if clicked {
            ui.close();
        }
        clicked
    };
    let command = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    egui::Panel::top("menu")
        .exact_size(26.0)
        .frame(
            Frame::new()
                .fill(PAL.panel)
                .inner_margin(Margin::symmetric(6, 0)),
        )
        .show(ui, |ui| {
            let top = ui.max_rect().expand2(vec2(6.0, 0.0));
            ui.painter().line_segment(
                [top.left_top(), top.right_top()],
                Stroke::new(1.0, PAL.line),
            );
            egui::MenuBar::new().ui(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let title = |name: &str| RichText::new(name).font(body(12.5)).color(PAL.text_soft);
                let snap = editor.map(|editor| &editor.snap);
                ui.menu_button(title("File"), |ui| {
                    if item(ui, true, "Open a project file…", "") {
                        chrome.open_file = true;
                    }
                    if item(ui, editor.is_some(), "Close the site", "") {
                        chrome.close_site = true;
                    }
                    ui.separator();
                    if item(ui, editor.is_some(), "Preview in browser", "") {
                        actions.push(Action::OpenPreview);
                    }
                    let ready = editor.is_some_and(|editor| editor.can_deploy && !editor.deploying);
                    if item(ui, ready, "Publish to Vercel", "") {
                        actions.push(Action::Deploy);
                    }
                    if item(ui, editor.is_some(), "Export the site to a folder", "") {
                        actions.push(Action::Publish);
                    }
                    let exported = snap.is_some_and(|snap| snap.ever_published);
                    if item(ui, exported, "Open the exported folder", "") {
                        actions.push(Action::OpenOutputFolder);
                    }
                    ui.separator();
                    if item(ui, true, "Quit", "") {
                        chrome.quit = true;
                    }
                });
                ui.menu_button(title("Edit"), |ui| {
                    let undo = snap.is_some_and(|snap| snap.can_undo);
                    let redo = snap.is_some_and(|snap| snap.can_redo);
                    if item(ui, undo, "Undo", &format!("{command}+Z")) {
                        actions.push(Action::Undo);
                    }
                    if item(ui, redo, "Redo", &format!("{command}+Shift+Z")) {
                        actions.push(Action::Redo);
                    }
                    ui.separator();
                    let selected = editor.and_then(|editor| {
                        Some((editor.selected.clone()?, editor.page.clone()?, editor))
                    });
                    if item(ui, selected.is_some(), "Delete the section", "Delete") {
                        if let Some((section, page, editor)) = selected {
                            actions.push(Action::Apply(Op::DeleteSection {
                                page,
                                lang: editor.op_lang(),
                                section,
                            }));
                        }
                    }
                    let discard = snap.is_some_and(|snap| snap.ever_published && snap.unpublished);
                    if item(ui, discard, "Discard changes since the last publish", "") {
                        actions.push(Action::Discard);
                    }
                });
                ui.menu_button(title("View"), |ui| {
                    for device in Device::ALL {
                        let on = editor.is_some_and(|editor| editor.device == device);
                        let name = format!("{}{}", if on { "• " } else { "   " }, device.label());
                        if item(ui, editor.is_some(), &name, "") {
                            actions.push(Action::SetDevice(device));
                        }
                    }
                    ui.separator();
                    let look = match theme::mode() {
                        Mode::Dark => "Light look",
                        Mode::Light => "Dark look",
                    };
                    if item(ui, true, look, "") {
                        chrome.toggle_theme = true;
                    }
                    if item(ui, true, "Show or hide the assistant", "") {
                        chrome.toggle_assistant = true;
                    }
                });
                ui.menu_button(title("Site"), |ui| {
                    if item(ui, editor.is_some(), "Pages", "") {
                        if let Some(page) = editor.and_then(|editor| editor.page.clone()) {
                            actions.push(Action::SelectPage(page));
                        }
                    }
                    for (view, name) in View::SITE {
                        if item(ui, editor.is_some(), name, "") {
                            actions.push(Action::SetView(view));
                        }
                    }
                });
                ui.menu_button(title("Settings"), |ui| {
                    if item(ui, editor.is_some(), "Project settings…", "") {
                        chrome.dialog = Some(Dialog::Project);
                    }
                    if item(ui, true, "Software settings…", "") {
                        chrome.dialog = Some(Dialog::Software);
                    }
                });
                ui.menu_button(title("Help"), |ui| {
                    if item(ui, true, "Documentation", "") {
                        let _ = open::that("https://github.com/iairu/tables-cms#readme");
                    }
                    if item(ui, true, "About TABLES CMS", "") {
                        chrome.dialog = Some(Dialog::About);
                    }
                });
            });
        });
}

fn dialog_title(ui: &mut Ui, text: &str, about: &str) {
    ui.label(RichText::new(text).font(semi(17.0)).color(PAL.text));
    if !about.is_empty() {
        inspector::hint(ui, about);
    }
    ui.add_space(10.0);
}

/// A field for a secret: dots unless shown. True when it was changed.
fn token_field(ui: &mut Ui, value: &mut String, show: bool, hint: &str) -> bool {
    ui.add(
        egui::TextEdit::singleline(value)
            .password(!show)
            .hint_text(hint)
            .font(mono(12.0))
            .desired_width(f32::INFINITY),
    )
    .changed()
}

fn line_field(ui: &mut Ui, value: &mut String, hint: &str) -> bool {
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    )
    .changed()
}

fn software_settings(ui: &mut Ui, prefs: &mut Prefs, show: &mut bool, chrome: &mut Chrome) {
    dialog_title(
        ui,
        "Software settings",
        "For every site on this computer. Kept in your user folder, never in a project file.",
    );
    caption(ui, "Look");
    let looks = [(Mode::Dark, "Dark"), (Mode::Light, "Light")];
    if segments(ui, theme::mode(), &looks).is_some() {
        chrome.toggle_theme = true;
    }
    ui.add_space(10.0);
    caption(ui, "Vercel API token");
    token_field(
        ui,
        &mut prefs.vercel_token,
        *show,
        "Paste a token from vercel.com/account/tokens",
    );
    inspector::hint(
        ui,
        "Used to publish every site that has no token of its own in its project settings.",
    );
    ui.add_space(6.0);
    caption(ui, "Vercel team (optional)");
    line_field(
        ui,
        &mut prefs.vercel_team,
        "team_… or empty for a personal account",
    );
    ui.add_space(4.0);
    ui.checkbox(show, "Show the token");
    ui.add_space(10.0);
    caption(ui, "Assistant: Ollama address (optional)");
    line_field(
        ui,
        &mut prefs.ollama_address,
        "Empty: looked for on this computer and in WSL",
    );
    inspector::hint(
        ui,
        "The assistant runs on a model from Ollama, installed for Windows or inside WSL. Write an address only if it is not found, such as 172.20.0.5:11434.",
    );
    ui.add_space(6.0);
    caption(ui, "Assistant: model (optional)");
    line_field(
        ui,
        &mut prefs.ollama_model,
        "Empty: picked from the models Ollama has",
    );
}

fn project_settings(
    ui: &mut Ui,
    prefs: &mut Prefs,
    show: &mut bool,
    editor: Option<&Editor>,
    actions: &mut Vec<Action>,
    chrome: &mut Chrome,
) {
    let Some(editor) = editor else {
        dialog_title(ui, "Project settings", "Open a site first.");
        return;
    };
    let project = &editor.snap.project;
    dialog_title(
        ui,
        "Project settings",
        &format!("How {} is published.", tables_site::seo::site_name(project)),
    );
    caption(ui, "Vercel project");
    let mut name = project
        .settings
        .extra
        .get(publish::PROJECT_KEY)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string();
    if line_field(ui, &mut name, &publish::vercel_project(project)) {
        let mut patch = serde_json::Map::new();
        let value = if name.trim().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::Value::String(name)
        };
        patch.insert(publish::PROJECT_KEY.to_string(), value);
        actions.push(Action::Type(
            Op::UpdateSettings { patch },
            publish::PROJECT_KEY.to_string(),
        ));
    }
    inspector::hint(
        ui,
        "The name of the project on Vercel. Left empty, it is made from the domain. A project that does not exist yet is created by the first publish.",
    );
    ui.add_space(10.0);
    caption(ui, "Vercel API token for this site (optional)");
    let mut site = prefs.site(&editor.path);
    let mut changed = token_field(
        ui,
        &mut site.vercel_token,
        *show,
        "Empty: the software's token is used",
    );
    ui.add_space(6.0);
    caption(ui, "Vercel team for this token (optional)");
    changed |= line_field(
        ui,
        &mut site.vercel_team,
        "team_… or empty for a personal account",
    );
    if changed {
        prefs.set_site(
            &editor.path,
            SitePrefs {
                vercel_token: site.vercel_token,
                vercel_team: site.vercel_team,
            },
        );
    }
    ui.add_space(4.0);
    ui.checkbox(show, "Show the token");
    ui.add_space(8.0);
    let (text, colour) = match prefs.credentials(&editor.path).map(|found| found.source) {
        Some(TokenSource::Site) => ("This site is published with its own token.", PAL.ok),
        Some(TokenSource::Software) => (
            "This site is published with the token from the software settings.",
            PAL.ok,
        ),
        None => (
            "There is no token here or in the software settings, so Publish is switched off.",
            PAL.warn,
        ),
    };
    ui.add(egui::Label::new(RichText::new(text).font(body(12.0)).color(colour)).wrap());
    inspector::hint(
        ui,
        "The token is kept in your user folder on this computer, not in the project file, so the project can be shared safely.",
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if small_button(ui, "Software settings").clicked() {
            chrome.dialog = Some(Dialog::Software);
        }
        if small_button(ui, "Name, domain, languages and branding").clicked() {
            actions.push(Action::SetView(View::Settings));
            chrome.dialog_close = true;
        }
    });
}

fn about(ui: &mut Ui) {
    ui.horizontal(|ui| {
        mark(ui);
        ui.label(RichText::new("TABLES CMS").font(semi(17.0)).color(PAL.text));
    });
    ui.label(
        RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
            .font(mono(10.5))
            .color(PAL.text_faint),
    );
    ui.add_space(8.0);
    inspector::label(
        ui,
        "A visual editor for static websites. A site is one project file with an uploads folder beside it; the finished site is plain HTML with its SEO built in.",
    );
    ui.add_space(8.0);
    caption(ui, "Keys");
    for (keys, what) in [
        ("Ctrl+Z", "Undo"),
        ("Ctrl+Shift+Z", "Redo"),
        ("Delete", "Delete the selected section"),
        ("Escape", "Leave the selected section"),
    ] {
        ui.horizontal(|ui| {
            ui.add_sized(
                vec2(110.0, 16.0),
                egui::Label::new(RichText::new(keys).font(mono(10.5)).color(PAL.text_soft)),
            );
            ui.label(RichText::new(what).font(body(12.0)).color(PAL.text_soft));
        });
    }
}

fn top_bar(
    ui: &mut Ui,
    editor: &Editor,
    actions: &mut Vec<Action>,
    close: &mut bool,
    chrome: &mut Chrome,
) {
    let snap = &editor.snap;
    egui::Panel::top("bar")
        .exact_size(46.0)
        .frame(title_bar_frame())
        .show(ui, |ui| {
            drag_window(ui);
            ui.horizontal_centered(|ui| {
                mark(ui);
                if ui
                    .add(
                        egui::Button::new(RichText::new("TABLES").font(semi(13.0)).color(PAL.text))
                            .frame(false),
                    )
                    .on_hover_text("Close this site and choose another")
                    .clicked()
                {
                    *close = true;
                }
                ui.label(
                    RichText::new(tables_site::seo::site_name(&snap.project))
                        .font(body(13.0))
                        .color(PAL.text_soft),
                );
                let (state, colour) = if !snap.ever_published {
                    ("Not published yet", PAL.text_faint)
                } else if snap.unpublished {
                    ("Unpublished changes", PAL.warn)
                } else {
                    ("Published", PAL.ok)
                };
                ui.label(
                    RichText::new(state.to_uppercase())
                        .font(mono(10.0))
                        .color(colour),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    window_controls(ui);
                    ui.add_space(4.0);
                    theme_switch(ui, chrome);
                    ui.add_space(4.0);
                    let publish = egui::Button::new(
                        RichText::new("Publish")
                            .font(semi(12.5))
                            .color(PAL.accent_text),
                    )
                    .fill(PAL.accent);
                    if ui
                        .add_enabled(editor.can_deploy && !editor.deploying, publish)
                        .on_hover_text(format!(
                            "Build the site and send it to Vercel, as the project {}",
                            publish::vercel_project(&snap.project)
                        ))
                        .on_disabled_hover_text(if editor.deploying {
                            "The site is on its way to Vercel."
                        } else {
                            "Publishing needs a Vercel API token. Add one under Settings in the menu."
                        })
                        .clicked()
                    {
                        actions.push(Action::Deploy);
                    }
                    if ui
                        .button("Preview in browser")
                        .on_hover_text(
                            "Open the site as it will be, before publishing. It follows your changes.",
                        )
                        .clicked()
                    {
                        actions.push(Action::OpenPreview);
                    }
                    if ui
                        .add_enabled(
                            snap.ever_published && snap.unpublished,
                            egui::Button::new("Discard changes"),
                        )
                        .on_hover_text("Go back to the published version. Undo brings the changes back.")
                        .clicked()
                    {
                        actions.push(Action::Discard);
                    }
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(snap.can_redo, egui::Button::new("Redo"))
                        .clicked()
                    {
                        actions.push(Action::Redo);
                    }
                    if ui
                        .add_enabled(snap.can_undo, egui::Button::new("Undo"))
                        .clicked()
                    {
                        actions.push(Action::Undo);
                    }
                    ui.add_space(8.0);
                    let languages = tables_site::routes::languages(&snap.project);
                    if languages.len() > 1 {
                        let options: Vec<(usize, &str)> = languages
                            .iter()
                            .enumerate()
                            .map(|(index, code)| (index, code.as_str()))
                            .collect();
                        let current = languages
                            .iter()
                            .position(|code| code == &editor.lang)
                            .unwrap_or(0);
                        if let Some(index) = segments(ui, current, &options) {
                            actions.push(Action::SetLanguage(languages[index].clone()));
                        }
                        ui.add_space(8.0);
                    }
                    let devices: Vec<(Device, &str)> = Device::ALL
                        .iter()
                        .map(|device| (*device, device.label()))
                        .collect();
                    if let Some(device) = segments(ui, editor.device, &devices) {
                        actions.push(Action::SetDevice(device));
                    }
                });
            });
        });
}

fn status_bar(ui: &mut Ui, editor: &Editor) {
    egui::Panel::bottom("status")
        .exact_size(24.0)
        .frame(
            Frame::new()
                .fill(PAL.bg)
                .inner_margin(Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                match editor.current_status() {
                    Some(status) => {
                        let colour = if status.error {
                            PAL.danger
                        } else {
                            PAL.text_soft
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(&status.text).font(body(11.5)).color(colour),
                            )
                            .truncate(),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new("Every change is saved as you make it.")
                                .font(body(11.5))
                                .color(PAL.text_faint),
                        );
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(editor.path.display().to_string())
                                .font(mono(10.0))
                                .color(PAL.text_faint),
                        )
                        .truncate(),
                    );
                });
            });
        });
}

/// A row that is chosen by clicking anywhere on it.
fn row(ui: &mut Ui, text: &str, note: &str, on: bool) -> egui::Response {
    let height = 26.0;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let fill = if on {
        PAL.accent.gamma_multiply(0.22)
    } else if response.hovered() {
        PAL.raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    if on {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, vec2(2.0, height)),
            0.0,
            PAL.accent,
        );
    }
    let painter = ui.painter().with_clip_rect(rect);
    let note_width = if note.is_empty() {
        0.0
    } else {
        let galley = painter.layout_no_wrap(note.to_uppercase(), mono(9.5), PAL.text_faint);
        let width = galley.size().x;
        painter.galley(
            egui::pos2(
                rect.right() - width - 8.0,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            PAL.text_faint,
        );
        width + 12.0
    };
    painter
        .with_clip_rect(rect.with_max_x(rect.right() - note_width))
        .text(
            egui::pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            if on { semi(12.5) } else { body(12.5) },
            if on { PAL.text } else { PAL.text_soft },
        );
    response
}

fn pages_list(
    ui: &mut Ui,
    editor: &Editor,
    new_page: &mut Option<String>,
    actions: &mut Vec<Action>,
) {
    let project = &editor.snap.project;
    ui.spacing_mut().item_spacing.y = 1.0;
    caption(ui, "Pages");
    ui.add_space(4.0);
    let home = tables_site::routes::home_page(project).map(|page| page.id.as_str());
    let count = project.pages.len();
    for (index, page) in project.pages.iter().enumerate() {
        let open = editor.view == View::Page && editor.page.as_deref() == Some(page.id.as_str());
        let note = if home == Some(page.id.as_str()) {
            "Home"
        } else if !page.in_menu() {
            "Hidden"
        } else {
            ""
        };
        // Pages under other pages are set in, a step per level.
        let depth = tables_site::routes::ancestors(&editor.snap.project, page).len();
        let title = format!("{}{}", "    ".repeat(depth), page.title_in(&editor.lang));
        let response = row(ui, &title, note, open);
        if response.clicked() {
            actions.push(Action::SelectPage(page.id.clone()));
            actions.push(Action::Select(None));
        }
        response.context_menu(|ui| {
            if ui
                .add_enabled(index > 0, egui::Button::new("Move up"))
                .clicked()
            {
                actions.push(Action::Apply(Op::MovePage {
                    id: page.id.clone(),
                    index: index - 1,
                }));
                ui.close();
            }
            if ui
                .add_enabled(index + 1 < count, egui::Button::new("Move down"))
                .clicked()
            {
                actions.push(Action::Apply(Op::MovePage {
                    id: page.id.clone(),
                    index: index + 1,
                }));
                ui.close();
            }
            if ui.button("Duplicate").clicked() {
                actions.push(Action::Apply(Op::DuplicatePage {
                    id: page.id.clone(),
                }));
                ui.close();
            }
        });
    }
    ui.add_space(6.0);
    match new_page {
        Some(title) => {
            let response = ui.add(
                egui::TextEdit::singleline(title)
                    .hint_text("Title of the new page")
                    .desired_width(f32::INFINITY),
            );
            if !response.has_focus() && !response.lost_focus() {
                response.request_focus();
            }
            let entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let mut done = false;
            ui.horizontal(|ui| {
                let ready = !title.trim().is_empty();
                if (ui
                    .add_enabled(ready, |ui: &mut Ui| small_button(ui, "Add"))
                    .clicked()
                    || entered)
                    && ready
                {
                    actions.push(Action::Apply(Op::AddPage {
                        title: title.trim().to_string(),
                        slug: None,
                        index: None,
                    }));
                    done = true;
                }
                if small_button(ui, "Cancel").clicked() {
                    done = true;
                }
            });
            if done {
                *new_page = None;
            }
        }
        None => {
            if small_button(ui, "Add a page").clicked() {
                *new_page = Some(String::new());
            }
        }
    }
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            RichText::new("Right-click a page to move or duplicate it.")
                .font(body(11.0))
                .color(PAL.text_faint),
        )
        .wrap()
        .selectable(false),
    );
}

/// The kinds of section there are. A click adds one below the selected
/// section, or at the end of the page.
fn kinds_list(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    let Some(page) = editor.current_page() else {
        return;
    };
    caption(ui, "Add a section");
    ui.add_space(4.0);
    let sections = page.sections_in(&editor.lang);
    let index = editor
        .selected
        .as_ref()
        .and_then(|id| sections.iter().position(|section| &section.id == id))
        .map(|position| position + 1);
    // The most used kinds first: uses across the sites this software was
    // shaped by, plus the uses in the open site.
    let mut kinds = schema::schemas();
    let uses = |kind: &str| {
        editor
            .snap
            .project
            .pages
            .iter()
            .flat_map(|page| page.sections.iter())
            .filter(|section| section.kind == kind)
            .count()
    };
    kinds.sort_by_cached_key(|kind| std::cmp::Reverse(usize::from(kind.uses) + uses(kind.kind)));
    for kind in kinds {
        let response = row(ui, kind.label, "", false).on_hover_text(kind.description);
        if response.clicked() {
            actions.push(canvas::add_section(
                &page.id,
                editor.op_lang(),
                &kind,
                index,
            ));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);

        // A project file dropped on the window is opened.
        let dropped = ui.ctx().input(|input| {
            input.raw.dropped_files.iter().find_map(|file| {
                let path = file.path().to_path_buf();
                let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
                (name.ends_with(PROJECT_EXTENSION) || name.ends_with(LEGACY_EXTENSION))
                    .then_some(path)
            })
        });
        if let Some(path) = dropped {
            self.open(&path);
        }

        if let Some(shot) = &mut self.shot {
            shot.frames += 1;
            if shot.done.load(Ordering::Relaxed) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else if shot.frames > 12
                && shot.since.elapsed() > std::time::Duration::from_millis(1500)
                && !shot.asked
            {
                shot.asked = true;
                let (path, done) = (shot.path.clone(), shot.done.clone());
                let callback =
                    egui::ScreenshotCallback::new(move |image: Arc<egui::ColorImage>| {
                        let [width, height] = image.resolution();
                        let saved = image::save_buffer(
                            &path,
                            image.as_raw(),
                            width as u32,
                            height as u32,
                            image::ColorType::Rgba8,
                        );
                        if let Err(error) = saved {
                            eprintln!("The screenshot was not saved: {error}");
                        }
                        done.store(true, Ordering::Relaxed);
                    });
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
            }
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::tests::demo;
    use eframe::egui::{pos2, Context, RawInput, Rect};

    fn app_with(editor: Editor) -> App {
        let mut app = App::new(Options {
            no_recent: true,
            ..Options::default()
        });
        app.editor = Some(editor);
        app
    }

    fn context() -> Context {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        egui_extras::install_image_loaders(&ctx);
        ctx
    }

    fn draw(ctx: &Context, app: &mut App, width: f32) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 900.0))),
            ..RawInput::default()
        };
        // Twice: some of the layout settles on the second frame.
        for _ in 0..2 {
            let mut output = ctx.run_ui(input.clone(), |ui| app.frame(ui));
            output.textures_delta.clear();
        }
    }

    #[test]
    fn the_welcome_screen_draws() {
        let mut app = App::new(Options {
            no_recent: true,
            ..Options::default()
        });
        draw(&context(), &mut app, 1280.0);
        assert!(app.editor().is_none());
    }

    #[test]
    fn every_section_kind_draws_on_every_device() {
        let (_dir, editor) = demo();
        let mut app = app_with(editor);
        let ctx = context();
        for device in Device::ALL {
            app.editor_mut().unwrap().device = device;
            for width in [1440.0, 900.0, 640.0] {
                draw(&ctx, &mut app, width);
            }
        }
    }

    #[test]
    fn every_section_draws_selected_with_its_form() {
        let (_dir, editor) = demo();
        let ids: Vec<String> = editor
            .current_page()
            .unwrap()
            .sections
            .iter()
            .map(|section| section.id.clone())
            .collect();
        assert_eq!(ids.len(), schema::schemas().len());
        let mut app = app_with(editor);
        let ctx = context();
        for id in ids {
            app.editor_mut().unwrap().apply(Action::Select(Some(id)));
            draw(&ctx, &mut app, 1440.0);
        }
    }

    #[test]
    fn every_site_view_draws_and_works() {
        let (_dir, editor) = demo();
        let mut app = app_with(editor);
        let ctx = context();
        let editor = app.editor_mut().unwrap();
        editor.apply(Action::Apply(Op::AddArticle {
            title: "First post".into(),
        }));
        let article = editor.article.clone().expect("the new article is opened");
        editor.apply(Action::Apply(Op::UpdateArticle {
            id: article,
            patch: serde_json::from_value(serde_json::json!({
                "content": "# Hello\n\nSome **bold** text.\n\n- one\n- two",
                "status": "published"
            }))
            .unwrap(),
        }));
        editor.apply(Action::Apply(Op::SetTable {
            key: "inventoryRows".into(),
            rows: vec![serde_json::json!({"name": "Mug", "stock": 3})],
        }));
        editor.apply(Action::Apply(Op::AddGroup {
            name: "Shows".into(),
        }));
        assert_eq!(editor.table.as_deref(), Some("inventoryRows"));
        let picture = editor.path.with_file_name("cover.svg");
        std::fs::write(&picture, "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        editor.apply(Action::AddUpload(picture));
        assert_eq!(editor.snap.uploads.len(), 1);

        for (view, _) in View::SITE {
            app.editor_mut().unwrap().apply(Action::SetView(view));
            for width in [1440.0, 960.0] {
                draw(&ctx, &mut app, width);
            }
        }

        let editor = app.editor_mut().unwrap();
        let change = editor
            .snap
            .history
            .iter()
            .find(|line| line.label.starts_with("Changed article"))
            .unwrap()
            .id
            .clone();
        editor.apply(Action::Restore(change));
        assert!(!editor.current_status().unwrap().error);
        assert_eq!(editor.snap.project.blog_articles[0].content, "");
        editor.apply(Action::DeleteUpload("cover.svg".into()));
        assert!(editor.snap.uploads.is_empty());
        editor.apply(Action::Publish);
        assert!(editor.snap.ever_published && !editor.snap.unpublished);
        let pages = editor.snap.project.pages[0].id.clone();
        editor.apply(Action::SelectPage(pages));
        assert_eq!(editor.view, View::Page);
    }

    #[test]
    fn the_menu_and_every_box_draw() {
        let ctx = context();
        let mut bare = App::new(Options {
            no_recent: true,
            dialog: Some("software".into()),
            ..Options::default()
        });
        draw(&ctx, &mut bare, 1280.0);
        let (_dir, editor) = demo();
        let mut app = app_with(editor);
        for dialog in [Dialog::Software, Dialog::Project, Dialog::About] {
            app.dialog = Some(dialog);
            draw(&ctx, &mut app, 1440.0);
        }
        // The settings are opened from the review page too.
        app.dialog = None;
        app.editor_mut()
            .unwrap()
            .apply(Action::SetView(View::Review));
        draw(&ctx, &mut app, 1440.0);
        assert!(!app.editor().unwrap().can_deploy);
    }

    #[test]
    fn publishing_needs_a_token_and_reports_until_the_site_is_live() {
        use crate::publish::tests::Fake;
        let ctx = context();
        let (_dir, editor) = demo();
        let path = editor.path.clone();
        let mut app = app_with(editor);

        // Without a token nothing starts, and Publish is switched off.
        draw(&ctx, &mut app, 1440.0);
        assert!(!app.editor().unwrap().can_deploy);
        app.deploy(&ctx, Some(Box::new(Fake::default())));
        assert!(app.job.is_none());
        assert!(app.editor().unwrap().current_status().unwrap().error);

        // The software's token switches it on.
        app.prefs.vercel_token = "software-token".into();
        draw(&ctx, &mut app, 1440.0);
        assert!(app.editor().unwrap().can_deploy);

        let fake = Fake::default();
        let (uploads, bodies) = (fake.uploads.clone(), fake.bodies.clone());
        app.deploy(&ctx, Some(Box::new(fake)));
        let job = app.job.as_mut().expect("the deployment started");
        assert_eq!(job.project, "demo");
        job.wait();
        let state = job.state();
        assert_eq!(state.outcome, Some(Ok("https://demo.vercel.app".into())));
        assert_eq!(
            state.progress,
            Some(tables_deploy::Progress::Ready {
                url: "https://demo.vercel.app".into()
            })
        );
        // Every file of the finished site was named, and the missing sent.
        let body = bodies.lock().unwrap()[0].clone();
        let files: Vec<&str> = body["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|file| file["file"].as_str().unwrap())
            .collect();
        assert!(files.contains(&"index.html") && files.contains(&"assets/site.css"));
        assert_eq!(body["target"], "production");
        assert!(!uploads.lock().unwrap().is_empty());
        assert!(app.editor().unwrap().snap.ever_published);
        // The bar draws the result and stays until dismissed.
        draw(&ctx, &mut app, 1440.0);
        assert!(app.job.is_some() && !app.editor().unwrap().deploying);

        // A refused token is said in the bar.
        app.prefs.set_site(
            &path,
            SitePrefs {
                vercel_token: "site-token".into(),
                vercel_team: String::new(),
            },
        );
        app.deploy(
            &ctx,
            Some(Box::new(Fake {
                refuse: true,
                ..Fake::default()
            })),
        );
        let job = app.job.as_mut().unwrap();
        job.wait();
        assert!(job.state().outcome.unwrap().unwrap_err().contains("token"));
        draw(&ctx, &mut app, 1440.0);

        // A bar standing still, for pictures.
        app.job = Some(Job::still(
            "demo",
            tables_deploy::Progress::Processing {
                state: "BUILDING".into(),
            },
        ));
        draw(&ctx, &mut app, 1440.0);
        assert!(app.editor().unwrap().deploying);
    }

    /// A model that adds a page, then says so.
    struct AddsAPage(std::sync::atomic::AtomicUsize);

    impl tables_assist::Model for AddsAPage {
        fn chat(
            &self,
            _messages: &[serde_json::Value],
            _tools: &[serde_json::Value],
        ) -> tables_assist::Result<serde_json::Value> {
            let step = self.0.fetch_add(1, Ordering::Relaxed);
            Ok(match step {
                0 => serde_json::json!({"role": "assistant", "content": "", "tool_calls": [
                    {"function": {"name": "add_page", "arguments": {"title": "Prices"}}},
                    {"function": {"name": "add_section", "arguments": {"page": "prices", "kind": "Cards"}}},
                    {"function": {"name": "delete_page", "arguments": {"page": "nowhere"}}},
                    {"function": {"name": "open_preview", "arguments": {}}},
                    {"function": {"name": "publish_site", "arguments": {}}},
                ]}),
                1 => {
                    serde_json::json!({"role": "assistant", "content": "There is a Prices page now."})
                }
                _ => return Err(tables_assist::AssistError::Model("out of memory".into())),
            })
        }
    }

    #[test]
    fn the_assistant_changes_the_site_and_the_editor_follows() {
        use crate::assist::Line;
        let ctx = context();
        let (_dir, editor) = demo();
        let shared = editor.shared.clone();
        let pages = editor.snap.project.pages.len();
        let mut app = app_with(editor);
        // The pane shows by default, with nothing said yet.
        draw(&ctx, &mut app, 1440.0);
        assert!(!app.prefs.assistant_hidden && app.chat.lines.is_empty());

        let model = Box::new(AddsAPage(Default::default()));
        app.chat
            .send(&ctx, shared.clone(), model, "Add a prices page".into())
            .join()
            .unwrap();
        draw(&ctx, &mut app, 1440.0);
        let editor = app.editor().unwrap();
        assert_eq!(
            editor.snap.project.pages.len(),
            pages + 1,
            "the editor read the project again"
        );
        assert!(editor.snap.can_undo);
        assert!(!app.chat.busy);
        let lines = &app.chat.lines;
        assert_eq!(lines[0], Line::You("Add a prices page".into()));
        assert!(lines.contains(&Line::Did {
            line: "Added page Prices".into(),
            failed: false
        }));
        assert!(lines
            .iter()
            .any(|line| matches!(line, Line::Did { failed: true, .. })));
        assert!(lines.contains(&Line::Publish { answered: false }));
        assert_eq!(
            lines.last().unwrap(),
            &Line::Assistant("There is a Prices page now.".into())
        );

        // A model that fails says so in the pane.
        let model = Box::new(AddsAPage(std::sync::atomic::AtomicUsize::new(5)));
        app.chat
            .send(&ctx, shared, model, "More".into())
            .join()
            .unwrap();
        draw(&ctx, &mut app, 1440.0);
        assert!(
            matches!(app.chat.lines.last(), Some(Line::Problem(problem)) if problem.contains("out of memory"))
        );

        // Hidden, the pane is gone and comes back; narrow windows draw too.
        app.prefs.assistant_hidden = true;
        draw(&ctx, &mut app, 1440.0);
        app.prefs.assistant_hidden = false;
        draw(&ctx, &mut app, 960.0);

        // The sample conversation, for pictures, and the pane with no site.
        app.chat = Chat::sample();
        draw(&ctx, &mut app, 1440.0);
        let mut bare = App::new(Options {
            no_recent: true,
            ..Options::default()
        });
        draw(&ctx, &mut bare, 1280.0);
        assert!(bare.chat.found.is_none());
    }

    #[test]
    fn text_being_typed_draws() {
        let (_dir, editor) = demo();
        let section = editor.current_page().unwrap().sections[0].clone();
        let mut app = app_with(editor);
        app.editor_mut().unwrap().apply(Action::Edit(
            section.id.clone(),
            crate::editor::FieldPath::top("heading"),
        ));
        draw(&context(), &mut app, 1440.0);
        let editor = app.editor().unwrap();
        assert_eq!(editor.selected.as_deref(), Some(section.id.as_str()));
        assert!(!editor.focus_editing, "focus is asked for once");
    }

    #[test]
    fn an_empty_site_and_an_empty_page_draw() {
        let (_dir, mut editor) = demo();
        let pages: Vec<String> = editor
            .snap
            .project
            .pages
            .iter()
            .map(|p| p.id.clone())
            .collect();
        editor.apply(Action::SelectPage(pages[1].clone()));
        let mut app = app_with(editor);
        let ctx = context();
        draw(&ctx, &mut app, 1280.0);
        for id in pages {
            app.editor_mut()
                .unwrap()
                .apply(Action::Apply(Op::DeletePage { id }));
        }
        draw(&ctx, &mut app, 1280.0);
        assert!(app.editor().unwrap().current_page().is_none());
    }

    #[test]
    fn a_new_site_is_created_and_opened() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(Options {
            no_recent: true,
            ..Options::default()
        });
        app.create("Ľuba Struková", &dir.path().join("luba"));
        let editor = app.editor().expect("opened");
        assert!(editor.path.ends_with(format!("luba{PROJECT_EXTENSION}")));
        assert_eq!(editor.snap.project.settings.site_name, "Ľuba Struková");
        assert!(tables_core::package::is_package(&editor.path));
        app.open(&dir.path().join("missing.tables"));
        assert!(app.problem.is_some());
    }

    #[test]
    fn an_earlier_project_is_gathered_into_one_file_when_opened() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.json.cms");
        ProjectFile::new("old", Project::starter("Old site"))
            .save(&old)
            .unwrap();
        std::fs::create_dir_all(dir.path().join("uploads")).unwrap();
        std::fs::write(dir.path().join("uploads/logo.svg"), "<svg/>").unwrap();

        let mut app = App::new(Options {
            no_recent: true,
            ..Options::default()
        });
        app.open(&old);
        let editor = app.editor().expect("opened");
        assert!(editor.path.ends_with("old.tables"));
        assert!(editor.uploads_dir.join("logo.svg").is_file());
        assert!(editor.current_status().is_some());
        assert!(old.is_file());

        // The second time the file made the first time is opened.
        app.open(&old);
        let editor = app.editor().expect("opened");
        assert!(editor.path.ends_with("old.tables"));
        assert!(editor.current_status().is_none());
    }
}
