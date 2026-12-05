//! The preview over HTTP, without a socket: requests go straight into the
//! router, and edits go through the workspace the way the editor makes them.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::json;
use tables_core::{Op, Project, ProjectFile};
use tables_server::{preview, Shared, Workspace};
use tempfile::TempDir;
use tower::ServiceExt;

struct Harness {
    _dir: TempDir,
    shared: Shared,
    router: Router,
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("site.json.cms");
    let mut project = Project::starter("Site");
    project.settings.domain = "example.com".into();
    ProjectFile::new("site", project).save(&path).unwrap();
    let shared = Shared::new(Workspace::open(&path, None).unwrap());
    Harness {
        router: preview::router(shared.clone()),
        shared,
        _dir: dir,
    }
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

async fn request(router: &Router, method: Method, path: &str) -> Reply {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .unwrap();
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

async fn get(router: &Router, path: &str) -> Reply {
    request(router, Method::GET, path).await
}

#[tokio::test]
async fn an_edit_shows_in_the_preview_at_once() {
    let harness = harness();
    let before = get(&harness.router, "/").await;
    assert_eq!(before.status, StatusCode::OK);
    assert!(!before.text().contains("Hello there"));

    let mut revisions = harness.shared.revisions();
    let page = harness.shared.lock().project().pages[0].id.clone();
    harness
        .shared
        .change(|workspace| {
            workspace.apply(Op::AddSection {
                page,
                lang: None,
                kind: "TitleSlide".into(),
                fields: json!({"heading": "Hello there"})
                    .as_object()
                    .unwrap()
                    .clone(),
                index: None,
            })
        })
        .unwrap();
    assert!(
        revisions.has_changed().unwrap(),
        "open preview pages are told to reload"
    );
    assert_eq!(*revisions.borrow_and_update(), 2);

    let after = get(&harness.router, "/").await;
    let html = after.text();
    assert!(html.contains("<h1>Hello there</h1>"));
    assert!(html.contains("noindex, nofollow"));
    assert!(html.contains("/__tables/preview.js"));
    assert_eq!(after.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(after.headers["x-robots-tag"], "noindex, nofollow");

    harness.shared.change(Workspace::undo).unwrap();
    assert!(!get(&harness.router, "/")
        .await
        .text()
        .contains("Hello there"));
}

#[tokio::test]
async fn the_preview_shows_the_draft_not_the_published_site() {
    let harness = harness();
    harness.shared.change(Workspace::publish).unwrap();
    harness
        .shared
        .change(|w| {
            w.apply(Op::AddPage {
                title: "About".into(),
                slug: None,
                index: None,
            })
        })
        .unwrap();
    assert_eq!(get(&harness.router, "/about/").await.status, StatusCode::OK);
    assert_eq!(get(&harness.router, "/about").await.status, StatusCode::OK);
    harness.shared.change(Workspace::discard).unwrap();
    assert_eq!(
        get(&harness.router, "/about/").await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn the_preview_cannot_change_anything() {
    let harness = harness();
    for method in [Method::POST, Method::PUT, Method::DELETE, Method::PATCH] {
        for path in ["/", "/api/ops", "/uploads/x.png", "/__tables/events"] {
            let reply = request(&harness.router, method.clone(), path).await;
            assert!(
                reply.status == StatusCode::METHOD_NOT_ALLOWED
                    || reply.status == StatusCode::NOT_FOUND,
                "{method} {path} gave {}",
                reply.status
            );
        }
    }
    assert_eq!(harness.shared.lock().revision(), 1);
}

#[tokio::test]
async fn uploads_are_served_and_nothing_else_from_disk() {
    let harness = harness();
    harness
        .shared
        .change(|w| w.add_upload("My Logo.SVG", b"<svg/>"))
        .unwrap();
    let served = get(&harness.router, "/uploads/my-logo.svg").await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.headers[header::CONTENT_TYPE], "image/svg+xml");
    assert_eq!(served.body, b"<svg/>");
    for path in [
        "/uploads/../site.json.cms",
        "/uploads/%2e%2e/site.json.cms",
        "/uploads/..%2Fsite.json.cms",
        "/uploads/..%5Csite.json.cms",
        "/site.json.cms",
        "/.tables/site/history.json",
    ] {
        let reply = get(&harness.router, path).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
        assert!(!reply.text().contains("\"pages\""), "{path}");
    }
    harness
        .shared
        .change(|w| w.delete_upload("my-logo.svg"))
        .unwrap();
    assert_eq!(
        get(&harness.router, "/uploads/my-logo.svg").await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn assets_and_the_not_found_page() {
    let harness = harness();
    let css = get(&harness.router, "/assets/site.css").await;
    assert_eq!(css.status, StatusCode::OK);
    assert!(css.headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/css"));
    assert!(get(&harness.router, "/__tables/preview.js")
        .await
        .text()
        .contains("EventSource"));
    let missing = get(&harness.router, "/nothing/here/").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert!(missing.text().contains("Page not found"));
}

#[tokio::test]
async fn a_real_listener_serves_the_preview() {
    let harness = harness();
    let server =
        tables_server::PreviewServer::bind(harness.shared.clone(), "127.0.0.1".parse().unwrap(), 0)
            .await
            .unwrap();
    assert!(server.url.starts_with("http://127.0.0.1:"));
    let addr = server
        .url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(server.run(async {
        let _ = stopped.await;
    }));

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(&addr).await.unwrap();
    stream
        .write_all(
            format!("GET / HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .await
        .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(reply.contains("<title>Site</title>"));

    stop.send(()).unwrap();
    running.await.unwrap().unwrap();
}
