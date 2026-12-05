//! Site text on the canvas.
//!
//! Section fields hold HTML. Most of it is plain: a heading, or a few
//! paragraphs without markup. That kind is edited in place as plain text and
//! written back in the shape it had. The rest (emphasis, links, lists) is
//! drawn with its formatting and edited as HTML in the inspector.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Align, Color32, Stroke};

use crate::theme::site_font;

/// How a plain field was written, so an edit keeps the shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Text with no markup; line breaks are `<br>`.
    Bare,
    /// One `<p>` per line.
    Paragraphs,
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = [
            ("&amp;", "&"),
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&#39;", "'"),
            ("&apos;", "'"),
            ("&nbsp;", "\u{a0}"),
        ];
        match known.iter().find(|(entity, _)| rest.starts_with(entity)) {
            Some((entity, plain)) => {
                out.push_str(plain);
                rest = &rest[entity.len()..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn encode_entities(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Text with nothing but `<br>` in it, as plain text.
fn bare(html: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let tag = ["<br>", "<br/>", "<br />"].iter().find(|tag| {
            rest.get(..tag.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(tag))
        })?;
        out.push('\n');
        rest = &rest[tag.len()..];
    }
    out.push_str(rest);
    Some(decode_entities(&out))
}

/// The plain text of a field and the shape to write it back in, when the
/// field holds no formatting.
pub fn as_plain(html: &str) -> Option<(String, Shape)> {
    let trimmed = html.trim();
    if !trimmed.starts_with("<p>") {
        return bare(html).map(|text| (text, Shape::Bare));
    }
    let mut lines = Vec::new();
    let mut rest = trimmed;
    while !rest.is_empty() {
        let inner = rest.strip_prefix("<p>")?;
        let end = inner.find("</p>")?;
        lines.push(bare(&inner[..end])?);
        rest = inner[end + 4..].trim_start();
    }
    Some((lines.join("\n"), Shape::Paragraphs))
}

/// [`as_plain`] for a field by name: an empty running-text field starts as
/// paragraphs, an empty heading or caption as bare text.
pub fn as_plain_field(key: &str, html: &str) -> Option<(String, Shape)> {
    if html.is_empty() {
        let running = key.ends_with("ext") || key.ends_with("aption");
        return Some((
            String::new(),
            if running {
                Shape::Paragraphs
            } else {
                Shape::Bare
            },
        ));
    }
    as_plain(html)
}

/// Plain text back to the HTML a field stores.
pub fn to_html(text: &str, shape: Shape) -> String {
    match shape {
        Shape::Bare => encode_entities(text).replace('\n', "<br>"),
        Shape::Paragraphs if text.is_empty() => String::new(),
        Shape::Paragraphs => text
            .split('\n')
            .map(|line| format!("<p>{}</p>", encode_entities(line)))
            .collect(),
    }
}

/// How a run of site text is drawn.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub upper: bool,
    pub underline: bool,
    /// Set in the heading face of the site rather than the body face.
    pub is_heading: bool,
    pub color: Color32,
    pub link: Color32,
    pub align: Align,
    pub line_height: f32,
}

impl Style {
    pub fn new(size: f32, color: Color32) -> Self {
        Style {
            size,
            bold: false,
            italic: false,
            upper: false,
            underline: false,
            is_heading: false,
            color,
            link: color,
            align: Align::Min,
            line_height: 1.6,
        }
    }

    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    pub fn upper(mut self) -> Self {
        self.upper = true;
        self
    }

    pub fn heading(mut self) -> Self {
        self.bold = true;
        self.is_heading = true;
        self.line_height = 1.15;
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn link(mut self, link: Color32) -> Self {
        self.link = link;
        self
    }

    fn serif(&self) -> bool {
        let pal = crate::theme::site::pal();
        if self.is_heading {
            pal.heading_serif
        } else {
            pal.body_serif
        }
    }

    fn format(&self, bold: bool, italic: bool, link: bool, scale: f32) -> TextFormat {
        let size = self.size * scale;
        let color = if link { self.link } else { self.color };
        TextFormat {
            font_id: site_font(size, self.bold || bold, self.serif()),
            color,
            italics: self.italic || italic,
            underline: if link || self.underline {
                Stroke::new((size / 14.0).max(1.0), color)
            } else {
                Stroke::NONE
            },
            line_height: Some(size * self.line_height),
            ..Default::default()
        }
    }
}

/// Lays out HTML for the canvas: paragraphs, line breaks, emphasis, links,
/// list items and subheadings. Anything else is dropped, its text kept.
pub fn layout(html: &str, style: &Style, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.halign = style.align;

    let (mut bold, mut italic, mut link) = (0u32, 0u32, 0u32);
    let mut scale = 1.0f32;
    // Whether a block has ended and the next text starts a new one.
    let mut pending_break = false;
    let mut at_line_start = true;
    let mut rest = html;

    let push = |job: &mut LayoutJob, text: &str, format: TextFormat| {
        if !text.is_empty() {
            job.append(text, 0.0, format);
        }
    };

    while !rest.is_empty() {
        let (text, tag, after) = match rest.find('<') {
            Some(at) => match rest[at..].find('>') {
                Some(end) => (&rest[..at], &rest[at + 1..at + end], &rest[at + end + 1..]),
                None => (rest, "", ""),
            },
            None => (rest, "", ""),
        };

        let decoded = decode_entities(text);
        let mut words = decoded.as_str();
        if at_line_start {
            words = words.trim_start_matches([' ', '\n', '\t', '\r']);
        }
        if !words.is_empty() {
            if pending_break && !job.text.is_empty() {
                let gap = style.format(false, false, false, 0.55);
                push(&mut job, "\n\n", gap);
            }
            pending_break = false;
            at_line_start = false;
            let collapsed: String = words.split_whitespace().collect::<Vec<_>>().join(" ");
            let lead = words.starts_with(char::is_whitespace) && !job.text.ends_with(['\n', ' ']);
            let trail = words.ends_with(char::is_whitespace);
            let mut shown = String::new();
            if lead {
                shown.push(' ');
            }
            shown.push_str(&collapsed);
            if trail && !collapsed.is_empty() {
                shown.push(' ');
            }
            if style.upper {
                shown = shown.to_uppercase();
            }
            push(
                &mut job,
                &shown,
                style.format(bold > 0, italic > 0, link > 0, scale),
            );
        }

        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let step = |count: &mut u32| {
            if closing {
                *count = count.saturating_sub(1);
            } else {
                *count += 1;
            }
        };
        match name.as_str() {
            "b" | "strong" => step(&mut bold),
            "i" | "em" => step(&mut italic),
            "a" => step(&mut link),
            "br" => {
                push(&mut job, "\n", style.format(false, false, false, scale));
                at_line_start = true;
            }
            "td" | "th" if closing => {
                push(&mut job, "    ", style.format(false, false, false, scale));
            }
            "p" | "div" | "ul" | "ol" | "blockquote" | "table" | "tr" | "pre" => {
                pending_break = true;
                at_line_start = true;
            }
            "h1" | "h2" | "h3" | "h4" => {
                pending_break = true;
                at_line_start = true;
                step(&mut bold);
                scale = if closing {
                    1.0
                } else if name == "h4" {
                    1.1
                } else {
                    1.3
                };
            }
            "li" if !closing => {
                if !job.text.is_empty() {
                    push(&mut job, "\n", style.format(false, false, false, scale));
                }
                push(&mut job, "•  ", style.format(false, false, false, scale));
                pending_break = false;
                at_line_start = true;
            }
            "li" => {
                pending_break = true;
                at_line_start = true;
            }
            _ => {}
        }
        rest = after;
    }
    job
}

/// A job for text that is drawn as it stands, without reading markup.
pub fn layout_plain(text: &str, style: &Style, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.halign = style.align;
    let shown = if style.upper {
        text.to_uppercase()
    } else {
        text.to_string()
    };
    job.append(&shown, 0.0, style.format(false, false, false, 1.0));
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_fields_round_trip_in_their_shape() {
        for html in [
            "New heading",
            "Tom &amp; Jerry",
            "one<br>two",
            "<p>One.</p>",
            "<p>One.</p><p>Two &lt;3</p>",
            "",
        ] {
            let (text, shape) = as_plain(html).unwrap();
            assert_eq!(to_html(&text, shape), html, "{html}");
        }
        assert_eq!(
            as_plain("<p>a</p>\n<p>b</p>").unwrap(),
            ("a\nb".into(), Shape::Paragraphs)
        );
    }

    #[test]
    fn typing_a_space_at_the_end_is_kept() {
        let (text, shape) = as_plain("<p>Hello</p>").unwrap();
        let html = to_html(&format!("{text} "), shape);
        assert_eq!(as_plain(&html).unwrap().0, "Hello ");
    }

    #[test]
    fn formatted_fields_are_not_plain() {
        assert!(as_plain("<p>Hello <strong>you</strong></p>").is_none());
        assert!(as_plain("a <a href=\"/x\">link</a>").is_none());
        assert!(as_plain("<p>unclosed").is_none());
        assert!(as_plain("<ul><li>x</li></ul>").is_none());
    }

    #[test]
    fn layout_keeps_text_and_marks_formatting() {
        let style = Style::new(16.0, Color32::BLACK);
        let job = layout(
            "<p>Hello <strong>bold</strong> and <a href=\"/x\">a link</a>.</p>\n<p>Second&nbsp;one</p><ul><li>First</li><li>Then</li></ul>",
            &style,
            400.0,
        );
        assert_eq!(
            job.text,
            "Hello bold and a link.\n\nSecond one\n•  First\n•  Then"
        );
        let bold = job
            .sections
            .iter()
            .find(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0] == "bold")
            .unwrap();
        assert_ne!(bold.format.font_id, job.sections[0].format.font_id);
        let link = job
            .sections
            .iter()
            .find(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0] == "a link")
            .unwrap();
        assert_ne!(link.format.underline, Stroke::NONE);
    }

    #[test]
    fn layout_can_shout() {
        let style = Style::new(16.0, Color32::BLACK).upper();
        assert_eq!(
            layout("Čaute <em>svet</em>", &style, 100.0).text,
            "ČAUTE SVET"
        );
        assert_eq!(layout_plain("years", &style, 100.0).text, "YEARS");
    }

    #[test]
    fn broken_markup_does_not_panic() {
        let style = Style::new(16.0, Color32::BLACK);
        for html in [
            "<",
            "a < b",
            "<p",
            "</strong></strong>x",
            "<<>>",
            "&",
            "&amp",
        ] {
            let _ = layout(html, &style, 100.0);
            let _ = as_plain(html);
        }
    }
}
