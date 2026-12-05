//! The editor's user interface: one page, its stylesheet and its script.
//!
//! The page is a shell. It asks the API for the project and draws from that,
//! and every edit it makes is one operation sent to `/api/ops`.

use axum::extract::State;
use axum::http::header;
use axum::response::{Html, IntoResponse};
use maud::{html, DOCTYPE};

use crate::AppState;

const EDITOR_CSS: &str = include_str!("../assets/editor.css");
const EDITOR_JS: &str = include_str!("../assets/editor.js");

pub async fn index(State(state): State<AppState>) -> Html<String> {
    let name = state.workspace().name().to_string();
    // The page may frame the preview and nothing else, and runs only its own
    // script.
    let policy = format!(
        "default-src 'self'; img-src 'self' {preview} data:; frame-src {preview}; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'",
        preview = state.preview_origin
    );
    Html(
        html! {
            (DOCTYPE)
            html lang="en" {
                head {
                    meta charset="utf-8";
                    meta name="viewport" content="width=device-width, initial-scale=1";
                    meta http-equiv="Content-Security-Policy" content=(policy);
                    meta name="robots" content="noindex";
                    title { (name) " · TABLES CMS" }
                    link rel="stylesheet" href="/assets/editor.css";
                    script src="/assets/editor.js" defer {}
                }
                body data-preview-origin=(state.preview_origin) {
                    header.toolbar {
                        strong.brand { "TABLES" }
                        span #project-name { (name) }
                        span #status.status role="status" aria-live="polite" {}
                        span.spacer {}
                        div.devices role="group" aria-label="Preview width" {
                            button type="button" data-device="desktop" aria-pressed="true" { "Desktop" }
                            button type="button" data-device="tablet" aria-pressed="false" { "Tablet" }
                            button type="button" data-device="phone" aria-pressed="false" { "Phone" }
                        }
                        button #undo type="button" disabled { "Undo" }
                        button #redo type="button" disabled { "Redo" }
                        button #discard type="button" disabled { "Discard changes" }
                        button #publish.primary type="button" disabled { "Publish" }
                    }
                    div.workspace {
                        aside.sidebar aria-label="Project" {
                            nav #tabs.tabs aria-label="Editor sections" {}
                            div #panel.panel {}
                        }
                        main.stage {
                            div #frame-wrap.frame-wrap data-device="desktop" {
                                iframe #preview title="Preview of the site" {}
                            }
                        }
                        aside #inspector.inspector aria-label="Selected section" hidden {}
                    }
                    div #toast.toast role="alert" hidden {}
                    noscript { p { "The editor needs JavaScript." } }
                }
            }
        }
        .into_string(),
    )
}

pub async fn stylesheet() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        EDITOR_CSS,
    )
}

pub async fn script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        EDITOR_JS,
    )
}
