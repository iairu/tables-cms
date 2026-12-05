//! How the editor looks: a square-cornered chrome, dark or light, around a canvas that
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

/// Whether the editor chrome is dark or light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

const DARK: Pal = Pal {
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

/// The light chrome. Its accent is the blue of the TABLES CMS icon.
const LIGHT: Pal = Pal {
    bg: Color32::from_rgb(0xee, 0xf0, 0xf3),
    panel: Color32::from_rgb(0xfb, 0xfb, 0xfc),
    raised: Color32::from_rgb(0xe9, 0xeb, 0xef),
    line: Color32::from_rgb(0xd5, 0xd9, 0xdf),
    line_strong: Color32::from_rgb(0xae, 0xb4, 0xbd),
    text: Color32::from_rgb(0x14, 0x16, 0x19),
    text_soft: Color32::from_rgb(0x47, 0x4e, 0x58),
    text_faint: Color32::from_rgb(0x74, 0x7c, 0x88),
    accent: Color32::from_rgb(0x1d, 0x4e, 0xd8),
    accent_text: Color32::WHITE,
    danger: Color32::from_rgb(0xc6, 0x28, 0x28),
    ok: Color32::from_rgb(0x15, 0x7a, 0x49),
    warn: Color32::from_rgb(0x8f, 0x62, 0x00),
};

static LIGHT_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The palette in use. `PAL.text` reads the colour of the current mode.
pub struct Current;

pub static PAL: Current = Current;

impl std::ops::Deref for Current {
    type Target = Pal;

    fn deref(&self) -> &Pal {
        if LIGHT_MODE.load(std::sync::atomic::Ordering::Relaxed) {
            &LIGHT
        } else {
            &DARK
        }
    }
}

/// The mode the chrome is drawn in.
pub fn mode() -> Mode {
    if LIGHT_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        Mode::Light
    } else {
        Mode::Dark
    }
}

/// Switches the chrome between dark and light.
pub fn set_mode(ctx: &egui::Context, mode: Mode) {
    LIGHT_MODE.store(mode == Mode::Light, std::sync::atomic::Ordering::Relaxed);
    apply_visuals(ctx);
}

const ICON_SVG: &str = include_str!("../assets/tables-icon.svg");
/// The blue of the icon as the file has it.
const ICON_BLUE: &str = "rgb(29,78,216)";

/// The TABLES CMS mark in one colour: white on the dark chrome, black on
/// the light one.
pub fn icon() -> egui::ImageSource<'static> {
    let (uri, colour) = match mode() {
        Mode::Dark => ("bytes://tables-icon-white.svg", "rgb(255,255,255)"),
        Mode::Light => ("bytes://tables-icon-black.svg", "rgb(0,0,0)"),
    };
    egui::ImageSource::Bytes {
        uri: uri.into(),
        bytes: ICON_SVG.replace(ICON_BLUE, colour).into_bytes().into(),
    }
}

/// The blue icon of the program, for the window and the task bar.
pub fn window_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/tables-icon.png")).ok()
}

/// The colours and fonts of the site being edited: the stylesheet's
/// defaults (see `site.css`) with the site's branding over them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SitePal {
    pub bg: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub light_bg: Color32,
    pub light_text: Color32,
    pub dark_bg: Color32,
    pub dark_text: Color32,
    /// Corner radius of buttons and cards, in site pixels.
    pub radius: f32,
    pub heading_serif: bool,
    pub body_serif: bool,
}

impl SitePal {
    pub const DEFAULT: SitePal = SitePal {
        bg: Color32::from_rgb(0xfd, 0xfd, 0xfd),
        text: Color32::from_rgb(0x16, 0x18, 0x1d),
        muted: Color32::from_rgb(0x5b, 0x64, 0x72),
        surface: Color32::from_rgb(0xf4, 0xf4, 0xf4),
        border: Color32::from_rgb(0xe2, 0xe8, 0xf0),
        accent: Color32::from_rgb(0x1d, 0x4e, 0xd8),
        accent_text: Color32::WHITE,
        light_bg: Color32::WHITE,
        light_text: Color32::from_rgb(0x16, 0x18, 0x1d),
        dark_bg: Color32::BLACK,
        dark_text: Color32::WHITE,
        radius: 4.0,
        heading_serif: false,
        body_serif: false,
    };

    /// The palette of a site with this branding.
    pub fn of(theme: &tables_core::Theme) -> Self {
        let base = Self::DEFAULT;
        let colour = |value: &str, default: Color32| parse_color(value).unwrap_or(default);
        let bg = colour(&theme.background, base.bg);
        let text = colour(&theme.text, base.text);
        // On a dark page the defaults for the quieter colours follow the
        // text, as light greys would glare.
        let dark_page = luminance(bg) < 0.4;
        let (muted, surface, border) = if dark_page {
            (
                mix(text, bg, 0.35),
                mix(bg, text, 0.07),
                mix(bg, text, 0.16),
            )
        } else {
            (base.muted, base.surface, base.border)
        };
        SitePal {
            bg,
            text,
            muted: colour(&theme.muted, muted),
            surface: colour(&theme.surface, surface),
            border: colour(&theme.border, border),
            accent: colour(&theme.accent, base.accent),
            accent_text: colour(&theme.accent_text, base.accent_text),
            light_bg: colour(&theme.light_background, base.light_bg),
            light_text: colour(&theme.light_text, base.light_text),
            dark_bg: colour(&theme.dark_background, base.dark_bg),
            dark_text: colour(&theme.dark_text, base.dark_text),
            radius: theme
                .radius
                .trim()
                .trim_end_matches("px")
                .parse()
                .unwrap_or(base.radius),
            heading_serif: is_serif(&theme.heading_font),
            body_serif: is_serif(&theme.body_font),
        }
    }
}

/// Whether a CSS font stack ends in a serif face.
pub fn is_serif(stack: &str) -> bool {
    let stack = stack.to_ascii_lowercase();
    let last = stack.rsplit(',').next().unwrap_or("").trim();
    last == "serif"
        || (!stack.contains("sans") && (stack.contains("georgia") || stack.contains("times")))
}

/// How light a colour is, from 0 (black) to 1 (white).
pub fn luminance(colour: Color32) -> f32 {
    (0.2126 * colour.r() as f32 + 0.7152 * colour.g() as f32 + 0.0722 * colour.b() as f32) / 255.0
}

/// `a` with `amount` of `b` mixed in.
pub fn mix(a: Color32, b: Color32, amount: f32) -> Color32 {
    let channel = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * amount).round() as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

/// The palette the canvas draws with. It is set at the start of a frame from
/// the open project; drawing happens on one thread.
pub mod site {
    use super::SitePal;
    use eframe::egui::Color32;
    use std::cell::Cell;

    thread_local! {
        static CURRENT: Cell<SitePal> = const { Cell::new(SitePal::DEFAULT) };
    }

    pub fn set(pal: SitePal) {
        CURRENT.with(|current| current.set(pal));
    }

    pub fn pal() -> SitePal {
        CURRENT.with(Cell::get)
    }

    pub fn bg() -> Color32 {
        pal().bg
    }
    pub fn text() -> Color32 {
        pal().text
    }
    pub fn muted() -> Color32 {
        pal().muted
    }
    pub fn surface() -> Color32 {
        pal().surface
    }
    pub fn border() -> Color32 {
        pal().border
    }
    pub fn accent() -> Color32 {
        pal().accent
    }
    pub fn dark_bg() -> Color32 {
        pal().dark_bg
    }
}

const SEMIBOLD: &str = "semibold";
const SITE: &str = "site";
const SITE_BOLD: &str = "site-bold";
const SITE_SERIF: &str = "site-serif";
const SITE_SERIF_BOLD: &str = "site-serif-bold";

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
pub fn site_font(size: f32, bold: bool, serif: bool) -> FontId {
    let family = match (serif, bold) {
        (false, false) => SITE,
        (false, true) => SITE_BOLD,
        (true, false) => SITE_SERIF,
        (true, true) => SITE_SERIF_BOLD,
    };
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
    let serif = system_font(&[
        "georgia.ttf",
        "DejaVuSerif.ttf",
        "LiberationSerif-Regular.ttf",
        "Georgia.ttf",
    ]);
    let serif_bold = system_font(&[
        "georgiab.ttf",
        "DejaVuSerif-Bold.ttf",
        "LiberationSerif-Bold.ttf",
        "Georgia Bold.ttf",
    ]);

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
    let serif_chain = add("system-serif", serif);
    let serif_bold_chain = add("system-serif-bold", serif_bold);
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
    fonts
        .families
        .insert(FontFamily::Name(SITE_SERIF.into()), serif_chain);
    fonts
        .families
        .insert(FontFamily::Name(SITE_SERIF_BOLD.into()), serif_bold_chain);
    fonts.families.insert(FontFamily::Proportional, site_chain);
    ctx.set_fonts(fonts);

    apply_visuals(ctx);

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

/// The colours of egui's own widgets, from the current palette.
fn apply_visuals(ctx: &egui::Context) {
    let p: &Pal = &PAL;
    let mut visuals = match mode() {
        Mode::Dark => egui::Visuals::dark(),
        Mode::Light => egui::Visuals::light(),
    };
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chrome_has_a_dark_and_a_light_palette() {
        // Both palettes keep text readable on their panels.
        for pal in [&DARK, &LIGHT] {
            let contrast = (luminance(pal.text) - luminance(pal.panel)).abs();
            assert!(contrast > 0.6, "text on panel");
            let on_accent = (luminance(pal.accent_text) - luminance(pal.accent)).abs();
            assert!(on_accent > 0.4, "text on the accent");
        }
        assert!(luminance(DARK.panel) < 0.2 && luminance(LIGHT.panel) > 0.9);
        // The mark is one colour, taken from the blue of the file.
        assert_eq!(ICON_SVG.matches(ICON_BLUE).count(), 1);
        assert!(window_icon().is_some_and(|icon| icon.width == 256 && icon.height == 256));
    }

    #[test]
    fn colours_parse_and_print() {
        assert_eq!(parse_color("#fff"), Some(Color32::WHITE));
        assert_eq!(parse_color(" #1d4ed8 "), Some(SitePal::DEFAULT.accent));
        assert_eq!(parse_color("black"), Some(Color32::BLACK));
        assert_eq!(parse_color("#12"), None);
        assert_eq!(parse_color("#čč"), None);
        assert_eq!(parse_color("rgb(1,2,3)"), None);
    }

    #[test]
    fn a_site_palette_follows_its_branding() {
        let mut theme = tables_core::Theme::default();
        assert_eq!(SitePal::of(&theme), SitePal::DEFAULT);
        theme.background = "#0e0e12".into();
        theme.text = "#ffffff".into();
        theme.accent = "#0074e0".into();
        theme.heading_font = "\"Cormorant Garamond\", Georgia, serif".into();
        theme.body_font = "Figtree, system-ui, sans-serif".into();
        theme.radius = "0".into();
        let pal = SitePal::of(&theme);
        assert_eq!(pal.bg, Color32::from_rgb(0x0e, 0x0e, 0x12));
        assert_eq!(pal.accent, Color32::from_rgb(0x00, 0x74, 0xe0));
        assert!(
            luminance(pal.surface) < 0.2,
            "cards stay dark on a dark page"
        );
        assert!(luminance(pal.muted) > 0.5, "secondary text stays readable");
        assert!(pal.heading_serif && !pal.body_serif);
        assert_eq!(pal.radius, 0.0);
        assert_eq!(to_hex(SitePal::DEFAULT.accent), "#1d4ed8");
    }
}
