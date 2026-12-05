//! The panel on the right: every setting of the selected section, drawn
//! from its schema, or of the page when no section is selected.

use eframe::egui::{self, vec2, Color32, RichText, Stroke, TextEdit, Ui};
use serde_json::{json, Map, Value};
use tables_core::{Op, Page, Section};
use tables_site::schema::{self, Field, FieldType};
use tables_site::seo::Severity;

use crate::editor::{upload_uri, Action, Editor, FieldPath, UploadTarget};
use crate::rich;
use crate::theme::{self, body, mono, semi, PAL};

/// A small heading over a group of controls.
pub fn caption(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text.to_uppercase())
                .font(mono(10.0))
                .color(PAL.text_faint),
        )
        .selectable(false),
    );
}

pub fn hint(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).font(body(11.0)).color(PAL.text_faint))
            .wrap()
            .selectable(false),
    );
}

pub fn label(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).font(body(12.0)).color(PAL.text_soft))
            .wrap()
            .selectable(false),
    );
}

pub fn small_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).font(semi(11.0))).min_size(vec2(0.0, 22.0)))
}

/// A line of text that is stored when the keyboard leaves it, for values
/// that are checked as a whole: a title, an address.
pub fn committed_line(ui: &mut Ui, id: egui::Id, current: &str) -> Option<String> {
    let mut buffer: String = ui
        .data(|data| data.get_temp(id))
        .unwrap_or_else(|| current.to_string());
    let response = ui.add(TextEdit::singleline(&mut buffer).desired_width(f32::INFINITY));
    if response.lost_focus() {
        ui.data_mut(|data| data.remove::<String>(id));
        return (buffer != current).then_some(buffer);
    }
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, buffer));
    } else {
        ui.data_mut(|data| data.remove::<String>(id));
    }
    None
}

pub fn pick_file(images_only: bool) -> Option<std::path::PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Choose a file");
    if images_only {
        dialog = dialog.add_filter(
            "Images",
            &["png", "jpg", "jpeg", "webp", "gif", "svg", "avif"],
        );
    }
    dialog.add_filter("All files", &["*"]).pick_file()
}

/// A media address: a thumbnail, the address, and a button that copies a
/// file into the project.
pub fn media(
    ui: &mut Ui,
    editor: &Editor,
    value: &str,
    on_pick: impl FnOnce(std::path::PathBuf),
) -> Option<String> {
    let mut changed = None;
    ui.horizontal(|ui| {
        let side = 44.0;
        let (rect, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0.0, PAL.bg);
        ui.painter().rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, PAL.line),
            egui::StrokeKind::Inside,
        );
        if let Some(uri) = upload_uri(&editor.uploads_dir, value) {
            egui::Image::from_uri(uri)
                .fit_to_exact_size(vec2(side - 4.0, side - 4.0))
                .paint_at(ui, rect.shrink(2.0));
        }
        ui.vertical(|ui| {
            let mut buffer = value.to_string();
            let response = ui.add(
                TextEdit::singleline(&mut buffer)
                    .hint_text("No file chosen")
                    .desired_width(f32::INFINITY),
            );
            if response.changed() {
                changed = Some(buffer);
            }
            ui.horizontal(|ui| {
                if small_button(ui, "Choose a file").clicked() {
                    if let Some(file) = pick_file(false) {
                        on_pick(file);
                    }
                }
                if !value.is_empty() && small_button(ui, "Clear").clicked() {
                    changed = Some(String::new());
                }
            });
        });
    });
    changed
}

struct Form<'a> {
    editor: &'a Editor,
    section: &'a Section,
    actions: &'a mut Vec<Action>,
}

impl Form<'_> {
    fn update(&self, fields: Map<String, Value>) -> Op {
        Op::UpdateSection {
            page: self.editor.page.clone().unwrap_or_default(),
            lang: self.editor.op_lang(),
            section: self.section.id.clone(),
            fields,
        }
    }

    /// Stores a value as part of a run of typing.
    fn typed(&mut self, path: &FieldPath, value: Value) {
        let op = self.update(path.patch(self.section, value));
        self.actions.push(Action::Type(
            op,
            format!("{}:{}", self.section.id, path.name()),
        ));
    }

    /// Stores a value as a change of its own.
    fn set(&mut self, path: &FieldPath, value: Value) {
        let op = self.update(path.patch(self.section, value));
        self.actions.push(Action::Apply(op));
    }

    fn field(&mut self, ui: &mut Ui, field: &Field, path: FieldPath) {
        let value = path.get(self.section);
        let text = value.and_then(Value::as_str).unwrap_or_default();
        ui.push_id(path.name(), |ui| {
            if !matches!(field.field_type, FieldType::Bool | FieldType::List) {
                label(ui, field.label);
            }
            match field.field_type {
                FieldType::Text | FieldType::Url => {
                    let mut buffer = text.to_string();
                    let hint_text = if field.field_type == FieldType::Url {
                        "https://… or /page"
                    } else {
                        ""
                    };
                    let edit = TextEdit::singleline(&mut buffer)
                        .hint_text(hint_text)
                        .desired_width(f32::INFINITY);
                    if ui.add(edit).changed() {
                        self.typed(&path, Value::String(buffer));
                    }
                }
                FieldType::RichText => match rich::as_plain_field(field.key, text) {
                    Some((mut buffer, shape)) => {
                        let rows = if shape == rich::Shape::Paragraphs {
                            3
                        } else {
                            1
                        };
                        let edit = TextEdit::multiline(&mut buffer)
                            .desired_rows(rows)
                            .desired_width(f32::INFINITY);
                        if ui.add(edit).changed() {
                            self.typed(&path, Value::String(rich::to_html(&buffer, shape)));
                        }
                    }
                    None => {
                        let mut buffer = text.to_string();
                        let edit = TextEdit::multiline(&mut buffer)
                            .font(mono(12.0))
                            .desired_rows(4)
                            .desired_width(f32::INFINITY);
                        if ui.add(edit).changed() {
                            self.typed(&path, Value::String(buffer));
                        }
                        hint(ui, "This text has formatting, so it is shown as HTML.");
                    }
                },
                FieldType::Code => {
                    let mut buffer = text.to_string();
                    let edit = TextEdit::multiline(&mut buffer)
                        .code_editor()
                        .desired_rows(8)
                        .desired_width(f32::INFINITY);
                    if ui.add(edit).changed() {
                        self.typed(&path, Value::String(buffer));
                    }
                }
                FieldType::Media => {
                    let mut picked = None;
                    let changed = media(ui, self.editor, text, |file| picked = Some(file));
                    if let Some(address) = changed {
                        self.typed(&path, Value::String(address));
                    }
                    if let Some(file) = picked {
                        self.actions.push(Action::Upload(
                            file,
                            UploadTarget::Field(self.section.id.clone(), path.clone()),
                        ));
                    }
                }
                FieldType::Color => {
                    ui.horizontal(|ui| {
                        let mut colour = theme::parse_color(text).unwrap_or(Color32::WHITE);
                        if ui.color_edit_button_srgba(&mut colour).changed() {
                            self.typed(&path, Value::String(theme::to_hex(colour)));
                        }
                        let mut buffer = text.to_string();
                        let edit = TextEdit::singleline(&mut buffer)
                            .hint_text("#1d4ed8")
                            .desired_width(110.0);
                        if ui.add(edit).changed() {
                            self.typed(&path, Value::String(buffer));
                        }
                        if !text.is_empty() && small_button(ui, "Clear").clicked() {
                            self.set(&path, Value::Null);
                        }
                    });
                }
                FieldType::Number => {
                    let stored = match value {
                        Some(Value::Number(n)) => n.as_f64(),
                        Some(Value::String(s)) => s.trim().parse().ok(),
                        _ => None,
                    };
                    ui.horizontal(|ui| {
                        let mut number = stored.unwrap_or(0.0);
                        let drag = egui::DragValue::new(&mut number).speed(1.0).max_decimals(2);
                        if ui.add(drag).changed() {
                            let whole = number.fract() == 0.0 && number.abs() < 1e15;
                            let value = if whole {
                                json!(number as i64)
                            } else {
                                json!(number)
                            };
                            self.typed(&path, value);
                        }
                        if stored.is_none() {
                            hint(ui, "not set");
                        } else if small_button(ui, "Clear").clicked() {
                            self.set(&path, Value::Null);
                        }
                    });
                }
                FieldType::Bool => {
                    let mut on = match value {
                        Some(Value::Bool(b)) => *b,
                        Some(Value::String(s)) => s == "true" || s == "1",
                        _ => false,
                    };
                    let text = RichText::new(field.label).font(body(12.5));
                    if ui.checkbox(&mut on, text).changed() {
                        self.set(&path, Value::Bool(on));
                    }
                }
                FieldType::Select => {
                    // Sections from before tones existed say "dark" with a
                    // switch; the choice shows it and replaces it.
                    let is_tone = field.key == "tone" && matches!(path, FieldPath::Top(_));
                    let text = if is_tone {
                        tables_site::sections::tone(self.section)
                    } else {
                        text
                    };
                    let shown = field
                        .options
                        .iter()
                        .find(|(option, _)| *option == text)
                        .or(field.options.first().filter(|_| text.is_empty()))
                        .map_or(text, |(_, name)| *name);
                    egui::ComboBox::from_id_salt("select")
                        .width(ui.available_width() - 8.0)
                        .selected_text(RichText::new(shown).font(body(12.5)))
                        .show_ui(ui, |ui| {
                            for (option, name) in &field.options {
                                if ui.selectable_label(text == *option, *name).clicked()
                                    && text != *option
                                {
                                    let mut fields = path.patch(self.section, json!(*option));
                                    if is_tone {
                                        fields.insert("darkTheme".into(), Value::Null);
                                    }
                                    let op = self.update(fields);
                                    self.actions.push(Action::Apply(op));
                                }
                            }
                        });
                }
                FieldType::List => {
                    if let FieldPath::Top(key) = &path {
                        self.list(ui, field, key);
                    }
                }
            }
            if !field.hint.is_empty() {
                hint(ui, field.hint);
            }
        });
        ui.add_space(4.0);
    }

    /// A list field: its items, each folded away under a line that says
    /// what it holds.
    fn list(&mut self, ui: &mut Ui, field: &Field, key: &str) {
        let items = self.section.list(key);
        ui.add_space(4.0);
        caption(ui, &format!("{} ({})", field.label, items.len()));
        let replace = |this: &mut Self, items: Vec<Value>| {
            let mut fields = Map::new();
            fields.insert(key.to_string(), Value::Array(items));
            let op = this.update(fields);
            this.actions.push(Action::Apply(op));
        };
        for (index, item) in items.iter().enumerate() {
            let summary = field
                .item
                .iter()
                .filter(|f| matches!(f.field_type, FieldType::Text | FieldType::RichText))
                .filter_map(|f| item.get(f.key).and_then(Value::as_str))
                .map(tables_site::text::plain_text)
                .find(|text| !text.is_empty())
                .unwrap_or_default();
            let title = format!(
                "{}. {}",
                index + 1,
                tables_site::text::truncate(&summary, 32)
            );
            egui::CollapsingHeader::new(RichText::new(title).font(semi(12.0)))
                .id_salt((key, index))
                .show(ui, |ui| {
                    for item_field in &field.item {
                        self.field(ui, item_field, FieldPath::item(key, index, item_field.key));
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(index > 0, |ui: &mut Ui| small_button(ui, "Up"))
                            .clicked()
                        {
                            let mut moved = items.to_vec();
                            moved.swap(index, index - 1);
                            replace(self, moved);
                        }
                        if ui
                            .add_enabled(index + 1 < items.len(), |ui: &mut Ui| {
                                small_button(ui, "Down")
                            })
                            .clicked()
                        {
                            let mut moved = items.to_vec();
                            moved.swap(index, index + 1);
                            replace(self, moved);
                        }
                        if small_button(ui, "Duplicate").clicked() {
                            let mut copied = items.to_vec();
                            copied.insert(index + 1, item.clone());
                            replace(self, copied);
                        }
                        if small_button(ui, "Remove").clicked() {
                            let mut rest = items.to_vec();
                            rest.remove(index);
                            replace(self, rest);
                        }
                    });
                });
        }
        if small_button(ui, "Add one").clicked() {
            let mut longer = items.to_vec();
            longer.push(json!({}));
            replace(self, longer);
        }
        ui.add_space(4.0);
    }
}

fn section_form(ui: &mut Ui, editor: &Editor, section: &Section, actions: &mut Vec<Action>) {
    let Some(schema) = schema::schema_of(&section.kind) else {
        ui.label(RichText::new(&section.kind).font(semi(16.0)));
        hint(
            ui,
            "This version has no form for this kind of section. It is kept and published as it is.",
        );
        return;
    };
    ui.label(RichText::new(schema.label).font(semi(16.0)));
    hint(ui, schema.description);
    ui.add_space(8.0);
    let mut form = Form {
        editor,
        section,
        actions,
    };
    for field in &schema.fields {
        form.field(ui, field, FieldPath::top(field.key));
    }
}

/// A counter that turns to a warning past the length search engines show.
pub fn length(ui: &mut Ui, text: &str, best: usize) {
    let count = text.chars().count();
    let colour = if count > best {
        PAL.warn
    } else {
        PAL.text_faint
    };
    ui.add(
        egui::Label::new(
            RichText::new(format!("{count} of about {best} characters"))
                .font(body(11.0))
                .color(colour),
        )
        .selectable(false),
    );
}

fn page_form(ui: &mut Ui, editor: &Editor, page: &Page, actions: &mut Vec<Action>) {
    let project = &editor.snap.project;
    let lang = editor.op_lang();
    ui.label(RichText::new("Page").font(semi(16.0)));
    hint(
        ui,
        "Click a section on the page to change it. These settings are for the page as a whole.",
    );
    ui.add_space(8.0);

    label(ui, "Title");
    let title_id = ui.scope_id().with(("title", &page.id, &editor.lang));
    if let Some(title) = committed_line(ui, title_id, page.title_in(&editor.lang)) {
        actions.push(Action::Apply(match &lang {
            None => Op::UpdatePage {
                id: page.id.clone(),
                patch: Map::from_iter([("title".to_string(), json!(title))]),
            },
            Some(lang) => Op::SetPageTranslation {
                page: page.id.clone(),
                lang: lang.clone(),
                title: Some(title),
                seo: None,
                copy_sections: false,
            },
        }));
    }
    ui.add_space(4.0);

    if lang.is_none() {
        label(ui, "Address");
        let slug_id = ui.scope_id().with(("slug", &page.id));
        if let Some(slug) = committed_line(ui, slug_id, &page.slug) {
            actions.push(Action::Apply(Op::UpdatePage {
                id: page.id.clone(),
                patch: Map::from_iter([("slug".to_string(), json!(slug))]),
            }));
        }
        hint(
            ui,
            &format!(
                "Found at {}",
                tables_site::routes::page_path(project, page, &editor.lang)
            ),
        );
        ui.add_space(4.0);
        label(ui, "Sits under");
        let none = "No page: it stands on its own";
        let above = project
            .page(&page.parent)
            .filter(|_| !page.parent.is_empty());
        let mut chosen: Option<String> = None;
        egui::ComboBox::from_id_salt(("parent", &page.id))
            .width(ui.available_width())
            .selected_text(above.map_or(none, |parent| parent.title.as_str()))
            .show_ui(ui, |ui| {
                if ui.selectable_label(above.is_none(), none).clicked() {
                    chosen = Some(String::new());
                }
                for other in project.pages.iter().filter(|other| other.id != page.id) {
                    let on = other.id == page.parent;
                    if ui.selectable_label(on, other.title.as_str()).clicked() {
                        chosen = Some(other.id.clone());
                    }
                }
            });
        if let Some(parent) = chosen.filter(|parent| *parent != page.parent) {
            actions.push(Action::Apply(Op::UpdatePage {
                id: page.id.clone(),
                patch: Map::from_iter([("parent".to_string(), json!(parent))]),
            }));
        }
        hint(
            ui,
            "A page under another takes its address after it, and its breadcrumbs pass through it.",
        );
        ui.add_space(4.0);
        let mut in_menu = page.in_menu();
        if ui
            .checkbox(
                &mut in_menu,
                RichText::new("Show in the menu").font(body(12.5)),
            )
            .changed()
        {
            actions.push(Action::Apply(Op::UpdatePage {
                id: page.id.clone(),
                patch: Map::from_iter([("showInMenu".to_string(), json!(in_menu))]),
            }));
        }
    } else {
        hint(
            ui,
            "You are editing a translation. Changes to sections and to these fields apply to this language only.",
        );
    }

    ui.add_space(12.0);
    caption(ui, "Search engines and sharing");
    let seo = editor.page_seo(page);
    let key = format!("seo:{}:{}", page.id, editor.lang);

    label(ui, "Title in search results");
    let mut seo_title = seo.title.clone();
    let edit = TextEdit::singleline(&mut seo_title)
        .hint_text(page.title_in(&editor.lang))
        .desired_width(f32::INFINITY);
    if ui.add(edit).changed() {
        let mut next = seo.clone();
        next.title = seo_title;
        actions.push(Action::Type(
            editor.seo_op(page, next),
            format!("{key}:title"),
        ));
    }
    length(ui, &seo.title, 60);
    ui.add_space(4.0);

    label(ui, "Description");
    let mut description = seo.description.clone();
    let edit = TextEdit::multiline(&mut description)
        .hint_text("One or two sentences that say what this page offers.")
        .desired_rows(3)
        .desired_width(f32::INFINITY);
    if ui.add(edit).changed() {
        let mut next = seo.clone();
        next.description = description;
        actions.push(Action::Type(
            editor.seo_op(page, next),
            format!("{key}:description"),
        ));
    }
    length(ui, &seo.description, 160);
    ui.add_space(4.0);

    label(ui, "Image shown when the page is shared");
    let mut picked = None;
    if let Some(address) = media(ui, editor, &seo.image, |file| picked = Some(file)) {
        let mut next = seo.clone();
        next.image = address;
        actions.push(Action::Type(
            editor.seo_op(page, next),
            format!("{key}:image"),
        ));
    }
    if let Some(file) = picked {
        actions.push(Action::Upload(file, UploadTarget::PageImage));
    }
    ui.add_space(4.0);

    let mut hidden = seo.noindex;
    if ui
        .checkbox(
            &mut hidden,
            RichText::new("Keep this page out of search engines").font(body(12.5)),
        )
        .changed()
    {
        let mut next = seo.clone();
        next.noindex = hidden;
        actions.push(Action::Apply(editor.seo_op(page, next)));
    }

    ui.add_space(12.0);
    caption(ui, "Checks");
    let path = tables_site::routes::page_path(project, page, &editor.lang);
    let findings: Vec<_> = editor
        .snap
        .findings
        .iter()
        .filter(|finding| finding.path.is_empty() || finding.path == path)
        .collect();
    if findings.is_empty() {
        ui.label(
            RichText::new("Nothing to improve on this page.")
                .font(body(12.0))
                .color(PAL.ok),
        );
    }
    for finding in findings {
        let (mark, colour) = match finding.severity {
            Severity::Warning => ("Fix", PAL.warn),
            Severity::Advice => ("Tip", PAL.text_soft),
        };
        ui.horizontal_top(|ui| {
            ui.add(
                egui::Label::new(RichText::new(mark).font(semi(11.0)).color(colour))
                    .selectable(false),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(&finding.message)
                        .font(body(12.0))
                        .color(PAL.text_soft),
                )
                .wrap(),
            );
        });
    }

    if lang.is_none() {
        ui.add_space(12.0);
        caption(ui, "This page");
        ui.horizontal(|ui| {
            if small_button(ui, "Duplicate").clicked() {
                actions.push(Action::Apply(Op::DuplicatePage {
                    id: page.id.clone(),
                }));
            }
            let confirm_id = ui.scope_id().with(("delete", &page.id));
            let confirming: bool = ui.data(|data| data.get_temp(confirm_id)).unwrap_or(false);
            if confirming {
                let sure = egui::Button::new(
                    RichText::new("Delete the page")
                        .font(semi(11.0))
                        .color(PAL.danger),
                )
                .min_size(vec2(0.0, 22.0));
                if ui.add(sure).clicked() {
                    actions.push(Action::Apply(Op::DeletePage {
                        id: page.id.clone(),
                    }));
                    ui.data_mut(|data| data.remove::<bool>(confirm_id));
                }
                if small_button(ui, "Keep it").clicked() {
                    ui.data_mut(|data| data.remove::<bool>(confirm_id));
                }
            } else if ui
                .add_enabled(project.pages.len() > 1, |ui: &mut Ui| {
                    small_button(ui, "Delete")
                })
                .clicked()
            {
                ui.data_mut(|data| data.insert_temp(confirm_id, true));
            }
        });
        hint(ui, "A deleted page comes back with Undo.");
    }
}

/// Draws the inspector for whatever is selected.
pub fn show(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if let Some(section) = editor.selected_section() {
                ui.push_id(&section.id, |ui| section_form(ui, editor, section, actions));
            } else if let Some(page) = editor.current_page() {
                ui.push_id(&page.id, |ui| page_form(ui, editor, page, actions));
            } else {
                hint(ui, "This site has no pages yet. Add one on the left.");
            }
            ui.add_space(24.0);
        });
}
