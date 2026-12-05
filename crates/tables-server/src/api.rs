//! The editor's JSON API.
//!
//! Everything the user interface does goes through here. The API is small
//! because editing itself is one endpoint: `POST /api/ops` takes an edit
//! operation (see `tables_core::ops`) and answers with the new state.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tables_core::model::Millis;
use tables_core::Op;
use tables_site::seo;

use crate::workspace::{Workspace, WorkspaceError};
use crate::{ui, AppState};

/// The largest upload the editor accepts.
const UPLOAD_LIMIT: usize = 64 * 1024 * 1024;

/// The editor: the user interface and the API.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/state", get(get_state))
        .route("/project", get(get_project))
        .route("/ops", post(post_op))
        .route("/undo", post(post_undo))
        .route("/redo", post(post_redo))
        .route("/history", get(get_history))
        .route("/history/{id}/restore", post(post_restore))
        .route("/changes", get(get_changes))
        .route("/publish", post(post_publish))
        .route("/discard", post(post_discard))
        .route("/seo", get(get_seo))
        .route("/uploads", get(get_uploads).post(post_upload))
        .route("/uploads/{name}", delete(delete_upload))
        .fallback(|| async { ApiError::not_found("There is no such API endpoint.") });
    Router::new()
        .route("/", get(ui::index))
        .route("/assets/editor.css", get(ui::stylesheet))
        .route("/assets/editor.js", get(ui::script))
        .nest("/api", api)
        .layer(DefaultBodyLimit::max(UPLOAD_LIMIT))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// Keeps other websites away from the editor.
///
/// A page on any site can make the browser send requests to a server on this
/// machine. Two checks stop that from reaching the project:
///
/// * the `Host` must be the editor's own address, which defeats DNS
///   rebinding (a hostile domain pointed at 127.0.0.1), and
/// * a request that changes something must come from the editor's own
///   pages, judged by `Origin`. The preview is a different origin and so is
///   refused too.
async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !state.allowed_hosts.iter().any(|allowed| allowed == host) {
        return ApiError::new(StatusCode::FORBIDDEN, "This address is not the editor's.")
            .into_response();
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
        let own = |origin: &str| {
            origin
                .strip_prefix("http://")
                .is_some_and(|rest| state.allowed_hosts.iter().any(|h| h == rest))
        };
        if origin.is_some_and(|origin| !own(origin)) {
            return ApiError::new(
                StatusCode::FORBIDDEN,
                "Changes are accepted from the editor only.",
            )
            .into_response();
        }
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::X_FRAME_OPTIONS,
        header::HeaderValue::from_static("DENY"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

/// An error as the API reports it: a status and a sentence for the user.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        ApiError {
            status,
            message: message.into(),
        }
    }

    fn not_found(message: &str) -> Self {
        ApiError::new(StatusCode::NOT_FOUND, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": self.message}))).into_response()
    }
}

impl From<WorkspaceError> for ApiError {
    fn from(error: WorkspaceError) -> Self {
        let status = if error.is_invalid() {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        ApiError::new(status, error.to_string())
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

/// Where the editor stands: enough for the toolbar.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorState {
    pub name: String,
    pub file: String,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub unpublished_changes: bool,
    pub published_at: Option<Millis>,
    pub publish_folder: String,
    pub preview_origin: String,
    /// What would stop a publish: repeated or empty slugs.
    pub problems: Vec<String>,
    pub seo_warnings: usize,
}

fn editor_state(state: &AppState, workspace: &Workspace) -> EditorState {
    let findings = seo::audit(workspace.project());
    EditorState {
        name: workspace.name().to_string(),
        file: workspace.path().display().to_string(),
        revision: workspace.revision(),
        can_undo: workspace.can_undo(),
        can_redo: workspace.can_redo(),
        unpublished_changes: workspace.has_unpublished_changes(),
        published_at: workspace.published_at(),
        publish_folder: workspace.out_dir().display().to_string(),
        preview_origin: state.preview_origin.clone(),
        problems: workspace.project().validate(),
        seo_warnings: findings
            .iter()
            .filter(|f| f.severity == seo::Severity::Warning)
            .count(),
    }
}

/// Runs a change, tells the preview about it, and answers with the new state
/// next to whatever the change itself returned.
fn change<T: Serialize>(
    state: &AppState,
    run: impl FnOnce(&mut Workspace) -> Result<T, WorkspaceError>,
) -> ApiResult<Value> {
    let mut workspace = state.workspace();
    let result = run(&mut workspace)?;
    state.announce(workspace.revision());
    Ok(Json(
        json!({"result": result, "state": editor_state(state, &workspace)}),
    ))
}

async fn get_state(State(state): State<AppState>) -> Json<EditorState> {
    Json(editor_state(&state, &state.workspace()))
}

async fn get_project(State(state): State<AppState>) -> Json<Value> {
    let workspace = state.workspace();
    Json(json!({
        "project": workspace.project(),
        "state": editor_state(&state, &workspace),
        "sectionKinds": tables_site::sections::KINDS,
    }))
}

async fn post_op(State(state): State<AppState>, Json(op): Json<Op>) -> ApiResult<Value> {
    change(&state, |workspace| workspace.apply(op))
}

async fn post_undo(State(state): State<AppState>) -> ApiResult<Value> {
    change(&state, Workspace::undo)
}

async fn post_redo(State(state): State<AppState>) -> ApiResult<Value> {
    change(&state, Workspace::redo)
}

async fn get_history(State(state): State<AppState>) -> Json<Value> {
    let workspace = state.workspace();
    // The list leaves the recorded data out; a restore names the entry.
    let entries: Vec<Value> = workspace
        .history()
        .entries
        .iter()
        .map(|entry| {
            json!({
                "id": entry.id, "timestamp": entry.timestamp, "label": entry.label,
                "kind": entry.kind, "target": entry.target, "title": entry.title,
            })
        })
        .collect();
    Json(json!({"entries": entries}))
}

async fn post_restore(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Value> {
    change(&state, |workspace| workspace.restore(&id))
}

async fn get_changes(State(state): State<AppState>) -> Json<Value> {
    Json(json!(state.workspace().changes()))
}

async fn post_publish(State(state): State<AppState>) -> ApiResult<Value> {
    change(&state, Workspace::publish)
}

async fn post_discard(State(state): State<AppState>) -> ApiResult<Value> {
    change(&state, Workspace::discard)
}

async fn get_seo(State(state): State<AppState>) -> Json<Value> {
    let workspace = state.workspace();
    let findings: Vec<Value> = seo::audit(workspace.project())
        .into_iter()
        .map(|finding| {
            json!({
                "severity": match finding.severity {
                    seo::Severity::Warning => "warning",
                    seo::Severity::Advice => "advice",
                },
                "path": finding.path,
                "message": finding.message,
            })
        })
        .collect();
    Json(json!({"findings": findings}))
}

async fn get_uploads(State(state): State<AppState>) -> ApiResult<Value> {
    Ok(Json(json!({"uploads": state.workspace().uploads()?})))
}

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
}

/// Stores the request body as a file named by `?name=`.
async fn post_upload(
    State(state): State<AppState>,
    Query(query): Query<UploadQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Value> {
    // A plain HTML form on another site cannot send this content type, which
    // backs up the origin check for browsers that leave `Origin` out.
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if content_type != "application/octet-stream" {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Send the file as application/octet-stream.",
        ));
    }
    if body.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The file is empty.",
        ));
    }
    change(&state, |workspace| workspace.add_upload(&query.name, &body))
}

async fn delete_upload(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Value> {
    change(&state, |workspace| workspace.delete_upload(&name))
}
