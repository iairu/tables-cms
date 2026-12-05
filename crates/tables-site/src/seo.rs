//! Search engine and sharing data.
//!
//! Every page the generator writes gets a title, a description, a canonical
//! address, Open Graph and Twitter tags, language alternates and structured
//! data. The site gets a sitemap and a robots file. None of it can be turned
//! off: it is part of what a page is. [`audit`] reports what an author should
//! still fix by hand.

use maud::{html, Markup, PreEscaped};
use serde_json::{json, Value};
use tables_core::Project;

use crate::routes::{self, Route, RouteKind};
use crate::sections::{images_without_alt, section_text};
use crate::text::{iso_date, plain_text, truncate};
use crate::{Context, Mode};

/// The longest description search engines show in full, roughly.
pub const DESCRIPTION_MAX: usize = 160;
/// The longest title search engines show in full, roughly.
pub const TITLE_MAX: usize = 60;

/// The head data of one page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    pub title: String,
    pub description: String,
    /// The site-relative address of the page: `/about/`.
    pub path: String,
    /// The sharing image, as the author gave it.
    pub image: String,
    pub noindex: bool,
    /// Open Graph type: `website` or `article`.
    pub og_type: &'static str,
    /// The same page in every language: language code and site-relative path.
    pub alternates: Vec<(String, String)>,
    pub structured_data: Vec<Value>,
}

/// The meta of a route.
pub fn meta_for(ctx: &Context, route: &Route) -> Meta {
    let project = ctx.project;
    let settings = &project.settings;
    let site_name = site_name(project);
    let lang = ctx.lang;
    let mut meta = Meta {
        path: route.path.clone(),
        og_type: "website",
        alternates: routes::alternates(project, route, ctx.mode),
        ..Meta::default()
    };
    match &route.kind {
        RouteKind::Page(page) => {
            let translated = page.translations.get(lang).and_then(|t| t.seo.as_ref());
            let seo = translated.unwrap_or(&page.seo);
            let is_home = routes::home_page(project).is_some_and(|home| home.id == page.id);
            let page_title = page.title_in(lang);
            meta.title = if !seo.title.is_empty() {
                seo.title.clone()
            } else if is_home || page_title.is_empty() {
                site_name.to_string()
            } else {
                format!("{page_title} | {site_name}")
            };
            meta.description = if !seo.description.is_empty() {
                seo.description.clone()
            } else {
                let from_content = page
                    .sections_in(lang)
                    .iter()
                    .map(section_text)
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if is_home && !settings.site_description.is_empty() || from_content.is_empty() {
                    settings.site_description.clone()
                } else {
                    truncate(&from_content, DESCRIPTION_MAX)
                }
            };
            meta.image = seo.image.clone();
            meta.noindex = seo.noindex || page.seo.noindex;
            let mut data = json!({
                "@context": "https://schema.org",
                "@type": if is_home { "WebSite" } else { "WebPage" },
                "name": if is_home { site_name } else { page_title },
                "inLanguage": lang,
            });
            add_common(ctx, &mut data, &meta);
            if !is_home {
                if let Some(base) = settings.base_url() {
                    data["isPartOf"] =
                        json!({"@type": "WebSite", "name": site_name, "url": format!("{base}/")});
                }
            }
            meta.structured_data.push(data);
        }
        RouteKind::BlogIndex => {
            let blog = crate::i18n::t(crate::i18n::Phrase::Blog, lang);
            meta.title = format!("{blog} | {site_name}");
            meta.description = settings.site_description.clone();
            let mut data = json!({
                "@context": "https://schema.org", "@type": "Blog", "name": meta.title, "inLanguage": lang,
            });
            add_common(ctx, &mut data, &meta);
            meta.structured_data.push(data);
        }
        RouteKind::Article(article) => {
            let title = article.text_in(lang, "title", &article.title);
            meta.title = if article.seo.title.is_empty() {
                format!("{title} | {site_name}")
            } else {
                article.seo.title.clone()
            };
            let excerpt = article.text_in(lang, "excerpt", &article.excerpt);
            meta.description = if !article.seo.description.is_empty() {
                article.seo.description.clone()
            } else if !excerpt.is_empty() {
                truncate(&plain_text(excerpt), DESCRIPTION_MAX)
            } else {
                let content = article.text_in(lang, "content", &article.content);
                truncate(
                    &plain_text(&crate::blog::markdown(content)),
                    DESCRIPTION_MAX,
                )
            };
            meta.image = if article.seo.image.is_empty() {
                article.image.clone()
            } else {
                article.seo.image.clone()
            };
            meta.noindex = article.seo.noindex || !article.is_published();
            meta.og_type = "article";
            let mut data = json!({
                "@context": "https://schema.org",
                "@type": "BlogPosting",
                "headline": title,
                "inLanguage": lang,
                "datePublished": iso_date(crate::blog::published_at(article)),
                "dateModified": iso_date(article.updated_at.max(article.created_at)),
            });
            let author = if article.author.is_empty() {
                &settings.author
            } else {
                &article.author
            };
            if !author.is_empty() {
                data["author"] = json!({"@type": "Person", "name": author});
            }
            add_common(ctx, &mut data, &meta);
            meta.structured_data.push(data);
        }
        RouteKind::NotFound => {
            meta.title = format!(
                "{} | {site_name}",
                crate::i18n::t(crate::i18n::Phrase::NotFound, lang)
            );
            meta.noindex = true;
            meta.alternates.clear();
        }
    }
    // Search engines show the trail instead of the bare address.
    let crumbs = routes::crumbs(project, route, lang);
    if crumbs.len() > 1 {
        let items: Vec<Value> = crumbs
            .iter()
            .enumerate()
            .map(|(index, (name, path))| {
                let mut item = json!({"@type": "ListItem", "position": index + 1, "name": name});
                if let Some(url) = absolute(project, path) {
                    item["item"] = json!(url);
                }
                item
            })
            .collect();
        meta.structured_data.push(json!({
            "@context": "https://schema.org", "@type": "BreadcrumbList", "itemListElement": items,
        }));
    }
    if ctx.mode == Mode::Preview {
        meta.noindex = true;
    }
    meta
}

fn add_common(ctx: &Context, data: &mut Value, meta: &Meta) {
    if !meta.description.is_empty() {
        data["description"] = json!(meta.description);
    }
    if let Some(url) = absolute(ctx.project, &meta.path) {
        data["url"] = json!(url);
    }
    if let Some(image) = absolute(ctx.project, &meta.image).filter(|_| !meta.image.is_empty()) {
        data["image"] = json!(image);
    }
}

/// The name of the site, or a stand-in when none is set.
pub fn site_name(project: &Project) -> &str {
    if project.settings.site_name.is_empty() {
        "TABLES"
    } else {
        &project.settings.site_name
    }
}

/// A site-relative address made absolute, when the project has a domain.
/// Addresses that are already absolute pass through.
pub fn absolute(project: &Project, path: &str) -> Option<String> {
    if path.starts_with("http://") || path.starts_with("https://") {
        return Some(path.to_string());
    }
    let base = project.settings.base_url()?;
    Some(if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    })
}

/// The tags for `<head>`.
pub fn head_tags(ctx: &Context, meta: &Meta) -> Markup {
    let project = ctx.project;
    let canonical = absolute(project, &meta.path);
    let image = if meta.image.is_empty() {
        None
    } else {
        absolute(project, &meta.image)
    };
    let default_lang = project.settings.default_language();
    html! {
        title { (meta.title) }
        @if !meta.description.is_empty() {
            meta name="description" content=(meta.description);
        }
        @if !project.settings.author.is_empty() {
            meta name="author" content=(project.settings.author);
        }
        @if meta.noindex {
            meta name="robots" content="noindex, nofollow";
        } @else {
            meta name="robots" content="index, follow, max-image-preview:large";
        }
        @if let Some(canonical) = &canonical {
            @if !meta.noindex {
                link rel="canonical" href=(canonical);
            }
        }
        @if meta.alternates.len() > 1 {
            @for (lang, path) in &meta.alternates {
                @if let Some(url) = absolute(project, path) {
                    link rel="alternate" hreflang=(lang) href=(url);
                    @if lang == default_lang {
                        link rel="alternate" hreflang="x-default" href=(url);
                    }
                }
            }
        }
        meta property="og:type" content=(meta.og_type);
        meta property="og:title" content=(meta.title);
        @if !meta.description.is_empty() {
            meta property="og:description" content=(meta.description);
        }
        meta property="og:site_name" content=(site_name(project));
        meta property="og:locale" content=(ctx.lang.replace('-', "_"));
        @if let Some(canonical) = &canonical {
            meta property="og:url" content=(canonical);
        }
        @if let Some(image) = &image {
            meta property="og:image" content=(image);
            meta name="twitter:card" content="summary_large_image";
            meta name="twitter:image" content=(image);
        } @else {
            meta name="twitter:card" content="summary";
        }
        meta name="twitter:title" content=(meta.title);
        @if !meta.description.is_empty() {
            meta name="twitter:description" content=(meta.description);
        }
        @for data in &meta.structured_data {
            script type="application/ld+json" { (PreEscaped(json_for_script(data))) }
        }
    }
}

/// JSON that is safe inside a `<script>` element.
fn json_for_script(value: &Value) -> String {
    value
        .to_string()
        .replace("</", "<\\/")
        .replace("<!--", "<\\!--")
}

/// The sitemap, when the project has a domain. Pages kept out of search
/// engines are left out.
pub fn sitemap(project: &Project, routes: &[Route]) -> Option<String> {
    project.settings.base_url()?;
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n",
    );
    for route in routes {
        let (noindex, modified) = match &route.kind {
            RouteKind::Page(page) => (page.seo.noindex, page.updated_at),
            RouteKind::Article(article) => (
                article.seo.noindex || !article.is_published(),
                article.updated_at,
            ),
            RouteKind::BlogIndex => (
                false,
                project
                    .blog_articles
                    .iter()
                    .map(|a| a.updated_at)
                    .max()
                    .unwrap_or(0),
            ),
            RouteKind::NotFound => (true, 0),
        };
        if noindex {
            continue;
        }
        let Some(url) = absolute(project, &route.path) else {
            continue;
        };
        xml.push_str("  <url>\n");
        xml.push_str(&format!("    <loc>{}</loc>\n", xml_escape(&url)));
        if modified > 0 {
            xml.push_str(&format!("    <lastmod>{}</lastmod>\n", iso_date(modified)));
        }
        let alternates = routes::alternates(project, route, Mode::Publish);
        if alternates.len() > 1 {
            for (lang, path) in alternates {
                if let Some(alternate) = absolute(project, &path) {
                    xml.push_str(&format!(
                        "    <xhtml:link rel=\"alternate\" hreflang=\"{}\" href=\"{}\"/>\n",
                        xml_escape(&lang),
                        xml_escape(&alternate)
                    ));
                }
            }
        }
        xml.push_str("  </url>\n");
    }
    xml.push_str("</urlset>\n");
    Some(xml)
}

/// The robots file. It points at the sitemap when there is one.
pub fn robots(project: &Project) -> String {
    let mut text = String::from("User-agent: *\nAllow: /\n");
    if let Some(base) = project.settings.base_url() {
        text.push_str(&format!("\nSitemap: {base}/sitemap.xml\n"));
    }
    text
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// How much an audit finding matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Worth improving.
    Advice,
    /// Hurts how the site is found or shared.
    Warning,
}

/// One finding of the SEO audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    /// The address of the page concerned; empty for the whole site.
    pub path: String,
    pub message: String,
}

/// Checks a project for what the generator cannot fix on its own: a missing
/// domain, missing or overlong titles and descriptions, repeated titles,
/// images without alternative text, empty pages.
pub fn audit(project: &Project) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut add = |severity, path: &str, message: String| {
        findings.push(Finding {
            severity,
            path: path.to_string(),
            message,
        });
    };
    if project.settings.base_url().is_none() {
        add(
            Severity::Warning,
            "",
            "No domain is set, so pages have no canonical address and no sitemap is written."
                .into(),
        );
    }
    if project.settings.site_name.is_empty() {
        add(Severity::Warning, "", "The site has no name.".into());
    }
    if project.settings.site_description.is_empty() {
        add(Severity::Advice, "", "The site has no description.".into());
    }
    let all = routes::routes(project, Mode::Publish);
    let mut titles: std::collections::BTreeMap<(String, String), String> = Default::default();
    for route in &all {
        if matches!(route.kind, RouteKind::NotFound) {
            continue;
        }
        let ctx = Context {
            project,
            lang: &route.lang,
            mode: Mode::Publish,
            year: 0,
        };
        let meta = meta_for(&ctx, route);
        if meta.noindex {
            continue;
        }
        let path = route.path.as_str();
        let title_length = meta.title.chars().count();
        if title_length > TITLE_MAX {
            add(
                Severity::Advice,
                path,
                format!("The title is {title_length} characters; search results cut it after about {TITLE_MAX}."),
            );
        }
        // Translations of one page may share a title; two pages in the same
        // language should not.
        let key = (route.lang.clone(), meta.title.clone());
        if let Some(other) = titles.insert(key, path.to_string()) {
            add(
                Severity::Warning,
                path,
                format!("The title \"{}\" is also used by {other}.", meta.title),
            );
        }
        let description_length = meta.description.chars().count();
        if description_length == 0 {
            add(
                Severity::Warning,
                path,
                "The page has no description.".into(),
            );
        } else if description_length > DESCRIPTION_MAX {
            add(
                Severity::Advice,
                path,
                format!("The description is {description_length} characters; search results cut it after about {DESCRIPTION_MAX}."),
            );
        } else if description_length < 50 {
            add(
                Severity::Advice,
                path,
                format!("The description is only {description_length} characters; 50 to {DESCRIPTION_MAX} reads best."),
            );
        }
        if let RouteKind::Page(page) = &route.kind {
            let sections = page.sections_in(&route.lang);
            if sections.is_empty() {
                add(Severity::Warning, path, "The page is empty.".into());
            }
            let translated = page
                .translations
                .get(&route.lang)
                .and_then(|t| t.seo.as_ref());
            let written = !translated.unwrap_or(&page.seo).description.is_empty()
                || meta.description == project.settings.site_description;
            if !written && !sections.is_empty() {
                add(
                    Severity::Advice,
                    path,
                    "The description is taken from the page text; write one for the page.".into(),
                );
            }
            for section in sections {
                for image in images_without_alt(section) {
                    add(
                        Severity::Warning,
                        path,
                        format!("The image {image} has no alternative text."),
                    );
                }
            }
        }
    }
    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.path.cmp(&b.path))
    });
    findings
}
