//! Which addresses a project has.

use tables_core::{BlogArticle, Page, Project};

use crate::Mode;

/// What lives at an address.
#[derive(Debug, Clone)]
pub enum RouteKind<'a> {
    Page(&'a Page),
    BlogIndex,
    Article(&'a BlogArticle),
    NotFound,
}

/// One address of the site, in one language.
#[derive(Debug, Clone)]
pub struct Route<'a> {
    pub lang: String,
    /// The site-relative address, with a trailing slash: `/`, `/about/`,
    /// `/sk/about/`. The not-found page is `/404.html`.
    pub path: String,
    pub kind: RouteKind<'a>,
}

impl Route<'_> {
    /// The file the route is written to: `index.html`, `about/index.html`.
    pub fn file(&self) -> String {
        let trimmed = self.path.trim_start_matches('/');
        if trimmed.is_empty() || trimmed.ends_with('/') {
            format!("{trimmed}index.html")
        } else {
            trimmed.to_string()
        }
    }
}

/// The language codes the site is published in, the default first.
pub fn languages(project: &Project) -> Vec<String> {
    let default = project.settings.default_language().to_string();
    let mut codes = vec![default];
    for language in &project.settings.languages {
        if !language.code.is_empty() && !codes.contains(&language.code) {
            codes.push(language.code.clone());
        }
    }
    codes
}

/// The page served at `/`: the one with the slug `home` or `index`, or else
/// the first page.
pub fn home_page(project: &Project) -> Option<&Page> {
    visible_pages(project)
        .find(|p| p.slug == "home" || p.slug == "index")
        .or_else(|| visible_pages(project).next())
}

/// The pages that get an address. A page with the slug `blog` gives way to
/// the blog itself.
fn visible_pages(project: &Project) -> impl Iterator<Item = &Page> {
    project
        .pages
        .iter()
        .filter(|p| !p.slug.is_empty() && p.slug != "blog")
}

/// Whether the blog is part of the site.
pub fn blog_enabled(project: &Project, mode: Mode) -> bool {
    project.extension_enabled("blog-extension-enabled", true)
        && visible_articles(project, mode).next().is_some()
}

/// The articles that get an address: published ones, and drafts too in a
/// preview. Newest first.
pub fn visible_articles(project: &Project, mode: Mode) -> impl Iterator<Item = &BlogArticle> {
    let mut articles: Vec<&BlogArticle> = project
        .blog_articles
        .iter()
        .filter(|a| !a.slug.is_empty() && (a.is_published() || mode == Mode::Preview))
        .collect();
    articles.sort_by_key(|a| std::cmp::Reverse(crate::blog::published_at(a)));
    articles.into_iter()
}

fn prefix(project: &Project, lang: &str) -> String {
    if lang == project.settings.default_language() {
        String::new()
    } else {
        format!("/{lang}")
    }
}

/// The address of a page in a language.
pub fn page_path(project: &Project, page: &Page, lang: &str) -> String {
    let prefix = prefix(project, lang);
    if home_page(project).is_some_and(|home| home.id == page.id) {
        format!("{prefix}/")
    } else {
        let mut path = String::new();
        for above in ancestors(project, page) {
            path.push_str(&above.slug);
            path.push('/');
        }
        format!("{prefix}/{path}{}/", page.slug)
    }
}

/// The pages a page sits under, the outermost first. The home page is never
/// one of them: it is the start of every trail already.
pub fn ancestors<'a>(project: &'a Project, page: &Page) -> Vec<&'a Page> {
    let home = home_page(project).map(|home| home.id.as_str());
    let mut trail: Vec<&Page> = Vec::new();
    let mut above = page.parent.as_str();
    while let Some(parent) = project.page(above).filter(|_| !above.is_empty()) {
        if parent.id == page.id
            || trail.iter().any(|seen| seen.id == parent.id)
            || parent.slug.is_empty()
            || parent.slug == "blog"
        {
            break;
        }
        if Some(parent.id.as_str()) != home {
            trail.push(parent);
        }
        above = parent.parent.as_str();
    }
    trail.reverse();
    trail
}

/// The way from the home page to a route: label and address of each step,
/// the route itself last. Empty for the home page and the not-found page.
pub fn crumbs(project: &Project, route: &Route, lang: &str) -> Vec<(String, String)> {
    use crate::i18n::{t, Phrase};
    let home = (t(Phrase::Home, lang).to_string(), home_path(project, lang));
    let mut trail = vec![home];
    match &route.kind {
        RouteKind::Page(page) => {
            if home_page(project).is_some_and(|home| home.id == page.id) {
                return Vec::new();
            }
            for above in ancestors(project, page) {
                trail.push((
                    above.title_in(lang).to_string(),
                    page_path(project, above, lang),
                ));
            }
            trail.push((page.title_in(lang).to_string(), route.path.clone()));
        }
        RouteKind::BlogIndex => trail.push((t(Phrase::Blog, lang).to_string(), route.path.clone())),
        RouteKind::Article(article) => {
            trail.push((t(Phrase::Blog, lang).to_string(), blog_path(project, lang)));
            trail.push((
                article.text_in(lang, "title", &article.title).to_string(),
                route.path.clone(),
            ));
        }
        RouteKind::NotFound => return Vec::new(),
    }
    trail
}

/// The address of the blog index in a language.
pub fn blog_path(project: &Project, lang: &str) -> String {
    format!("{}/blog/", prefix(project, lang))
}

/// The address of an article in a language.
pub fn article_path(project: &Project, article: &BlogArticle, lang: &str) -> String {
    format!("{}/blog/{}/", prefix(project, lang), article.slug)
}

/// The address of the home page in a language.
pub fn home_path(project: &Project, lang: &str) -> String {
    format!("{}/", prefix(project, lang))
}

/// Every address of the site.
pub fn routes(project: &Project, mode: Mode) -> Vec<Route<'_>> {
    let mut routes = Vec::new();
    let blog = blog_enabled(project, mode);
    for lang in languages(project) {
        for page in visible_pages(project) {
            routes.push(Route {
                path: page_path(project, page, &lang),
                lang: lang.clone(),
                kind: RouteKind::Page(page),
            });
        }
        if blog {
            routes.push(Route {
                path: blog_path(project, &lang),
                lang: lang.clone(),
                kind: RouteKind::BlogIndex,
            });
            for article in visible_articles(project, mode) {
                routes.push(Route {
                    path: article_path(project, article, &lang),
                    lang: lang.clone(),
                    kind: RouteKind::Article(article),
                });
            }
        }
    }
    routes.push(Route {
        lang: project.settings.default_language().to_string(),
        path: "/404.html".to_string(),
        kind: RouteKind::NotFound,
    });
    routes
}

/// The same route in every language of the site: language code and address.
pub fn alternates(project: &Project, route: &Route, _mode: Mode) -> Vec<(String, String)> {
    languages(project)
        .into_iter()
        .filter_map(|lang| {
            let path = match &route.kind {
                RouteKind::Page(page) => page_path(project, page, &lang),
                RouteKind::BlogIndex => blog_path(project, &lang),
                RouteKind::Article(article) => article_path(project, article, &lang),
                RouteKind::NotFound => return None,
            };
            Some((lang, path))
        })
        .collect()
}
