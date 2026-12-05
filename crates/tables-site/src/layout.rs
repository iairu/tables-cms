//! The page shell: head, header with the menu, footer.

use maud::{html, Markup, PreEscaped, DOCTYPE};
use tables_core::{Page, PageGroup};

use crate::i18n::{t, Phrase};
use crate::routes::{self, Route};
use crate::seo::{self, Meta};
use crate::{Context, Mode};

/// A whole HTML document around a page body.
pub fn document(ctx: &Context, route: &Route, meta: &Meta, body: Markup) -> String {
    let settings = &ctx.project.settings;
    let favicon = settings
        .extra
        .get("favicon")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    html! {
        (DOCTYPE)
        html lang=(ctx.lang) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                (seo::head_tags(ctx, meta))
                meta name="generator" content="TABLES CMS";
                @if !favicon.is_empty() {
                    link rel="icon" href=(favicon);
                }
                link rel="stylesheet" href="/assets/site.css";
                @if let Some(css) = theme_css(&settings.theme) {
                    style { (PreEscaped(css)) }
                }
                script src="/assets/site.js" defer {}
                @if ctx.mode == Mode::Preview {
                    script src=(crate::PREVIEW_JS_PATH) defer {}
                }
            }
            body {
                a.skip-link href="#content" { (t(Phrase::SkipToContent, ctx.lang)) }
                (header(ctx, route, meta))
                main #content tabindex="-1" { (body) }
                (footer(ctx))
                @if settings.search {
                    (search_dialog(ctx))
                }
            }
        }
    }
    .into_string()
}

/// The pages listed directly in the menu: those not switched off and not
/// inside a group that shows as a dropdown.
fn menu_pages<'a>(ctx: &Context<'a>, dropdowns: &[&PageGroup]) -> Vec<&'a Page> {
    ctx.project
        .pages
        .iter()
        .filter(|p| p.in_menu() && !p.slug.is_empty() && p.slug != "blog")
        .filter(|p| {
            !dropdowns
                .iter()
                .any(|g| g.pages.contains(&p.id) || p.groups.contains(&g.id))
        })
        .collect()
}

fn group_pages<'a>(ctx: &Context<'a>, group: &PageGroup) -> Vec<&'a Page> {
    let mut pages: Vec<&Page> = group
        .pages
        .iter()
        .filter_map(|id| ctx.project.page(id))
        .collect();
    for page in &ctx.project.pages {
        if page.groups.contains(&group.id) && !pages.iter().any(|p| p.id == page.id) {
            pages.push(page);
        }
    }
    pages.retain(|p| !p.slug.is_empty() && p.slug != "blog");
    pages
}

fn header(ctx: &Context, route: &Route, meta: &Meta) -> Markup {
    let project = ctx.project;
    let settings = &project.settings;
    let groups_on = project.extension_enabled("page-groups-extension-enabled", true);
    let mut dropdowns: Vec<&PageGroup> = project
        .page_groups
        .iter()
        .filter(|g| groups_on && g.show_in_menu && g.show_in_dropdown && !g.pages.is_empty())
        .collect();
    dropdowns.sort_by_key(|g| g.order);
    let current = |path: &str| (path == route.path).then_some("page");
    html! {
        header.site-header.dark[settings.header_dark_theme] {
            div.wrap {
                a.logo href=(routes::home_path(project, ctx.lang)) {
                    @if settings.site_logo.is_empty() {
                        span.site-title { (seo::site_name(project)) }
                    } @else {
                        img src=(settings.site_logo) alt=(seo::site_name(project)) height="40";
                    }
                }
                @if settings.search {
                    (search_button(ctx, "search-open"))
                }
                button.menu-toggle type="button" aria-expanded="false" aria-controls="site-nav" hidden {
                    span aria-hidden="true" { "☰" }
                    span.visually-hidden { (t(Phrase::Menu, ctx.lang)) }
                }
                nav #site-nav aria-label=(t(Phrase::Menu, ctx.lang)) {
                    ul {
                        @for page in menu_pages(ctx, &dropdowns) {
                            @let path = routes::page_path(project, page, ctx.lang);
                            li { a href=(path) aria-current=[current(&path)] { (page.title_in(ctx.lang)) } }
                        }
                        @for group in &dropdowns {
                            li {
                                details.dropdown {
                                    summary { (group.name) }
                                    ul {
                                        @for page in group_pages(ctx, group) {
                                            @let path = routes::page_path(project, page, ctx.lang);
                                            li { a href=(path) aria-current=[current(&path)] { (page.title_in(ctx.lang)) } }
                                        }
                                    }
                                }
                            }
                        }
                        @if routes::blog_enabled(project, ctx.mode) {
                            @let path = routes::blog_path(project, ctx.lang);
                            li { a href=(path) aria-current=[current(&path)] { (t(Phrase::Blog, ctx.lang)) } }
                        }
                    }
                    @if meta.alternates.len() > 1 {
                        ul.languages {
                            @for (lang, path) in &meta.alternates {
                                li {
                                    a href=(path) hreflang=(lang) lang=(lang)
                                        aria-current=[(lang == ctx.lang).then_some("true")] {
                                        (lang.to_uppercase())
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Where the search index of a language lives.
pub fn search_index_path(project: &tables_core::Project, lang: &str) -> String {
    format!("{}search.json", routes::home_path(project, lang))
}

/// A button that opens the search. Hidden until the site script is there to
/// answer it.
fn search_button(ctx: &Context, class: &str) -> Markup {
    html! {
        button class=(class) type="button" data-search-open hidden {
            svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor"
                stroke-width="2" stroke-linecap="round" aria-hidden="true" {
                circle cx="11" cy="11" r="7" {}
                path d="m20 20-3.6-3.6" {}
            }
            span { (t(Phrase::Search, ctx.lang)) }
            kbd data-kbd aria-hidden="true" {}
        }
    }
}

fn search_dialog(ctx: &Context) -> Markup {
    let label = t(Phrase::Search, ctx.lang);
    html! {
        dialog.site-search #site-search aria-label=(label)
            data-index=(search_index_path(ctx.project, ctx.lang))
            data-none=(t(Phrase::NothingFound, ctx.lang)) {
            form method="dialog" role="search" {
                input type="search" #site-search-q autocomplete="off" spellcheck="false"
                    placeholder=(t(Phrase::SearchHint, ctx.lang)) aria-label=(label)
                    aria-controls="site-search-list";
                button type="submit" aria-label=(t(Phrase::Close, ctx.lang)) { "×" }
            }
            p.visually-hidden role="status" aria-live="polite" {}
            ul #site-search-list {}
        }
    }
}

const SOCIAL: &[(&str, &str)] = &[
    ("facebookUrl", "Facebook"),
    ("instagramUrl", "Instagram"),
    ("twitterUrl", "X"),
    ("linkedinUrl", "LinkedIn"),
    ("youtubeUrl", "YouTube"),
    ("tiktokUrl", "TikTok"),
    ("githubUrl", "GitHub"),
];

fn footer(ctx: &Context) -> Markup {
    let project = ctx.project;
    let settings = &project.settings;
    let footer = &settings.footer;
    let full = !footer.is_default();
    let social: Vec<(&str, &str)> = SOCIAL
        .iter()
        .filter_map(|(key, label)| {
            let url = settings.extra.get(*key)?.as_str()?;
            (!url.is_empty()).then_some((url, *label))
        })
        .collect();
    let sitemaps: Vec<&PageGroup> = project
        .page_groups
        .iter()
        .filter(|g| {
            g.show_sitemap && project.extension_enabled("page-groups-extension-enabled", true)
        })
        .collect();
    let columns: Vec<_> = footer
        .columns
        .iter()
        .filter(|column| column.links.iter().any(|link| !link.label.is_empty()))
        .collect();
    let map = !sitemaps.is_empty() || !columns.is_empty() || footer.show_pages;
    let external = |link: &str| link.starts_with("http").then_some("noopener");
    html! {
        footer.site-footer.full[full] {
            div.wrap {
                div.footer-top.full[full] {
                    @if full {
                        div.footer-about {
                            a.logo href=(routes::home_path(project, ctx.lang)) {
                                @if settings.site_logo.is_empty() {
                                    span.site-title { (seo::site_name(project)) }
                                } @else {
                                    img src=(settings.site_logo) alt=(seo::site_name(project)) height="40" loading="lazy";
                                }
                            }
                            @if !footer.text.is_empty() {
                                p.footer-text { (footer.text) }
                            }
                            @if settings.search {
                                (search_button(ctx, "search-open wide"))
                            }
                            @if !footer.email.is_empty() {
                                p { a href=(format!("mailto:{}", footer.email)) { (footer.email) } }
                            }
                        }
                    }
                    @if map {
                        nav.footer-sitemap aria-label="Sitemap" {
                            @if footer.show_pages {
                                div {
                                    h2 { (t(Phrase::Pages, ctx.lang)) }
                                    ul {
                                        li { a href=(routes::home_path(project, ctx.lang)) { (t(Phrase::Home, ctx.lang)) } }
                                        @for page in menu_pages(ctx, &[]) {
                                            @if !routes::home_page(project).is_some_and(|home| home.id == page.id) {
                                                li { a href=(routes::page_path(project, page, ctx.lang)) { (page.title_in(ctx.lang)) } }
                                            }
                                        }
                                        @if routes::blog_enabled(project, ctx.mode) {
                                            li { a href=(routes::blog_path(project, ctx.lang)) { (t(Phrase::Blog, ctx.lang)) } }
                                        }
                                    }
                                }
                            }
                            @for column in columns {
                                div {
                                    @if !column.heading.is_empty() {
                                        h2 { (column.heading) }
                                    }
                                    ul {
                                        @for link in column.links.iter().filter(|link| !link.label.is_empty()) {
                                            li {
                                                @if link.link.is_empty() {
                                                    (link.label)
                                                } @else {
                                                    a href=(link.link) rel=[external(&link.link)] { (link.label) }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            @for group in sitemaps {
                                div {
                                    h2 { (group.name) }
                                    ul {
                                        @for page in group_pages(ctx, group) {
                                            li { a href=(routes::page_path(project, page, ctx.lang)) { (page.title_in(ctx.lang)) } }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                @if !social.is_empty() {
                    ul.social {
                        @for (url, label) in social {
                            li { a href=(url) rel="me noopener" { (label) } }
                        }
                    }
                }
                div.footer-bottom.full[full] {
                    p.copyright { "© " (ctx.year) " " (seo::site_name(project)) }
                    @if full {
                        p.footer-note {
                            @if !footer.note.is_empty() {
                                (footer.note) " · "
                            }
                            a href="#content" { (t(Phrase::BackToTop, ctx.lang)) " ↑" }
                        }
                    }
                }
            }
        }
    }
}

/// The body of the not-found page.
pub fn not_found(ctx: &Context) -> Markup {
    html! {
        section.not-found {
            div.prose {
                h1 { (t(Phrase::NotFound, ctx.lang)) }
                p { a href=(routes::home_path(ctx.project, ctx.lang)) { (t(Phrase::NotFoundHint, ctx.lang)) } }
            }
        }
    }
}

/// The site's branding as overrides of the stylesheet's custom properties.
pub fn theme_css(theme: &tables_core::Theme) -> Option<String> {
    let mut rules: Vec<String> = theme
        .properties()
        .into_iter()
        .map(|(name, value)| format!("{name}:{}", crate::sections::css_value(value)))
        .collect();
    if let Ok(radius) = theme.radius.trim().trim_end_matches("px").parse::<u16>() {
        rules.push(format!("--radius:{radius}px"));
    }
    (!rules.is_empty()).then(|| format!(":root{{{}}}", rules.join(";")))
}
