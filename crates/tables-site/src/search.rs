//! The search index of a site.
//!
//! When the header carries a search box, each language gets a `search.json`:
//! one entry per page and article with its title, address, description and
//! text. The site script loads it the first time a visitor opens the search.

use serde_json::{json, Value};

use crate::routes::{Route, RouteKind};
use crate::sections::section_text;
use crate::text::{plain_text, truncate};
use crate::Mode;

/// How much of a page's text goes into the index.
const BODY_MAX: usize = 3000;

/// The index of one language, as JSON.
pub fn index(routes: &[Route], lang: &str, mode: Mode) -> String {
    let mut items: Vec<Value> = Vec::new();
    for route in routes.iter().filter(|route| route.lang == lang) {
        match &route.kind {
            RouteKind::Page(page) => {
                if page.seo.noindex && mode == Mode::Publish {
                    continue;
                }
                let body = page
                    .sections_in(lang)
                    .iter()
                    .map(section_text)
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let seo = page
                    .translations
                    .get(lang)
                    .and_then(|translation| translation.seo.as_ref())
                    .unwrap_or(&page.seo);
                items.push(json!({
                    "t": page.title_in(lang),
                    "u": route.path,
                    "d": seo.description,
                    "b": truncate(&body, BODY_MAX),
                }));
            }
            RouteKind::Article(article) => {
                let content = article.text_in(lang, "content", &article.content);
                items.push(json!({
                    "t": article.text_in(lang, "title", &article.title),
                    "u": route.path,
                    "d": plain_text(article.text_in(lang, "excerpt", &article.excerpt)),
                    "b": truncate(&plain_text(&crate::blog::markdown(content)), BODY_MAX),
                    "s": article.tags.join(" "),
                }));
            }
            RouteKind::BlogIndex => items.push(json!({
                "t": crate::i18n::t(crate::i18n::Phrase::Blog, lang),
                "u": route.path,
            })),
            RouteKind::NotFound => {}
        }
    }
    Value::Array(items).to_string()
}
