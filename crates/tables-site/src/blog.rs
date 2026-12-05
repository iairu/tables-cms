//! The blog: Markdown, the index and the article pages.

use maud::{html, Markup, PreEscaped};
use pulldown_cmark::{html::push_html, Options, Parser};
use tables_core::BlogArticle;

use crate::i18n::{t, Phrase};
use crate::routes;
use crate::text::{iso_date, plain_text, truncate};
use crate::Context;

/// Markdown to HTML, with tables, strikethrough and footnotes.
pub fn markdown(source: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES;
    let mut out = String::with_capacity(source.len() * 3 / 2);
    push_html(&mut out, Parser::new_ext(source, options));
    out
}

/// When an article counts as published: its `publishedAt` when the editor set
/// one, else when it was created.
pub fn published_at(article: &BlogArticle) -> u64 {
    article
        .extra
        .get("publishedAt")
        .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()))
        .filter(|time| *time > 0)
        .unwrap_or(article.created_at)
}

fn byline(ctx: &Context, article: &BlogArticle) -> Markup {
    let date = iso_date(published_at(article));
    html! {
        p.byline {
            @if !article.author.is_empty() {
                (t(Phrase::By, ctx.lang)) " " (article.author) " · "
            }
            time datetime=(date) { (date) }
            @if !article.is_published() {
                " · " span.draft { (t(Phrase::Draft, ctx.lang)) }
            }
        }
    }
}

/// The body of the blog index.
pub fn index(ctx: &Context) -> Markup {
    let articles: Vec<_> = routes::visible_articles(ctx.project, ctx.mode).collect();
    html! {
        section.blog-index {
            div.prose {
                h1 { (t(Phrase::Blog, ctx.lang)) }
                @if articles.is_empty() {
                    p { (t(Phrase::NoBlogPosts, ctx.lang)) }
                }
                @for article in articles {
                    @let title = article.text_in(ctx.lang, "title", &article.title);
                    @let excerpt = article.text_in(ctx.lang, "excerpt", &article.excerpt);
                    @let content = article.text_in(ctx.lang, "content", &article.content);
                    article.blog-card {
                        @if !article.image.is_empty() {
                            img src=(article.image) alt="" loading="lazy" decoding="async";
                        }
                        h2 { a href=(routes::article_path(ctx.project, article, ctx.lang)) { (title) } }
                        (byline(ctx, article))
                        p {
                            @if excerpt.is_empty() {
                                (truncate(&plain_text(&markdown(content)), 200))
                            } @else {
                                (excerpt)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The body of an article page.
pub fn article(ctx: &Context, article: &BlogArticle) -> Markup {
    let title = article.text_in(ctx.lang, "title", &article.title);
    let content = article.text_in(ctx.lang, "content", &article.content);
    html! {
        article.blog-article {
            div.prose {
                p { a href=(routes::blog_path(ctx.project, ctx.lang)) { (t(Phrase::BackToBlog, ctx.lang)) } }
                h1 { (title) }
                (byline(ctx, article))
                @if !article.image.is_empty() {
                    img.cover src=(article.image) alt="" fetchpriority="high" decoding="async";
                }
                (PreEscaped(markdown(content)))
                @if !article.tags.is_empty() {
                    ul.tags {
                        @for tag in &article.tags { li { (tag) } }
                    }
                }
            }
        }
    }
}
