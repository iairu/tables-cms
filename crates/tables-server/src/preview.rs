//! The preview: the draft as a real site.
//!
//! The pages come straight from memory (the workspace rebuilds them after
//! every change), uploads come from the uploads folder. Each preview page
//! listens on `/__tables/events` and reloads when the draft changes, so a
//! preview open in another window or on a phone follows the editor too.

use std::convert::Infallible;

use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tables_core::mime::guess_mime_type;
use tokio_stream::wrappers::WatchStream;
use tokio_stream::{Stream, StreamExt};

use crate::Shared;

/// The preview site.
pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/__tables/events", get(events))
        .fallback(serve)
        .with_state(state)
}

/// The draft's revision, sent now and again on every change.
async fn events(State(state): State<Shared>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = WatchStream::new(state.revisions()).map(|revision| {
        Ok(Event::default()
            .event("revision")
            .data(revision.to_string()))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

fn file_response(status: StatusCode, path: &str, body: Vec<u8>) -> Response {
    let mime = guess_mime_type(std::path::Path::new(path));
    let mut response = (status, body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    // The draft changes under the same addresses, so nothing may be cached.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    response
}

async fn serve(State(state): State<Shared>, request: Request) -> Response {
    // The preview only reads.
    if request.method() != axum::http::Method::GET && request.method() != axum::http::Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = request.uri().path().to_string();
    let decoded = percent_decode(&path);

    if let Some(name) = decoded.strip_prefix("/uploads/") {
        let found = state.lock().upload_path(name);
        if let Some(file) = found {
            if let Ok(bytes) = tokio::fs::read(&file).await {
                return file_response(StatusCode::OK, name, bytes);
            }
        }
    }

    let site = state.lock().preview();
    if let Some((file, bytes)) = site.resolve(&decoded) {
        return file_response(StatusCode::OK, file, bytes.to_vec());
    }
    match site.files.get("404.html") {
        Some(page) => file_response(StatusCode::NOT_FOUND, "404.html", page.clone()),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Decodes `%20` and the like in a URL path. Bytes that do not form UTF-8
/// are replaced, and a malformed escape is kept as it is.
fn percent_decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn decodes_escapes() {
        assert_eq!(percent_decode("/uploads/a%20b.png"), "/uploads/a b.png");
        assert_eq!(percent_decode("/%C4%BDuba/"), "/Ľuba/");
        assert_eq!(percent_decode("/100%"), "/100%");
        assert_eq!(percent_decode("/a%2"), "/a%2");
        assert_eq!(percent_decode("/a%zz"), "/a%zz");
        assert_eq!(percent_decode("/plain/"), "/plain/");
    }
}
