//! Checking a drawing the model wrote before it becomes a file of the site.
//!
//! The assistant can make pictures, but only as SVG: shapes and text written
//! out as markup. An SVG can also carry scripts and fetch things from other
//! places, and it ends up on a public website, so a drawing is accepted only
//! when it is well-formed, built from drawing elements alone, and refers to
//! nothing outside itself. Anything else is refused with a reason the model
//! can act on.

use roxmltree::{Document, Node};

/// The most a drawing may weigh. Icons and illustrations are far below it.
pub const MAX_BYTES: usize = 200 * 1024;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// The elements a drawing may be made of. Filter primitives (`fe…`) are
/// allowed as a group.
const ELEMENTS: &[&str] = &[
    "svg",
    "g",
    "defs",
    "title",
    "desc",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "tspan",
    "textPath",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "pattern",
    "symbol",
    "use",
    "marker",
    "filter",
    "style",
];

fn allowed(name: &str) -> bool {
    ELEMENTS.contains(&name)
        || (name.starts_with("fe") && name != "feImage" && name.len() > 2)
        || matches!(name, "animate" | "animateTransform" | "animateMotion")
}

/// Whether a value reaches outside the drawing: a script address, or a
/// `url(...)` that is not a reference to something in the same file.
fn reaches_out(value: &str) -> bool {
    let compact: String = value
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.contains("javascript:")
        || compact.contains("@import")
        || compact.contains("expression(")
    {
        return true;
    }
    compact.match_indices("url(").any(|(at, _)| {
        let target = compact[at + 4..].trim_start_matches(['"', '\'']);
        !target.starts_with('#')
    })
}

fn check(node: Node) -> Result<(), String> {
    let name = node.tag_name().name();
    if node
        .tag_name()
        .namespace()
        .is_some_and(|ns| ns != SVG_NAMESPACE)
        || !allowed(name)
    {
        return Err(format!(
            "The element <{name}> is not allowed in a drawing. Use shapes, paths, text and gradients only: no scripts, no embedded pictures, no HTML."
        ));
    }
    for attribute in node.attributes() {
        let key = attribute.name().to_ascii_lowercase();
        let value = attribute.value();
        if key.starts_with("on") {
            return Err(format!(
                "The attribute {key} on <{name}> is not allowed: a drawing cannot run scripts."
            ));
        }
        if key == "href" || key == "src" {
            if !value.trim().starts_with('#') {
                return Err(format!(
                    "<{name}> points to \"{value}\". A drawing may only refer to its own parts, as in href=\"#id\"."
                ));
            }
        } else if reaches_out(value) {
            return Err(format!(
                "The attribute {key} on <{name}> refers to something outside the drawing, which is not allowed."
            ));
        }
    }
    if name == "style" {
        let css: String = node.children().filter_map(|child| child.text()).collect();
        if reaches_out(&css) {
            return Err(
                "The <style> of the drawing loads something from outside, which is not allowed."
                    .to_string(),
            );
        }
    }
    for child in node.children().filter(Node::is_element) {
        check(child)?;
    }
    Ok(())
}

/// Checks a drawing and returns it ready to be stored: trimmed, and with the
/// SVG namespace on its root so that it shows as a picture on a page.
pub fn clean(source: &str) -> Result<String, String> {
    let mut source = source.trim();
    // Models like to wrap what they write in a code fence.
    if let Some(inner) = source.strip_prefix("```") {
        let inner = inner.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        source = inner.strip_suffix("```").unwrap_or(inner).trim();
    }
    if source.is_empty() {
        return Err(
            "The drawing is empty. Give the whole SVG markup in `svg`, from <svg to </svg>.".into(),
        );
    }
    if source.len() > MAX_BYTES {
        return Err(format!(
            "The drawing is {} KB; the most is {} KB. Draw it with fewer, simpler shapes.",
            source.len() / 1024,
            MAX_BYTES / 1024
        ));
    }
    let Some(start) = source.find("<svg") else {
        return Err("This is not SVG: the markup has to start with <svg and end with </svg>. Only SVG drawings can be made; photos cannot.".into());
    };
    let mut text = source[start..].to_string();
    let open_end = text.find('>').unwrap_or(text.len());
    if !text[..open_end].contains("xmlns=") {
        text.insert_str(4, &format!(" xmlns=\"{SVG_NAMESPACE}\""));
    }

    let document = Document::parse(&text).map_err(|error| {
        format!("The SVG is not well-formed ({error}). Close every element and quote every attribute, then send it again.")
    })?;
    let root = document.root_element();
    if root.tag_name().name() != "svg" {
        return Err("The outermost element has to be <svg>.".into());
    }
    let sized = root.attribute("viewBox").is_some()
        || (root.attribute("width").is_some() && root.attribute("height").is_some());
    if !sized {
        return Err(
            "Give the <svg> a viewBox, for example viewBox=\"0 0 200 200\", so the drawing scales."
                .into(),
        );
    }
    check(root)?;
    let draws = root.descendants().any(|node| {
        matches!(
            node.tag_name().name(),
            "path"
                | "rect"
                | "circle"
                | "ellipse"
                | "line"
                | "polyline"
                | "polygon"
                | "text"
                | "use"
        )
    });
    if !draws {
        return Err("The drawing has no shapes in it, so it would show nothing. Add paths, circles, rectangles or text.".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BREAD: &str = r##"<svg viewBox="0 0 200 120">
        <defs><linearGradient id="crust" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stop-color="#e0a458"/><stop offset="1" stop-color="#a8641f"/>
        </linearGradient></defs>
        <path d="M20 90 Q20 30 100 30 Q180 30 180 90 Z" fill="url(#crust)"/>
        <line x1="70" y1="45" x2="85" y2="70" stroke="#fff" stroke-width="4"/>
        <style>path { stroke: #7a4512; }</style>
    </svg>"##;

    #[test]
    fn a_plain_drawing_is_taken_and_given_its_namespace() {
        let cleaned = clean(BREAD).unwrap();
        assert!(cleaned.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox"));
        assert_eq!(clean(&cleaned).unwrap(), cleaned);
        let fenced = format!("```svg\n{BREAD}\n```");
        assert_eq!(clean(&fenced).unwrap(), cleaned);
        let with_prolog = format!("<?xml version=\"1.0\"?>\n{BREAD}");
        assert_eq!(clean(&with_prolog).unwrap(), cleaned);
    }

    #[test]
    fn what_could_run_or_fetch_is_refused() {
        let refused = [
            r#"<svg viewBox="0 0 1 1"><script>alert(1)</script><rect/></svg>"#,
            r#"<svg viewBox="0 0 1 1" onload="alert(1)"><rect/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><rect onclick="x()"/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><a href="javascript:alert(1)"><rect/></a></svg>"#,
            r#"<svg viewBox="0 0 1 1"><image href="https://example.com/a.png"/><rect/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><use href="https://example.com/a.svg#x"/></svg>"#,
            r#"<svg viewBox="0 0 1 1" xmlns:xlink="http://www.w3.org/1999/xlink"><use xlink:href="other.svg#x"/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><foreignObject><div/></foreignObject><rect/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><rect fill="url(https://example.com/p.svg#g)"/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><rect style="background: u r l ( 'http://x' )"/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><style>@import "http://x/a.css";</style><rect/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><style>rect { fill: url(http://x/a.svg#p) }</style><rect/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><filter id="f"><feImage href="http://x/a.png"/></filter><rect/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><set attributeName="href" to="javascript:x"/><rect/></svg>"#,
            r#"<!DOCTYPE svg [<!ENTITY x "y">]><svg viewBox="0 0 1 1"><text>&x;</text></svg>"#,
        ];
        for source in refused {
            assert!(clean(source).is_err(), "{source}");
        }
    }

    #[test]
    fn what_is_not_a_usable_drawing_is_refused_with_a_reason() {
        let cases = [
            ("", "empty"),
            ("a loaf of bread, golden", "not SVG"),
            (r#"<svg viewBox="0 0 1 1"><rect></svg>"#, "not well-formed"),
            (r#"<svg><rect/></svg>"#, "viewBox"),
            (r#"<svg viewBox="0 0 1 1"><g/></svg>"#, "no shapes"),
        ];
        for (source, reason) in cases {
            let error = clean(source).unwrap_err();
            assert!(error.contains(reason), "{source}: {error}");
        }
        let huge = format!(
            r#"<svg viewBox="0 0 1 1"><path d="{}"/></svg>"#,
            "M0 0 ".repeat(MAX_BYTES / 4)
        );
        assert!(clean(&huge).unwrap_err().contains("KB"));
    }

    #[test]
    fn references_inside_the_drawing_are_fine() {
        let source = r##"<svg viewBox="0 0 10 10" xmlns:xlink="http://www.w3.org/1999/xlink">
            <defs><circle id="dot" r="1"/><clipPath id="c"><rect width="5" height="5"/></clipPath></defs>
            <use href="#dot" x="2" y="2"/><use xlink:href="#dot" x="4" y="4"/>
            <rect width="10" height="10" clip-path="url(#c)" style="fill: url('#g')"/>
        </svg>"##;
        clean(source).unwrap();
    }
}
