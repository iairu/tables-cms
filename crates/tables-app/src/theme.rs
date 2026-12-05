//! How the editor looks: a dark, square-cornered chrome around a canvas that
//! takes its colours from the site being edited.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
};

/// The colours of the editor chrome.
pub struct Pal {
    pub bg: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub text: Color32,
    pub text_soft: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub danger: Color32,
    pub ok: Color32,
    pub warn: Color32,
}

pub const PAL: Pal = Pal {
    bg: Color32::from_rgb(0x0d, 0x0e, 0x10),
    panel: Color32::from_rgb(0x14, 0x16, 0x19),
    raised: Color32::from_rgb(0x1c, 0x1f, 0x23),
    line: Color32::from_rgb(0x29, 0x2d, 0x33),
    line_strong: Color32::from_rgb(0x3a, 0x40, 0x48),
    text: Color32::from_rgb(0xe7, 0xe9, 0xec),
    text_soft: Color32::from_rgb(0xa6, 0xac, 0xb5),
    text_faint: Color32::from_rgb(0x6f, 0x77, 0x82),
    accent: Color32::from_rgb(0x4f, 0x9c, 0xff),
    accent_text: Color32::from_rgb(0x05, 0x0b, 0x14),
    danger: Color32::from_rgb(0xf0, 0x5d, 0x5d),
    ok: Color32::from_rgb(0x4c, 0xc3, 0x8a),
    warn: Color32::from_rgb(0xe8, 0xb3, 0x39),
};

/// The colours a generated site starts with (see `site.css`).
pub mod site {
    use eframe::egui::Color32;
    pub const BG: Color32 = Color32::from_rgb(0xfd, 0xfd, 0xfd);
    pub const TEXT: Color32 = Color32::from_rgb(0x16, 0x18, 0x1d);
    pub const MUTED: Color32 = Color32::from_rgb(0x5b, 0x64, 0x72);
    pub const SURFACE: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf4);
    pub const BORDER: Color32 = Color32::from_rgb(0xe2, 0xe8, 0xf0);
    pub const ACCENT: Color32 = Color32::from_rgb(0x1d, 0x4e, 0xd8);
    pub const DARK_BG: Color32 = Color32::BLACK;
    pub const DARK_TEXT: Color32 = Color32::WHITE;
    pub const DARK_BORDER: Color32 = Color32::from_rgb(0x42, 0x42, 0x42);
}

const SEMIBOLD: &str = "semibold";
const SITE: &str = "site";
const SITE_BOLD: &str = "site-bold";

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// The font the canvas draws site text in.
pub fn site_font(size: f32, bold: bool) -> FontId {
    let family = if bold { SITE_BOLD } else { SITE };
    FontId::new(size, FontFamily::Name(family.into()))
}

/// The first of `names` found among the system's fonts.
fn system_font(names: &[&str]) -> Option<Vec<u8>> {
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(windows) = std::env::var_os("WINDIR") {
        folders.push(PathBuf::from(windows).join("Fonts"));
    }
    folders.extend(
        [
            "/usr/share/fonts/truetype/dejavu",
            "/usr/share/fonts/truetype/liberation",
            "/usr/share/fonts/TTF",
            "/usr/share/fonts/dejavu",
            "/System/Library/Fonts/Supplemental",
            "/Library/Fonts",
        ]
        .iter()
        .map(PathBuf::from),
    );
    names.iter().find_map(|name| {
        folders
            .iter()
            .find_map(|folder| std::fs::read(folder.join(name)).ok())
    })
}

/// Sets fonts, colours and metrics. Regular and bold faces come from the
/// system (Segoe UI on Windows); where none is found the built-in font stands
/// in, so the window always opens.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let regular = system_font(&[
        "segoeui.ttf",
        "DejaVuSans.ttf",
        "LiberationSans-Regular.ttf",
        "Arial.ttf",
    ]);
    let bold = system_font(&[
        "segoeuib.ttf",
        "DejaVuSans-Bold.ttf",
        "LiberationSans-Bold.ttf",
        "Arial Bold.ttf",
    ]);
    let semibold = system_font(&["seguisb.ttf"]);

    let mut add = |key: &str, data: Option<Vec<u8>>| -> Vec<String> {
        let mut chain = fallback.clone();
        if let Some(bytes) = data {
            fonts
                .font_data
                .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
            chain.insert(0, key.to_string());
        }
        chain
    };
    let site_chain = add("system-regular", regular);
    let bold_chain = add("system-bold", bold);
    let semibold_chain = add("system-semibold", semibold);
    let has_semibold = semibold_chain.len() > fallback.len();

    fonts
        .families
        .insert(FontFamily::Name(SITE.into()), site_chain.clone());
    fonts
        .families
        .insert(FontFamily::Name(SITE_BOLD.into()), bold_chain.clone());
    fonts.families.insert(
        FontFamily::Name(SEMIBOLD.into()),
        if has_semibold {
            semibold_chain
        } else {
            bold_chain
        },
    );
    fonts.families.insert(FontFamily::Proportional, site_chain);
    ctx.set_fonts(fonts);

    let p = &PAL;
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = p.panel;
    visuals.window_fill = p.raised;
    visuals.extreme_bg_color = p.bg;
    visuals.faint_bg_color = p.raised;
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    visuals.window_stroke = Stroke::new(1.0, p.line_strong);
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.text_cursor.stroke = Stroke::new(2.0, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.override_text_color = Some(p.text);
    let widgets = &mut visuals.widgets;
    for (state, fill, stroke, fg) in [
        (&mut widgets.noninteractive, p.panel, p.line, p.text_soft),
        (&mut widgets.inactive, p.raised, p.line, p.text),
        (&mut widgets.hovered, p.raised, p.line_strong, p.text),
        (&mut widgets.active, p.line, p.accent, p.text),
        (&mut widgets.open, p.raised, p.accent, p.text),
    ] {
        state.corner_radius = CornerRadius::ZERO;
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, fg);
        state.expansion = 0.0;
    }
    ctx.set_visuals(visuals);

    ctx.global_style_mut(|style| {
        #[cfg(debug_assertions)]
        {
            style.debug.show_unaligned = false;
        }
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style.text_styles.insert(egui::TextStyle::Body, body(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, semi(12.5));
        style.text_styles.insert(egui::TextStyle::Small, body(11.0));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, mono(12.0));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, semi(18.0));
    });
}

/// Parses a CSS colour as far as the editor needs: `#rgb`, `#rrggbb`,
/// `#rrggbbaa` and a few names.
pub fn parse_color(value: &str) -> Option<Color32> {
    let value = value.trim();
    match value.to_ascii_lowercase().as_str() {
        "white" => return Some(Color32::WHITE),
        "black" => return Some(Color32::BLACK),
        "transparent" => return Some(Color32::TRANSPARENT),
        _ => {}
    }
    let hex = value.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok();
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        3 => Some(Color32::from_rgb(
            digit(0)? * 17,
            digit(1)? * 17,
            digit(2)? * 17,
        )),
        6 => Some(Color32::from_rgb(pair(0)?, pair(2)?, pair(4)?)),
        8 => Some(Color32::from_rgba_unmultiplied(
            pair(0)?,
            pair(2)?,
            pair(4)?,
            pair(6)?,
        )),
        _ => None,
    }
}

pub fn to_hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse_and_print() {
        assert_eq!(parse_color("#fff"), Some(Color32::WHITE));
        assert_eq!(parse_color(" #1d4ed8 "), Some(site::ACCENT));
        assert_eq!(parse_color("black"), Some(Color32::BLACK));
        assert_eq!(parse_color("#12"), None);
        assert_eq!(parse_color("#čč"), None);
        assert_eq!(parse_color("rgb(1,2,3)"), None);
        assert_eq!(to_hex(site::ACCENT), "#1d4ed8");
    }
}
