//! The page, drawn natively.
//!
//! Every section kind has a drawing here that follows the generated site's
//! stylesheet closely enough to work on: the same order, proportions,
//! colours and breakpoints. Text is typed where it stands; everything else
//! about a section is in the inspector.

use std::path::Path;

use eframe::egui::{
    self, pos2, vec2, Align, Color32, CursorIcon, Frame, Layout, Rangef, Rect, Sense, Shape,
    Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};
use serde_json::{Map, Value};
use tables_core::{Op, Page, Project, Section};
use tables_site::i18n::{t, Phrase};
use tables_site::schema::{self, KindSchema};

use crate::editor::{Action, Device, FieldPath};
use crate::rich::{self, Style};
use crate::theme::{self, body, semi, site, PAL};

/// How an image fills the space it is given.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fit {
    Cover,
    Contain,
    /// As tall as the space, against its right edge.
    ContainRight,
}

struct Picture<'s> {
    src: &'s str,
    fit: Fit,
    opacity: f32,
}

/// A full-width strip with a background and centred content.
struct Band<'s> {
    salt: &'s str,
    fill: Color32,
    picture: Option<Picture<'s>>,
    min_height: f32,
    pad: Vec2,
    /// The widest the content gets.
    max_width: f32,
}

/// A band whose content is drawn but whose background waits for its height.
struct Pending {
    id: egui::Id,
    fill_at: egui::layers::ShapeIdx,
    picture_at: egui::layers::ShapeIdx,
    fill: Color32,
    picture: Option<(String, Fit, f32)>,
    content_height: f32,
    natural_height: f32,
}

/// A piece of text on the canvas.
struct Text<'p> {
    path: FieldPath,
    /// Whether the field holds HTML rather than plain text.
    html: bool,
    style: Style,
    max_width: f32,
    /// Take the width of the text, not of the space.
    fit: bool,
    placeholder: &'p str,
}

impl<'p> Text<'p> {
    fn html(path: FieldPath, style: Style) -> Self {
        Text {
            path,
            html: true,
            style,
            max_width: f32::INFINITY,
            fit: false,
            placeholder: "",
        }
    }

    fn plain(path: FieldPath, style: Style) -> Self {
        Text {
            html: false,
            ..Text::html(path, style)
        }
    }

    fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }

    fn fit(mut self) -> Self {
        self.fit = true;
        self
    }

    fn placeholder(mut self, placeholder: &'p str) -> Self {
        self.placeholder = placeholder;
        self
    }
}

/// The colours text takes on a light or a dark background.
#[derive(Clone, Copy)]
struct Ink {
    text: Color32,
    muted: Color32,
    link: Color32,
    button: Color32,
    button_text: Color32,
    border: Color32,
    bg: Color32,
    /// The background of cards standing on `bg`.
    card: Color32,
}

/// The colours of a tone: the page's own for `""`, or `soft`, `light`,
/// `dark`, `accent`.
fn ink_for(tone: &str) -> Ink {
    let pal = site::pal();
    let on = |bg: Color32, text: Color32| Ink {
        bg,
        text,
        muted: theme::mix(text, bg, 0.3),
        link: text,
        button: pal.accent,
        button_text: pal.accent_text,
        border: theme::mix(bg, text, 0.2),
        card: theme::mix(bg, text, 0.07),
    };
    match tone {
        "light" => Ink {
            link: pal.accent,
            ..on(pal.light_bg, pal.light_text)
        },
        "dark" => on(pal.dark_bg, pal.dark_text),
        "accent" => Ink {
            button: pal.accent_text,
            button_text: pal.accent,
            ..on(pal.accent, pal.accent_text)
        },
        soft => Ink {
            bg: if soft == "soft" { pal.surface } else { pal.bg },
            text: pal.text,
            muted: pal.muted,
            link: pal.accent,
            button: pal.accent,
            button_text: pal.accent_text,
            border: pal.border,
            card: if soft == "soft" { pal.bg } else { pal.surface },
        },
    }
}

fn ink(dark: bool) -> Ink {
    ink_for(if dark { "dark" } else { "" })
}

/// The colours of a section, and whether it sets a tone at all.
fn tone_ink(section: &Section) -> (Ink, bool) {
    let tone = tables_site::sections::tone(section);
    (ink_for(tone), !tone.is_empty())
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn item_text<'a>(item: &'a Value, key: &str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or("")
}

fn item_flag(item: &Value, key: &str) -> bool {
    match item.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "true" || s == "1",
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        _ => false,
    }
}

/// The file name at the end of an address, for placeholders.
fn file_name(src: &str) -> &str {
    src.rsplit(['/', '\\']).next().unwrap_or(src)
}

/// A row of widgets placed left, centre or right. The width is known only
/// once the row is drawn, so the row is placed by its width a frame ago.
fn aligned_row(ui: &mut Ui, salt: &str, align: Align, gap: f32, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(("row", salt));
    let previous: f32 = ui.data(|data| data.get_temp(id)).unwrap_or(0.0);
    let available = ui.available_width();
    let offset = match align {
        Align::Min => 0.0,
        Align::Center => (available - previous) / 2.0,
        Align::Max => available - previous,
    }
    .max(0.0);
    let width = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(offset);
            ui.spacing_mut().item_spacing.x = gap;
            let start = ui.cursor().left();
            add(ui);
            ui.min_rect().right() - start
        })
        .inner;
    if (width - previous).abs() > 0.5 {
        ui.data_mut(|data| data.insert_temp(id, width));
        ui.ctx().request_repaint();
    }
}

pub struct Canvas<'a> {
    pub project: &'a Project,
    pub page: &'a Page,
    pub lang: &'a str,
    pub op_lang: Option<String>,
    pub uploads: &'a Path,
    pub selected: Option<&'a str>,
    pub editing: Option<&'a (String, FieldPath)>,
    pub focus_editing: bool,
    /// Scroll the selected section into view.
    pub reveal: bool,
    pub device: Device,
    pub actions: &'a mut Vec<Action>,
    /// Canvas points per site pixel.
    pub zoom: f32,
    /// Whether the page has had its first heading, which is the largest.
    seen_heading: bool,
}

impl<'a> Canvas<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        project: &'a Project,
        page: &'a Page,
        lang: &'a str,
        op_lang: Option<String>,
        uploads: &'a Path,
        selected: Option<&'a str>,
        editing: Option<&'a (String, FieldPath)>,
        focus_editing: bool,
        reveal: bool,
        device: Device,
        actions: &'a mut Vec<Action>,
    ) -> Self {
        Canvas {
            project,
            page,
            lang,
            op_lang,
            uploads,
            selected,
            editing,
            focus_editing,
            reveal,
            device,
            actions,
            zoom: 1.0,
            seen_heading: false,
        }
    }

    // Measures, in canvas points.

    fn px(&self, site_pixels: f32) -> f32 {
        site_pixels * self.zoom
    }

    fn rem(&self, rems: f32) -> f32 {
        rems * 16.0 * self.zoom
    }

    fn vh(&self, percent: f32) -> f32 {
        self.device.screen().1 * percent / 100.0 * self.zoom
    }

    /// CSS `clamp(min, vw, max)` with the bounds in rem.
    fn fluid(&self, min_rem: f32, vw: f32, max_rem: f32) -> f32 {
        let wanted = self.device.screen().0 * vw / 100.0;
        wanted.clamp(min_rem * 16.0, max_rem * 16.0) * self.zoom
    }

    fn small(&self) -> bool {
        self.device.is_small()
    }

    /// The size of the next heading: the first on a page is its `h1`.
    fn heading_size(&mut self) -> f32 {
        let first = !std::mem::replace(&mut self.seen_heading, true);
        if first {
            self.fluid(2.0, 5.0, 3.5)
        } else {
            self.fluid(1.5, 3.5, 2.25)
        }
    }

    fn is_selected(&self, section: &Section) -> bool {
        self.selected == Some(section.id.as_str())
    }

    fn update(&self, section: &Section, fields: Map<String, Value>) -> Op {
        Op::UpdateSection {
            page: self.page.id.clone(),
            lang: self.op_lang.clone(),
            section: section.id.clone(),
            fields,
        }
    }

    // Images.

    /// Where the image loaders find an address: uploads are read from disk.
    fn uri(&self, src: &str) -> Option<String> {
        crate::editor::upload_uri(self.uploads, src)
    }

    fn texture(&self, ui: &Ui, src: &str) -> Option<egui::load::SizedTexture> {
        let uri = self.uri(src)?;
        match ui.ctx().try_load_texture(
            &uri,
            egui::TextureOptions::LINEAR,
            egui::SizeHint::default(),
        ) {
            Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture),
            Ok(egui::load::TexturePoll::Pending { .. }) => {
                ui.ctx().request_repaint();
                None
            }
            Err(_) => None,
        }
    }

    /// The shape that paints `src` into `rect`, if the image can be shown.
    fn picture_shape(&self, ui: &Ui, src: &str, rect: Rect, fit: Fit, opacity: f32) -> Shape {
        let Some(texture) = self.texture(ui, src) else {
            return self.missing_shape(ui, src, rect);
        };
        let size = texture.size;
        if size.x <= 0.0 || size.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
            return Shape::Noop;
        }
        let mut uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let mut target = rect;
        let (image_ratio, rect_ratio) = (size.x / size.y, rect.width() / rect.height());
        match fit {
            Fit::Cover => {
                if image_ratio > rect_ratio {
                    let shown = rect_ratio / image_ratio;
                    uv = Rect::from_min_max(
                        pos2((1.0 - shown) / 2.0, 0.0),
                        pos2((1.0 + shown) / 2.0, 1.0),
                    );
                } else {
                    let shown = image_ratio / rect_ratio;
                    uv = Rect::from_min_max(
                        pos2(0.0, (1.0 - shown) / 2.0),
                        pos2(1.0, (1.0 + shown) / 2.0),
                    );
                }
            }
            Fit::Contain => {
                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                target = Rect::from_center_size(rect.center(), size * scale);
            }
            Fit::ContainRight => {
                let width = rect.height() * image_ratio;
                target = Rect::from_min_max(pos2(rect.right() - width, rect.top()), rect.max);
                if width > rect.width() {
                    // Wider than the space: the left part is cut off.
                    uv.min.x = 1.0 - rect.width() / width;
                    target.min.x = rect.left();
                }
            }
        }
        let tint = Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0));
        Shape::image(texture.id, target, uv, tint)
    }

    /// A stand-in for an image that is not among the uploads.
    fn missing_shape(&self, ui: &Ui, src: &str, rect: Rect) -> Shape {
        let label = format!("Image: {}", file_name(src));
        let galley = ui.painter().layout_no_wrap(
            label,
            body(self.px(12.0).max(9.0)),
            Color32::from_gray(0x70),
        );
        let at = pos2(
            rect.right() - galley.size().x - self.px(10.0),
            rect.bottom() - galley.size().y - self.px(8.0),
        );
        Shape::Vec(vec![
            Shape::rect_filled(rect, 0.0, Color32::from_gray(0x80).gamma_multiply(0.18)),
            Shape::galley(at, galley, Color32::from_gray(0x70)),
        ])
    }

    /// An image in the flow of the page, as large as it fits in the bounds.
    fn picture(&mut self, ui: &mut Ui, src: &str, max: Vec2, align: Align) -> Rect {
        let size = match self.texture(ui, src) {
            Some(texture) if texture.size.x > 0.0 && texture.size.y > 0.0 => {
                let natural = texture.size * self.zoom;
                let scale = (max.x / natural.x).min(max.y / natural.y).min(1.0);
                natural * scale
            }
            _ => vec2(max.x.min(self.px(480.0)), max.y.min(self.px(160.0))),
        };
        let available = ui.available_width();
        let (space, _) =
            ui.allocate_exact_size(vec2(available.max(size.x), size.y), Sense::hover());
        let left = match align {
            Align::Min => space.left(),
            Align::Center => space.center().x - size.x / 2.0,
            Align::Max => space.right() - size.x,
        };
        let rect = Rect::from_min_size(pos2(left, space.top()), size);
        let shape = self.picture_shape(ui, src, rect, Fit::Contain, 1.0);
        ui.painter().add(shape);
        rect
    }

    // Text.

    /// Draws a field's text. A click on it starts typing there when the text
    /// is plain; formatted text selects the section instead.
    fn text(&mut self, ui: &mut Ui, section: &Section, text: Text) {
        let value = text
            .path
            .get(section)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let selected = self.is_selected(section);
        if value.is_empty() && (!selected || text.placeholder.is_empty()) {
            return;
        }
        let plain = if text.html {
            let key = match &text.path {
                FieldPath::Top(key) | FieldPath::Item(_, _, key) => key.as_str(),
            };
            rich::as_plain_field(key, value).map(|(plain, shape)| (plain, Some(shape)))
        } else {
            Some((value.to_string(), None))
        };
        let style = text.style;
        let available = ui.available_width();
        let width = text.max_width.min(available).max(self.px(40.0));
        let offset = match style.align {
            Align::Min => 0.0,
            Align::Center => (available - width) / 2.0,
            Align::Max => available - width,
        };
        let editing = self
            .editing
            .is_some_and(|(id, path)| id == &section.id && path == &text.path);

        if let (true, Some((mut buffer, shape))) = (editing, plain.clone()) {
            let id = ui.scope_id().with(("edit", text.path.name()));
            let typing = Style {
                upper: false,
                ..style
            };
            let fitted = text.fit.then(|| {
                let job = rich::layout_plain(&buffer, &typing, f32::INFINITY);
                ui.painter().layout_job(job).size().x + style.size
            });
            let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, wrap: f32| {
                ui.painter()
                    .layout_job(rich::layout_plain(buffer.as_str(), &typing, wrap))
            };
            let output = ui
                .horizontal(|ui| {
                    if !text.fit {
                        ui.add_space(offset);
                    }
                    TextEdit::multiline(&mut buffer)
                        .id(id)
                        .frame(Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .desired_rows(1)
                        .desired_width(fitted.unwrap_or(width))
                        .align(egui::Align2([style.align, Align::Min]))
                        .text_color(style.color)
                        .layouter(&mut layouter)
                        .show(ui)
                })
                .inner;
            let response = output.response;
            ui.painter().rect_stroke(
                response.rect.expand(self.px(3.0)),
                0.0,
                Stroke::new(1.0, PAL.accent),
                StrokeKind::Outside,
            );
            if self.focus_editing {
                response.request_focus();
            }
            if response.changed() {
                let stored = match shape {
                    Some(shape) => rich::to_html(&buffer, shape),
                    None => buffer.clone(),
                };
                self.actions.push(Action::Type(
                    self.update(section, text.path.patch(section, Value::String(stored))),
                    format!("{}:{}", section.id, text.path.name()),
                ));
            }
            if response.lost_focus() && !self.focus_editing {
                self.actions.push(Action::StopEditing);
            }
            return;
        }

        let job = if value.is_empty() {
            let faded = Style {
                color: style.color.gamma_multiply(0.4),
                ..style
            };
            rich::layout_plain(text.placeholder, &faded, width)
        } else if text.html {
            rich::layout(value, &style, width)
        } else {
            rich::layout_plain(value, &style, width)
        };
        let galley = ui.painter().layout_job(job);
        let size = galley.size();
        let (space, rect) = if text.fit {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            (rect, rect)
        } else {
            let (space, _) = ui.allocate_exact_size(vec2(available, size.y), Sense::hover());
            let rect = Rect::from_min_size(space.min + vec2(offset, 0.0), vec2(width, size.y));
            (space, rect)
        };
        let anchor = match style.align {
            Align::Min => rect.left(),
            Align::Center => rect.center().x,
            Align::Max => rect.right(),
        };
        ui.painter()
            .galley(pos2(anchor, space.top()), galley.clone(), style.color);

        // Only the text itself answers the pointer, not the empty space
        // beside it.
        let inked = match style.align {
            Align::Min => Rect::from_min_size(rect.min, size),
            Align::Center => Rect::from_center_size(rect.center(), size),
            Align::Max => Rect::from_min_size(pos2(rect.right() - size.x, rect.top()), size),
        };
        let response = ui.interact(
            inked,
            ui.scope_id().with(("text", text.path.name())),
            Sense::click(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(if plain.is_some() {
                CursorIcon::Text
            } else {
                CursorIcon::PointingHand
            });
            ui.painter().rect_stroke(
                inked.expand(self.px(3.0)),
                0.0,
                Stroke::new(1.0, PAL.accent.gamma_multiply(0.6)),
                StrokeKind::Outside,
            );
        }
        if response.clicked() {
            if plain.is_some() {
                self.actions
                    .push(Action::Edit(section.id.clone(), text.path.clone()));
            } else {
                self.actions.push(Action::Select(Some(section.id.clone())));
                self.actions.push(Action::Notify(
                    "This text has formatting. Change it in the panel on the right.".into(),
                ));
            }
        }
    }

    /// The buttons and links of a section.
    fn buttons(&mut self, ui: &mut Ui, section: &Section, list: &str, colours: Ink, align: Align) {
        let items = section.list(list);
        if items.is_empty() {
            return;
        }
        ui.add_space(self.rem(1.25));
        let (pad_x, pad_y) = (self.rem(1.4), self.rem(0.7));
        let radius = self.px(site::pal().radius);
        aligned_row(ui, list, align, self.rem(0.75), |ui| {
            for (index, item) in items.iter().enumerate() {
                let path = FieldPath::item(list, index, "title");
                let icon = item_text(item, "icon");
                let as_button = item_flag(item, "showAsButton");
                let colour = if as_button {
                    colours.button_text
                } else {
                    colours.link
                };
                let mut style = Style::new(self.rem(1.0), colour).bold();
                style.underline = !as_button;
                style.line_height = 1.3;
                let frame = Frame::new()
                    .inner_margin(egui::Margin::symmetric(
                        if as_button { pad_x as i8 } else { 0 },
                        pad_y as i8,
                    ))
                    .corner_radius(radius)
                    .fill(if as_button {
                        colours.button
                    } else {
                        Color32::TRANSPARENT
                    });
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = self.rem(0.4);
                        if !icon.is_empty() {
                            let job = rich::layout_plain(icon, &style, f32::INFINITY);
                            let galley = ui.painter().layout_job(job);
                            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                            ui.painter().galley(rect.min, galley, colour);
                        }
                        self.text(
                            ui,
                            section,
                            Text::plain(path, style).fit().placeholder("Label"),
                        );
                    });
                });
            }
        });
    }

    // Bands.

    /// Draws the content of a band between `x`, starting at `top`. The
    /// background is painted by [`Self::finish`], once the height is known.
    fn panel(
        &mut self,
        ui: &mut Ui,
        x: Rangef,
        top: f32,
        band: &Band,
        add: impl FnOnce(&mut Self, &mut Ui),
    ) -> Pending {
        let fill_at = ui.painter().add(Shape::Noop);
        let picture_at = ui.painter().add(Shape::Noop);
        let id = ui.scope_id().with(("band", band.salt));
        // Content is centred by the heights of the frame before.
        let previous: Option<(f32, f32)> = ui.data(|data| data.get_temp(id));
        let offset = previous
            .map(|(content, total)| (total - content) / 2.0)
            .unwrap_or(0.0)
            .max(band.pad.y);
        let width = (x.span() - 2.0 * band.pad.x).min(band.max_width).max(10.0);
        let left = x.center() - width / 2.0;
        let rect = Rect::from_min_size(pos2(left, top + offset), vec2(width, 1.0));
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("band", band.salt))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let clip = Rect::from_x_y_ranges(x, ui.clip_rect().y_range()).intersect(ui.clip_rect());
        child.set_clip_rect(clip);
        add(self, &mut child);
        let content_height = (child.min_rect().bottom() - (top + offset)).max(0.0);
        Pending {
            id,
            fill_at,
            picture_at,
            fill: band.fill,
            picture: band
                .picture
                .as_ref()
                .filter(|picture| !picture.src.is_empty())
                .map(|picture| (picture.src.to_string(), picture.fit, picture.opacity)),
            content_height,
            natural_height: (content_height + 2.0 * band.pad.y).max(band.min_height),
        }
    }

    fn finish(&self, ui: &Ui, pending: Pending, rect: Rect) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.set(pending.fill_at, Shape::rect_filled(rect, 0.0, pending.fill));
        if let Some((src, fit, opacity)) = &pending.picture {
            let shape = self.picture_shape(ui, src, rect, *fit, *opacity);
            painter.set(pending.picture_at, shape);
        }
        let now = (pending.content_height, rect.height());
        let previous: Option<(f32, f32)> = ui.data(|data| data.get_temp(pending.id));
        let moved = previous.is_none_or(|(content, total)| {
            (content - now.0).abs() > 0.5 || (total - now.1).abs() > 0.5
        });
        if moved {
            ui.data_mut(|data| data.insert_temp(pending.id, now));
            ui.ctx().request_repaint();
        }
    }

    /// A band across the whole width.
    fn band(&mut self, ui: &mut Ui, band: Band, add: impl FnOnce(&mut Self, &mut Ui)) -> Rect {
        let space = ui.available_rect_before_wrap();
        let pending = self.panel(ui, space.x_range(), space.top(), &band, add);
        let rect = Rect::from_min_size(space.min, vec2(space.width(), pending.natural_height));
        self.finish(ui, pending, rect);
        ui.allocate_rect(rect, Sense::hover());
        rect
    }

    // The page.

    /// Draws the page into the space `ui` has, scrolling as needed.
    pub fn show(&mut self, ui: &mut Ui) {
        site::set(theme::SitePal::of(&self.project.settings.theme));
        let (screen_width, _) = self.device.screen();
        let margin = 24.0;
        let available = ui.available_width();
        self.zoom = ((available - 2.0 * margin) / screen_width).clamp(0.2, 1.0);
        let page_width = (screen_width * self.zoom).round();

        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                // A click beside the page lets go of the selection.
                let around =
                    ui.interact(ui.clip_rect(), ui.scope_id().with("around"), Sense::click());
                if around.clicked() {
                    self.actions.push(Action::Select(None));
                }
                ui.add_space(margin);
                let left =
                    ui.max_rect().left() + ((ui.available_width() - page_width) / 2.0).max(0.0);
                let top = ui.cursor().top();
                let backdrop = ui.painter().add(Shape::Noop);
                let mut page = ui.new_child(
                    UiBuilder::new()
                        .id_salt(("page", &self.page.id, self.lang))
                        .max_rect(Rect::from_min_size(pos2(left, top), vec2(page_width, 1.0)))
                        .layout(Layout::top_down(Align::Min)),
                );
                page.spacing_mut().item_spacing = Vec2::ZERO;
                page.set_clip_rect(
                    Rect::from_x_y_ranges(left..=left + page_width, ui.clip_rect().y_range())
                        .intersect(ui.clip_rect()),
                );

                self.header(&mut page);
                let sections = self.page.sections_in(self.lang);
                for (index, section) in sections.iter().enumerate() {
                    self.section(&mut page, index, sections.len(), section);
                }
                self.add_box(&mut page, sections.len());
                self.footer(&mut page);

                let bottom = page.min_rect().bottom();
                let rect = Rect::from_min_max(pos2(left, top), pos2(left + page_width, bottom));
                ui.painter()
                    .set(backdrop, Shape::rect_filled(rect, 0.0, site::bg()));
                ui.painter().rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, PAL.line_strong),
                    StrokeKind::Outside,
                );
                ui.allocate_rect(rect, Sense::hover());
                ui.add_space(margin);
            });
    }

    /// The site header as visitors see it. The menu switches pages here.
    fn header(&mut self, ui: &mut Ui) {
        let settings = &self.project.settings;
        let dark = settings.header_dark_theme;
        let colours = ink(dark);
        let fill = colours.bg;
        let height = self.px(60.0);
        let small = self.small();
        let band = Band {
            salt: "header",
            fill,
            picture: None,
            min_height: height,
            pad: vec2(self.px(20.0), self.px(10.0)),
            max_width: self.px(1160.0),
        };
        let rect = self.band(ui, band, |this, ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(this.px(40.0));
                ui.spacing_mut().item_spacing.x = this.rem(1.25);
                let name = tables_site::seo::site_name(this.project);
                if settings.site_logo.is_empty() || this.uri(&settings.site_logo).is_none() {
                    ui.label(
                        egui::RichText::new(name)
                            .font(theme::site_font(
                                this.rem(1.5),
                                false,
                                site::pal().heading_serif,
                            ))
                            .color(colours.text),
                    );
                } else {
                    let max = vec2(this.px(220.0), this.px(40.0));
                    ui.allocate_ui(max, |ui| {
                        this.picture(ui, &settings.site_logo, max, Align::Min);
                    });
                }
                if settings.search && !small {
                    ui.add_space(this.rem(1.5));
                    let width = (ui.available_width() * 0.4).clamp(this.px(160.0), this.px(400.0));
                    this.search_box(ui, width, colours);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if small {
                        ui.label(
                            egui::RichText::new("Menu")
                                .font(theme::site_font(
                                    this.rem(0.875),
                                    false,
                                    site::pal().body_serif,
                                ))
                                .color(colours.text),
                        );
                        return;
                    }
                    let pages: Vec<&Page> =
                        this.project.pages.iter().filter(|p| p.in_menu()).collect();
                    for page in pages.into_iter().rev() {
                        let current = page.id == this.page.id;
                        let mut style = Style::new(this.rem(0.875), colours.text).upper();
                        style.underline = current;
                        let job =
                            rich::layout_plain(page.title_in(this.lang), &style, f32::INFINITY);
                        let galley = ui.painter().layout_job(job);
                        let (rect, response) =
                            ui.allocate_exact_size(galley.size(), Sense::click());
                        ui.painter().galley(rect.min, galley, colours.text);
                        if response
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Open this page in the editor")
                            .clicked()
                        {
                            this.actions.push(Action::SelectPage(page.id.clone()));
                        }
                    }
                });
            });
        });
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            Stroke::new(1.0, colours.border),
        );
    }

    fn footer(&mut self, ui: &mut Ui) {
        let band = Band {
            salt: "footer",
            fill: site::bg(),
            picture: None,
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.rem(2.0)),
            max_width: self.px(1160.0),
        };
        let settings = &self.project.settings;
        let footer = &settings.footer;
        let full = !footer.is_default();
        let colours = ink_for("");
        let lang = self.lang;
        let rect = self.band(ui, band, |this, ui| {
            let name = tables_site::seo::site_name(this.project);
            let mut small = Style::new(this.rem(0.875), site::muted());
            small.line_height = 1.6;
            if full {
                let mut columns: Vec<(String, Vec<String>)> = Vec::new();
                if footer.show_pages {
                    let home =
                        tables_site::routes::home_page(this.project).map(|page| page.id.as_str());
                    let mut links = vec![t(Phrase::Home, lang).to_string()];
                    links.extend(
                        this.project
                            .pages
                            .iter()
                            .filter(|page| page.in_menu() && Some(page.id.as_str()) != home)
                            .map(|page| page.title_in(lang).to_string()),
                    );
                    columns.push((t(Phrase::Pages, lang).to_string(), links));
                }
                for column in &footer.columns {
                    let links: Vec<String> = column
                        .links
                        .iter()
                        .filter(|link| !link.label.is_empty())
                        .map(|link| link.label.clone())
                        .collect();
                    if !links.is_empty() {
                        columns.push((column.heading.clone(), links));
                    }
                }
                let about = |this: &mut Self, ui: &mut Ui| {
                    let title = Style::new(this.rem(1.5), colours.text).heading();
                    if settings.site_logo.is_empty() || this.uri(&settings.site_logo).is_none() {
                        this.line(ui, name, &title);
                    } else {
                        let max = vec2(this.px(220.0), this.px(40.0));
                        this.picture(ui, &settings.site_logo, max, Align::Min);
                    }
                    ui.add_space(this.rem(0.75));
                    if !footer.text.is_empty() {
                        let width = ui.available_width().min(this.rem(20.0));
                        let job = rich::layout_plain(&footer.text, &small, width);
                        let galley = ui.painter().layout_job(job);
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), galley.size().y),
                            Sense::hover(),
                        );
                        ui.painter().galley(rect.min, galley, site::muted());
                        ui.add_space(this.rem(1.0));
                    }
                    if settings.search {
                        let width = ui.available_width().min(this.px(350.0));
                        this.search_box(ui, width, colours);
                        ui.add_space(this.rem(1.0));
                    }
                    if !footer.email.is_empty() {
                        let mut link = Style::new(this.rem(0.875), colours.link);
                        link.underline = true;
                        this.line(ui, &footer.email, &link);
                    }
                };
                let map = |this: &mut Self, ui: &mut Ui| {
                    if columns.is_empty() {
                        return;
                    }
                    let per_row = if this.small() {
                        2
                    } else {
                        columns.len().min(4)
                    };
                    let gap = this.rem(1.25);
                    let width =
                        (ui.available_width() - gap * (per_row as f32 - 1.0)) / per_row as f32;
                    for (row_index, row) in columns.chunks(per_row).enumerate() {
                        let widths = vec![Some(width); row.len()];
                        let salt = format!("footer-row{row_index}");
                        this.side_by_side(ui, &salt, &widths, gap, |this, ui, column| {
                            let (heading, links) = &row[column];
                            let mut head = Style::new(this.rem(1.0), colours.text).bold();
                            head.line_height = 1.5;
                            if !heading.is_empty() {
                                this.line(ui, heading, &head);
                                ui.add_space(this.rem(0.4));
                            }
                            for link in links {
                                this.line(ui, link, &small);
                            }
                        });
                        ui.add_space(gap);
                    }
                };
                if this.small() {
                    about(this, ui);
                    ui.add_space(this.rem(1.5));
                    map(this, ui);
                } else {
                    let widths = [Some(this.px(300.0)), None];
                    let gap = this.rem(2.0);
                    this.side_by_side(ui, "footer", &widths, gap, |this, ui, column| {
                        if column == 0 {
                            about(this, ui);
                        } else {
                            map(this, ui);
                        }
                    });
                }
                ui.add_space(this.rem(1.5));
                let line = ui.available_rect_before_wrap();
                ui.painter()
                    .hline(line.x_range(), line.top(), Stroke::new(1.0, site::border()));
                ui.add_space(this.rem(1.25));
            }
            let at = this.line(ui, &format!("© {name}"), &small);
            if full {
                let top = format!("{} ↑", t(Phrase::BackToTop, lang));
                let note = if footer.note.is_empty() {
                    top
                } else {
                    format!("{} · {top}", footer.note)
                };
                let job = rich::layout_plain(&note, &small, f32::INFINITY);
                let galley = ui.painter().layout_job(job);
                if galley.size().x < at.width() * 0.6 {
                    ui.painter().galley(
                        pos2(at.right() - galley.size().x, at.top()),
                        galley,
                        site::muted(),
                    );
                }
            }
        });
        ui.painter()
            .hline(rect.x_range(), rect.top(), Stroke::new(1.0, site::border()));
    }

    /// One section with its outline and, when selected, its toolbar.
    fn section(&mut self, ui: &mut Ui, index: usize, count: usize, section: &Section) {
        let selected = self.is_selected(section);
        let scope = ui.scope_builder(
            UiBuilder::new()
                .id_salt(("section", &section.id))
                .sense(Sense::click()),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                self.draw(ui, section);
            },
        );
        let rect = scope.response.rect;
        if scope.response.clicked() {
            self.actions.push(Action::Select(Some(section.id.clone())));
        }
        let schema = schema::schema_of(&section.kind);
        let label = schema.as_ref().map_or(section.kind.as_str(), |s| s.label);
        let painter = ui.painter().clone();
        if selected {
            if self.reveal {
                ui.scroll_to_rect(rect, Some(Align::Center));
            }
            painter.rect_stroke(
                rect.shrink(1.0),
                0.0,
                Stroke::new(2.0, PAL.accent),
                StrokeKind::Inside,
            );
            self.toolbar(ui, rect, index, count, section, label);
        } else if ui.rect_contains_pointer(rect) {
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0, PAL.accent.gamma_multiply(0.7)),
                StrokeKind::Inside,
            );
            let galley = painter.layout_no_wrap(label.to_uppercase(), semi(10.0), PAL.accent_text);
            let tag = Rect::from_min_size(rect.min, galley.size() + vec2(12.0, 6.0));
            painter.rect_filled(tag, 0.0, PAL.accent.gamma_multiply(0.85));
            painter.galley(tag.min + vec2(6.0, 3.0), galley, PAL.accent_text);
        }
    }

    /// The controls of the selected section, along its top edge.
    fn toolbar(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        index: usize,
        count: usize,
        section: &Section,
        label: &str,
    ) {
        let height = 26.0;
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), height));
        let painter = ui.painter().clone();
        let galley = painter.layout_no_wrap(label.to_uppercase(), semi(10.5), PAL.accent_text);
        let tag = Rect::from_min_size(bar.min, vec2(galley.size().x + 16.0, height));
        painter.rect_filled(tag, 0.0, PAL.accent);
        painter.galley(
            pos2(tag.left() + 8.0, tag.center().y - galley.size().y / 2.0),
            galley,
            PAL.accent_text,
        );

        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("toolbar", &section.id))
                .max_rect(bar)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let ui = &mut child;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.spacing_mut().button_padding = vec2(9.0, 4.0);
        let button = |ui: &mut Ui, text: &str, enabled: bool, hint: &str| {
            let widget = egui::Button::new(egui::RichText::new(text).font(semi(11.5)))
                .fill(PAL.panel)
                .stroke(Stroke::new(1.0, PAL.accent))
                .min_size(vec2(0.0, height));
            ui.add_enabled(enabled, widget)
                .on_hover_text(hint)
                .clicked()
        };
        let (page, lang, id) = (
            self.page.id.clone(),
            self.op_lang.clone(),
            section.id.clone(),
        );
        if button(ui, "Delete", true, "Remove this section (Delete)") {
            self.actions.push(Action::Apply(Op::DeleteSection {
                page: page.clone(),
                lang: lang.clone(),
                section: id.clone(),
            }));
        }
        if button(ui, "Duplicate", true, "Add a copy below") {
            self.actions.push(Action::Apply(Op::DuplicateSection {
                page: page.clone(),
                lang: lang.clone(),
                section: id.clone(),
            }));
        }
        if button(ui, "Down", index + 1 < count, "Move below the next section") {
            self.actions.push(Action::Apply(Op::MoveSection {
                page: page.clone(),
                lang: lang.clone(),
                section: id.clone(),
                index: index + 1,
            }));
        }
        if button(ui, "Up", index > 0, "Move above the previous section") {
            self.actions.push(Action::Apply(Op::MoveSection {
                page: page.clone(),
                lang: lang.clone(),
                section: id.clone(),
                index: index.saturating_sub(1),
            }));
        }
        ui.scope(|ui| {
            let visuals = &mut ui.visuals_mut().widgets;
            for state in [
                &mut visuals.inactive,
                &mut visuals.hovered,
                &mut visuals.open,
            ] {
                state.weak_bg_fill = PAL.panel;
                state.bg_stroke = Stroke::new(1.0, PAL.accent);
            }
            ui.menu_button(egui::RichText::new("Add below").font(semi(11.5)), |ui| {
                self.kind_menu(ui, index + 1);
            });
        });
    }

    /// A menu of section kinds; choosing one adds it at `index`.
    fn kind_menu(&mut self, ui: &mut Ui, index: usize) {
        ui.set_min_width(260.0);
        for schema in schema::schemas() {
            let chosen = ui
                .add(
                    egui::Button::new(egui::RichText::new(schema.label).font(semi(12.5)))
                        .frame(false),
                )
                .on_hover_text(schema.description)
                .clicked();
            if chosen {
                self.actions.push(add_section(
                    &self.page.id,
                    self.op_lang.clone(),
                    &schema,
                    Some(index),
                ));
                ui.close();
            }
        }
    }

    /// The dashed box at the end of the page that adds a section.
    fn add_box(&mut self, ui: &mut Ui, count: usize) {
        let height = if count == 0 { 180.0 } else { 72.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let inner = rect.shrink(12.0);
        let dash = Stroke::new(1.0, Color32::from_gray(0xa8));
        let corners = [
            inner.left_top(),
            inner.right_top(),
            inner.right_bottom(),
            inner.left_bottom(),
            inner.left_top(),
        ];
        ui.painter()
            .extend(Shape::dashed_line(&corners, dash, 6.0, 4.0));
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt("add-box")
                .max_rect(inner)
                .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
        );
        child.scope(|ui| {
            // The menu button stands on the page, so it is drawn light.
            let visuals = ui.visuals_mut();
            visuals.override_text_color = Some(site::text());
            for state in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.open,
                &mut visuals.widgets.active,
            ] {
                state.weak_bg_fill = Color32::TRANSPARENT;
                state.bg_fill = Color32::TRANSPARENT;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke = Stroke::new(1.0, site::text());
            }
            let label = if count == 0 {
                "This page is empty. Add its first section"
            } else {
                "Add a section"
            };
            ui.menu_button(egui::RichText::new(label).font(semi(13.0)), |ui| {
                ui.visuals_mut().override_text_color = Some(PAL.text);
                self.kind_menu(ui, count);
            });
        });
    }

    fn draw(&mut self, ui: &mut Ui, section: &Section) {
        match section.kind.as_str() {
            "TitleSlide" => self.title_slide(ui, section),
            "Slide" => self.slide(ui, section),
            "Boxes" => self.boxes(ui, section),
            "Infobar" => self.infobar(ui, section),
            "Flies" => self.flies(ui, section),
            "Video" => self.video(ui, section),
            "Ranking" => self.ranking(ui, section),
            "References" => self.references(ui, section),
            "Reviews" => self.reviews(ui, section),
            "Slideshow" => self.slideshow(ui, section),
            "RichText" => self.rich_text(ui, section),
            "Image" => self.image(ui, section),
            "Html" => self.html(ui, section),
            "Split" => self.split(ui, section),
            "Cards" => self.cards(ui, section),
            "Quote" => self.quote(ui, section),
            "Gallery" => self.gallery(ui, section),
            "Contact" => self.contact(ui, section),
            "Links" => self.links(ui, section),
            "Cta" => self.cta(ui, section),
            "Facts" => self.facts(ui, section),
            "Finder" => self.finder(ui, section),
            "Doc" => self.doc(ui, section),
            "SiteMap" => self.site_map(ui, section),
            _ => self.note(
                ui,
                &format!(
                    "A section of a kind this version does not draw: {}",
                    section.kind
                ),
            ),
        }
    }

    /// A strip that stands for something the canvas does not draw.
    fn note(&mut self, ui: &mut Ui, text: &str) {
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), self.px(56.0).max(36.0)),
            Sense::hover(),
        );
        let inner = rect.shrink(6.0);
        let corners = [
            inner.left_top(),
            inner.right_top(),
            inner.right_bottom(),
            inner.left_bottom(),
            inner.left_top(),
        ];
        ui.painter().extend(Shape::dashed_line(
            &corners,
            Stroke::new(1.0, site::border()),
            5.0,
            4.0,
        ));
        ui.painter().text(
            inner.center(),
            egui::Align2::CENTER_CENTER,
            text,
            body(self.px(14.0).max(11.0)),
            site::muted(),
        );
    }

    fn title_slide(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, toned) = tone_ink(section);
        let align = match section.text("alignment") {
            "center" => Align::Center,
            "right" => Align::Max,
            _ => Align::Min,
        };
        let fill = theme::parse_color(section.text("backgroundColor")).unwrap_or(if toned {
            colours.bg
        } else {
            site::surface()
        });
        let mobile = section.text("mobileBackgroundImage");
        let src = if self.small() && !mobile.is_empty() {
            mobile
        } else {
            section.text("backgroundImage")
        };
        let fit = if section.flag("scaleImageToWholeBackground") {
            Fit::Cover
        } else {
            Fit::ContainRight
        };
        let min_height = number(section.fields.get("minimalHeight"))
            .filter(|h| *h > 0.0)
            .unwrap_or(40.0) as f32;
        let big = section.text("headingSize") == "big";
        let band = Band {
            salt: "title",
            fill,
            picture: Some(Picture {
                src,
                fit,
                opacity: 1.0,
            }),
            min_height: self.vh(min_height),
            pad: vec2(self.px(20.0), self.rem(4.0)),
            max_width: self.px(1160.0),
        };
        self.band(ui, band, |this, ui| {
            let regular = this.heading_size();
            let mut heading = Style::new(regular, colours.text)
                .heading()
                .align(align)
                .link(colours.link);
            if big {
                heading.size = this.fluid(2.75, 9.0, 6.0);
                heading.upper = true;
            }
            this.crumbs(ui, section, colours, align);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
            );
            ui.add_space(heading.size * 0.5);
            let text = Style::new(this.rem(1.125), colours.text)
                .align(align)
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("text"), text)
                    .max_width(this.rem(40.0))
                    .placeholder("Text"),
            );
            this.buttons(ui, section, "buttons", colours, align);
        });
    }

    fn slide(&mut self, ui: &mut Ui, section: &Section) {
        let larger = section.flag("largerSlide");
        let small = self.small();
        let mut sides = vec![
            ("left", "Left", site::surface()),
            ("right", "Right", Color32::WHITE),
        ];
        if small {
            if section.flag("switchOrderOnMobile") {
                sides.reverse();
            }
            sides.retain(|(side, capital, _)| {
                let _ = side;
                !section.flag(&format!("hide{capital}OnMobile"))
            });
        }
        if sides.is_empty() {
            self.note(ui, "Both halves are hidden on phones.");
            return;
        }
        let space = ui.available_rect_before_wrap();
        let columns = if small { 1 } else { sides.len() };
        let column_width = space.width() / columns as f32;
        let pad = vec2(self.fluid(1.25, 5.0, 4.0), self.rem(3.0));

        let mut top = space.top();
        let mut drawn: Vec<(Pending, Rangef, f32)> = Vec::new();
        for (index, (side, capital, default_fill)) in sides.iter().enumerate() {
            let key = |suffix: &str| format!("{side}{suffix}");
            let dark = section.flag(&key("DarkTheme"));
            let colours = ink(dark);
            let fill = theme::parse_color(section.text(&key("BackgroundColor")))
                .unwrap_or(if dark { site::dark_bg() } else { *default_fill });
            let fit = if section.flag(&format!("fit{capital}Background")) {
                Fit::Contain
            } else {
                Fit::Cover
            };
            let min_height = number(section.fields.get(&format!("minimal{capital}Height")))
                .filter(|h| *h > 0.0)
                .unwrap_or(if larger { 70.0 } else { 30.0 }) as f32;
            let x = if small {
                space.x_range()
            } else {
                let left = space.left() + column_width * index as f32;
                Rangef::new(left, left + column_width)
            };
            let image = key("BackgroundImage");
            let band = Band {
                salt: side,
                fill,
                picture: Some(Picture {
                    src: section.text(&image),
                    fit,
                    opacity: 1.0,
                }),
                min_height: self.vh(min_height),
                pad,
                max_width: f32::INFINITY,
            };
            let pending = self.panel(ui, x, top, &band, |this, ui| {
                let heading = Style::new(this.heading_size(), colours.text)
                    .heading()
                    .upper()
                    .link(colours.link);
                this.text(
                    ui,
                    section,
                    Text::html(FieldPath::Top(key("Heading")), heading).placeholder("Heading"),
                );
                ui.add_space(heading.size * 0.5);
                let text = Style::new(this.rem(1.0), colours.text).link(colours.link);
                this.text(
                    ui,
                    section,
                    Text::html(FieldPath::Top(key("Text")), text).placeholder("Text"),
                );
                this.buttons(ui, section, &key("Buttons"), colours, Align::Min);
            });
            if small {
                let height = pending.natural_height;
                let rect = Rect::from_min_size(pos2(x.min, top), vec2(x.span(), height));
                self.finish(ui, pending, rect);
                top += height;
            } else {
                let height = pending.natural_height;
                drawn.push((pending, x, height));
            }
        }
        if !small {
            let height = drawn.iter().map(|(_, _, h)| *h).fold(0.0, f32::max);
            for (pending, x, _) in drawn {
                let rect = Rect::from_min_size(pos2(x.min, top), vec2(x.span(), height));
                self.finish(ui, pending, rect);
            }
            top += height;
        }
        ui.allocate_rect(
            Rect::from_min_max(space.min, pos2(space.right(), top)),
            Sense::hover(),
        );
    }

    fn boxes(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _toned) = tone_ink(section);
        let items = section.list("boxes");
        let band = Band {
            salt: "boxes",
            fill: colours.bg,
            picture: Some(Picture {
                src: section.text("backgroundImage"),
                fit: Fit::Cover,
                opacity: 1.0,
            }),
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.px(50.0)),
            max_width: self.px(1160.0),
        };
        self.band(ui, band, |this, ui| {
            if items.is_empty() {
                this.note(ui, "No boxes yet. Add one in the panel on the right.");
                return;
            }
            let gap = this.px(10.0);
            let space = ui.available_rect_before_wrap();
            let widest = if this.small() {
                space.width()
            } else {
                this.px(300.0)
            };
            let per_row =
                (((space.width() + gap) / (widest + gap)).floor() as usize).clamp(1, items.len());
            let width = widest.min((space.width() - gap * (per_row as f32 - 1.0)) / per_row as f32);
            let pad = this.px(15.0);
            let box_fill = colours.bg;
            let mut top = space.top();
            for (row_index, row) in items.chunks(per_row).enumerate() {
                // Boxes in a row are spread evenly, as `space-evenly` does.
                let free = space.width() - width * row.len() as f32;
                let between = free / (row.len() as f32 + 1.0);
                let mut drawn = Vec::new();
                for (column, _) in row.iter().enumerate() {
                    let index = row_index * per_row + column;
                    let left =
                        space.left() + between * (column as f32 + 1.0) + width * column as f32;
                    let salt = format!("box{index}");
                    let band = Band {
                        salt: &salt,
                        fill: box_fill,
                        picture: None,
                        min_height: 0.0,
                        pad: vec2(pad, pad),
                        max_width: f32::INFINITY,
                    };
                    let x = Rangef::new(left, left + width);
                    let pending = this.panel(ui, x, top, &band, |this, ui| {
                        let path = |key: &str| FieldPath::item("boxes", index, key);
                        let heading = Style::new(this.rem(1.5), colours.text)
                            .heading()
                            .upper()
                            .link(colours.link);
                        this.text(
                            ui,
                            section,
                            Text::html(path("heading"), heading).placeholder("Heading"),
                        );
                        let sub = Style::new(this.rem(1.0), colours.muted);
                        this.text(ui, section, Text::html(path("subheading"), sub));
                        let icon = item_text(&items[index], "icon");
                        if !icon.is_empty() {
                            ui.add_space(this.px(30.0));
                            let side = (ui.available_width() - this.px(60.0)).max(10.0);
                            this.picture(ui, icon, vec2(side, side), Align::Center);
                            ui.add_space(this.px(30.0));
                        } else {
                            ui.add_space(this.rem(0.5));
                        }
                        let text = Style::new(this.rem(1.0), colours.text).link(colours.link);
                        this.text(
                            ui,
                            section,
                            Text::html(path("text"), text).placeholder("Text"),
                        );
                        let corner = Style::new(this.rem(0.875), colours.muted).align(Align::Max);
                        if !item_text(&items[index], "lowerCornerText").is_empty() {
                            ui.add_space(this.rem(1.0));
                        }
                        this.text(ui, section, Text::html(path("lowerCornerText"), corner));
                    });
                    drawn.push((pending, x));
                }
                let height = drawn
                    .iter()
                    .map(|(pending, _)| pending.content_height + 2.0 * pad)
                    .fold(0.0, f32::max);
                for (mut pending, x) in drawn {
                    // Boxes keep their content at the top.
                    pending.content_height = height - 2.0 * pad;
                    let rect = Rect::from_min_size(pos2(x.min, top), vec2(x.span(), height));
                    this.finish(ui, pending, rect);
                    ui.painter().rect_stroke(
                        rect,
                        0.0,
                        Stroke::new(1.0, colours.border),
                        StrokeKind::Inside,
                    );
                }
                top += height + gap;
            }
            ui.allocate_rect(
                Rect::from_min_max(space.min, pos2(space.right(), top - gap)),
                Sense::hover(),
            );
        });
    }

    fn infobar(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, toned) = tone_ink(section);
        let band = Band {
            salt: "infobar",
            fill: if toned { colours.bg } else { site::surface() },
            picture: None,
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.rem(1.0)),
            max_width: f32::INFINITY,
        };
        self.band(ui, band, |this, ui| {
            let logo = section.text("logo");
            if !logo.is_empty() {
                this.picture(ui, logo, vec2(this.px(200.0), this.px(40.0)), Align::Center);
                ui.add_space(this.rem(0.5));
            }
            let text = Style::new(this.rem(1.0), colours.text)
                .align(Align::Center)
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("text"), text).placeholder("Text"),
            );
            this.buttons(ui, section, "buttons", colours, Align::Center);
        });
    }

    fn flies(&mut self, ui: &mut Ui, section: &Section) {
        let count = section.list("flies").len();
        let text = match count {
            0 => "Floating images: none yet. Add them in the panel on the right.".to_string(),
            1 => "1 floating image, shown over the section below".to_string(),
            n => format!("{n} floating images, shown over the section below"),
        };
        self.note(ui, &text);
    }

    fn video(&mut self, ui: &mut Ui, section: &Section) {
        let theme_name = section.text("specialTheme");
        let embedded = theme_name.contains("embedded");
        let portrait = theme_name.contains("iphone");
        let full = theme_name.contains("fullwidth");
        let source = if !section.text("youtubeUrl").is_empty() {
            section.text("youtubeUrl")
        } else {
            section.text("localVideo")
        };
        let title = section.text("videoTitle");
        let band = Band {
            salt: "video",
            fill: if embedded {
                site::bg()
            } else {
                site::dark_bg()
            },
            picture: None,
            min_height: 0.0,
            pad: if embedded {
                vec2(self.px(20.0), self.rem(2.0))
            } else {
                Vec2::ZERO
            },
            max_width: if portrait {
                self.px(340.0)
            } else if full {
                f32::INFINITY
            } else {
                self.px(1200.0)
            },
        };
        self.band(ui, band, |this, ui| {
            let width = ui.available_width();
            let height = if portrait {
                width * 16.0 / 9.0
            } else {
                width * 9.0 / 16.0
            };
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                if portrait { this.px(28.0) } else { 0.0 },
                Color32::from_gray(0x12),
            );
            let radius = this.px(34.0).max(14.0);
            let centre = rect.center();
            painter.circle_filled(centre, radius, Color32::from_white_alpha(40));
            painter.add(Shape::convex_polygon(
                vec![
                    centre + vec2(-radius * 0.3, -radius * 0.45),
                    centre + vec2(radius * 0.5, 0.0),
                    centre + vec2(-radius * 0.3, radius * 0.45),
                ],
                Color32::WHITE,
                Stroke::NONE,
            ));
            let caption = match (title.is_empty(), source.is_empty()) {
                (_, true) => {
                    "No video yet. Paste a YouTube link in the panel on the right.".to_string()
                }
                (true, false) => source.to_string(),
                (false, false) => format!("{title}  ·  {source}"),
            };
            painter.text(
                pos2(centre.x, centre.y + radius + this.px(18.0)),
                egui::Align2::CENTER_TOP,
                caption,
                body(this.px(14.0).max(10.0)),
                Color32::from_gray(0xc0),
            );
        });
    }

    fn ranking(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, toned) = tone_ink(section);
        let items = section.list("ranks");
        let band = Band {
            salt: "ranking",
            fill: if toned { colours.bg } else { site::surface() },
            picture: Some(Picture {
                src: section.text("backgroundImage"),
                fit: Fit::Cover,
                opacity: 1.0,
            }),
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.rem(3.0)),
            max_width: self.px(1160.0),
        };
        self.band(ui, band, |this, ui| {
            if items.is_empty() {
                this.note(ui, "No numbers yet. Add one in the panel on the right.");
                return;
            }
            let per_row = if this.small() { 2 } else { items.len() }.min(items.len());
            let space = ui.available_rect_before_wrap();
            let width = space.width() / per_row as f32;
            let mut top = space.top();
            for (row_index, row) in items.chunks(per_row).enumerate() {
                let mut tallest: f32 = 0.0;
                for (column, _) in row.iter().enumerate() {
                    let index = row_index * per_row + column;
                    let cell = Rect::from_min_size(
                        pos2(space.left() + width * column as f32, top),
                        vec2(width, 1.0),
                    );
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("rank", index))
                            .max_rect(cell.shrink2(vec2(this.px(8.0), 0.0)))
                            .layout(Layout::top_down(Align::Min)),
                    );
                    child.spacing_mut().item_spacing = Vec2::ZERO;
                    let mut count = Style::new(this.fluid(2.0, 6.0, 4.0), colours.text)
                        .heading()
                        .align(Align::Center);
                    count.line_height = 1.0;
                    this.text(
                        &mut child,
                        section,
                        Text::html(FieldPath::item("ranks", index, "heading"), count)
                            .placeholder("0"),
                    );
                    child.add_space(this.rem(0.4));
                    let name = Style::new(this.rem(1.0), colours.text)
                        .upper()
                        .align(Align::Center);
                    this.text(
                        &mut child,
                        section,
                        Text::html(FieldPath::item("ranks", index, "subheading"), name)
                            .placeholder("Caption"),
                    );
                    tallest = tallest.max(child.min_rect().bottom() - top);
                }
                top += tallest + this.rem(2.0);
            }
            ui.allocate_rect(
                Rect::from_min_max(space.min, pos2(space.right(), top - this.rem(2.0))),
                Sense::hover(),
            );
        });
    }

    fn references(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, toned) = tone_ink(section);
        let items = section.list("images");
        let band = Band {
            salt: "references",
            fill: if toned { colours.bg } else { site::surface() },
            picture: None,
            min_height: 0.0,
            pad: vec2(0.0, self.rem(1.5)),
            max_width: f32::INFINITY,
        };
        self.band(ui, band, |this, ui| {
            if items.is_empty() {
                this.note(ui, "No logos yet. Add them in the panel on the right.");
                return;
            }
            let gap = this.rem(3.0);
            aligned_row(ui, "logos", Align::Center, gap, |ui| {
                for item in items {
                    let width = number(item.get("width"))
                        .filter(|w| *w > 0.0)
                        .unwrap_or(150.0);
                    let height = number(item.get("height"))
                        .filter(|h| *h > 0.0)
                        .unwrap_or(70.0);
                    let size = vec2(this.px(width as f32), this.px(height as f32));
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let shape = this.picture_shape(
                        ui,
                        item_text(item, "imageUrl"),
                        rect,
                        Fit::Contain,
                        1.0,
                    );
                    ui.painter().add(shape);
                }
            });
        });
    }

    /// Which item of a carousel is shown, with the controls to change it.
    fn carousel(&mut self, ui: &mut Ui, section: &Section, count: usize, colour: Color32) -> usize {
        let id = egui::Id::unique(("carousel", &section.id));
        let mut shown: usize = ui.data(|data| data.get_temp(id)).unwrap_or(0);
        shown = shown.min(count.saturating_sub(1));
        if count > 1 {
            ui.add_space(self.rem(1.0));
            aligned_row(ui, "pager", Align::Center, self.rem(0.75), |ui| {
                ui.visuals_mut().override_text_color = Some(colour);
                let font = theme::site_font(self.rem(0.875), false, site::pal().body_serif);
                let link = |ui: &mut Ui, text: &str| {
                    ui.add(
                        egui::Button::new(
                            egui::RichText::new(text).font(font.clone()).color(colour),
                        )
                        .frame(false),
                    )
                    .clicked()
                };
                if link(ui, "Previous") {
                    shown = (shown + count - 1) % count;
                }
                ui.label(
                    egui::RichText::new(format!("{} of {count}", shown + 1))
                        .font(font.clone())
                        .color(colour),
                );
                if link(ui, "Next") {
                    shown = (shown + 1) % count;
                }
            });
            ui.data_mut(|data| data.insert_temp(id, shown));
        }
        shown
    }

    fn reviews(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _toned) = tone_ink(section);
        let items = section.list("reviews");
        let band = Band {
            salt: "reviews",
            fill: colours.bg,
            picture: None,
            min_height: 0.0,
            pad: vec2(
                self.rem(if self.small() { 1.25 } else { 4.0 }),
                self.rem(3.0),
            ),
            max_width: self.rem(46.0),
        };
        self.band(ui, band, |this, ui| {
            if items.is_empty() {
                this.note(ui, "No reviews yet. Add one in the panel on the right.");
                return;
            }
            let id = egui::Id::unique(("carousel", &section.id));
            let shown: usize = ui.data(|data| data.get_temp(id)).unwrap_or(0);
            let shown = shown.min(items.len() - 1);
            let item = &items[shown];
            let quote = Style::new(this.rem(1.25), colours.text)
                .italic()
                .align(Align::Center)
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::item("reviews", shown, "text"), quote).placeholder("Quote"),
            );
            ui.add_space(this.rem(1.0));
            let author = Style::new(this.rem(1.0), colours.text).align(Align::Center);
            this.text(
                ui,
                section,
                Text::plain(FieldPath::item("reviews", shown, "author"), author)
                    .placeholder("Author"),
            );
            let stars = number(item.get("stars")).unwrap_or(0.0).clamp(0.0, 5.0) as usize;
            if stars > 0 {
                let size = this.rem(1.1);
                let gap = size * 0.25;
                let total = stars as f32 * size + (stars as f32 - 1.0) * gap;
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), size * 1.6), Sense::hover());
                let mut x = rect.center().x - total / 2.0 + size / 2.0;
                for _ in 0..stars {
                    ui.painter()
                        .add(star(pos2(x, rect.center().y), size / 2.0, colours.text));
                    x += size + gap;
                }
            }
            this.carousel(ui, section, items.len(), colours.muted);
        });
    }

    fn slideshow(&mut self, ui: &mut Ui, section: &Section) {
        let items = section.list("slides");
        let colours = ink(true);
        let min_height = number(section.fields.get("minHeight"))
            .filter(|h| *h > 0.0)
            .unwrap_or(30.0) as f32;
        let id = egui::Id::unique(("carousel", &section.id));
        let shown: usize = ui.data(|data| data.get_temp(id)).unwrap_or(0);
        let shown = shown.min(items.len().saturating_sub(1));
        let src = items
            .get(shown)
            .map_or("", |item| item_text(item, "backgroundImage"));
        let band = Band {
            salt: "slideshow",
            fill: site::dark_bg(),
            picture: Some(Picture {
                src,
                fit: Fit::Cover,
                opacity: 0.8,
            }),
            min_height: self.vh(min_height),
            pad: vec2(self.fluid(1.25, 5.0, 4.0), self.rem(2.0)),
            max_width: f32::INFINITY,
        };
        self.band(ui, band, |this, ui| {
            if items.is_empty() {
                this.note(ui, "No slides yet. Add one in the panel on the right.");
                return;
            }
            let heading = Style::new(this.heading_size(), colours.text)
                .heading()
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::item("slides", shown, "heading"), heading)
                    .placeholder("Heading"),
            );
            ui.add_space(heading.size * 0.4);
            let text = Style::new(this.rem(1.0), colours.text).link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::item("slides", shown, "text"), text).placeholder("Text"),
            );
            this.carousel(ui, section, items.len(), colours.text);
        });
    }

    fn rich_text(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _toned) = tone_ink(section);
        let band = Band {
            salt: "prose",
            fill: colours.bg,
            picture: None,
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.rem(3.0)),
            max_width: self.rem(46.0) - self.px(40.0),
        };
        self.band(ui, band, |this, ui| {
            let heading = Style::new(this.heading_size(), colours.text)
                .heading()
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
            );
            ui.add_space(heading.size * 0.5);
            let text = Style::new(this.rem(1.0), colours.text).link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("text"), text).placeholder("Text"),
            );
        });
    }

    fn image(&mut self, ui: &mut Ui, section: &Section) {
        let src = section.text("src");
        let (colours, _) = tone_ink(section);
        let band = Band {
            salt: "image",
            fill: colours.bg,
            picture: None,
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.rem(2.0)),
            max_width: self.px(1160.0),
        };
        self.band(ui, band, |this, ui| {
            if src.is_empty() {
                this.note(ui, "No image yet. Choose one in the panel on the right.");
            } else {
                let max = vec2(ui.available_width(), this.vh(90.0));
                this.picture(ui, src, max, Align::Center);
            }
            ui.add_space(this.rem(0.5));
            let caption = Style::new(this.rem(0.875), colours.muted).align(Align::Center);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("caption"), caption).placeholder("Caption"),
            );
        });
    }

    /// The band most of the newer kinds stand in.
    fn wide_band<'s>(&self, salt: &'s str, fill: Color32) -> Band<'s> {
        Band {
            salt,
            fill,
            picture: None,
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.fluid(3.0, 7.0, 6.0)),
            max_width: self.px(1160.0),
        }
    }

    /// A heading centred over a band's content.
    fn centred_heading(&mut self, ui: &mut Ui, section: &Section, colours: Ink) {
        let heading = Style::new(self.heading_size(), colours.text)
            .heading()
            .align(Align::Center)
            .link(colours.link);
        let had = !section.text("heading").is_empty();
        self.text(
            ui,
            section,
            Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
        );
        if had || self.is_selected(section) {
            ui.add_space(self.fluid(1.5, 4.0, 3.0));
        }
    }

    /// Width over height of an image, when it is loaded.
    fn ratio(&self, ui: &Ui, src: &str) -> Option<f32> {
        let size = self.texture(ui, src)?.size;
        (size.x > 0.0 && size.y > 0.0).then(|| size.x / size.y)
    }

    fn split(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let band = self.wide_band("split", colours.bg);
        self.band(ui, band, |this, ui| {
            let image = section.text("image");
            let small = this.small();
            let space = ui.available_rect_before_wrap();
            let gap = this.fluid(2.0, 6.0, 5.5);
            let column = if small {
                space.width()
            } else {
                (space.width() - gap) / 2.0
            };
            let picture_height = if image.is_empty() {
                0.0
            } else {
                let ratio = match section.text("imageShape") {
                    "square" => 1.0,
                    "portrait" => 0.8,
                    "wide" => 1.6,
                    _ => this.ratio(ui, image).unwrap_or(4.0 / 3.0),
                };
                column / ratio
            };
            let flip = section.text("imageSide") == "left";
            let id = ui.scope_id().with("split-text");
            let text_height: f32 = ui.data(|data| data.get_temp(id)).unwrap_or(0.0);
            // On small screens the picture comes first, then the text.
            let (picture_at, text_at) = if small {
                let below = if image.is_empty() {
                    0.0
                } else {
                    picture_height + gap * 0.6
                };
                (space.min, space.min + vec2(0.0, below))
            } else {
                let tallest = picture_height.max(text_height);
                let (picture_x, text_x) = if flip {
                    (space.left(), space.left() + column + gap)
                } else {
                    (space.left() + column + gap, space.left())
                };
                (
                    pos2(picture_x, space.top() + (tallest - picture_height) / 2.0),
                    pos2(text_x, space.top() + (tallest - text_height) / 2.0),
                )
            };
            if !image.is_empty() {
                let rect = Rect::from_min_size(picture_at, vec2(column, picture_height));
                let shape = this.picture_shape(ui, image, rect, Fit::Cover, 1.0);
                ui.painter().add(shape);
            }
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt("split-text")
                    .max_rect(Rect::from_min_size(text_at, vec2(column, 1.0)))
                    .layout(Layout::top_down(Align::Min)),
            );
            child.spacing_mut().item_spacing = Vec2::ZERO;
            {
                let ui = &mut child;
                this.crumbs(ui, section, colours, Align::Min);
                let mut eyebrow = Style::new(this.rem(0.8125), colours.button).bold().upper();
                eyebrow.line_height = 1.3;
                if !section.text("eyebrow").is_empty() {
                    this.text(ui, section, Text::plain(FieldPath::top("eyebrow"), eyebrow));
                    ui.add_space(this.rem(0.5));
                }
                let heading = Style::new(this.heading_size(), colours.text)
                    .heading()
                    .link(colours.link);
                this.text(
                    ui,
                    section,
                    Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
                );
                ui.add_space(heading.size * 0.5);
                let text = Style::new(this.rem(1.0625), colours.text).link(colours.link);
                this.text(
                    ui,
                    section,
                    Text::html(FieldPath::top("text"), text).placeholder("Text"),
                );
                this.buttons(ui, section, "buttons", colours, Align::Min);
                if !section.text("note").is_empty() {
                    ui.add_space(this.rem(1.0));
                    let note = Style::new(this.rem(0.875), colours.muted).link(colours.link);
                    this.text(ui, section, Text::html(FieldPath::top("note"), note));
                }
            }
            let now = child.min_rect().bottom() - text_at.y;
            if (now - text_height).abs() > 0.5 {
                ui.data_mut(|data| data.insert_temp(id, now));
                ui.ctx().request_repaint();
            }
            let bottom = (text_at.y + now).max(picture_at.y + picture_height);
            ui.allocate_rect(
                Rect::from_min_max(space.min, pos2(space.right(), bottom)),
                Sense::hover(),
            );
        });
    }

    /// How many columns a grid gets on the device being shown.
    fn grid_columns(&self, section: &Section, count: usize) -> usize {
        let wanted = match section.text("columns") {
            "2" => 2,
            "4" => 4,
            _ => 3,
        };
        let width = self.device.screen().0;
        let allowed = if width <= 600.0 {
            1
        } else if width <= 900.0 {
            2
        } else {
            wanted
        };
        allowed.min(wanted).min(count.max(1))
    }

    fn cards(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let items = section.list("cards");
        let band = self.wide_band("cards", colours.bg);
        self.band(ui, band, |this, ui| {
            this.centred_heading(ui, section, colours);
            if !section.text("text").is_empty() {
                let intro = Style::new(this.rem(1.0), colours.text)
                    .align(Align::Center)
                    .link(colours.link);
                this.text(
                    ui,
                    section,
                    Text::html(FieldPath::top("text"), intro).max_width(this.rem(46.0)),
                );
                ui.add_space(this.fluid(1.5, 4.0, 3.0));
            }
            if items.is_empty() {
                this.note(ui, "No cards yet. Add one in the panel on the right.");
                return;
            }
            let per_row = this.grid_columns(section, items.len());
            let gap = this.px(24.0);
            let space = ui.available_rect_before_wrap();
            let width = (space.width() - gap * (per_row as f32 - 1.0)) / per_row as f32;
            let pad = this.fluid(1.25, 3.0, 2.25);
            let mut top = space.top();
            for (row_index, row) in items.chunks(per_row).enumerate() {
                let mut drawn = Vec::new();
                for (column, item) in row.iter().enumerate() {
                    let index = row_index * per_row + column;
                    let left = space.left() + (width + gap) * column as f32;
                    let salt = format!("card{index}");
                    let band = Band {
                        salt: &salt,
                        fill: colours.card,
                        picture: None,
                        min_height: 0.0,
                        pad: Vec2::ZERO,
                        max_width: f32::INFINITY,
                    };
                    let x = Rangef::new(left, left + width);
                    let pending = this.panel(ui, x, top, &band, |this, ui| {
                        let path = |key: &str| FieldPath::item("cards", index, key);
                        let image = item_text(item, "image");
                        if !image.is_empty() {
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), ui.available_width() / 1.6),
                                Sense::hover(),
                            );
                            let shape = this.picture_shape(ui, image, rect, Fit::Cover, 1.0);
                            ui.painter().add(shape);
                        }
                        Frame::new().inner_margin(pad).show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            let heading = Style::new(this.fluid(1.25, 2.2, 1.75), colours.text)
                                .heading()
                                .link(colours.link);
                            this.text(
                                ui,
                                section,
                                Text::html(path("heading"), heading).placeholder("Heading"),
                            );
                            ui.add_space(this.rem(0.75));
                            let text = Style::new(this.rem(1.0), colours.muted).link(colours.link);
                            this.text(
                                ui,
                                section,
                                Text::html(path("text"), text).placeholder("Text"),
                            );
                            if !item_text(item, "meta").is_empty() {
                                ui.add_space(this.rem(1.0));
                                let line = ui.available_rect_before_wrap();
                                ui.painter().hline(
                                    line.x_range(),
                                    line.top(),
                                    Stroke::new(1.0, colours.border),
                                );
                                ui.add_space(this.rem(1.0));
                                let meta = Style::new(this.rem(1.0), colours.text).bold();
                                this.text(ui, section, Text::plain(path("meta"), meta));
                            }
                        });
                    });
                    drawn.push((pending, x));
                }
                let height = drawn
                    .iter()
                    .map(|(pending, _)| pending.content_height)
                    .fold(0.0, f32::max);
                for (mut pending, x) in drawn {
                    // Cards keep their content at the top.
                    pending.content_height = height;
                    let rect = Rect::from_min_size(pos2(x.min, top), vec2(x.span(), height));
                    this.finish(ui, pending, rect);
                    ui.painter().rect_filled(
                        Rect::from_min_size(rect.min, vec2(rect.width(), this.px(3.0).max(2.0))),
                        0.0,
                        colours.button,
                    );
                }
                top += height + gap;
            }
            ui.allocate_rect(
                Rect::from_min_max(space.min, pos2(space.right(), top - gap)),
                Sense::hover(),
            );
            this.buttons(ui, section, "buttons", colours, Align::Center);
        });
    }

    fn quote(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let band = self.wide_band("quote", colours.bg);
        self.band(ui, band, |this, ui| {
            let mut quote = Style::new(this.fluid(1.75, 4.5, 3.5), colours.text)
                .heading()
                .align(Align::Center)
                .link(colours.link);
            quote.bold = false;
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("text"), quote)
                    .max_width(quote.size * 13.0)
                    .placeholder("Quote"),
            );
            if !section.text("author").is_empty() {
                ui.add_space(this.rem(1.25));
                let author = Style::new(this.rem(1.0), colours.muted).align(Align::Center);
                this.text(ui, section, Text::plain(FieldPath::top("author"), author));
            }
        });
    }

    fn gallery(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let items = section.list("images");
        let band = self.wide_band("gallery", colours.bg);
        self.band(ui, band, |this, ui| {
            this.centred_heading(ui, section, colours);
            if items.is_empty() {
                this.note(ui, "No pictures yet. Add them in the panel on the right.");
                return;
            }
            let gap = this.px(12.0);
            let space = ui.available_rect_before_wrap();
            if section.text("layout") == "carousel" {
                // A row at one height; what does not fit scrolls on the site.
                let height = (this.device.screen().0 * 0.42).clamp(220.0, 520.0) * this.zoom;
                let mut left = space.left();
                for item in items {
                    let src = item_text(item, "src");
                    let width = height * this.ratio(ui, src).unwrap_or(4.0 / 3.0);
                    let rect = Rect::from_min_size(pos2(left, space.top()), vec2(width, height));
                    let shape = this.picture_shape(ui, src, rect, Fit::Cover, 1.0);
                    ui.painter().add(shape);
                    left += width + gap;
                    if left > space.right() {
                        break;
                    }
                }
                ui.allocate_rect(
                    Rect::from_min_size(space.min, vec2(space.width(), height)),
                    Sense::hover(),
                );
                return;
            }
            let per_row = this.grid_columns(section, items.len());
            let width = (space.width() - gap * (per_row as f32 - 1.0)) / per_row as f32;
            let mut top = space.top();
            for (row_index, row) in items.chunks(per_row).enumerate() {
                let mut tallest: f32 = 0.0;
                for (column, item) in row.iter().enumerate() {
                    let index = row_index * per_row + column;
                    let left = space.left() + (width + gap) * column as f32;
                    let rect = Rect::from_min_size(pos2(left, top), vec2(width, width * 0.75));
                    let shape =
                        this.picture_shape(ui, item_text(item, "src"), rect, Fit::Cover, 1.0);
                    ui.painter().add(shape);
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("caption", index))
                            .max_rect(Rect::from_min_size(
                                pos2(left, rect.bottom() + this.rem(0.4)),
                                vec2(width, 1.0),
                            ))
                            .layout(Layout::top_down(Align::Min)),
                    );
                    let caption = Style::new(this.rem(0.875), colours.muted);
                    this.text(
                        &mut child,
                        section,
                        Text::plain(FieldPath::item("images", index, "caption"), caption),
                    );
                    tallest = tallest.max(child.min_rect().bottom().max(rect.bottom()) - top);
                }
                top += tallest + gap;
            }
            ui.allocate_rect(
                Rect::from_min_max(space.min, pos2(space.right(), top - gap)),
                Sense::hover(),
            );
        });
    }

    fn contact(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let items = section.list("items");
        let band = self.wide_band("contact", colours.bg);
        self.band(ui, band, |this, ui| {
            let heading = Style::new(this.heading_size(), colours.text)
                .heading()
                .align(Align::Center)
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
            );
            ui.add_space(heading.size * 0.4);
            let lede = Style::new(this.rem(1.25), colours.text)
                .align(Align::Center)
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("text"), lede)
                    .max_width(this.rem(40.0))
                    .placeholder("Text"),
            );
            this.buttons(ui, section, "buttons", colours, Align::Center);
            if items.is_empty() {
                return;
            }
            ui.add_space(this.fluid(2.0, 5.0, 4.0));
            let per_row = if this.small() { 1 } else { items.len().min(2) };
            let gap = this.px(32.0);
            let full = ui.available_rect_before_wrap();
            let total = full.width().min(this.px(900.0));
            let left_edge = full.center().x - total / 2.0;
            let width = (total - gap * (per_row as f32 - 1.0)) / per_row as f32;
            let mut top = full.top();
            for (row_index, row) in items.chunks(per_row).enumerate() {
                let mut tallest: f32 = 0.0;
                for (column, item) in row.iter().enumerate() {
                    let index = row_index * per_row + column;
                    let left = left_edge + (width + gap) * column as f32;
                    ui.painter().hline(
                        Rangef::new(left, left + width),
                        top,
                        Stroke::new(1.0, colours.border),
                    );
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("contact", index))
                            .max_rect(Rect::from_min_size(
                                pos2(left, top + this.px(24.0)),
                                vec2(width, 1.0),
                            ))
                            .layout(Layout::top_down(Align::Min)),
                    );
                    child.spacing_mut().item_spacing = Vec2::ZERO;
                    let path = |key: &str| FieldPath::item("items", index, key);
                    let mut label = Style::new(this.rem(0.8125), colours.muted)
                        .bold()
                        .upper()
                        .align(Align::Center);
                    label.line_height = 1.4;
                    this.text(&mut child, section, Text::plain(path("label"), label));
                    child.add_space(this.px(6.0));
                    let value = Style::new(this.fluid(1.375, 3.0, 2.25), colours.text)
                        .heading()
                        .align(Align::Center);
                    this.text(
                        &mut child,
                        section,
                        Text::plain(path("value"), value).placeholder("Address"),
                    );
                    if !item_text(item, "action").is_empty() {
                        child.add_space(this.px(6.0));
                        let action = Style::new(this.rem(1.0), colours.link)
                            .bold()
                            .align(Align::Center);
                        this.text(&mut child, section, Text::plain(path("action"), action));
                    }
                    tallest = tallest.max(child.min_rect().bottom() + this.px(24.0) - top);
                }
                top += tallest;
            }
            ui.allocate_rect(
                Rect::from_min_max(full.min, pos2(full.right(), top)),
                Sense::hover(),
            );
        });
    }

    fn links(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let items = section.list("links");
        let band = Band {
            salt: "links",
            fill: colours.bg,
            picture: None,
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.rem(1.25)),
            max_width: self.px(1160.0),
        };
        let rect = self.band(ui, band, |this, ui| {
            if items.is_empty() {
                this.note(ui, "No links yet. Add them in the panel on the right.");
                return;
            }
            let icon = this.px(22.0);
            aligned_row(ui, "links", Align::Center, this.rem(2.0), |ui| {
                if !section.text("heading").is_empty() {
                    let mut title = Style::new(this.rem(0.8125), colours.muted).bold().upper();
                    title.line_height = 1.4;
                    this.text(
                        ui,
                        section,
                        Text::plain(FieldPath::top("heading"), title).fit(),
                    );
                }
                for (index, item) in items.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = this.rem(0.5);
                        let src = item_text(item, "icon");
                        if !src.is_empty() {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(icon, icon), Sense::hover());
                            let shape = this.picture_shape(ui, src, rect, Fit::Contain, 1.0);
                            ui.painter().add(shape);
                        }
                        let mut label = Style::new(this.rem(1.0), colours.text).bold();
                        label.line_height = 1.4;
                        this.text(
                            ui,
                            section,
                            Text::plain(FieldPath::item("links", index, "label"), label)
                                .fit()
                                .placeholder("Label"),
                        );
                    });
                }
            });
        });
        for y in [rect.top(), rect.bottom()] {
            ui.painter()
                .hline(rect.x_range(), y, Stroke::new(1.0, colours.border));
        }
    }

    fn cta(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let band = self.wide_band("cta", colours.bg);
        self.band(ui, band, |this, ui| {
            let heading = Style::new(this.heading_size(), colours.text)
                .heading()
                .align(Align::Center)
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
            );
            if !section.text("text").is_empty() {
                ui.add_space(heading.size * 0.4);
            }
            let text = Style::new(this.rem(1.125), colours.text)
                .align(Align::Center)
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("text"), text).max_width(this.rem(40.0)),
            );
            this.buttons(ui, section, "buttons", colours, Align::Center);
        });
    }

    // Navigation pieces.

    /// A line of text that is not edited in place.
    fn line(&self, ui: &mut Ui, text: &str, style: &Style) -> Rect {
        let job = rich::layout_plain(text, style, ui.available_width());
        let galley = ui.painter().layout_job(job);
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
        let x = match style.align {
            Align::Center => rect.center().x - galley.size().x / 2.0,
            Align::Max => rect.right() - galley.size().x,
            Align::Min => rect.left(),
        };
        ui.painter()
            .galley(pos2(x, rect.top()), galley, style.color);
        rect
    }

    /// The trail from the home page to this one.
    fn crumbs(&mut self, ui: &mut Ui, section: &Section, colours: Ink, align: Align) {
        if !section.flag("breadcrumbs") {
            return;
        }
        let home = tables_site::routes::home_page(self.project);
        if home.is_some_and(|home| home.id == self.page.id) {
            return;
        }
        let mut steps = vec![t(Phrase::Home, self.lang).to_string()];
        for above in tables_site::routes::ancestors(self.project, self.page) {
            steps.push(above.title_in(self.lang).to_string());
        }
        steps.push(self.page.title_in(self.lang).to_string());
        let mut style = Style::new(self.rem(0.8125), colours.muted).align(align);
        style.line_height = 1.4;
        self.line(ui, &steps.join("  /  "), &style);
        ui.add_space(self.rem(1.0));
    }

    /// A tag: a word in a thin box. `count` is shown small after it.
    fn chip(&self, ui: &mut Ui, tag: &str, count: Option<usize>, colour: Color32, border: Color32) {
        let size = self.rem(0.8125);
        let mut job = rich::layout_plain(tag, &Style::new(size, colour), f32::INFINITY);
        if let Some(count) = count {
            let small = Style::new(size * 0.85, colour.gamma_multiply(0.65));
            let more = rich::layout_plain("", &small, f32::INFINITY);
            let format = match more.sections.first() {
                Some(section) => section.format.clone(),
                None => egui::TextFormat::simple(body(size * 0.85), small.color),
            };
            job.append(&format!("  {count}"), 0.0, format);
        }
        let galley = ui.painter().layout_job(job);
        let pad = vec2(self.rem(0.6), self.rem(0.4));
        let (rect, _) = ui.allocate_exact_size(galley.size() + pad * 2.0, Sense::hover());
        ui.painter().rect_stroke(
            rect,
            self.px(site::pal().radius),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(rect.min + pad, galley, colour);
    }

    fn chips(
        &self,
        ui: &mut Ui,
        tags: &[(String, Option<usize>)],
        colour: Color32,
        border: Color32,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(self.rem(0.4));
            for (tag, count) in tags {
                self.chip(ui, tag, *count, colour, border);
            }
        });
    }

    fn facts(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let columns = section.list("columns");
        let band = Band {
            pad: vec2(self.px(20.0), self.fluid(1.5, 4.0, 3.0)),
            ..self.wide_band("facts", colours.bg)
        };
        self.band(ui, band, |this, ui| {
            if !section.text("heading").is_empty() {
                let heading = Style::new(this.heading_size(), colours.text)
                    .heading()
                    .link(colours.link);
                this.text(ui, section, Text::html(FieldPath::top("heading"), heading));
                ui.add_space(this.rem(1.0));
            }
            if columns.is_empty() {
                this.note(ui, "No columns yet. Add them in the panel on the right.");
                return;
            }
            let line = ui.available_rect_before_wrap();
            ui.painter()
                .hline(line.x_range(), line.top(), Stroke::new(1.0, colours.border));
            ui.add_space(this.rem(1.25));
            let per_row = if this.small() {
                1
            } else {
                columns.len().min(4)
            };
            for (row_index, row) in columns.chunks(per_row).enumerate() {
                ui.columns(per_row, |cells| {
                    for (column, item) in row.iter().enumerate() {
                        let ui = &mut cells[column];
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let index = row_index * per_row + column;
                        let mut label = Style::new(this.rem(0.875), colours.muted).bold();
                        label.line_height = 1.4;
                        this.text(
                            ui,
                            section,
                            Text::plain(FieldPath::item("columns", index, "label"), label)
                                .placeholder("Label"),
                        );
                        ui.add_space(this.rem(0.4));
                        if item_flag(item, "asText") {
                            let value = Style::new(this.rem(0.9), colours.text);
                            this.text(
                                ui,
                                section,
                                Text::plain(FieldPath::item("columns", index, "tags"), value),
                            );
                        } else {
                            let linked = !item_text(item, "link").is_empty();
                            let colour = if linked { colours.link } else { colours.text };
                            let border = if linked {
                                colours.link.gamma_multiply(0.6)
                            } else {
                                colours.border
                            };
                            let tags: Vec<(String, Option<usize>)> =
                                tables_site::sections::tag_list(item_text(item, "tags"))
                                    .into_iter()
                                    .map(|tag| (tag.to_string(), None))
                                    .collect();
                            this.chips(ui, &tags, colour, border);
                        }
                        ui.add_space(this.rem(1.0));
                    }
                });
            }
            let line = ui.available_rect_before_wrap();
            ui.painter()
                .hline(line.x_range(), line.top(), Stroke::new(1.0, colours.border));
        });
    }

    /// Two or three columns side by side, each as tall as its content. The
    /// widths are given for all but the widest, which takes the rest: `None`.
    fn side_by_side(
        &mut self,
        ui: &mut Ui,
        salt: &str,
        widths: &[Option<f32>],
        gap: f32,
        mut add: impl FnMut(&mut Self, &mut Ui, usize),
    ) {
        let space = ui.available_rect_before_wrap();
        let fixed: f32 = widths.iter().flatten().sum();
        let rest = (space.width() - fixed - gap * (widths.len() as f32 - 1.0)).max(40.0);
        let mut left = space.left();
        let mut bottom = space.top();
        for (index, width) in widths.iter().enumerate() {
            let width = width.unwrap_or(rest);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt((salt, index))
                    .max_rect(Rect::from_min_size(
                        pos2(left, space.top()),
                        vec2(width, 1.0),
                    ))
                    .layout(Layout::top_down(Align::Min)),
            );
            child.spacing_mut().item_spacing = Vec2::ZERO;
            child.set_width(width);
            add(self, &mut child, index);
            bottom = bottom.max(child.min_rect().bottom());
            left += width + gap;
        }
        ui.allocate_rect(
            Rect::from_min_max(space.min, pos2(space.right(), bottom)),
            Sense::hover(),
        );
    }

    /// A box with a thin border, as the sidebars of the site have.
    fn boxed(&mut self, ui: &mut Ui, colours: Ink, add: impl FnOnce(&mut Self, &mut Ui)) {
        Frame::new()
            .fill(colours.card)
            .stroke(Stroke::new(1.0, colours.border))
            .corner_radius(self.px(site::pal().radius))
            .inner_margin(self.rem(1.0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_width(ui.available_width());
                add(self, ui);
            });
    }

    fn finder_panel(&mut self, ui: &mut Ui, section: &Section, colours: Ink) {
        let groups = tables_site::sections::finder_groups(self.lang, section);
        let mut label = Style::new(self.rem(1.0), colours.text).bold();
        label.line_height = 1.4;
        let mut hint = Style::new(self.rem(0.8125), colours.muted);
        hint.line_height = 1.4;
        self.boxed(ui, colours, |this, ui| {
            this.line(ui, t(Phrase::Search, this.lang), &label);
            ui.add_space(this.rem(0.3));
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), this.px(44.0)), Sense::hover());
            ui.painter()
                .rect_filled(rect, this.px(site::pal().radius), colours.bg);
            ui.painter().rect_stroke(
                rect,
                this.px(site::pal().radius),
                Stroke::new(1.0, colours.border),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                rect.left_center() + vec2(this.rem(0.8), 0.0),
                egui::Align2::LEFT_CENTER,
                section.text("searchHint"),
                body(this.rem(1.0)),
                colours.muted.gamma_multiply(0.7),
            );
            for (name, note, tags) in &groups {
                ui.add_space(this.rem(1.1));
                this.line(ui, name, &label);
                if !note.is_empty() {
                    this.line(ui, note, &hint);
                }
                ui.add_space(this.rem(0.4));
                let tags: Vec<(String, Option<usize>)> = tags
                    .iter()
                    .map(|(tag, count)| (tag.clone(), Some(*count)))
                    .collect();
                this.chips(ui, &tags, colours.text, colours.border);
            }
            ui.add_space(this.rem(1.1));
            let clear = Style::new(this.rem(0.875), colours.button_text).bold();
            let job = rich::layout_plain(t(Phrase::ClearAll, this.lang), &clear, f32::INFINITY);
            let galley = ui.painter().layout_job(job);
            let pad = vec2(this.rem(1.0), this.rem(0.5));
            let (rect, _) = ui.allocate_exact_size(galley.size() + pad * 2.0, Sense::hover());
            ui.painter()
                .rect_filled(rect, this.px(site::pal().radius), colours.button);
            ui.painter()
                .galley(rect.min + pad, galley, colours.button_text);
        });
    }

    fn finder_cards(&mut self, ui: &mut Ui, section: &Section, colours: Ink) {
        let items = section.list("items");
        let status = Style::new(self.rem(1.0), colours.text).bold();
        let shown = format!(
            "{} {} / {}",
            t(Phrase::Shown, self.lang),
            items.len(),
            items.len()
        );
        self.line(ui, &shown, &status);
        ui.add_space(self.rem(1.0));
        if items.is_empty() {
            self.note(ui, "No cards yet. Add one in the panel on the right.");
            return;
        }
        let wanted = match section.text("columns") {
            "2" => 2,
            "4" => 4,
            _ => 3,
        };
        let per_row = if ui.available_width() < self.px(520.0) {
            1
        } else if ui.available_width() < self.px(760.0) {
            wanted.min(2)
        } else {
            wanted
        };
        let pad = self.rem(1.25);
        let gap = self.px(24.0);
        let width = (ui.available_width() - gap * (per_row as f32 - 1.0)) / per_row as f32;
        for (row_index, row) in items.chunks(per_row).enumerate() {
            let widths = vec![Some(width); row.len()];
            let salt = format!("finder-row{row_index}");
            self.side_by_side(ui, &salt, &widths, gap, |this, ui, column| {
                let item = &row[column];
                let index = row_index * per_row + column;
                let path = |key: &str| FieldPath::item("items", index, key);
                let top = ui.cursor().min;
                let fill_at = ui.painter().add(Shape::Noop);
                let image = item_text(item, "image");
                if !image.is_empty() {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(width, width / 1.6), Sense::hover());
                    let shape = this.picture_shape(ui, image, rect, Fit::Cover, 1.0);
                    ui.painter().add(shape);
                }
                Frame::new().inner_margin(pad).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_width(width - pad * 2.0);
                    let heading = Style::new(this.fluid(1.15, 2.0, 1.5), colours.text)
                        .heading()
                        .link(colours.link);
                    this.text(
                        ui,
                        section,
                        Text::html(path("heading"), heading).placeholder("Heading"),
                    );
                    ui.add_space(this.rem(0.5));
                    let text = Style::new(this.rem(1.0), colours.muted).link(colours.link);
                    this.text(
                        ui,
                        section,
                        Text::html(path("text"), text).placeholder("Text"),
                    );
                    let tags: Vec<(String, Option<usize>)> =
                        tables_site::sections::tag_list(item_text(item, "tags"))
                            .into_iter()
                            .map(|tag| (tag.to_string(), None))
                            .collect();
                    if !tags.is_empty() {
                        ui.add_space(this.rem(1.0));
                        this.chips(ui, &tags, colours.text, colours.border);
                    }
                });
                let rect = Rect::from_min_max(top, pos2(top.x + width, ui.min_rect().bottom()));
                ui.painter().set(
                    fill_at,
                    Shape::rect_filled(rect, this.px(site::pal().radius), colours.card),
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, vec2(width, this.px(3.0).max(2.0))),
                    0.0,
                    colours.button,
                );
            });
            ui.add_space(gap);
        }
    }

    fn finder(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let band = self.wide_band("finder", colours.bg);
        self.band(ui, band, |this, ui| {
            let had = !section.text("heading").is_empty();
            let heading = Style::new(this.heading_size(), colours.text)
                .heading()
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
            );
            if !section.text("text").is_empty() {
                ui.add_space(this.rem(0.5));
                let intro = Style::new(this.rem(1.0), colours.text).link(colours.link);
                this.text(ui, section, Text::html(FieldPath::top("text"), intro));
            }
            if had || this.is_selected(section) {
                ui.add_space(this.rem(1.5));
            }
            if this.small() {
                this.finder_panel(ui, section, colours);
                ui.add_space(this.rem(1.5));
                this.finder_cards(ui, section, colours);
            } else {
                let gap = this.fluid(1.25, 3.0, 2.5);
                let widths = [Some(this.px(300.0)), None];
                this.side_by_side(ui, "finder", &widths, gap, |this, ui, column| {
                    if column == 0 {
                        this.finder_panel(ui, section, colours);
                    } else {
                        this.finder_cards(ui, section, colours);
                    }
                });
            }
        });
    }

    /// A list of links down the side of a documentation page.
    fn side_list(
        &mut self,
        ui: &mut Ui,
        title: &str,
        rows: &[(String, usize, bool)],
        colours: Ink,
    ) {
        let mut heading = Style::new(self.rem(1.0), colours.text).bold();
        heading.line_height = 1.4;
        self.line(ui, title, &heading);
        ui.add_space(self.rem(0.6));
        for (label, depth, current) in rows {
            let colour = if *current {
                colours.link
            } else {
                colours.muted
            };
            let mut style = Style::new(self.rem(0.9), colour);
            style.line_height = 1.35;
            let indent = self.rem(0.5) + self.rem(0.9) * *depth as f32;
            let job = rich::layout_plain(label, &style, (ui.available_width() - indent).max(20.0));
            let galley = ui.painter().layout_job(job);
            let pad = self.rem(0.3);
            let (rect, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), galley.size().y + pad * 2.0),
                Sense::hover(),
            );
            if *current {
                ui.painter().vline(
                    rect.left() + 1.0,
                    rect.y_range(),
                    Stroke::new(2.0, colours.link),
                );
            }
            ui.painter()
                .galley(rect.min + vec2(indent, pad), galley, colour);
        }
    }

    fn doc(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let (html, headings) =
            tables_site::blog::markdown_with_headings(section.text("markdown"), self.seen_heading);
        if headings.iter().any(|heading| heading.level == 1) {
            self.seen_heading = true;
        }
        let top = headings
            .iter()
            .filter(|heading| (2..=3).contains(&heading.level))
            .map(|heading| heading.level)
            .min()
            .unwrap_or(2);
        let contents: Vec<(String, usize, bool)> = headings
            .iter()
            .filter(|heading| (2..=3).contains(&heading.level) && !section.flag("hideContents"))
            .enumerate()
            .map(|(index, heading)| {
                (
                    heading.text.clone(),
                    (heading.level - top) as usize,
                    index == 0,
                )
            })
            .collect();
        let parent = self
            .project
            .page(&self.page.parent)
            .filter(|_| !self.page.parent.is_empty());
        let beside: Vec<&Page> = match parent {
            Some(parent) => self
                .project
                .pages
                .iter()
                .filter(|page| page.parent == parent.id && !page.slug.is_empty())
                .collect(),
            None => Vec::new(),
        };
        let side = section.flag("sidebar") && beside.len() > 1;
        let pages: Vec<(String, usize, bool)> = beside
            .iter()
            .map(|page| {
                (
                    page.title_in(self.lang).to_string(),
                    0,
                    page.id == self.page.id,
                )
            })
            .collect();
        let at = beside.iter().position(|page| page.id == self.page.id);
        let previous = at.and_then(|at| at.checked_sub(1)).map(|at| beside[at]);
        let next = at.and_then(|at| beside.get(at + 1).copied());
        let pager = section.flag("pager") && (previous.is_some() || next.is_some());
        let lang = self.lang;
        let band = Band {
            pad: vec2(self.px(20.0), self.fluid(2.0, 5.0, 4.0)),
            ..self.wide_band("doc", colours.bg)
        };
        self.band(ui, band, |this, ui| {
            let wide = ui.available_width() >= this.px(1100.0);
            let medium = ui.available_width() >= this.px(720.0);
            let title = parent.map_or("", |page| page.title_in(lang));
            let content = |this: &mut Self, ui: &mut Ui| {
                this.crumbs(ui, section, colours, Align::Min);
                if section.text("markdown").trim().is_empty() {
                    this.note(ui, "No text yet. Write it in the panel on the right.");
                } else {
                    let width = ui.available_width().min(this.rem(46.0));
                    let text = Style::new(this.rem(1.0), colours.text).link(colours.link);
                    let galley = ui.painter().layout_job(rich::layout(&html, &text, width));
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), galley.size().y),
                        Sense::hover(),
                    );
                    ui.painter().galley(rect.min, galley, colours.text);
                }
                if pager {
                    ui.add_space(this.rem(3.0));
                    let gap = this.rem(1.0);
                    let half = (ui.available_width().min(this.rem(46.0)) - gap) / 2.0;
                    let widths = [Some(half), Some(half)];
                    this.side_by_side(ui, "pager", &widths, gap, |this, ui, column| {
                        let (page, word, align) = if column == 0 {
                            (previous, t(Phrase::Previous, lang), Align::Min)
                        } else {
                            (next, t(Phrase::Next, lang), Align::Max)
                        };
                        let Some(page) = page else { return };
                        Frame::new()
                            .stroke(Stroke::new(1.0, colours.border))
                            .corner_radius(this.px(site::pal().radius))
                            .inner_margin(this.rem(0.8))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                ui.set_width(ui.available_width());
                                let mut small = Style::new(this.rem(0.72), colours.muted)
                                    .upper()
                                    .align(align);
                                small.line_height = 1.5;
                                this.line(ui, word, &small);
                                let name =
                                    Style::new(this.rem(1.0), colours.text).bold().align(align);
                                this.line(ui, page.title_in(lang), &name);
                            });
                    });
                }
            };
            let toc_title = t(Phrase::OnThisPage, lang);
            let gap = this.fluid(1.5, 4.0, 2.5);
            let mut content = Some(content);
            if !medium {
                if side {
                    this.boxed(ui, colours, |this, ui| {
                        this.side_list(ui, title, &pages, colours)
                    });
                    ui.add_space(gap);
                }
                if !contents.is_empty() {
                    this.boxed(ui, colours, |this, ui| {
                        this.side_list(ui, toc_title, &contents, colours)
                    });
                    ui.add_space(gap);
                }
                if let Some(content) = content.take() {
                    content(this, ui);
                }
                return;
            }
            let show_toc = !contents.is_empty() && wide;
            if !contents.is_empty() && !wide && !side {
                this.boxed(ui, colours, |this, ui| {
                    this.side_list(ui, toc_title, &contents, colours)
                });
                ui.add_space(gap);
            }
            let mut widths: Vec<Option<f32>> = Vec::new();
            if side {
                widths.push(Some(this.px(220.0)));
            }
            widths.push(None);
            if show_toc {
                widths.push(Some(this.px(240.0)));
            }
            let middle = usize::from(side);
            this.side_by_side(ui, "doc", &widths, gap, |this, ui, column| {
                if column == middle {
                    if let Some(content) = content.take() {
                        content(this, ui);
                    }
                } else if column < middle {
                    this.side_list(ui, title, &pages, colours);
                    if !contents.is_empty() && !show_toc {
                        ui.add_space(this.rem(1.5));
                        this.side_list(ui, toc_title, &contents, colours);
                    }
                } else {
                    this.side_list(ui, toc_title, &contents, colours);
                }
            });
        });
    }

    fn site_map(&mut self, ui: &mut Ui, section: &Section) {
        let (colours, _) = tone_ink(section);
        let project = self.project;
        let lang = self.lang;
        let mut rows: Vec<(String, usize)> = Vec::new();
        fn walk(
            project: &Project,
            lang: &str,
            parent: &str,
            depth: usize,
            rows: &mut Vec<(String, usize)>,
        ) {
            if depth > 5 {
                return;
            }
            for page in &project.pages {
                let top = page.parent.is_empty() || project.page(&page.parent).is_none();
                let here = if parent.is_empty() {
                    top
                } else {
                    page.parent == parent
                };
                if here && !page.slug.is_empty() && page.slug != "blog" {
                    rows.push((page.title_in(lang).to_string(), depth));
                    walk(project, lang, &page.id, depth + 1, rows);
                }
            }
        }
        walk(project, lang, "", 0, &mut rows);
        let band = Band {
            pad: vec2(self.px(20.0), self.fluid(2.0, 5.0, 4.0)),
            ..self.wide_band("site-map", colours.bg)
        };
        self.band(ui, band, |this, ui| {
            let heading = Style::new(this.heading_size(), colours.text)
                .heading()
                .link(colours.link);
            this.text(
                ui,
                section,
                Text::html(FieldPath::top("heading"), heading).placeholder("Heading"),
            );
            ui.add_space(this.rem(1.0));
            let title = Style::new(this.rem(1.25), colours.text).heading();
            this.line(ui, t(Phrase::Pages, lang), &title);
            ui.add_space(this.rem(0.5));
            for (label, depth) in &rows {
                let mut style = Style::new(this.rem(1.0), colours.link);
                style.underline = true;
                style.line_height = 1.9;
                let indent = this.rem(1.1) * (*depth as f32 + 1.0);
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    let (dot, _) =
                        ui.allocate_exact_size(vec2(this.rem(0.8), this.rem(1.9)), Sense::hover());
                    ui.painter().circle_filled(
                        dot.left_center() + vec2(2.0, 0.0),
                        this.rem(0.15),
                        colours.text,
                    );
                    this.line(ui, label, &style);
                });
            }
            if section.flag("includeBlog")
                && tables_site::routes::blog_enabled(project, tables_site::Mode::Preview)
            {
                ui.add_space(this.rem(1.0));
                this.line(ui, t(Phrase::Blog, lang), &title);
                for article in
                    tables_site::routes::visible_articles(project, tables_site::Mode::Preview)
                {
                    let mut style = Style::new(this.rem(1.0), colours.link);
                    style.underline = true;
                    style.line_height = 1.9;
                    this.line(ui, article.text_in(lang, "title", &article.title), &style);
                }
            }
        });
    }

    /// The search box of the header or the footer.
    fn search_box(&self, ui: &mut Ui, width: f32, colours: Ink) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, self.px(40.0)), Sense::hover());
        let radius = self.px(site::pal().radius);
        ui.painter().rect_filled(rect, radius, colours.card);
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, colours.border),
            egui::StrokeKind::Inside,
        );
        let lens = rect.left_center() + vec2(self.px(20.0), 0.0);
        let r = self.px(6.0);
        ui.painter()
            .circle_stroke(lens - vec2(1.0, 1.0), r, Stroke::new(1.5, colours.muted));
        ui.painter().line_segment(
            [lens + vec2(r * 0.6, r * 0.6), lens + vec2(r * 1.3, r * 1.3)],
            Stroke::new(1.5, colours.muted),
        );
        ui.painter().text(
            rect.left_center() + vec2(self.px(40.0), 0.0),
            egui::Align2::LEFT_CENTER,
            t(Phrase::Search, self.lang),
            body(self.rem(0.9)),
            colours.muted,
        );
        if width > self.px(200.0) {
            ui.painter().text(
                rect.right_center() - vec2(self.px(12.0), 0.0),
                egui::Align2::RIGHT_CENTER,
                "Ctrl K",
                egui::FontId::monospace(self.rem(0.7)),
                colours.muted,
            );
        }
    }

    fn html(&mut self, ui: &mut Ui, section: &Section) {
        let band = Band {
            salt: "html",
            fill: site::bg(),
            picture: None,
            min_height: 0.0,
            pad: vec2(self.px(20.0), self.rem(1.5)),
            max_width: self.rem(46.0) - self.px(40.0),
        };
        self.band(ui, band, |this, ui| {
            let tag = Style::new(this.rem(0.75), site::muted()).upper();
            let job = rich::layout_plain("Your own HTML, shown here as text", &tag, f32::INFINITY);
            let galley = ui.painter().layout_job(job);
            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley(rect.min, galley, site::muted());
            ui.add_space(this.rem(0.5));
            let style = Style::new(this.rem(1.0), site::text()).link(site::accent());
            let job = rich::layout(section.text("html"), &style, ui.available_width());
            let galley = ui.painter().layout_job(job);
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
            ui.painter().galley(rect.min, galley, site::text());
        });
    }
}

/// A five-pointed star.
fn star(centre: egui::Pos2, radius: f32, colour: Color32) -> Shape {
    let points: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
            let r = if i % 2 == 0 { radius } else { radius * 0.42 };
            centre + vec2(angle.cos(), angle.sin()) * r
        })
        .collect();
    // A star is not convex: it is painted as a fan of triangles.
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(centre, colour);
    for point in &points {
        mesh.colored_vertex(*point, colour);
    }
    for i in 0..10u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10);
    }
    Shape::mesh(mesh)
}

/// The operation that adds a section of a kind, with its starter content.
pub fn add_section(
    page: &str,
    lang: Option<String>,
    schema: &KindSchema,
    index: Option<usize>,
) -> Action {
    Action::Apply(Op::AddSection {
        page: page.to_string(),
        lang,
        kind: schema.kind.to_string(),
        fields: schema.starter.clone(),
        index,
    })
}
