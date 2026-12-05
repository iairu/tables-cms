//! What each section kind is made of.
//!
//! The editor draws its forms from these descriptions, so a section kind is
//! defined in two places only: its renderer in [`crate::sections`] and its
//! schema here. A test keeps the two lists in step.

use serde::Serialize;
use serde_json::{json, Map, Value};

/// How a field is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    /// One line of text.
    Text,
    /// Text that may hold HTML: paragraphs, emphasis, links.
    RichText,
    /// Raw HTML, written out as it is.
    Code,
    /// A link target.
    Url,
    /// The address of an image or video, usually an upload.
    Media,
    /// A CSS colour.
    Color,
    Number,
    Bool,
    /// One of `options`.
    Select,
    /// A list of items, each made of `item` fields.
    List,
}

/// One field of a section, or of an item in a list field.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    #[serde(rename = "type")]
    pub field_type: FieldType,
    /// For a select: value and label of each choice.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<(&'static str, &'static str)>,
    /// For a list: the fields of one item.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub item: Vec<Field>,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub hint: &'static str,
}

fn field(key: &'static str, label: &'static str, field_type: FieldType) -> Field {
    Field {
        key,
        label,
        field_type,
        options: Vec::new(),
        item: Vec::new(),
        hint: "",
    }
}

impl Field {
    fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }
}

fn text(key: &'static str, label: &'static str) -> Field {
    field(key, label, FieldType::Text)
}

fn rich(key: &'static str, label: &'static str) -> Field {
    field(key, label, FieldType::RichText)
}

fn media(key: &'static str, label: &'static str) -> Field {
    field(key, label, FieldType::Media)
}

fn number(key: &'static str, label: &'static str) -> Field {
    field(key, label, FieldType::Number)
}

fn flag(key: &'static str, label: &'static str) -> Field {
    field(key, label, FieldType::Bool)
}

fn color(key: &'static str, label: &'static str) -> Field {
    field(key, label, FieldType::Color)
}

fn select(
    key: &'static str,
    label: &'static str,
    options: &[(&'static str, &'static str)],
) -> Field {
    Field {
        options: options.to_vec(),
        ..field(key, label, FieldType::Select)
    }
}

fn list(key: &'static str, label: &'static str, item: Vec<Field>) -> Field {
    Field {
        item,
        ..field(key, label, FieldType::List)
    }
}

fn buttons(key: &'static str, label: &'static str) -> Field {
    list(
        key,
        label,
        vec![
            text("title", "Label"),
            field("link", "Link", FieldType::Url),
            flag("showAsButton", "Show as a button"),
            flag("openAsPopup", "Open in a new tab"),
            text("icon", "Icon").hint("A character or emoji shown before the label."),
        ],
    )
}

/// The colours of a section, from the site's branding.
fn tone() -> Field {
    select(
        "tone",
        "Colours",
        &[
            ("", "As the page"),
            ("soft", "Soft"),
            ("light", "Light"),
            ("dark", "Dark"),
            ("accent", "Accent"),
        ],
    )
    .hint("The colours themselves are set once for the site, under Site settings.")
}

fn columns() -> Field {
    select(
        "columns",
        "Columns",
        &[("3", "Three"), ("2", "Two"), ("4", "Four")],
    )
}

/// Whether the section shows the way back to the home page.
fn breadcrumbs() -> Field {
    flag("breadcrumbs", "Show breadcrumbs")
        .hint("The way back: Home, the pages this one sits under, and this page.")
}

/// A section kind as the editor sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KindSchema {
    pub kind: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub fields: Vec<Field>,
    /// The content a newly added section starts with, so it is visible in
    /// the preview straight away.
    pub starter: Map<String, Value>,
    /// How many times the kind is used across the sites this software was
    /// shaped by. The editor offers the most used kinds first.
    pub uses: u16,
}

/// Uses of each kind on strukshow.com, lubastrukova.sk and iairu.com,
/// counted once per page layout.
const USES: &[(&str, u16)] = &[
    ("Split", 6),
    ("Cards", 6),
    ("Gallery", 3),
    ("TitleSlide", 2),
    ("RichText", 2),
    ("Contact", 2),
    ("Video", 2),
    ("Doc", 2),
    ("Links", 1),
    ("Cta", 1),
    ("Quote", 1),
    ("Ranking", 1),
    ("References", 1),
    ("Reviews", 1),
    ("Slideshow", 1),
    ("Facts", 1),
    ("Finder", 1),
    ("SiteMap", 1),
];

fn kind(
    kind: &'static str,
    label: &'static str,
    description: &'static str,
    fields: Vec<Field>,
    starter: Value,
) -> KindSchema {
    let starter = starter.as_object().cloned().unwrap_or_default();
    let uses = USES
        .iter()
        .find(|(name, _)| *name == kind)
        .map_or(0, |(_, uses)| *uses);
    KindSchema {
        kind,
        label,
        description,
        fields,
        starter,
        uses,
    }
}

/// The schema of every section kind, in the order the editor offers them:
/// the most used first.
pub fn schemas() -> Vec<KindSchema> {
    let mut all = written();
    all.sort_by_key(|schema| std::cmp::Reverse(schema.uses));
    all
}

fn written() -> Vec<KindSchema> {
    vec![
        kind(
            "TitleSlide",
            "Title",
            "A large heading with text, buttons and a background image or video.",
            vec![
                rich("heading", "Heading"),
                rich("text", "Text"),
                buttons("buttons", "Buttons"),
                select(
                    "alignment",
                    "Alignment",
                    &[("left", "Left"), ("center", "Centre"), ("right", "Right")],
                ),
                select(
                    "headingSize",
                    "Heading size",
                    &[("normal", "Normal"), ("big", "Big")],
                ),
                media("backgroundImage", "Image"),
                media("mobileBackgroundImage", "Image on phones"),
                flag("scaleImageToWholeBackground", "Image fills the background"),
                media("backgroundVideo", "Background video"),
                number("videoOpacity", "Video opacity (0 to 100)"),
                color("backgroundColor", "Background colour"),
                media("backgroundTexture", "Background texture"),
                number("minimalHeight", "Minimum height (% of the screen)"),
                breadcrumbs(),
                tone(),
            ],
            json!({"heading": "New heading", "text": "<p>A sentence that says what this page is about.</p>"}),
        ),
        kind(
            "RichText",
            "Text",
            "A heading and running text.",
            vec![rich("heading", "Heading"), rich("text", "Text"), tone()],
            json!({"heading": "New section", "text": "<p>Write here.</p>"}),
        ),
        kind(
            "Split",
            "Picture and text",
            "A picture beside a heading, text and buttons.",
            vec![
                text("eyebrow", "Small line above the heading"),
                rich("heading", "Heading"),
                rich("text", "Text"),
                buttons("buttons", "Buttons"),
                rich("note", "Note under the buttons"),
                media("image", "Picture"),
                text("alt", "Alternative text")
                    .hint("What the picture shows, for screen readers and search engines."),
                select(
                    "imageSide",
                    "Picture on the",
                    &[("right", "Right"), ("left", "Left")],
                ),
                select(
                    "imageShape",
                    "Picture shape",
                    &[
                        ("", "As it is"),
                        ("square", "Square"),
                        ("portrait", "Portrait"),
                        ("wide", "Wide"),
                    ],
                ),
                breadcrumbs(),
                tone(),
            ],
            json!({"heading": "About us", "text": "<p>Say who you are and what you do.</p>"}),
        ),
        kind(
            "Cards",
            "Cards",
            "A grid of cards with a picture, a heading, text and a link: services, programmes, articles.",
            vec![
                rich("heading", "Heading"),
                rich("text", "Introduction"),
                list(
                    "cards",
                    "Cards",
                    vec![
                        media("image", "Picture"),
                        text("alt", "Alternative text"),
                        rich("heading", "Heading"),
                        rich("text", "Text"),
                        text("meta", "Bottom line").hint("A price, a duration, a date."),
                        field("link", "Link", FieldType::Url)
                            .hint("With a link, the whole card can be clicked."),
                    ],
                ),
                columns(),
                buttons("buttons", "Buttons under the cards"),
                tone(),
            ],
            json!({"heading": "What we offer", "cards": [
                {"heading": "First", "text": "<p>What it is.</p>"},
                {"heading": "Second", "text": "<p>What it is.</p>"},
                {"heading": "Third", "text": "<p>What it is.</p>"}]}),
        ),
        kind(
            "Quote",
            "Quote",
            "One sentence, set large.",
            vec![rich("text", "Quote"), text("author", "Who said it"), tone()],
            json!({"text": "A sentence worth remembering."}),
        ),
        kind(
            "Gallery",
            "Gallery",
            "Pictures in a grid, or in a row that scrolls sideways.",
            vec![
                rich("heading", "Heading"),
                list(
                    "images",
                    "Pictures",
                    vec![
                        media("src", "Picture"),
                        text("alt", "Alternative text"),
                        text("caption", "Caption"),
                    ],
                ),
                select(
                    "layout",
                    "Layout",
                    &[("", "Grid"), ("carousel", "A row that scrolls")],
                ),
                columns(),
                tone(),
            ],
            json!({"images": []}),
        ),
        kind(
            "Contact",
            "Contact",
            "How to get in touch: a few words, a button, and addresses that can be clicked.",
            vec![
                rich("heading", "Heading"),
                rich("text", "Text"),
                buttons("buttons", "Buttons"),
                list(
                    "items",
                    "Addresses",
                    vec![
                        text("label", "Label"),
                        text("value", "Address"),
                        field("link", "Link", FieldType::Url)
                            .hint("mailto:name@example.com or tel:+421900000000"),
                        text("action", "Words of the link").hint("Such as Send an e-mail."),
                    ],
                ),
                tone(),
            ],
            json!({"heading": "Contact", "text": "<p>Write or call.</p>", "items": [
                {"label": "E-mail", "value": "name@example.com", "link": "mailto:name@example.com"}]}),
        ),
        kind(
            "Links",
            "Link strip",
            "A row of links to other places: media, profiles, shops.",
            vec![
                text("heading", "Title"),
                list(
                    "links",
                    "Links",
                    vec![
                        text("label", "Label"),
                        field("link", "Link", FieldType::Url),
                        media("icon", "Icon"),
                        flag("openAsPopup", "Open in a new tab"),
                    ],
                ),
                tone(),
            ],
            json!({"links": [{"label": "A place elsewhere", "link": "https://example.com"}]}),
        ),
        kind(
            "Cta",
            "Call to action",
            "A heading, a line of text and a button, centred.",
            vec![
                rich("heading", "Heading"),
                rich("text", "Text"),
                buttons("buttons", "Buttons"),
                tone(),
            ],
            json!({"heading": "Ready when you are", "buttons": [
                {"title": "Get in touch", "link": "#", "showAsButton": true}]}),
        ),
        kind(
            "Facts",
            "Tag columns",
            "Columns of facts about what the page shows, each a label with tags under it.",
            vec![
                rich("heading", "Heading"),
                list(
                    "columns",
                    "Columns",
                    vec![
                        text("label", "Label"),
                        text("tags", "Tags").hint("Separated by commas."),
                        field("link", "Tags link to", FieldType::Url).hint(
                            "The address of a page with a filtered gallery. Each tag then opens it with that tag chosen.",
                        ),
                        flag("asText", "Show as plain text"),
                    ],
                ),
                tone(),
            ],
            json!({"columns": [
                {"label": "Fields", "tags": "Software, Hardware"},
                {"label": "Tools", "tags": "Rust, Blender"},
                {"label": "Year", "tags": "2026", "asText": true}
            ]}),
        ),
        kind(
            "Finder",
            "Filtered gallery",
            "Cards with a sidebar that searches them and filters them by tag.",
            vec![
                rich("heading", "Heading"),
                rich("text", "Text"),
                list(
                    "items",
                    "Cards",
                    vec![
                        rich("heading", "Heading"),
                        rich("text", "Text"),
                        text("tags", "Tags").hint("Separated by commas. The sidebar filters by these."),
                        media("image", "Picture"),
                        text("alt", "Alternative text"),
                        field("link", "Link", FieldType::Url),
                    ],
                ),
                list(
                    "groups",
                    "Filter groups",
                    vec![
                        text("label", "Label"),
                        text("tags", "Tags in this group").hint("Separated by commas, in the order to show them."),
                        text("hint", "Hint"),
                    ],
                )
                .hint("Tags that are in no group are listed together after the groups."),
                text("searchHint", "Words shown in the empty search box"),
                columns(),
                tone(),
            ],
            json!({"heading": "Projects",
                   "items": [
                       {"heading": "First project", "text": "<p>What it is.</p>", "tags": "Software, Web"},
                       {"heading": "Second project", "text": "<p>What it is.</p>", "tags": "Hardware"},
                       {"heading": "Third project", "text": "<p>What it is.</p>", "tags": "Software, Hardware"}
                   ],
                   "groups": [{"label": "Field", "tags": "Software, Hardware"}]}),
        ),
        kind(
            "Doc",
            "Documentation",
            "A long text written in Markdown, with a list of its headings beside it.",
            vec![
                field("markdown", "Text (Markdown)", FieldType::Code)
                    .hint("Headings written with ## and ### appear in the list beside the text."),
                flag("hideContents", "Hide the list of headings"),
                flag("sidebar", "List the neighbouring pages on the left")
                    .hint("The pages that sit under the same page as this one."),
                flag("pager", "Links to the previous and next page"),
                breadcrumbs(),
                tone(),
            ],
            json!({"markdown": "# A guide\n\nWhat this page explains.\n\n## First step\n\nText of the first step.\n\n## Second step\n\nText of the second step.\n"}),
        ),
        kind(
            "SiteMap",
            "Site map",
            "Every page of the site as a list of links, kept up to date by itself.",
            vec![
                rich("heading", "Heading"),
                flag("includeBlog", "List the blog articles too"),
                tone(),
            ],
            json!({"heading": "Site map", "includeBlog": true}),
        ),
        kind(
            "Image",
            "Image",
            "One image with an optional caption.",
            vec![
                media("src", "Image"),
                text("alt", "Alternative text")
                    .hint("What the image shows, for screen readers and search engines."),
                rich("caption", "Caption"),
                tone(),
            ],
            json!({}),
        ),
        kind(
            "Slide",
            "Two halves",
            "Two columns side by side, each with text or a background image.",
            vec![
                rich("leftHeading", "Left heading"),
                rich("leftText", "Left text"),
                buttons("leftButtons", "Left buttons"),
                color("leftBackgroundColor", "Left background colour"),
                media("leftBackgroundImage", "Left background image"),
                flag("fitLeftBackground", "Show the whole left image"),
                flag("leftDarkTheme", "Left dark theme"),
                number("minimalLeftHeight", "Left minimum height (% of the screen)"),
                flag("hideLeftOnMobile", "Hide the left half on phones"),
                rich("rightHeading", "Right heading"),
                rich("rightText", "Right text"),
                buttons("rightButtons", "Right buttons"),
                color("rightBackgroundColor", "Right background colour"),
                media("rightBackgroundImage", "Right background image"),
                flag("fitRightBackground", "Show the whole right image"),
                flag("rightDarkTheme", "Right dark theme"),
                number(
                    "minimalRightHeight",
                    "Right minimum height (% of the screen)",
                ),
                flag("hideRightOnMobile", "Hide the right half on phones"),
                flag("largerSlide", "Taller"),
                flag("switchOrderOnMobile", "Right half first on phones"),
            ],
            json!({"leftHeading": "Left heading", "leftText": "<p>Text on the left.</p>",
                   "rightHeading": "Right heading", "rightText": "<p>Text on the right.</p>"}),
        ),
        kind(
            "Boxes",
            "Boxes",
            "A row of boxes, each with a heading, an icon and text.",
            vec![
                list(
                    "boxes",
                    "Boxes",
                    vec![
                        rich("heading", "Heading"),
                        rich("subheading", "Subheading"),
                        media("icon", "Icon"),
                        rich("text", "Text"),
                        rich("lowerCornerText", "Corner note"),
                        number("horizontalAdjustment", "Shift right (px)"),
                        number("verticalAdjustment", "Shift down (px)"),
                    ],
                ),
                media("backgroundImage", "Background image"),
                tone(),
            ],
            json!({"boxes": [{"heading": "First", "text": "Text"}, {"heading": "Second", "text": "Text"},
                             {"heading": "Third", "text": "Text"}]}),
        ),
        kind(
            "Infobar",
            "Info bar",
            "A slim bar with a logo or icon, a line of text and buttons.",
            vec![
                media("logo", "Logo"),
                text("alternativeIcon", "Icon class")
                    .hint("Used when there is no logo, for an icon font the site loads."),
                rich("text", "Text"),
                buttons("buttons", "Buttons"),
                tone(),
            ],
            json!({"text": "A short announcement."}),
        ),
        kind(
            "Ranking",
            "Numbers",
            "A row of large numbers with captions.",
            vec![
                list(
                    "ranks",
                    "Numbers",
                    vec![rich("heading", "Number"), rich("subheading", "Caption")],
                ),
                media("backgroundImage", "Background image"),
                tone(),
            ],
            json!({"ranks": [{"heading": "10", "subheading": "years"}, {"heading": "250", "subheading": "projects"}]}),
        ),
        kind(
            "Reviews",
            "Reviews",
            "Quotes from customers, shown one at a time.",
            vec![
                list(
                    "reviews",
                    "Reviews",
                    vec![
                        rich("text", "Quote"),
                        text("author", "Author"),
                        number("stars", "Stars (1 to 5)"),
                    ],
                ),
                tone(),
            ],
            json!({"reviews": [{"text": "A kind word from a customer.", "author": "Name", "stars": 5}]}),
        ),
        kind(
            "Slideshow",
            "Slideshow",
            "Large images with a heading and text, shown one at a time.",
            vec![
                list(
                    "slides",
                    "Slides",
                    vec![
                        media("backgroundImage", "Image"),
                        rich("heading", "Heading"),
                        rich("text", "Text"),
                    ],
                ),
                number("minHeight", "Minimum height (% of the screen)"),
                number("maxHeight", "Maximum height (% of the screen)"),
            ],
            json!({"slides": [{"heading": "First slide"}]}),
        ),
        kind(
            "References",
            "Logo strip",
            "A moving strip of logos: clients, partners, press.",
            vec![
                list(
                    "images",
                    "Logos",
                    vec![
                        media("imageUrl", "Logo"),
                        text("altText", "Alternative text").hint("The name the logo stands for."),
                        number("width", "Width (px)"),
                        number("height", "Height (px)"),
                    ],
                ),
                tone(),
            ],
            json!({"images": []}),
        ),
        kind(
            "Video",
            "Video",
            "A YouTube video or a video file.",
            vec![
                field("youtubeUrl", "YouTube link", FieldType::Url),
                media("localVideo", "Video file"),
                text("videoTitle", "Title").hint("Read out by screen readers."),
                select(
                    "specialTheme",
                    "Layout",
                    &[
                        ("", "Standard"),
                        ("fullwidth", "Full width"),
                        ("embedded", "Embedded, with a margin"),
                        ("iphone", "Portrait, phone-shaped"),
                        ("autoplay", "Plays by itself, muted"),
                        ("fullwidth autoplay", "Full width, plays by itself"),
                    ],
                ),
                number("videoOpacity", "Opacity (0 to 100)"),
            ],
            json!({}),
        ),
        kind(
            "Flies",
            "Floating images",
            "Decorative images that float over the section below.",
            vec![
                list(
                    "flies",
                    "Images",
                    vec![
                        media("backgroundImage", "Image"),
                        number("marginFromTop", "From the top (%)"),
                        number("marginFromEdge", "From the side (%)"),
                        flag("stickToRightSide", "Measure from the right"),
                        number("rotation", "Rotation (degrees)"),
                        number("scalingFactor", "Scale (1 is full size)"),
                        number("transparency", "Opacity (0 to 100)"),
                        flag("showOnMobile", "Show on phones"),
                    ],
                ),
                flag("hideOverflow", "Cut off at the section edge"),
                select(
                    "blendMode",
                    "Blend mode",
                    &[
                        ("", "Normal"),
                        ("multiply", "Multiply"),
                        ("screen", "Screen"),
                        ("overlay", "Overlay"),
                        ("darken", "Darken"),
                        ("lighten", "Lighten"),
                    ],
                ),
            ],
            json!({"flies": []}),
        ),
        kind(
            "Html",
            "HTML",
            "Your own HTML, written out as it is.",
            vec![field("html", "HTML", FieldType::Code)],
            json!({"html": "<section class=\"rich-text\"><div class=\"prose\"><p>Custom HTML.</p></div></section>"}),
        ),
    ]
}

/// The schema of one kind.
pub fn schema_of(kind: &str) -> Option<KindSchema> {
    schemas().into_iter().find(|schema| schema.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sections::KINDS;
    use std::collections::BTreeSet;

    #[test]
    fn every_rendered_kind_has_a_schema_and_the_other_way_round() {
        let rendered: BTreeSet<&str> = KINDS.iter().copied().collect();
        let described: BTreeSet<&str> = schemas().iter().map(|s| s.kind).collect();
        assert_eq!(rendered, described);
        assert_eq!(
            schemas().len(),
            described.len(),
            "no kind is described twice"
        );
    }

    #[test]
    fn the_most_used_kinds_come_first() {
        let all = schemas();
        assert!(all.windows(2).all(|pair| pair[0].uses >= pair[1].uses));
        assert_eq!(all[0].kind, "Split");
        for (name, _) in USES {
            assert!(KINDS.contains(name), "{name} is not a kind");
        }
    }

    #[test]
    fn fields_are_well_formed() {
        fn check(fields: &[Field], path: &str) {
            let mut keys = BTreeSet::new();
            for field in fields {
                assert!(
                    keys.insert(field.key),
                    "{path}: {} appears twice",
                    field.key
                );
                assert!(!field.label.is_empty(), "{path}.{}", field.key);
                assert_eq!(
                    field.field_type == FieldType::Select,
                    !field.options.is_empty(),
                    "{path}.{}",
                    field.key
                );
                assert_eq!(
                    field.field_type == FieldType::List,
                    !field.item.is_empty(),
                    "{path}.{}",
                    field.key
                );
                check(&field.item, &format!("{path}.{}", field.key));
            }
        }
        for schema in schemas() {
            assert!(!schema.fields.is_empty(), "{}", schema.kind);
            check(&schema.fields, schema.kind);
            for key in schema.starter.keys() {
                assert!(
                    schema.fields.iter().any(|f| f.key == key),
                    "{}: starter key {key}",
                    schema.kind
                );
            }
        }
    }

    #[test]
    fn schemas_serialise_for_the_editor() {
        let value = serde_json::to_value(schema_of("Video").unwrap()).unwrap();
        assert_eq!(value["label"], "Video");
        assert_eq!(value["uses"], 2);
        assert_eq!(value["fields"][0]["type"], "url");
        assert_eq!(
            value["fields"][3]["options"][1],
            serde_json::json!(["fullwidth", "Full width"])
        );
        assert!(value["fields"][0].get("item").is_none());
    }
}
