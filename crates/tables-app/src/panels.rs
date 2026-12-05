//! The views about the site as a whole: blog, files, data tables, settings,
//! history, and the review before publishing.

use eframe::egui::{self, vec2, Color32, Frame, Margin, RichText, Sense, Stroke, TextEdit, Ui};
use serde_json::{json, Map, Value};
use tables_core::{BlogArticle, Op};
use tables_site::seo::Severity;

use crate::editor::{upload_uri, Action, Editor, UploadTarget, View};
use crate::inspector::{caption, committed_line, hint, label, length, media, small_button};
use crate::rich::{self, Style};
use crate::theme::{body, mono, semi, site, SitePal, PAL};

fn patch(key: &str, value: Value) -> Map<String, Value> {
    Map::from_iter([(key.to_string(), value)])
}

fn title(ui: &mut Ui, text: &str, about: &str) {
    ui.label(RichText::new(text).font(semi(20.0)).color(PAL.text));
    hint(ui, about);
    ui.add_space(12.0);
}

/// A scrolling column in the middle of the window.
fn column(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let width = width.min(ui.available_width() - 48.0).max(200.0);
            let left = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.add_space(24.0);
            ui.horizontal_top(|ui| {
                ui.add_space(left);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    add(ui);
                });
            });
            ui.add_space(32.0);
        });
}

/// A button that asks once more before it acts.
fn confirmed(ui: &mut Ui, salt: &str, ask: &str, sure: &str) -> bool {
    let id = ui.scope_id().with(("confirm", salt));
    let asking: bool = ui.data(|data| data.get_temp(id)).unwrap_or(false);
    let mut confirmed = false;
    if asking {
        let button = egui::Button::new(RichText::new(sure).font(semi(11.0)).color(PAL.danger))
            .min_size(vec2(0.0, 22.0));
        if ui.add(button).clicked() {
            confirmed = true;
            ui.data_mut(|data| data.remove::<bool>(id));
        }
        if small_button(ui, "Keep").clicked() {
            ui.data_mut(|data| data.remove::<bool>(id));
        }
    } else if small_button(ui, ask).clicked() {
        ui.data_mut(|data| data.insert_temp(id, true));
    }
    confirmed
}

/// A row chosen by clicking anywhere on it, with a note at its right.
fn choice(ui: &mut Ui, text: &str, note: &str, note_colour: Color32, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let fill = if on {
        PAL.accent.gamma_multiply(0.22)
    } else if response.hovered() {
        PAL.raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    let painter = ui.painter().with_clip_rect(rect);
    let galley = painter.layout_no_wrap(note.to_uppercase(), mono(9.5), note_colour);
    let note_width = galley.size().x + 16.0;
    painter.galley(
        egui::pos2(
            rect.right() - note_width + 8.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        note_colour,
    );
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

/// A line of text stored with every keystroke, as one undo step per run.
fn typed_line(ui: &mut Ui, value: &str, placeholder: &str) -> Option<String> {
    let mut buffer = value.to_string();
    let edit = TextEdit::singleline(&mut buffer)
        .hint_text(placeholder)
        .desired_width(f32::INFINITY);
    ui.add(edit).changed().then_some(buffer)
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{bytes} bytes")
    }
}

// Blog.

fn article_form(ui: &mut Ui, editor: &Editor, article: &BlogArticle, actions: &mut Vec<Action>) {
    let id = &article.id;
    let update = |key: &str, value: Value| Op::UpdateArticle {
        id: id.clone(),
        patch: patch(key, value),
    };
    let typed = |actions: &mut Vec<Action>, key: &str, value: Value| {
        actions.push(Action::Type(
            update(key, value),
            format!("article:{id}:{key}"),
        ));
    };

    label(ui, "Title");
    if let Some(text) = committed_line(ui, ui.scope_id().with("title"), &article.title) {
        actions.push(Action::Apply(update("title", json!(text))));
    }
    ui.add_space(4.0);
    ui.columns(2, |columns| {
        let ui = &mut columns[0];
        label(ui, "Address");
        if let Some(text) = committed_line(ui, ui.scope_id().with("slug"), &article.slug) {
            actions.push(Action::Apply(update("slug", json!(text))));
        }
        let ui = &mut columns[1];
        label(ui, "Status");
        let published = article.is_published();
        egui::ComboBox::from_id_salt("status")
            .width(ui.available_width() - 8.0)
            .selected_text(if published { "Published" } else { "Draft" })
            .show_ui(ui, |ui| {
                if ui.selectable_label(!published, "Draft").clicked() && published {
                    actions.push(Action::Apply(update("status", json!("draft"))));
                }
                if ui.selectable_label(published, "Published").clicked() && !published {
                    actions.push(Action::Apply(update("status", json!("published"))));
                }
            });
    });
    hint(
        ui,
        "A draft shows in the preview only. A published article goes out with the next publish.",
    );
    ui.add_space(4.0);
    ui.columns(2, |columns| {
        let ui = &mut columns[0];
        label(ui, "Author");
        if let Some(text) = typed_line(ui, &article.author, "") {
            typed(actions, "author", json!(text));
        }
        let ui = &mut columns[1];
        label(ui, "Category");
        if let Some(text) = typed_line(ui, &article.category, "") {
            typed(actions, "category", json!(text));
        }
    });
    ui.add_space(4.0);
    label(ui, "Tags, separated by commas");
    let tags = article.tags.join(", ");
    if let Some(text) = committed_line(ui, ui.scope_id().with("tags"), &tags) {
        let tags: Vec<&str> = text
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .collect();
        actions.push(Action::Apply(update("tags", json!(tags))));
    }
    ui.add_space(4.0);
    label(ui, "Cover image");
    let mut picked = None;
    if let Some(address) = media(ui, editor, &article.image, |file| picked = Some(file)) {
        typed(actions, "image", json!(address));
    }
    if let Some(file) = picked {
        actions.push(Action::Upload(file, UploadTarget::ArticleImage(id.clone())));
    }
    ui.add_space(4.0);
    label(ui, "Summary");
    let mut excerpt = article.excerpt.clone();
    let edit = TextEdit::multiline(&mut excerpt)
        .hint_text("Shown in the list of articles and to search engines.")
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    if ui.add(edit).changed() {
        typed(actions, "excerpt", json!(excerpt));
    }
    length(ui, &article.excerpt, 160);
    ui.add_space(4.0);
    label(ui, "Text (Markdown)");
    let mut content = article.content.clone();
    let edit = TextEdit::multiline(&mut content)
        .font(mono(12.5))
        .desired_rows(18)
        .desired_width(f32::INFINITY);
    if ui.add(edit).changed() {
        typed(actions, "content", json!(content));
    }
    hint(
        ui,
        "# Heading, **bold**, *italic*, [link](https://…), - list item. The page on the right shows the result.",
    );

    ui.add_space(12.0);
    caption(ui, "Search engines and sharing");
    label(ui, "Title in search results");
    let mut seo_title = article.seo.title.clone();
    let edit = TextEdit::singleline(&mut seo_title)
        .hint_text(&article.title)
        .desired_width(f32::INFINITY);
    if ui.add(edit).changed() {
        let mut seo = article.seo.clone();
        seo.title = seo_title;
        typed(actions, "seo", json!(seo));
    }
    length(ui, &article.seo.title, 60);
    label(ui, "Description");
    let mut description = article.seo.description.clone();
    let edit = TextEdit::multiline(&mut description)
        .hint_text("The summary is used when this is empty.")
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    if ui.add(edit).changed() {
        let mut seo = article.seo.clone();
        seo.description = description;
        typed(actions, "seo", json!(seo));
    }
    length(ui, &article.seo.description, 160);

    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if confirmed(ui, id, "Delete this article", "Delete the article") {
            actions.push(Action::Apply(Op::DeleteArticle { id: id.clone() }));
        }
    });
    hint(ui, "A deleted article comes back with Undo.");
}

/// The article as its page will read, drawn natively.
fn article_page(ui: &mut Ui, editor: &Editor, article: &BlogArticle) {
    site::set(crate::theme::SitePal::of(
        &editor.snap.project.settings.theme,
    ));
    Frame::new()
        .fill(site::bg())
        .inner_margin(Margin::same(24))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = ui.available_width();
            let paint = |ui: &mut Ui, job: egui::text::LayoutJob, colour: Color32| {
                let galley = ui.painter().layout_job(job);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
                ui.painter().galley(rect.min, galley, colour);
            };
            if let Some(uri) = upload_uri(&editor.uploads_dir, &article.image) {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(width, width * 9.0 / 16.0), Sense::hover());
                egui::Image::from_uri(uri).paint_at(ui, rect);
                ui.add_space(14.0);
            }
            let heading = Style::new(26.0, site::text()).heading();
            paint(
                ui,
                rich::layout_plain(&article.title, &heading, width),
                site::text(),
            );
            ui.add_space(6.0);
            let date = tables_site::text::iso_date(tables_site::blog::published_at(article));
            let byline = [
                date.as_str(),
                article.author.as_str(),
                article.category.as_str(),
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
            let small = Style::new(12.0, site::muted());
            paint(
                ui,
                rich::layout_plain(&byline, &small, width),
                site::muted(),
            );
            ui.add_space(14.0);
            let text = Style::new(14.5, site::text()).link(site::accent());
            let html = tables_site::blog::markdown(&article.content);
            if article.content.trim().is_empty() {
                paint(
                    ui,
                    rich::layout_plain("The article has no text yet.", &small, width),
                    site::muted(),
                );
            } else {
                paint(ui, rich::layout(&html, &text, width), site::text());
            }
        });
}

fn blog(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    let project = &editor.snap.project;
    let enabled = project.extension_enabled("blog-extension-enabled", true);
    egui::Panel::left("articles")
        .default_size(250.0)
        .size_range(200.0..=380.0)
        .frame(
            Frame::new()
                .fill(PAL.panel)
                .inner_margin(Margin::symmetric(12, 10)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    caption(ui, &format!("Articles ({})", project.blog_articles.len()));
                    ui.add_space(4.0);
                    for article in &project.blog_articles {
                        let on = editor.article.as_deref() == Some(article.id.as_str());
                        let (note, colour) = if article.is_published() {
                            ("Published", PAL.ok)
                        } else {
                            ("Draft", PAL.text_faint)
                        };
                        if choice(ui, &article.title, note, colour, on).clicked() {
                            actions.push(Action::SelectArticle(article.id.clone()));
                        }
                    }
                    ui.add_space(8.0);
                    if small_button(ui, "Write a new article").clicked() {
                        actions.push(Action::Apply(Op::AddArticle {
                            title: "New article".into(),
                        }));
                    }
                    ui.add_space(12.0);
                    let mut on = enabled;
                    if ui
                        .checkbox(
                            &mut on,
                            RichText::new("The site has a blog").font(body(12.5)),
                        )
                        .changed()
                    {
                        actions.push(Action::Apply(Op::SetExtension {
                            key: "blog-extension-enabled".into(),
                            enabled: on,
                        }));
                    }
                    if !enabled {
                        hint(ui, "The blog is switched off: its pages are not built.");
                    }
                });
        });
    let article = editor
        .article
        .as_deref()
        .and_then(|id| project.blog_articles.iter().find(|a| a.id == id));
    let Some(article) = article else {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("No articles yet. Write the first one on the left.")
                    .color(PAL.text_soft),
            );
        });
        return;
    };
    egui::Panel::right("article-page")
        .default_size(420.0)
        .size_range(300.0..=640.0)
        .frame(Frame::new().fill(PAL.bg).inner_margin(Margin::same(16)))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| article_page(ui, editor, article));
        });
    egui::ScrollArea::vertical()
        .id_salt("article-form")
        .auto_shrink(false)
        .show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.push_id(&article.id, |ui| article_form(ui, editor, article, actions));
            });
        });
}

// Files.

fn files(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    column(ui, 760.0, |ui| {
        title(
            ui,
            "Files",
            "Images, videos and documents of the site. They are kept in the uploads folder beside the project and published with it.",
        );
        if ui.button("Add files").clicked() {
            let chosen = rfd::FileDialog::new()
                .set_title("Add files to the site")
                .pick_files()
                .unwrap_or_default();
            actions.extend(chosen.into_iter().map(Action::AddUpload));
        }
        ui.add_space(8.0);
        if editor.snap.uploads.is_empty() {
            hint(ui, "No files yet.");
        }
        for upload in &editor.snap.uploads {
            ui.push_id(&upload.name, |ui| {
                ui.horizontal(|ui| {
                    let side = 48.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, PAL.bg);
                    ui.painter().rect_stroke(
                        rect,
                        0.0,
                        Stroke::new(1.0, PAL.line),
                        egui::StrokeKind::Inside,
                    );
                    if upload.mime_type.starts_with("image/") {
                        if let Some(uri) = upload_uri(&editor.uploads_dir, &upload.url) {
                            egui::Image::from_uri(uri)
                                .fit_to_exact_size(vec2(side - 4.0, side - 4.0))
                                .paint_at(ui, rect.shrink(2.0));
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&upload.name).font(semi(12.5)));
                        ui.label(
                            RichText::new(format!(
                                "{}  ·  {}  ·  {}",
                                upload.url,
                                size_text(upload.size),
                                upload.mime_type
                            ))
                            .font(mono(10.5))
                            .color(PAL.text_faint),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if confirmed(ui, "delete", "Delete", "Delete the file") {
                            actions.push(Action::DeleteUpload(upload.name.clone()));
                        }
                        if small_button(ui, "Copy address").clicked() {
                            ui.ctx().copy_text(upload.url.clone());
                            actions.push(Action::Notify(format!("Copied {}", upload.url)));
                        }
                    });
                });
                ui.add_space(2.0);
            });
        }
    });
}

// Data tables.

/// A cell as text, and back: text that reads as a number or a switch is
/// stored as one when the cell held one before.
fn cell_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

fn cell_value(text: &str, before: Option<&Value>) -> Value {
    let was_text = matches!(before, Some(Value::String(_)));
    if !was_text {
        if let Ok(value) = serde_json::from_str::<Value>(text.trim()) {
            if !value.is_string() {
                return value;
            }
        }
    }
    Value::String(text.to_string())
}

/// The names of the columns of a table, in the order they first appear.
fn columns_of(rows: &[Value]) -> Vec<String> {
    let mut columns: Vec<String> = Vec::new();
    for row in rows {
        if let Value::Object(fields) = row {
            for key in fields.keys() {
                if !columns.contains(key) {
                    columns.push(key.clone());
                }
            }
        }
    }
    columns
}

fn tables(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    let project = &editor.snap.project;
    egui::Panel::left("tables")
        .default_size(230.0)
        .size_range(180.0..=360.0)
        .frame(Frame::new().fill(PAL.panel).inner_margin(Margin::symmetric(12, 10)))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            caption(ui, "Data tables");
            ui.add_space(4.0);
            for (key, value) in &project.tables {
                let rows = value.as_array().map_or(0, Vec::len);
                let on = editor.table.as_deref() == Some(key.as_str());
                if choice(ui, key, &rows.to_string(), PAL.text_faint, on).clicked() {
                    actions.push(Action::SelectTable(key.clone()));
                }
            }
            ui.add_space(8.0);
            let id = ui.scope_id().with("new-table");
            let mut name: String = ui.data(|data| data.get_temp(id)).unwrap_or_default();
            ui.add(
                TextEdit::singleline(&mut name)
                    .hint_text("Name of a new table")
                    .desired_width(f32::INFINITY),
            );
            let ready = !name.trim().is_empty() && !project.tables.contains_key(name.trim());
            if ui
                .add_enabled(ready, |ui: &mut Ui| small_button(ui, "Add the table"))
                .clicked()
            {
                actions.push(Action::Apply(Op::SetTable {
                    key: name.trim().to_string(),
                    rows: Vec::new(),
                }));
                actions.push(Action::SelectTable(name.trim().to_string()));
                name.clear();
            }
            ui.data_mut(|data| data.insert_temp(id, name));
            ui.add_space(8.0);
            hint(
                ui,
                "Tables hold the data of the old extensions (inventory, customers, lists) and anything else you keep with the site.",
            );
        });

    let Some(key) = editor.table.as_deref() else {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new("No data tables yet.").color(PAL.text_soft));
        });
        return;
    };
    let rows: Vec<Value> = project
        .tables
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let columns = columns_of(&rows);
    let replace = |actions: &mut Vec<Action>, rows: Vec<Value>| {
        actions.push(Action::Apply(Op::SetTable {
            key: key.to_string(),
            rows,
        }));
    };
    Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.push_id(key, |ui| {
            ui.label(RichText::new(key).font(semi(18.0)));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if small_button(ui, "Add a row").clicked() {
                    let empty: Map<String, Value> = columns
                        .iter()
                        .map(|column| (column.clone(), Value::String(String::new())))
                        .collect();
                    let mut longer = rows.clone();
                    longer.push(Value::Object(empty));
                    replace(actions, longer);
                }
                let id = ui.scope_id().with("new-column");
                let mut name: String = ui.data(|data| data.get_temp(id)).unwrap_or_default();
                ui.add(
                    TextEdit::singleline(&mut name)
                        .hint_text("Name of a new column")
                        .desired_width(180.0),
                );
                let ready = !name.trim().is_empty() && !columns.iter().any(|c| c == name.trim());
                if ui
                    .add_enabled(ready, |ui: &mut Ui| small_button(ui, "Add the column"))
                    .clicked()
                {
                    let mut wider = rows.clone();
                    if wider.is_empty() {
                        wider.push(json!({}));
                    }
                    for row in &mut wider {
                        if let Value::Object(fields) = row {
                            fields
                                .entry(name.trim().to_string())
                                .or_insert(Value::String(String::new()));
                        }
                    }
                    replace(actions, wider);
                    name.clear();
                }
                ui.data_mut(|data| data.insert_temp(id, name));
            });
            ui.add_space(8.0);
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                egui::Grid::new("rows")
                    .striped(true)
                    .min_col_width(120.0)
                    .spacing(vec2(6.0, 4.0))
                    .show(ui, |ui| {
                        for column in &columns {
                            ui.label(
                                RichText::new(column.to_uppercase())
                                    .font(mono(10.0))
                                    .color(PAL.text_faint),
                            );
                        }
                        ui.end_row();
                        for (index, row) in rows.iter().enumerate() {
                            for column in &columns {
                                let before = row.get(column);
                                let id = ui.scope_id().with((index, column));
                                ui.scope(|ui| {
                                    ui.set_width(160.0);
                                    if let Some(text) = committed_line(ui, id, &cell_text(before)) {
                                        let mut changed = rows.clone();
                                        if let Some(Value::Object(fields)) = changed.get_mut(index)
                                        {
                                            fields
                                                .insert(column.clone(), cell_value(&text, before));
                                        }
                                        replace(actions, changed);
                                    }
                                });
                            }
                            if small_button(ui, "Remove").clicked() {
                                let mut shorter = rows.clone();
                                shorter.remove(index);
                                replace(actions, shorter);
                            }
                            ui.end_row();
                        }
                    });
                if rows.is_empty() {
                    hint(ui, "The table is empty. Add a column, then rows.");
                }
            });
        });
    });
}

// Settings.

fn settings(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    let project = &editor.snap.project;
    let current = &project.settings;
    let typed = |actions: &mut Vec<Action>, key: &str, value: Value| {
        actions.push(Action::Type(
            Op::UpdateSettings {
                patch: patch(key, value),
            },
            format!("settings:{key}"),
        ));
    };
    let set = |actions: &mut Vec<Action>, key: &str, value: Value| {
        actions.push(Action::Apply(Op::UpdateSettings {
            patch: patch(key, value),
        }));
    };
    column(ui, 620.0, |ui| {
        title(ui, "Site settings", "What every page of the site shares.");

        label(ui, "Name of the site");
        if let Some(text) = typed_line(ui, &current.site_name, "") {
            typed(actions, "siteName", json!(text));
        }
        ui.add_space(4.0);
        label(ui, "Description");
        let mut description = current.site_description.clone();
        let edit = TextEdit::multiline(&mut description)
            .hint_text("What the site is about, in one or two sentences. Search engines show it for pages without a description of their own.")
            .desired_rows(3)
            .desired_width(f32::INFINITY);
        if ui.add(edit).changed() {
            typed(actions, "siteDescription", json!(description));
        }
        length(ui, &current.site_description, 160);
        ui.add_space(4.0);
        label(ui, "Domain");
        if let Some(text) = committed_line(ui, ui.scope_id().with("domain"), &current.domain) {
            set(actions, "domain", json!(text));
        }
        hint(
            ui,
            "Such as example.com. The sitemap, canonical addresses and sharing data need it.",
        );
        ui.add_space(4.0);
        label(ui, "Author");
        if let Some(text) = typed_line(ui, &current.author, "") {
            typed(actions, "author", json!(text));
        }
        ui.add_space(4.0);
        label(ui, "Logo");
        let mut picked = None;
        if let Some(address) = media(ui, editor, &current.site_logo, |file| picked = Some(file)) {
            typed(actions, "siteLogo", json!(address));
        }
        if let Some(file) = picked {
            actions.push(Action::Upload(file, UploadTarget::SiteLogo));
        }
        ui.add_space(4.0);
        let mut dark = current.header_dark_theme;
        if ui
            .checkbox(&mut dark, RichText::new("Dark header").font(body(12.5)))
            .changed()
        {
            set(actions, "headerDarkTheme", json!(dark));
        }

        let mut search = current.search;
        if ui
            .checkbox(
                &mut search,
                RichText::new("Search box in the header").font(body(12.5)),
            )
            .changed()
        {
            set(actions, "search", json!(search));
        }
        hint(
            ui,
            "Visitors search every page and article of the site. Ctrl K opens it too.",
        );

        ui.add_space(16.0);
        footer(ui, editor, actions);

        ui.add_space(16.0);
        branding(ui, editor, actions);

        ui.add_space(16.0);
        caption(ui, "Languages");
        hint(
            ui,
            "The first language is the site's own. Pages are translated per language from the bar at the top.",
        );
        let languages = &current.languages;
        let replace = |actions: &mut Vec<Action>, languages: Vec<Value>| {
            let first = languages
                .first()
                .and_then(|language| language.get("code"))
                .cloned();
            let mut fields = patch("languages", Value::Array(languages));
            if let Some(code) = first {
                fields.insert("language".into(), code);
            }
            actions.push(Action::Apply(Op::UpdateSettings { patch: fields }));
        };
        let as_values = || -> Vec<Value> {
            languages
                .iter()
                .map(|language| serde_json::to_value(language).unwrap_or(Value::Null))
                .collect()
        };
        for (index, language) in languages.iter().enumerate() {
            ui.push_id(("language", index), |ui| {
                ui.horizontal(|ui| {
                    ui.scope(|ui| {
                        ui.set_width(70.0);
                        let id = ui.scope_id().with("code");
                        if let Some(code) = committed_line(ui, id, &language.code) {
                            let mut changed = as_values();
                            changed[index]["code"] = json!(code.trim().to_lowercase());
                            replace(actions, changed);
                        }
                    });
                    ui.scope(|ui| {
                        ui.set_width(220.0);
                        let id = ui.scope_id().with("name");
                        if let Some(name) = committed_line(ui, id, &language.name) {
                            let mut changed = as_values();
                            changed[index]["name"] = json!(name);
                            replace(actions, changed);
                        }
                    });
                    if index == 0 {
                        hint(ui, "the site's own");
                    } else if small_button(ui, "Remove").clicked() {
                        let mut fewer = as_values();
                        fewer.remove(index);
                        replace(actions, fewer);
                    }
                });
            });
        }
        let id = ui.scope_id().with("new-language");
        let mut code: String = ui.data(|data| data.get_temp(id)).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut code)
                    .hint_text("code")
                    .desired_width(70.0),
            );
            let wanted = code.trim().to_lowercase();
            let ready = !wanted.is_empty() && !languages.iter().any(|l| l.code == wanted);
            if ui
                .add_enabled(ready, |ui: &mut Ui| small_button(ui, "Add the language"))
                .clicked()
            {
                let mut more = as_values();
                more.push(json!({"code": wanted, "name": wanted.to_uppercase()}));
                replace(actions, more);
                code.clear();
            }
        });
        ui.data_mut(|data| data.insert_temp(id, code));

        ui.add_space(16.0);
        caption(ui, "Page groups");
        let groups_on = project.extension_enabled("page-groups-extension-enabled", true);
        let mut on = groups_on;
        if ui
            .checkbox(
                &mut on,
                RichText::new("Group pages into menus").font(body(12.5)),
            )
            .changed()
        {
            actions.push(Action::Apply(Op::SetExtension {
                key: "page-groups-extension-enabled".into(),
                enabled: on,
            }));
        }
        if groups_on {
            for group in &project.page_groups {
                ui.push_id(("group", &group.id), |ui| {
                    let update = |key: &str, value: Value| {
                        Action::Apply(Op::UpdateGroup {
                            id: group.id.clone(),
                            patch: patch(key, value),
                        })
                    };
                    egui::CollapsingHeader::new(RichText::new(&group.name).font(semi(12.5)))
                        .id_salt("group")
                        .show(ui, |ui| {
                            label(ui, "Name");
                            let id = ui.scope_id().with("name");
                            if let Some(name) = committed_line(ui, id, &group.name) {
                                actions.push(update("name", json!(name)));
                            }
                            for (key, text, value) in [
                                ("showInMenu", "Show in the menu", group.show_in_menu),
                                (
                                    "showInDropdown",
                                    "Open as a dropdown",
                                    group.show_in_dropdown,
                                ),
                                ("showSitemap", "List in the footer", group.show_sitemap),
                            ] {
                                let mut on = value;
                                if ui
                                    .checkbox(&mut on, RichText::new(text).font(body(12.5)))
                                    .changed()
                                {
                                    actions.push(update(key, json!(on)));
                                }
                            }
                            label(ui, "Pages in this group");
                            for page in &project.pages {
                                let mut member = group.pages.contains(&page.id);
                                if ui
                                    .checkbox(
                                        &mut member,
                                        RichText::new(&page.title).font(body(12.5)),
                                    )
                                    .changed()
                                {
                                    let mut pages = group.pages.clone();
                                    if member {
                                        pages.push(page.id.clone());
                                    } else {
                                        pages.retain(|id| id != &page.id);
                                    }
                                    actions.push(update("pages", json!(pages)));
                                }
                            }
                            if confirmed(ui, "delete", "Delete the group", "Delete it") {
                                actions.push(Action::Apply(Op::DeleteGroup {
                                    id: group.id.clone(),
                                }));
                            }
                        });
                });
            }
            if small_button(ui, "Add a group").clicked() {
                actions.push(Action::Apply(Op::AddGroup {
                    name: "New group".into(),
                }));
            }
        }
    });
}

/// What the footer of every page holds.
fn footer(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    let current = &editor.snap.project.settings.footer;
    let store = |actions: &mut Vec<Action>, key: &str, next: &tables_core::Footer, typing: bool| {
        let op = Op::UpdateSettings {
            patch: patch("footer", serde_json::to_value(next).unwrap_or(Value::Null)),
        };
        actions.push(if typing {
            Action::Type(op, format!("footer:{key}"))
        } else {
            Action::Apply(op)
        });
    };
    caption(ui, "Footer");
    hint(
        ui,
        "Left empty, the footer is the copyright line alone. Fill any of this in and it grows: the logo with a few words on the left, columns of links beside them.",
    );
    ui.add_space(4.0);
    label(ui, "A few words about the site");
    let mut text = current.text.clone();
    let edit = TextEdit::multiline(&mut text)
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    if ui.add(edit).changed() {
        let mut next = current.clone();
        next.text = text;
        store(actions, "text", &next, true);
    }
    ui.add_space(4.0);
    label(ui, "E-mail address");
    if let Some(email) = typed_line(ui, &current.email, "") {
        let mut next = current.clone();
        next.email = email.trim().to_string();
        store(actions, "email", &next, true);
    }
    ui.add_space(4.0);
    label(ui, "Line beside the copyright");
    if let Some(note) = typed_line(ui, &current.note, "") {
        let mut next = current.clone();
        next.note = note;
        store(actions, "note", &next, true);
    }
    ui.add_space(4.0);
    let mut pages = current.show_pages;
    if ui
        .checkbox(
            &mut pages,
            RichText::new("First column lists the pages of the menu").font(body(12.5)),
        )
        .changed()
    {
        let mut next = current.clone();
        next.show_pages = pages;
        store(actions, "pages", &next, false);
    }
    for (at, column) in current.columns.iter().enumerate() {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Column {}", at + 1)).font(semi(12.5)));
            if small_button(ui, "Remove column").clicked() {
                let mut next = current.clone();
                next.columns.remove(at);
                store(actions, "columns", &next, false);
            }
        });
        ui.push_id(("footer-column", at), |ui| {
            if let Some(heading) = typed_line(ui, &column.heading, "Heading") {
                let mut next = current.clone();
                next.columns[at].heading = heading;
                store(actions, &format!("heading{at}"), &next, true);
            }
            for (row, link) in column.links.iter().enumerate() {
                ui.push_id(row, |ui| {
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 70.0) / 2.0;
                        let mut label = link.label.clone();
                        let edit = TextEdit::singleline(&mut label)
                            .hint_text("Label")
                            .desired_width(width);
                        if ui.add(edit).changed() {
                            let mut next = current.clone();
                            next.columns[at].links[row].label = label;
                            store(actions, &format!("label{at}.{row}"), &next, true);
                        }
                        let mut address = link.link.clone();
                        let edit = TextEdit::singleline(&mut address)
                            .hint_text("/page/ or https://…")
                            .desired_width(width);
                        if ui.add(edit).changed() {
                            let mut next = current.clone();
                            next.columns[at].links[row].link = address;
                            store(actions, &format!("link{at}.{row}"), &next, true);
                        }
                        if small_button(ui, "Remove").clicked() {
                            let mut next = current.clone();
                            next.columns[at].links.remove(row);
                            store(actions, "links", &next, false);
                        }
                    });
                });
            }
            if small_button(ui, "Add a link").clicked() {
                let mut next = current.clone();
                next.columns[at]
                    .links
                    .push(tables_core::FooterLink::default());
                store(actions, "links", &next, false);
            }
        });
    }
    ui.add_space(6.0);
    if small_button(ui, "Add a column").clicked() {
        let mut next = current.clone();
        next.columns.push(tables_core::FooterColumn {
            heading: "Explore".into(),
            links: vec![tables_core::FooterLink::default()],
        });
        store(actions, "columns", &next, false);
    }
}

/// The site's colours and fonts.
fn branding(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    let theme = &editor.snap.project.settings.theme;
    let shown = SitePal::of(theme);
    let store = |actions: &mut Vec<Action>, key: &str, next: &tables_core::Theme, typing: bool| {
        let op = Op::UpdateSettings {
            patch: patch("theme", serde_json::to_value(next).unwrap_or(Value::Null)),
        };
        actions.push(if typing {
            Action::Type(op, format!("theme:{key}"))
        } else {
            Action::Apply(op)
        });
    };
    caption(ui, "Branding");
    hint(
        ui,
        "The colours and fonts of the whole site. Each section then takes the page's colours or one of the tones: soft, light, dark or accent. A colour left empty keeps its default.",
    );
    ui.add_space(4.0);
    type Slot = fn(&mut tables_core::Theme) -> &mut String;
    let colours: [(&str, &str, Color32, Slot); 11] = [
        ("background", "Page background", shown.bg, |t| {
            &mut t.background
        }),
        ("text", "Text", shown.text, |t| &mut t.text),
        ("muted", "Secondary text", shown.muted, |t| &mut t.muted),
        ("surface", "Soft sections and cards", shown.surface, |t| {
            &mut t.surface
        }),
        ("border", "Lines", shown.border, |t| &mut t.border),
        ("accent", "Accent: buttons and links", shown.accent, |t| {
            &mut t.accent
        }),
        ("accentText", "Text on the accent", shown.accent_text, |t| {
            &mut t.accent_text
        }),
        ("lightBackground", "Light sections", shown.light_bg, |t| {
            &mut t.light_background
        }),
        (
            "lightText",
            "Text on light sections",
            shown.light_text,
            |t| &mut t.light_text,
        ),
        ("darkBackground", "Dark sections", shown.dark_bg, |t| {
            &mut t.dark_background
        }),
        ("darkText", "Text on dark sections", shown.dark_text, |t| {
            &mut t.dark_text
        }),
    ];
    egui::Grid::new("colours")
        .num_columns(2)
        .spacing(vec2(12.0, 4.0))
        .show(ui, |ui| {
            for (key, name, current, slot) in colours {
                label(ui, name);
                ui.horizontal(|ui| {
                    let mut next = theme.clone();
                    let stored = slot(&mut next).clone();
                    let mut colour = current;
                    if ui.color_edit_button_srgba(&mut colour).changed() {
                        *slot(&mut next) = crate::theme::to_hex(colour);
                        store(actions, key, &next, true);
                    }
                    let mut buffer = stored.clone();
                    let edit = TextEdit::singleline(&mut buffer)
                        .hint_text(crate::theme::to_hex(current))
                        .desired_width(100.0);
                    if ui.add(edit).changed() {
                        *slot(&mut next) = buffer;
                        store(actions, key, &next, true);
                    }
                    if !stored.is_empty() && small_button(ui, "Clear").clicked() {
                        slot(&mut next).clear();
                        store(actions, key, &next, false);
                    }
                });
                ui.end_row();
            }
        });
    ui.add_space(6.0);
    const FACES: [(&str, &str); 4] = [
        ("", "Sans-serif (default)"),
        ("Georgia, \"Times New Roman\", serif", "Serif"),
        (
            "\"Segoe UI\", Roboto, Helvetica, Arial, sans-serif",
            "Sans-serif, neutral",
        ),
        ("ui-monospace, Consolas, monospace", "Monospace"),
    ];
    let fonts: [(&str, &str, Slot); 2] = [
        ("headingFont", "Font of headings", |t| &mut t.heading_font),
        ("bodyFont", "Font of text", |t| &mut t.body_font),
    ];
    for (key, name, slot) in fonts {
        label(ui, name);
        let mut next = theme.clone();
        let stored = slot(&mut next).clone();
        ui.horizontal(|ui| {
            let chosen = FACES
                .iter()
                .find(|(stack, _)| *stack == stored)
                .map_or("Your own", |(_, name)| *name);
            egui::ComboBox::from_id_salt(key)
                .width(190.0)
                .selected_text(chosen)
                .show_ui(ui, |ui| {
                    for (stack, name) in FACES {
                        if ui.selectable_label(stored == stack, name).clicked() && stored != stack {
                            let mut next = theme.clone();
                            *slot(&mut next) = stack.to_string();
                            store(actions, key, &next, false);
                        }
                    }
                });
            let mut buffer = stored.clone();
            let edit = TextEdit::singleline(&mut buffer)
                .hint_text("or a CSS font stack")
                .desired_width(f32::INFINITY);
            if ui.add(edit).changed() {
                *slot(&mut next) = buffer;
                store(actions, key, &next, true);
            }
        });
    }
    hint(
        ui,
        "Fonts are named, not embedded: visitors see a font they have, or the next in the list. The editor shows a serif or a sans-serif face accordingly.",
    );
    ui.add_space(4.0);
    label(ui, "Roundness of buttons and cards (pixels)");
    let mut radius = shown.radius;
    if ui
        .add(
            egui::DragValue::new(&mut radius)
                .range(0.0..=40.0)
                .speed(0.2),
        )
        .changed()
    {
        let mut next = theme.clone();
        next.radius = format!("{}", radius.round() as u32);
        store(actions, "radius", &next, true);
    }
}

// History.

fn ago(now: u64, then: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    match seconds {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        _ => tables_site::text::iso_date(then),
    }
}

fn history(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    column(ui, 680.0, |ui| {
        title(
            ui,
            "History",
            "The latest changes, newest first. Bringing one back restores what it changed to the state before it; that is a change of its own and can be undone.",
        );
        if editor.snap.history.is_empty() {
            hint(ui, "Nothing has been changed yet.");
        }
        let now = tables_core::model::now_millis();
        for line in &editor.snap.history {
            ui.push_id(&line.id, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(ago(now, line.timestamp))
                            .font(mono(10.5))
                            .color(PAL.text_faint),
                    );
                    ui.label(RichText::new(&line.label).font(body(12.5)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_button(ui, "Bring back")
                            .on_hover_text(format!("Restore the state before: {}", line.label))
                            .clicked()
                        {
                            actions.push(Action::Restore(line.id.clone()));
                        }
                        if !line.title.is_empty() {
                            ui.label(
                                RichText::new(&line.title)
                                    .font(body(11.5))
                                    .color(PAL.text_faint),
                            );
                        }
                    });
                });
            });
        }
    });
}

// Review and publish.

fn review(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    let snap = &editor.snap;
    column(ui, 680.0, |ui| {
        title(
            ui,
            "Review and publish",
            "Publishing builds the finished site and sends it to Vercel. Exporting only writes it to a folder on this computer; nothing is sent anywhere.",
        );
        ui.horizontal(|ui| {
            let publish = egui::Button::new(
                RichText::new("Publish")
                    .font(semi(12.5))
                    .color(PAL.accent_text),
            )
            .fill(PAL.accent);
            if ui
                .add_enabled(editor.can_deploy && !editor.deploying, publish)
                .on_disabled_hover_text(if editor.deploying {
                    "The site is on its way to Vercel."
                } else {
                    "Publishing needs a Vercel API token."
                })
                .clicked()
            {
                actions.push(Action::Deploy);
            }
            if ui.button("Export to a folder").clicked() {
                actions.push(Action::Publish);
            }
            if ui.button("Preview in browser").clicked() {
                actions.push(Action::OpenPreview);
            }
            if ui
                .add_enabled(snap.ever_published, egui::Button::new("Open the folder"))
                .clicked()
            {
                actions.push(Action::OpenOutputFolder);
            }
        });
        ui.label(
            RichText::new(editor.out_dir.display().to_string())
                .font(mono(10.5))
                .color(PAL.text_faint),
        );
        if !editor.can_deploy {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Publish is switched off: there is no Vercel API token yet.")
                        .font(body(12.5))
                        .color(PAL.warn),
                );
                if small_button(ui, "Add a token").clicked() {
                    actions.push(Action::OpenSettings(false));
                }
            });
        }

        ui.add_space(16.0);
        caption(ui, "Changes since the last publish");
        if snap.changes.items.is_empty() {
            ui.label(
                RichText::new("The published site is up to date.")
                    .font(body(12.5))
                    .color(PAL.ok),
            );
        }
        for item in &snap.changes.items {
            ui.label(RichText::new(item).font(body(12.5)).color(PAL.text_soft));
        }

        ui.add_space(16.0);
        caption(ui, "Search engines and accessibility");
        hint(
            ui,
            "Titles, descriptions, canonical addresses, sharing data, the sitemap and robots.txt are written for every page on their own. These are the things only you can improve.",
        );
        if snap.findings.is_empty() {
            ui.label(
                RichText::new("Nothing to improve.")
                    .font(body(12.5))
                    .color(PAL.ok),
            );
        }
        for finding in &snap.findings {
            let (mark, colour) = match finding.severity {
                Severity::Warning => ("Fix", PAL.warn),
                Severity::Advice => ("Tip", PAL.text_soft),
            };
            ui.horizontal_top(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(mark).font(semi(11.0)).color(colour))
                        .selectable(false),
                );
                let place = if finding.path.is_empty() {
                    "Site"
                } else {
                    finding.path.as_str()
                };
                ui.add(
                    egui::Label::new(RichText::new(place).font(mono(10.5)).color(PAL.text_faint))
                        .selectable(false),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(&finding.message)
                            .font(body(12.5))
                            .color(PAL.text_soft),
                    )
                    .wrap(),
                );
            });
        }
    });
}

/// Draws a site view into the middle of the window.
pub fn show(ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
    match editor.view {
        View::Page => {}
        View::Blog => blog(ui, editor, actions),
        View::Files => files(ui, editor, actions),
        View::Tables => tables(ui, editor, actions),
        View::Settings => settings(ui, editor, actions),
        View::History => history(ui, editor, actions),
        View::Review => review(ui, editor, actions),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_keep_their_kind() {
        assert_eq!(cell_text(Some(&json!(3))), "3");
        assert_eq!(cell_text(Some(&json!("x"))), "x");
        assert_eq!(cell_text(None), "");
        assert_eq!(cell_value("4", Some(&json!(3))), json!(4));
        assert_eq!(cell_value("4", Some(&json!("3"))), json!("4"));
        assert_eq!(cell_value("true", Some(&json!(false))), json!(true));
        assert_eq!(cell_value("soon", Some(&json!(3))), json!("soon"));
        assert_eq!(cell_value("12", None), json!(12));
        assert_eq!(cell_value("\"q\"", None), json!("\"q\""));
    }

    #[test]
    fn columns_come_in_first_seen_order() {
        let rows = vec![
            json!({"name": "a", "price": 1}),
            json!({"name": "b", "stock": 2}),
            json!(7),
        ];
        assert_eq!(columns_of(&rows), ["name", "price", "stock"]);
    }

    #[test]
    fn sizes_and_times_read_well() {
        assert_eq!(size_text(12), "12 bytes");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(3 * 1_048_576), "3.0 MB");
        assert_eq!(ago(100_000, 90_000), "just now");
        assert_eq!(ago(10_000_000, 9_000_000), "16 min ago");
        assert_eq!(ago(2 * 86_400_000, 0), "1970-01-01");
    }
}
