//! The TABLES CMS static site generator.
//!
//! [`build`] turns a [`Project`] into a [`Site`]: every page, the blog, the
//! stylesheet, the sitemap and the robots file, held in memory. The command
//! line writes a `Site` to a folder; the editor server serves one straight
//! from memory as the preview.
//!
//! The output is plain HTML and CSS. A small script adds the mobile menu and
//! moving carousels, and the pages work without it.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use maud::html;
use tables_core::Project;

pub mod blog;
pub mod i18n;
pub mod layout;
pub mod routes;
pub mod schema;
pub mod search;
pub mod sections;
pub mod seo;
pub mod text;

use routes::RouteKind;

/// The stylesheet of every generated site.
pub const SITE_CSS: &str = include_str!("../assets/site.css");
/// The script of every generated site.
pub const SITE_JS: &str = include_str!("../assets/site.js");

/// The script that reloads a preview page when the draft changes.
pub const PREVIEW_JS: &str = include_str!("../assets/preview.js");
/// Where a preview build keeps that script.
pub const PREVIEW_JS_PATH: &str = "/__tables/preview.js";

/// What the site is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The site as visitors get it.
    #[default]
    Publish,
    /// The site before publishing: draft articles are included, every page
    /// is marked as not to be indexed, and each page loads a script that
    /// reloads it when the draft changes.
    Preview,
}

/// How to build.
#[derive(Debug, Clone, Default)]
pub struct BuildOptions {
    pub mode: Mode,
    /// The year in the footer; the current year when left out.
    pub year: Option<i64>,
}

/// What a page renderer knows about where it is.
pub struct Context<'a> {
    pub project: &'a Project,
    pub lang: &'a str,
    pub mode: Mode,
    pub year: i64,
}

/// A built site: file contents by path (`index.html`, `about/index.html`,
/// `assets/site.css`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Site {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Site {
    /// The file a browser asking for `url_path` gets, with its path: `/` and
    /// `/about/` and `/about` all find the page's `index.html`.
    pub fn resolve(&self, url_path: &str) -> Option<(&str, &[u8])> {
        let path = url_path
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .trim_start_matches('/');
        let candidates = if path.is_empty() {
            vec!["index.html".to_string()]
        } else if path.ends_with('/') {
            vec![format!("{path}index.html")]
        } else {
            vec![
                path.to_string(),
                format!("{path}/index.html"),
                format!("{path}.html"),
            ]
        };
        candidates.iter().find_map(|candidate| {
            self.files
                .get_key_value(candidate)
                .map(|(k, v)| (k.as_str(), v.as_slice()))
        })
    }

    /// The text of a file, for tests and tools.
    pub fn text(&self, path: &str) -> Option<&str> {
        self.files
            .get(path)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
    }

    /// Writes the site into a folder, creating it as needed. Files already
    /// there and not part of the site are left alone.
    pub fn write_to(&self, dir: &Path) -> std::io::Result<()> {
        for (path, contents) in &self.files {
            let target = dir.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(target, contents)?;
        }
        Ok(())
    }
}

/// Builds the whole site.
pub fn build(project: &Project, options: &BuildOptions) -> Site {
    let year = options
        .year
        .unwrap_or_else(|| text::civil_date(tables_core::model::now_millis()).0);
    let all = routes::routes(project, options.mode);
    let mut site = Site::default();
    for route in &all {
        let ctx = Context {
            project,
            lang: &route.lang,
            mode: options.mode,
            year,
        };
        let meta = seo::meta_for(&ctx, route);
        let body = match &route.kind {
            RouteKind::Page(page) => {
                let mut state = sections::PageState {
                    crumbs: routes::crumbs(project, route, ctx.lang),
                    page_id: page.id.clone(),
                    ..sections::PageState::default()
                };
                let sections =
                    sections::render_sections(&ctx, page.sections_in(ctx.lang), &mut state);
                html! {
                    // Every page has exactly one top heading. When no section
                    // wrote it, the page title stands in, for screen readers
                    // and search engines only.
                    @if !state.h1_used {
                        h1.visually-hidden { (page.title_in(ctx.lang)) }
                    }
                    (sections)
                }
            }
            RouteKind::BlogIndex => blog::index(&ctx),
            RouteKind::Article(article) => blog::article(&ctx, article),
            RouteKind::NotFound => layout::not_found(&ctx),
        };
        site.files.insert(
            route.file(),
            layout::document(&ctx, route, &meta, body).into_bytes(),
        );
    }
    site.files
        .insert("assets/site.css".into(), SITE_CSS.as_bytes().to_vec());
    site.files
        .insert("assets/site.js".into(), SITE_JS.as_bytes().to_vec());
    if options.mode == Mode::Preview {
        let path = PREVIEW_JS_PATH.trim_start_matches('/').to_string();
        site.files.insert(path, PREVIEW_JS.as_bytes().to_vec());
    }
    if project.settings.search {
        for lang in routes::languages(project) {
            let path = layout::search_index_path(project, &lang);
            let index = search::index(&all, &lang, options.mode);
            site.files
                .insert(path.trim_start_matches('/').to_string(), index.into_bytes());
        }
    }
    site.files
        .insert("robots.txt".into(), seo::robots(project).into_bytes());
    if let Some(sitemap) = seo::sitemap(project, &all) {
        site.files
            .insert("sitemap.xml".into(), sitemap.into_bytes());
    }
    site
}
