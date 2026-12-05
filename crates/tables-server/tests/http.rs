//! The editor and the preview over HTTP, without a socket: requests go
//! straight into the routers.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tables_core::{Project, ProjectFile};
use tables_server::{api, preview, AppState, Workspace};
use tempfile::TempDir;
use tower::ServiceExt;

const EDITOR: &str = "127.0.0.1:4700";
const PREVIEW: &str = "127.0.0.1:4701";

struct Harness {
    dir: TempDir,
    editor: Router,
    preview: Router,
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("site.json.cms");
    let mut project = Project::starter("Site");
    project.settings.domain = "example.com".into();
    ProjectFile::new("site", project).save(&path).unwrap();
    let workspace = Workspace::open(&path, None).unwrap();
    let state = AppState::new(workspace, EDITOR.parse().unwrap(), PREVIEW.parse().unwrap());
    Harness {
        dir,
        editor: api::router(state.clone()),
        preview: preview::router(state),
    }
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

async fn send(router: &Router, request: Request<Body>) -> Reply {
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

fn editor_request(method: Method, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, EDITOR)
}

async fn get(router: &Router, host: &str, path: &str) -> Reply {
    let request = Request::builder()
        .uri(path)
        .header(header::HOST, host)
        .body(Body::empty())
        .unwrap();
    send(router, request).await
}

async fn post_json(router: &Router, path: &str, body: Value) -> Reply {
    let request = editor_request(Method::POST, path)
        .header(header::ORIGIN, format!("http://{EDITOR}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(router, request).await
}

async fn op(harness: &Harness, body: Value) -> Value {
    let reply = post_json(&harness.editor, "/api/ops", body).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()
}

#[tokio::test]
async fn the_editor_page_and_its_assets() {
    let harness = harness();
    let page = get(&harness.editor, EDITOR, "/").await;
    assert_eq!(page.status, StatusCode::OK);
    let html = page.text();
    assert!(html.contains("<title>site · TABLES CMS</title>"));
    assert!(html.contains("data-preview-origin=\"http://127.0.0.1:4701\""));
    assert!(html.contains("frame-src http://127.0.0.1:4701"));
    assert_eq!(page.headers[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");

    let css = get(&harness.editor, EDITOR, "/assets/editor.css").await;
    assert!(css.headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/css"));
    let js = get(&harness.editor, EDITOR, "/assets/editor.js").await;
    assert!(js.headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/javascript"));
    assert!(js.text().contains("/api/ops"));
}

#[tokio::test]
async fn state_and_project() {
    let harness = harness();
    let state = get(&harness.editor, EDITOR, "/api/state").await.json();
    assert_eq!(state["name"], "site");
    assert_eq!(state["revision"], 1);
    assert_eq!(state["unpublishedChanges"], true);
    assert_eq!(state["canUndo"], false);
    assert_eq!(state["previewOrigin"], "http://127.0.0.1:4701");
    assert_eq!(state["publishedAt"], Value::Null);

    let data = get(&harness.editor, EDITOR, "/api/project").await.json();
    assert_eq!(data["project"]["pages"][0]["slug"], "home");
    assert!(data["sectionKinds"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "TitleSlide"));
}

#[tokio::test]
async fn an_edit_shows_in_the_preview_at_once() {
    let harness = harness();
    let before = get(&harness.preview, PREVIEW, "/").await;
    assert_eq!(before.status, StatusCode::OK);
    assert!(!before.text().contains("Hello there"));

    let page = get(&harness.editor, EDITOR, "/api/project").await.json()["project"]["pages"][0]
        ["id"]
        .as_str()
        .unwrap()
        .to_string();
    let reply = op(
        &harness,
        json!({"op": "addSection", "page": page, "kind": "TitleSlide", "fields": {"heading": "Hello there"}}),
    )
    .await;
    assert_eq!(reply["result"]["label"], "Added TitleSlide to Home");
    assert_eq!(reply["state"]["revision"], 2);
    assert_eq!(reply["state"]["canUndo"], true);
    let section = reply["result"]["created"].as_str().unwrap();

    let after = get(&harness.preview, PREVIEW, "/").await;
    let html = after.text();
    assert!(html.contains("<h1>Hello there</h1>"));
    assert!(html.contains(&format!("data-section-id=\"{section}\"")));
    assert!(html.contains("noindex, nofollow"));
    assert!(html.contains("/__tables/preview.js"));
    assert_eq!(after.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(after.headers["x-robots-tag"], "noindex, nofollow");

    let undone = post_json(&harness.editor, "/api/undo", json!(null)).await;
    assert_eq!(undone.status, StatusCode::OK);
    assert!(!get(&harness.preview, PREVIEW, "/")
        .await
        .text()
        .contains("Hello there"));
    let redone = post_json(&harness.editor, "/api/redo", json!(null))
        .await
        .json();
    assert_eq!(redone["state"]["canRedo"], false);
    assert!(get(&harness.preview, PREVIEW, "/")
        .await
        .text()
        .contains("Hello there"));
}

#[tokio::test]
async fn refused_edits_explain_themselves() {
    let harness = harness();
    let reply = post_json(
        &harness.editor,
        "/api/ops",
        json!({"op": "deletePage", "id": "ghost"}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json()["error"], "There is no page with the id ghost.");

    let reply = post_json(&harness.editor, "/api/ops", json!({"op": "noSuchOp"})).await;
    assert!(reply.status.is_client_error());
    let reply = post_json(&harness.editor, "/api/undo", json!(null)).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        get(&harness.editor, EDITOR, "/api/nope").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&harness.editor, EDITOR, "/api/state").await.json()["revision"],
        1
    );
}

#[tokio::test]
async fn other_sites_cannot_reach_the_editor() {
    let harness = harness();
    // DNS rebinding: the request arrives under a foreign host name.
    let rebound = get(&harness.editor, "evil.example:4700", "/api/project").await;
    assert_eq!(rebound.status, StatusCode::FORBIDDEN);
    assert!(!rebound.text().contains("pages"));
    assert_eq!(
        get(&harness.editor, "", "/api/state").await.status,
        StatusCode::FORBIDDEN
    );

    // A page on another site, or the preview itself, posting an edit.
    for origin in ["https://evil.example", "http://127.0.0.1:4701", "null"] {
        let request = editor_request(Method::POST, "/api/ops")
            .header(header::ORIGIN, origin)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"op": "addPage", "title": "X"}).to_string(),
            ))
            .unwrap();
        let reply = send(&harness.editor, request).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{origin}");
    }
    // A cross-site form cannot send JSON, so a post without it is refused.
    let request = editor_request(Method::POST, "/api/ops")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(
            json!({"op": "addPage", "title": "X"}).to_string(),
        ))
        .unwrap();
    assert!(send(&harness.editor, request)
        .await
        .status
        .is_client_error());
    assert_eq!(
        get(&harness.editor, EDITOR, "/api/state").await.json()["revision"],
        1
    );

    // The editor reached as localhost is the editor too.
    assert_eq!(
        get(&harness.editor, "localhost:4700", "/api/state")
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn publish_discard_changes_and_history() {
    let harness = harness();
    let changes = get(&harness.editor, EDITOR, "/api/changes").await.json();
    assert_eq!(changes["published"], false);

    let published = post_json(&harness.editor, "/api/publish", json!(null)).await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.text());
    let published = published.json();
    assert_eq!(published["state"]["unpublishedChanges"], false);
    assert!(published["result"]["files"].as_u64().unwrap() >= 5);
    let dist = harness.dir.path().join("dist");
    assert!(dist.join("index.html").is_file());
    assert!(dist.join("sitemap.xml").is_file());
    assert!(!std::fs::read_to_string(dist.join("index.html"))
        .unwrap()
        .contains("__tables"));

    op(&harness, json!({"op": "addPage", "title": "About"})).await;
    let changes = get(&harness.editor, EDITOR, "/api/changes").await.json();
    assert_eq!(changes["items"], json!(["Page About added"]));
    assert_eq!(
        get(&harness.preview, PREVIEW, "/about/").await.status,
        StatusCode::OK
    );
    assert!(
        !dist.join("about").exists(),
        "the draft is not published by editing"
    );

    let history = get(&harness.editor, EDITOR, "/api/history").await.json();
    assert_eq!(history["entries"][0]["label"], "Added page About");
    assert!(history["entries"][0].get("data").is_none());
    let entry = history["entries"][0]["id"].as_str().unwrap();
    let restored = post_json(
        &harness.editor,
        &format!("/api/history/{entry}/restore"),
        json!(null),
    )
    .await
    .json();
    assert_eq!(restored["result"], "Restored: removed page About");
    assert_eq!(restored["state"]["unpublishedChanges"], false);

    op(&harness, json!({"op": "addPage", "title": "Contact"})).await;
    let discarded = post_json(&harness.editor, "/api/discard", json!(null))
        .await
        .json();
    assert_eq!(discarded["state"]["unpublishedChanges"], false);
    assert_eq!(
        get(&harness.preview, PREVIEW, "/contact/").await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn seo_findings() {
    let harness = harness();
    let seo = get(&harness.editor, EDITOR, "/api/seo").await.json();
    let findings = seo["findings"].as_array().unwrap();
    assert!(findings
        .iter()
        .any(|f| f["severity"] == "warning" && f["message"] == "The page is empty."));
    assert!(
        get(&harness.editor, EDITOR, "/api/state").await.json()["seoWarnings"]
            .as_u64()
            .unwrap()
            >= 1
    );
}

#[tokio::test]
async fn uploads_round_trip() {
    let harness = harness();
    let upload = |name: &str, content_type: &str, body: &'static [u8]| {
        let request = editor_request(Method::POST, &format!("/api/uploads?name={name}"))
            .header(header::ORIGIN, format!("http://{EDITOR}"))
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(body))
            .unwrap();
        send(&harness.editor, request)
    };
    let stored = upload("My%20Logo.SVG", "application/octet-stream", b"<svg/>").await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.text());
    assert_eq!(stored.json()["result"]["url"], "/uploads/my-logo.svg");
    assert_eq!(
        upload("x.png", "image/png", b"x").await.status,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        upload("x.png", "application/octet-stream", b"")
            .await
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let list = get(&harness.editor, EDITOR, "/api/uploads").await.json();
    assert_eq!(list["uploads"][0]["name"], "my-logo.svg");
    assert_eq!(list["uploads"][0]["mimeType"], "image/svg+xml");

    let served = get(&harness.preview, PREVIEW, "/uploads/my-logo.svg").await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.headers[header::CONTENT_TYPE], "image/svg+xml");
    assert_eq!(served.body, b"<svg/>");
    for path in [
        "/uploads/../site.json.cms",
        "/uploads/%2e%2e/site.json.cms",
        "/uploads/..%2Fsite.json.cms",
    ] {
        let reply = get(&harness.preview, PREVIEW, path).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
        assert!(!reply.text().contains("\"pages\""), "{path}");
    }

    let request = editor_request(Method::DELETE, "/api/uploads/my-logo.svg")
        .header(header::ORIGIN, format!("http://{EDITOR}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&harness.editor, request).await.status, StatusCode::OK);
    assert_eq!(
        get(&harness.preview, PREVIEW, "/uploads/my-logo.svg")
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn preview_serves_assets_and_a_not_found_page() {
    let harness = harness();
    let css = get(&harness.preview, PREVIEW, "/assets/site.css").await;
    assert_eq!(css.status, StatusCode::OK);
    assert!(css.headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/css"));
    let bridge = get(&harness.preview, PREVIEW, "/__tables/preview.js").await;
    assert!(bridge.text().contains("tables:navigated"));
    let missing = get(&harness.preview, PREVIEW, "/nothing/here/").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert!(missing.text().contains("Page not found"));
}
