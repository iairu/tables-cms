//! The project data model.
//!
//! A project is one website: its pages, page groups, blog, settings and the
//! data tables of the optional extensions. Field names on disk are camelCase,
//! as the earlier JavaScript versions wrote them. Keys this version does not
//! know are kept in `extra` maps, so opening and saving a file never loses
//! data.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// Milliseconds since the Unix epoch, as JavaScript's `Date.now()` gives.
pub type Millis = u64;

/// The current time in milliseconds since the Unix epoch.
pub fn now_millis() -> Millis {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as Millis)
        .unwrap_or(0)
}

/// A fresh unique id for a page, section, article or group.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// A whole website project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Project {
    pub pages: Vec<Page>,
    pub page_groups: Vec<PageGroup>,
    pub blog_articles: Vec<BlogArticle>,
    pub settings: Settings,
    /// Extension switches, such as `"blog-extension-enabled": true`.
    pub extensions: BTreeMap<String, Value>,
    /// Access control settings; kept as written until the editor models them.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub acl: Value,
    pub uploads: Vec<Upload>,
    /// Every other top-level key. This is where the extension data tables
    /// live (`catRows`, `inventoryRows`, `movieList` and so on).
    #[serde(flatten)]
    pub tables: BTreeMap<String, Value>,
}

impl Project {
    /// A new project with one empty home page.
    pub fn starter(site_name: &str) -> Self {
        let mut project = Project::default();
        project.settings.site_name = site_name.to_string();
        project.settings.language = "en".to_string();
        project.settings.languages = vec![Language::new("en", "English")];
        project.pages.push(Page::new("Home", "home"));
        project
    }

    /// Whether an extension is switched on. A missing switch counts as
    /// `default`.
    pub fn extension_enabled(&self, key: &str, default: bool) -> bool {
        self.extensions
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    pub fn page(&self, id: &str) -> Option<&Page> {
        self.pages.iter().find(|p| p.id == id)
    }

    pub fn page_mut(&mut self, id: &str) -> Option<&mut Page> {
        self.pages.iter_mut().find(|p| p.id == id)
    }

    pub fn page_by_slug(&self, slug: &str) -> Option<&Page> {
        self.pages.iter().find(|p| p.slug == slug)
    }

    /// The rows of one extension data table; empty when the table is missing.
    pub fn table_rows(&self, key: &str) -> &[Value] {
        self.tables
            .get(key)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Problems that would break the built site: empty or repeated slugs.
    pub fn validate(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut seen = BTreeMap::new();
        for page in &self.pages {
            if page.slug.is_empty() {
                problems.push(format!("page \"{}\" has no slug", page.title));
            } else if let Some(other) = seen.insert(page.slug.as_str(), page.title.as_str()) {
                problems.push(format!(
                    "pages \"{}\" and \"{}\" share the slug \"{}\"",
                    other, page.title, page.slug
                ));
            }
        }
        let mut seen = BTreeMap::new();
        for article in &self.blog_articles {
            if article.slug.is_empty() {
                problems.push(format!("article \"{}\" has no slug", article.title));
            } else if let Some(other) = seen.insert(article.slug.as_str(), article.title.as_str()) {
                problems.push(format!(
                    "articles \"{}\" and \"{}\" share the slug \"{}\"",
                    other, article.title, article.slug
                ));
            }
        }
        problems
    }
}

/// Site-wide settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub site_name: String,
    pub site_description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub site_logo: String,
    /// The public domain, without scheme: `example.com`.
    pub domain: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// The default language code.
    pub language: String,
    /// The languages the site is published in.
    pub languages: Vec<Language>,
    pub header_dark_theme: bool,
    /// The site's colours and fonts.
    #[serde(skip_serializing_if = "Theme::is_default")]
    pub theme: Theme,
    /// Whether the header carries a search box over every page of the site.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub search: bool,
    /// What the footer holds besides the copyright line.
    #[serde(skip_serializing_if = "Footer::is_default")]
    pub footer: Footer,
    /// Everything else: social links, time zone, and keys from older versions.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The footer of every page: a few words about the site and columns of
/// links. Left empty, the footer is the copyright line alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Footer {
    /// A sentence or two beside the logo.
    pub text: String,
    /// An address shown under the text, as a link.
    pub email: String,
    /// Whether the first column lists the pages of the menu.
    pub show_pages: bool,
    pub columns: Vec<FooterColumn>,
    /// A line beside the copyright.
    pub note: String,
}

impl Footer {
    pub fn is_default(&self) -> bool {
        *self == Footer::default()
    }
}

/// One column of links in the footer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FooterColumn {
    pub heading: String,
    pub links: Vec<FooterLink>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FooterLink {
    pub label: String,
    pub link: String,
}

/// The branding of a site: its colours and fonts. Anything left empty keeps
/// the generator's default.
///
/// A page has a background and a text colour of its own; sections can take
/// one of four other tones (soft, light, dark, accent), each a pair of
/// colours from here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Theme {
    pub background: String,
    pub text: String,
    /// Captions, bylines and other secondary text.
    pub muted: String,
    /// The background of soft sections and of cards.
    pub surface: String,
    pub border: String,
    /// Buttons, links and accent sections.
    pub accent: String,
    pub accent_text: String,
    pub light_background: String,
    pub light_text: String,
    pub dark_background: String,
    pub dark_text: String,
    /// CSS font stacks, such as `Georgia, serif`.
    pub heading_font: String,
    pub body_font: String,
    /// How round buttons and cards are, in pixels.
    pub radius: String,
}

impl Theme {
    pub fn is_default(&self) -> bool {
        self == &Theme::default()
    }

    /// The custom properties of the site stylesheet and what this theme
    /// sets them to, for the ones it sets.
    pub fn properties(&self) -> Vec<(&'static str, &str)> {
        [
            ("--color-bg", &self.background),
            ("--color-text", &self.text),
            ("--color-muted", &self.muted),
            ("--color-surface", &self.surface),
            ("--color-border", &self.border),
            ("--color-accent", &self.accent),
            ("--color-accent-text", &self.accent_text),
            ("--color-light-bg", &self.light_background),
            ("--color-light-text", &self.light_text),
            ("--color-dark-bg", &self.dark_background),
            ("--color-dark-text", &self.dark_text),
            ("--font-heading", &self.heading_font),
            ("--font-body", &self.body_font),
        ]
        .into_iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(name, value)| (name, value.trim()))
        .collect()
    }
}

impl Settings {
    /// The default language code, `en` when none is set.
    pub fn default_language(&self) -> &str {
        if self.language.is_empty() {
            "en"
        } else {
            &self.language
        }
    }

    /// The site's address with scheme and no trailing slash, when a domain is
    /// set: `https://example.com`.
    pub fn base_url(&self) -> Option<String> {
        let domain = self.domain.trim().trim_end_matches('/');
        if domain.is_empty() {
            None
        } else if domain.starts_with("http://") || domain.starts_with("https://") {
            Some(domain.to_string())
        } else {
            Some(format!("https://{domain}"))
        }
    }
}

/// One language a site is published in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Language {
    pub code: String,
    pub name: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Language {
    pub fn new(code: &str, name: &str) -> Self {
        Language {
            code: code.to_string(),
            name: name.to_string(),
            extra: Map::new(),
        }
    }
}

/// Search engine and sharing data for a page or an article.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Seo {
    /// The `<title>`; the page title is used when empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The meta description; the site description is used when empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The sharing image (Open Graph).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// Keeps the page out of search engines and the sitemap.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub noindex: bool,
}

impl Seo {
    pub fn is_empty(&self) -> bool {
        self == &Seo::default()
    }
}

/// One page of the site.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    #[serde(deserialize_with = "lenient_string")]
    pub id: String,
    pub title: String,
    pub slug: String,
    /// The page content, top to bottom.
    pub sections: Vec<Section>,
    #[serde(skip_serializing_if = "Seo::is_empty")]
    pub seo: Seo,
    /// The ids of the page groups this page belongs to.
    pub groups: Vec<String>,
    /// The id of the page this one sits under: its address starts with the
    /// parent's, and its breadcrumbs pass through it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub parent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_in_menu: Option<bool>,
    /// Per-language overrides, by language code.
    pub translations: BTreeMap<String, PageTranslation>,
    #[serde(deserialize_with = "lenient_millis")]
    pub created_at: Millis,
    #[serde(deserialize_with = "lenient_millis")]
    pub updated_at: Millis,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Page {
    pub fn new(title: &str, slug: &str) -> Self {
        let now = now_millis();
        Page {
            id: new_id(),
            title: title.to_string(),
            slug: slug.to_string(),
            created_at: now,
            updated_at: now,
            ..Page::default()
        }
    }

    /// Whether the page is listed in the site menu. Pages are listed unless
    /// switched off.
    pub fn in_menu(&self) -> bool {
        self.show_in_menu.unwrap_or(true)
    }

    /// The title in a language, falling back to the page's own.
    pub fn title_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .and_then(|t| t.title.as_deref())
            .filter(|t| !t.is_empty())
            .unwrap_or(&self.title)
    }

    /// The sections in a language, falling back to the page's own.
    pub fn sections_in(&self, lang: &str) -> &[Section] {
        self.translations
            .get(lang)
            .and_then(|t| t.sections.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.sections)
    }
}

/// What a page overrides in one language. Anything left out falls back to the
/// page itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageTranslation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sections: Option<Vec<Section>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seo: Option<Seo>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One block of a page: a title slide, a row of boxes, a video and so on.
///
/// `kind` names the block type and `fields` holds its content. The fields stay
/// a JSON map so that block types can be added (by an import, by an extension)
/// without changing the file format.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    #[serde(deserialize_with = "lenient_string")]
    pub id: String,
    pub kind: String,
    pub fields: Map<String, Value>,
}

impl Section {
    pub fn new(kind: &str) -> Self {
        Section {
            id: new_id(),
            kind: kind.to_string(),
            fields: Map::new(),
        }
    }

    /// A text field; empty when missing or not text.
    pub fn text(&self, key: &str) -> &str {
        self.fields.get(key).and_then(Value::as_str).unwrap_or("")
    }

    /// A switch; off when missing.
    pub fn flag(&self, key: &str) -> bool {
        self.fields
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// A list field; empty when missing.
    pub fn list(&self, key: &str) -> &[Value] {
        self.fields
            .get(key)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

/// A named set of pages, shown together in the menu or the sitemap.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageGroup {
    #[serde(deserialize_with = "lenient_string")]
    pub id: String,
    pub name: String,
    pub slug: String,
    /// The ids of the pages in the group, in order.
    pub pages: Vec<String>,
    pub show_in_menu: bool,
    pub show_in_dropdown: bool,
    pub show_sitemap: bool,
    pub order: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A blog article.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlogArticle {
    #[serde(deserialize_with = "lenient_string")]
    pub id: String,
    pub title: String,
    pub slug: String,
    /// The body, as Markdown.
    pub content: String,
    pub excerpt: String,
    pub author: String,
    pub image: String,
    /// `draft` or `published`.
    pub status: String,
    pub category: String,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Seo::is_empty")]
    pub seo: Seo,
    /// Per-language overrides of the text fields, by language code.
    pub translations: BTreeMap<String, Map<String, Value>>,
    #[serde(deserialize_with = "lenient_millis")]
    pub created_at: Millis,
    #[serde(deserialize_with = "lenient_millis")]
    pub updated_at: Millis,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl BlogArticle {
    pub fn new(title: &str) -> Self {
        let now = now_millis();
        BlogArticle {
            id: new_id(),
            title: title.to_string(),
            slug: crate::slug::slugify(title),
            status: "draft".to_string(),
            created_at: now,
            updated_at: now,
            ..BlogArticle::default()
        }
    }

    pub fn is_published(&self) -> bool {
        self.status == "published"
    }

    /// A text field in a language, falling back to the article's own.
    pub fn text_in<'a>(&'a self, lang: &str, field: &str, own: &'a str) -> &'a str {
        self.translations
            .get(lang)
            .and_then(|t| t.get(field))
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .unwrap_or(own)
    }
}

/// A file uploaded into the project (an image, a PDF, a video).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Upload {
    #[serde(deserialize_with = "lenient_string")]
    pub id: String,
    pub name: String,
    /// Where the file is served from, such as `/uploads/logo.png`.
    pub url: String,
    pub mime_type: String,
    pub size: u64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Reads an id written as text or as a number.
fn lenient_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    })
}

/// Reads a time written as a number of milliseconds or as numeric text.
/// Anything else counts as unknown (zero).
fn lenient_millis<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Millis, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().map(|f| f.max(0.0) as u64))
            .unwrap_or(0),
        Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn starter_project_has_a_home_page() {
        let project = Project::starter("My site");
        assert_eq!(project.settings.site_name, "My site");
        assert_eq!(project.pages.len(), 1);
        assert_eq!(project.pages[0].slug, "home");
        assert!(project.validate().is_empty());
    }

    #[test]
    fn ids_and_times_may_be_numbers_or_text() {
        let page: Page =
            serde_json::from_value(json!({"id": 17, "createdAt": "1700000000000", "updatedAt": 5}))
                .unwrap();
        assert_eq!(page.id, "17");
        assert_eq!(page.created_at, 1_700_000_000_000);
        assert_eq!(page.updated_at, 5);
    }

    #[test]
    fn unknown_keys_survive_a_round_trip() {
        let source = json!({
            "pages": [{"id": "1", "title": "A", "slug": "a", "colour": "red"}],
            "settings": {"siteName": "S", "twitterUrl": "https://x.example"},
            "catRows": [{"name": "Tom"}],
            "movieList": []
        });
        let project: Project = serde_json::from_value(source).unwrap();
        assert_eq!(project.pages[0].extra["colour"], "red");
        assert_eq!(project.settings.extra["twitterUrl"], "https://x.example");
        assert_eq!(project.table_rows("catRows").len(), 1);
        let back = serde_json::to_value(&project).unwrap();
        assert_eq!(back["pages"][0]["colour"], "red");
        assert_eq!(back["settings"]["twitterUrl"], "https://x.example");
        assert_eq!(back["catRows"][0]["name"], "Tom");
        assert!(back["movieList"].is_array());
    }

    #[test]
    fn translations_fall_back_to_the_page() {
        let mut page = Page::new("Home", "home");
        page.sections.push(Section::new("TitleSlide"));
        page.translations.insert(
            "sk".into(),
            PageTranslation {
                title: Some("Domov".into()),
                ..Default::default()
            },
        );
        assert_eq!(page.title_in("sk"), "Domov");
        assert_eq!(page.title_in("de"), "Home");
        assert_eq!(page.sections_in("sk").len(), 1);
    }

    #[test]
    fn validation_reports_slug_problems() {
        let mut project = Project::starter("S");
        project.pages.push(Page::new("Other", "home"));
        project.pages.push(Page::new("Blank", ""));
        let problems = project.validate();
        assert_eq!(problems.len(), 2);
        assert!(problems[0].contains("share the slug"));
        assert!(problems[1].contains("has no slug"));
    }

    #[test]
    fn extension_switches() {
        let mut project = Project::default();
        assert!(project.extension_enabled("blog-extension-enabled", true));
        project
            .extensions
            .insert("blog-extension-enabled".into(), json!(false));
        assert!(!project.extension_enabled("blog-extension-enabled", true));
    }

    #[test]
    fn base_url_adds_the_scheme() {
        let mut settings = Settings::default();
        assert_eq!(settings.base_url(), None);
        settings.domain = "example.com/".into();
        assert_eq!(settings.base_url().as_deref(), Some("https://example.com"));
        settings.domain = "http://localhost:8080".into();
        assert_eq!(
            settings.base_url().as_deref(),
            Some("http://localhost:8080")
        );
    }

    #[test]
    fn section_field_helpers() {
        let section: Section = serde_json::from_value(json!({
            "id": "s", "kind": "Boxes",
            "fields": {"heading": "Hi", "darkTheme": true, "boxes": [1, 2]}
        }))
        .unwrap();
        assert_eq!(section.text("heading"), "Hi");
        assert_eq!(section.text("missing"), "");
        assert!(section.flag("darkTheme"));
        assert_eq!(section.list("boxes").len(), 2);
    }
}
