//! Multiplayer synchronization server powered by `axum`, [`canvas_core`], and SQLite.
//!
//! Boundary rule: all document invariants delegate to `canvas_core`, all SQL lives in `store`,
//! and all callers authenticate via server-derived `ClientId` and per-project roles (`T003`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use canvas_core::{
    NodeId, Op, ProjectEnvelope, ProjectId, ProjectSummary, SaveStatus, VisibleNode,
};
use collab_server::auth::{
    ApiError, AuthRegistry, Role, SessionIdentity, MAX_HTTP_BODY_BYTES, MAX_WS_FRAME_BYTES,
};
use collab_server::store::ProjectStore;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tracing::{info, warn};

#[derive(Clone)]
struct RoomEvent {
    origin_conn_id: Option<u64>,
    payload: String,
}

const ALLOWED_ORIGINS: [&str; 3] = [
    "http://127.0.0.1:4173",
    "http://127.0.0.1:5173",
    "http://localhost:5173",
];

#[derive(Clone)]
struct AppState {
    store: Arc<ProjectStore>,
    auth: Arc<AuthRegistry>,
    rooms: Arc<Mutex<BTreeMap<ProjectId, broadcast::Sender<RoomEvent>>>>,
    next_conn_id: Arc<AtomicU64>,
    peer_editor_token: Option<String>,
}

#[derive(Deserialize)]
struct WsAuthQuery {
    token: Option<String>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    project_count: usize,
}

#[derive(Serialize)]
struct ProjectSummaryDto {
    id: String,
    name: String,
    save_status: SaveStatus,
    state_hash: String,
    node_count: usize,
}

impl From<ProjectSummary> for ProjectSummaryDto {
    fn from(s: ProjectSummary) -> Self {
        Self {
            id: s.id.as_str().to_string(),
            name: s.name,
            save_status: s.save_status,
            state_hash: format!("{:016x}", s.state_hash),
            node_count: s.node_count,
        }
    }
}

#[derive(Serialize)]
struct ProjectListResponse {
    projects: Vec<ProjectSummaryDto>,
}

#[derive(Serialize)]
struct SessionResponse {
    user_id: String,
    client_id: u64,
}

#[derive(Deserialize)]
struct CreateProjectRequest {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct ProjectDetailResponse {
    project: ProjectSummaryDto,
    visible_nodes: Vec<VisibleNode>,
    /// Persisted op log in `seq` order, for reconnect catch-up (`T018`).
    ops: Vec<Op>,
    head_seq: u64,
    /// Latest snapshot for catch-up after compaction pruned the log (`T027`).
    snapshot: Option<collab_server::store::SnapshotCatchUp>,
}

#[derive(Deserialize)]
struct CreateSnapshotRequest {
    label: String,
}

#[derive(Serialize)]
struct CreateSnapshotResponse {
    version_id: u64,
    state_hash: String,
}

#[derive(Deserialize)]
struct CompactProjectRequest {
    #[serde(default)]
    label: Option<String>,
}

#[derive(Serialize)]
struct CompactProjectResponse {
    version_id: u64,
    state_hash: String,
    at_op_seq: u64,
    pruned_ops: u64,
}

#[derive(Serialize)]
struct WsAckResponse {
    kind: &'static str,
    project_id: String,
    head_seq: u64,
    state_hash: String,
    newly_applied: bool,
}

#[derive(Deserialize)]
struct PresenceInput {
    #[serde(default)]
    client_id: Option<u64>,
    x: f64,
    y: f64,
    #[serde(default)]
    selected_id: Option<NodeId>,
}

#[derive(Deserialize)]
struct PresenceLeaveInput {
    #[serde(default)]
    client_id: Option<u64>,
}

#[derive(Serialize)]
struct WsPresenceBroadcast {
    kind: &'static str,
    project_id: String,
    client_id: u64,
    user_id: String,
    x: f64,
    y: f64,
    selected_id: Option<NodeId>,
}

#[derive(Serialize)]
struct WsPresenceLeaveBroadcast {
    kind: &'static str,
    project_id: String,
    client_id: u64,
}

fn new_app_state(store: ProjectStore, auth: AuthRegistry) -> AppState {
    AppState {
        store: Arc::new(store),
        auth: Arc::new(auth),
        rooms: Arc::new(Mutex::new(BTreeMap::new())),
        next_conn_id: Arc::new(AtomicU64::new(1)),
        peer_editor_token: None,
    }
}

fn origin_allowed(origin: &str) -> bool {
    ALLOWED_ORIGINS.contains(&origin)
}

fn apply_cors_headers(headers: &mut HeaderMap, origin: &str) {
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization, content-type"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
}

async fn cors_middleware(request: Request, next: Next) -> Response {
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .filter(|origin| origin_allowed(origin))
        .map(str::to_owned);
    if request.method() == Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        if let Some(origin) = origin.as_deref() {
            apply_cors_headers(response.headers_mut(), origin);
        }
        return response;
    }
    let mut response = next.run(request).await;
    if let Some(origin) = origin.as_deref() {
        apply_cors_headers(response.headers_mut(), origin);
    }
    response
}

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/v1/session", get(session_identity))
        .route("/api/v1/projects", get(list_projects).post(create_project))
        .route("/api/v1/projects/:id", get(get_project))
        .route("/api/v1/projects/:id/snapshots", post(create_snapshot))
        .route("/api/v1/projects/:id/compact", post(compact_project))
        .route("/ws/v1/projects/:id", get(ws_project_handler))
        .layer(middleware::from_fn(cors_middleware))
        .layer(DefaultBodyLimit::max(MAX_HTTP_BODY_BYTES))
        .with_state(state)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let db_path = std::env::var("COLLAB_DB").unwrap_or_else(|_| "collab_projects.db".to_string());
    let store = match ProjectStore::open_file(Path::new(&db_path)) {
        Ok(s) => s,
        Err(err) => {
            warn!("failed to open sqlite store: {err}");
            return;
        }
    };
    let auth = AuthRegistry::new(
        ALLOWED_ORIGINS
            .iter()
            .map(|origin| (*origin).to_string())
            .collect(),
    );
    let dev_token = std::env::var("COLLAB_DEV_TOKEN").ok();
    let peer_token = std::env::var("COLLAB_DEV_PEER_TOKEN").ok();
    if let Some(token) = dev_token.as_deref() {
        let _ = auth.register_session(
            token,
            SessionIdentity {
                user_id: "alice".to_string(),
                client_id: canvas_core::ClientId(1),
                project_roles: BTreeMap::new(),
            },
        );
    }
    if let Some(token) = peer_token.as_deref() {
        let _ = auth.register_session(
            token,
            SessionIdentity {
                user_id: "bob".to_string(),
                client_id: canvas_core::ClientId(20),
                project_roles: BTreeMap::new(),
            },
        );
    }
    let mut state = new_app_state(store, auth);
    if dev_token.is_some() {
        state.peer_editor_token = peer_token;
    }
    let app = build_router(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], 8787));
    info!("collab-server listening on {addr}");

    match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => {
            if let Err(err) = axum::serve(listener, app).await {
                warn!("server exited with error: {err}");
            }
        }
        Err(err) => {
            warn!("failed to bind {addr}: {err}");
        }
    }
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let project_count = state.store.list_projects().map_or(0, |p| p.len());
    Json(HealthResponse {
        status: "ok",
        project_count,
    })
}

/// Returns the authenticated session's server-derived identity, so clients
/// can adopt its `ClientId` before sending any ops (`T017`).
async fn session_identity(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<SessionResponse>, ApiError> {
    state.auth.check_origin(&headers)?;
    let (_, identity) = state.auth.authenticate_headers(&headers)?;
    Ok(Json(SessionResponse {
        user_id: identity.user_id,
        client_id: identity.client_id.0,
    }))
}

async fn list_projects(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ProjectListResponse>, ApiError> {
    state.auth.check_origin(&headers)?;
    let (_, identity) = state.auth.authenticate_headers(&headers)?;
    let all = state.store.list_projects()?;
    let projects = all
        .into_iter()
        .filter(|summary| identity.project_roles.contains_key(&summary.id))
        .map(ProjectSummaryDto::from)
        .collect();
    Ok(Json(ProjectListResponse { projects }))
}

async fn create_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateProjectRequest>,
) -> Result<(StatusCode, Json<ProjectSummaryDto>), ApiError> {
    state.auth.check_origin(&headers)?;
    let (token, _) = state.auth.authenticate_headers(&headers)?;
    let summary = state.store.create_project(&req.id, &req.name)?;
    state
        .auth
        .grant_project_role(&token, summary.id.clone(), Role::Owner)?;
    if let Some(peer) = state.peer_editor_token.as_deref() {
        let _ = state
            .auth
            .grant_project_role(peer, summary.id.clone(), Role::Editor);
    }
    Ok((StatusCode::CREATED, Json(ProjectSummaryDto::from(summary))))
}

async fn get_project(
    State(state): State<AppState>,
    AxumPath(raw_id): AxumPath<String>,
    headers: HeaderMap,
) -> Result<Json<ProjectDetailResponse>, ApiError> {
    state.auth.check_origin(&headers)?;
    let (_, identity) = state.auth.authenticate_headers(&headers)?;
    let project_id = parse_project_id(&raw_id)?;
    state
        .auth
        .authorize_project(&identity, &project_id, false)?;

    let entry = state.store.load_project(&project_id)?;
    let visible_nodes = entry.doc.scene.visible_nodes();
    let (head_seq, ops) = state.store.project_ops(&project_id)?;
    let snapshot = state.store.latest_snapshot(&project_id)?;
    Ok(Json(ProjectDetailResponse {
        project: ProjectSummaryDto::from(entry.summary()),
        visible_nodes,
        ops,
        head_seq,
        snapshot,
    }))
}

async fn create_snapshot(
    State(state): State<AppState>,
    AxumPath(raw_id): AxumPath<String>,
    headers: HeaderMap,
    Json(req): Json<CreateSnapshotRequest>,
) -> Result<(StatusCode, Json<CreateSnapshotResponse>), ApiError> {
    state.auth.check_origin(&headers)?;
    let (_, identity) = state.auth.authenticate_headers(&headers)?;
    let project_id = parse_project_id(&raw_id)?;
    state.auth.authorize_project(&identity, &project_id, true)?;

    let version_id = state.store.create_snapshot(&project_id, &req.label)?;
    let entry = state.store.load_project(&project_id)?;
    Ok((
        StatusCode::CREATED,
        Json(CreateSnapshotResponse {
            version_id,
            state_hash: format!("{:016x}", entry.doc.state_hash()),
        }),
    ))
}

/// Compacts a project into a durable snapshot and prunes ops at or below
/// the snapshot seq (`T019`). Requires a write role, like snapshot creation.
async fn compact_project(
    State(state): State<AppState>,
    AxumPath(raw_id): AxumPath<String>,
    headers: HeaderMap,
    Json(req): Json<CompactProjectRequest>,
) -> Result<(StatusCode, Json<CompactProjectResponse>), ApiError> {
    state.auth.check_origin(&headers)?;
    let (_, identity) = state.auth.authenticate_headers(&headers)?;
    let project_id = parse_project_id(&raw_id)?;
    state.auth.authorize_project(&identity, &project_id, true)?;

    let label = req.label.as_deref().unwrap_or("compaction");
    let result = state.store.compact_project(&project_id, label)?;
    Ok((
        StatusCode::CREATED,
        Json(CompactProjectResponse {
            version_id: result.version_id,
            state_hash: format!("{:016x}", result.state_hash),
            at_op_seq: result.at_seq,
            pruned_ops: result.pruned_ops,
        }),
    ))
}

async fn ws_project_handler(
    ws: WebSocketUpgrade,
    AxumPath(raw_id): AxumPath<String>,
    Query(query): Query<WsAuthQuery>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    state.auth.check_origin(&headers)?;
    let identity = if headers.contains_key(header::AUTHORIZATION) {
        state.auth.authenticate_headers(&headers)?.1
    } else if let Some(token) = query.token.as_deref() {
        state.auth.authenticate_token(token)?.1
    } else {
        return Err(ApiError::unauthorized(
            "missing_auth",
            "missing authorization header",
        ));
    };
    let project_id = parse_project_id(&raw_id)?;
    let role = state
        .auth
        .authorize_project(&identity, &project_id, false)?;

    // Ensure the project exists before upgrading to WebSocket.
    let _ = state.store.load_project(&project_id)?;
    let room_tx = room_sender(&state, &project_id)?;

    Ok(ws
        .max_message_size(MAX_WS_FRAME_BYTES)
        .on_upgrade(move |socket| {
            handle_project_socket(socket, state, project_id, identity, role, room_tx)
        }))
}

struct WsConnCtx {
    socket: WebSocket,
    state: AppState,
    project_id: ProjectId,
    identity: SessionIdentity,
    role: Role,
    room_tx: broadcast::Sender<RoomEvent>,
    conn_id: u64,
    sent_presence: bool,
}

async fn handle_project_socket(
    socket: WebSocket,
    state: AppState,
    project_id: ProjectId,
    identity: SessionIdentity,
    role: Role,
    room_tx: broadcast::Sender<RoomEvent>,
) {
    let conn_id = state.next_conn_id.fetch_add(1, Ordering::Relaxed);
    let mut rx = room_tx.subscribe();
    let mut ctx = WsConnCtx {
        socket,
        state,
        project_id,
        identity,
        role,
        room_tx,
        conn_id,
        sent_presence: false,
    };

    loop {
        tokio::select! {
            incoming = ctx.socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if matches!(handle_ws_text_frame(&mut ctx, text).await, ControlFlow::Break(())) {
                            break;
                        }
                    }
                    Some(Ok(Message::Binary(_))) => {
                        let err = ApiError::bad_request("unsupported_binary", "binary frames not supported");
                        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    _ => {}
                }
            }
            broadcast_msg = rx.recv() => {
                if let Ok(event) = broadcast_msg {
                    if event.origin_conn_id == Some(ctx.conn_id) {
                        continue;
                    }
                    if ctx.socket.send(Message::Text(event.payload)).await.is_err() {
                        break;
                    }
                }
            }
        }
    }

    if ctx.sent_presence {
        broadcast_presence_leave(&ctx);
    }
}

async fn handle_ws_text_frame(ctx: &mut WsConnCtx, text: String) -> ControlFlow<()> {
    if text.len() > MAX_WS_FRAME_BYTES {
        let err = ApiError::bad_request("frame_too_large", "message exceeds 64 KiB limit");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return ControlFlow::Break(());
    }

    let Ok(raw_val) = serde_json::from_str::<serde_json::Value>(&text) else {
        let err = ApiError::bad_request("invalid_op_json", "malformed op payload");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return ControlFlow::Continue(());
    };

    match raw_val.get("kind").and_then(serde_json::Value::as_str) {
        Some("presence") => {
            handle_presence_frame(ctx, raw_val).await;
            return ControlFlow::Continue(());
        }
        Some("presence_leave") => {
            handle_presence_leave_frame(ctx, raw_val).await;
            return ControlFlow::Continue(());
        }
        _ => {}
    }

    handle_op_frame(ctx, raw_val, text).await;
    ControlFlow::Continue(())
}

async fn handle_presence_frame(ctx: &mut WsConnCtx, raw_val: serde_json::Value) {
    let Ok(input) = serde_json::from_value::<PresenceInput>(raw_val) else {
        let err = ApiError::bad_request("invalid_presence", "malformed presence payload");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return;
    };
    if let Some(claimed) = input.client_id {
        if claimed != ctx.identity.client_id.0 {
            let err = ApiError::forbidden(
                "client_id_spoofed",
                "presence client_id does not match session",
            );
            let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
            return;
        }
    }
    if !input.x.is_finite() || !input.y.is_finite() {
        let err = ApiError::bad_request("invalid_presence", "cursor coordinates must be finite");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return;
    }

    let msg = WsPresenceBroadcast {
        kind: "presence",
        project_id: ctx.project_id.as_str().to_string(),
        client_id: ctx.identity.client_id.0,
        user_id: ctx.identity.user_id.clone(),
        x: input.x,
        y: input.y,
        selected_id: input.selected_id,
    };
    if let Ok(payload) = serde_json::to_string(&msg) {
        ctx.sent_presence = true;
        let _ = ctx.room_tx.send(RoomEvent {
            origin_conn_id: Some(ctx.conn_id),
            payload,
        });
    }
}

async fn handle_presence_leave_frame(ctx: &mut WsConnCtx, raw_val: serde_json::Value) {
    let Ok(input) = serde_json::from_value::<PresenceLeaveInput>(raw_val) else {
        let err = ApiError::bad_request("invalid_presence", "malformed presence leave payload");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return;
    };
    if let Some(claimed) = input.client_id {
        if claimed != ctx.identity.client_id.0 {
            let err = ApiError::forbidden(
                "client_id_spoofed",
                "presence client_id does not match session",
            );
            let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
            return;
        }
    }
    ctx.sent_presence = false;
    broadcast_presence_leave(ctx);
}

fn broadcast_presence_leave(ctx: &WsConnCtx) {
    let msg = WsPresenceLeaveBroadcast {
        kind: "presence_leave",
        project_id: ctx.project_id.as_str().to_string(),
        client_id: ctx.identity.client_id.0,
    };
    if let Ok(payload) = serde_json::to_string(&msg) {
        let _ = ctx.room_tx.send(RoomEvent {
            origin_conn_id: Some(ctx.conn_id),
            payload,
        });
    }
}

async fn handle_op_frame(ctx: &mut WsConnCtx, raw_val: serde_json::Value, text: String) {
    if !ctx.role.can_write() {
        let err = ApiError::forbidden("viewer_read_only", "viewer role cannot mutate project");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return;
    }
    let Ok(op) = serde_json::from_value::<Op>(raw_val) else {
        let err = ApiError::bad_request("invalid_op_json", "malformed op payload");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return;
    };
    if op.id.client != ctx.identity.client_id {
        let err = ApiError::forbidden("client_id_spoofed", "op client_id does not match session");
        let _ = ctx.socket.send(Message::Text(err.to_json_string())).await;
        return;
    }
    let envelope = ProjectEnvelope {
        project_id: ctx.project_id.clone(),
        op,
    };
    match ctx.state.store.append_op(&envelope) {
        Ok(res) => {
            let ack = WsAckResponse {
                kind: "ack",
                project_id: ctx.project_id.as_str().to_string(),
                head_seq: res.head_seq,
                state_hash: format!("{:016x}", res.state_hash),
                newly_applied: res.newly_applied,
            };
            if let Ok(ack_json) = serde_json::to_string(&ack) {
                let _ = ctx.socket.send(Message::Text(ack_json)).await;
            }
            if res.newly_applied {
                let _ = ctx.room_tx.send(RoomEvent {
                    origin_conn_id: None,
                    payload: text,
                });
            }
        }
        Err(err) => {
            let api_err = ApiError::from(err);
            let _ = ctx
                .socket
                .send(Message::Text(api_err.to_json_string()))
                .await;
        }
    }
}

fn parse_project_id(raw: &str) -> Result<ProjectId, ApiError> {
    ProjectId::parse(raw)
        .ok_or_else(|| ApiError::bad_request("invalid_project_id", "invalid project id"))
}

fn room_sender(
    state: &AppState,
    project_id: &ProjectId,
) -> Result<broadcast::Sender<RoomEvent>, ApiError> {
    let mut rooms = state.rooms.lock().map_err(|_| ApiError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        code: "room_lock_poisoned",
        message: "room hub unavailable".to_string(),
    })?;
    Ok(rooms
        .entry(project_id.clone())
        .or_insert_with(|| {
            let (tx, _rx) = broadcast::channel(1024);
            tx
        })
        .clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use canvas_core::{ClientId, Command, Document, NodeKind};
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::Message as ClientMsg;

    async fn spawn_test_server() -> Option<(SocketAddr, AppState)> {
        let store = ProjectStore::open_in_memory().ok()?;
        let auth = AuthRegistry::new(vec!["http://127.0.0.1:4173".to_string()]);
        let state = new_app_state(store, auth);
        let app = build_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.ok()?;
        let addr = listener.local_addr().ok()?;
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Some((addr, state))
    }

    async fn http_call(
        addr: SocketAddr,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&str>,
    ) -> (u16, String) {
        let Ok(mut stream) = tokio::net::TcpStream::connect(addr).await else {
            return (0, String::new());
        };
        let payload = body.unwrap_or("");
        let auth_hdr = token.map_or_else(String::new, |t| format!("Authorization: Bearer {t}\r\n"));
        let content_hdr = if body.is_some() {
            format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                payload.len()
            )
        } else {
            String::new()
        };
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{auth_hdr}{content_hdr}Connection: close\r\n\r\n{payload}"
        );
        let _ = stream.write_all(req.as_bytes()).await;
        let mut raw = String::new();
        let _ = stream.read_to_string(&mut raw).await;
        let status = raw
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .unwrap_or(0);
        let resp_body = raw
            .split_once("\r\n\r\n")
            .map_or_else(String::new, |(_, b)| b.to_string());
        (status, resp_body)
    }

    fn ws_request(
        url: &str,
        token: Option<&str>,
        origin: Option<&str>,
    ) -> Option<tokio_tungstenite::tungstenite::handshake::client::Request> {
        let mut req = url.into_client_request().ok()?;
        if let Some(t) = token {
            if let Ok(val) = format!("Bearer {t}").parse() {
                req.headers_mut().insert("Authorization", val);
            }
        }
        if let Some(orig) = origin {
            if let Ok(val) = orig.parse() {
                req.headers_mut().insert("Origin", val);
            }
        }
        Some(req)
    }

    fn register_user(
        state: &AppState,
        token: &str,
        user: &str,
        client: u64,
        roles: Vec<(&str, Role)>,
    ) {
        let mut map = BTreeMap::new();
        for (raw_pid, role) in roles {
            if let Some(pid) = ProjectId::parse(raw_pid) {
                map.insert(pid, role);
            }
        }
        let _ = state.auth.register_session(
            token,
            SessionIdentity {
                user_id: user.to_string(),
                client_id: ClientId(client),
                project_roles: map,
            },
        );
    }

    #[tokio::test]
    async fn authenticated_multi_project_sync_and_snapshot() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };
        register_user(&state, "tok-alice", "alice", 10, vec![]);
        register_user(&state, "tok-bob", "bob", 20, vec![("proj-a", Role::Editor)]);

        let (st, _) = http_call(
            addr,
            "POST",
            "/api/v1/projects",
            Some("tok-alice"),
            Some(r#"{"id":"proj-a","name":"Alpha"}"#),
        )
        .await;
        assert_eq!(st, 201);

        // Connect identity: session returns the server-derived ClientId.
        let (sess_st, sess_body) =
            http_call(addr, "GET", "/api/v1/session", Some("tok-alice"), None).await;
        assert_eq!(sess_st, 200);
        assert!(sess_body.contains("\"client_id\":10"));
        assert!(sess_body.contains("\"user_id\":\"alice\""));
        let (sess_bob_st, sess_bob_body) =
            http_call(addr, "GET", "/api/v1/session", Some("tok-bob"), None).await;
        assert_eq!(sess_bob_st, 200);
        assert!(sess_bob_body.contains("\"client_id\":20"));

        let ws_url = format!("ws://{addr}/ws/v1/projects/proj-a");
        let (Some(req_a), Some(req_b)) = (
            ws_request(&ws_url, Some("tok-alice"), Some("http://127.0.0.1:4173")),
            ws_request(&ws_url, Some("tok-bob"), Some("http://127.0.0.1:4173")),
        ) else {
            return;
        };

        let Ok((mut ws_a, _)) = tokio_tungstenite::connect_async(req_a).await else {
            return;
        };
        let Ok((mut ws_b, _)) = tokio_tungstenite::connect_async(req_b).await else {
            return;
        };

        let mut alice_doc = Document::new(ClientId(10));
        let Ok(op) = alice_doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 20.0,
            y: 30.0,
            width: 100.0,
            height: 60.0,
            z_index: 1,
        }) else {
            return;
        };

        if let Ok(op_json) = serde_json::to_string(&op) {
            assert!(ws_a.send(ClientMsg::Text(op_json)).await.is_ok());
        }

        // Alice receives ack, Bob receives broadcast op.
        let ack_msg = ws_a.next().await;
        assert!(
            matches!(ack_msg, Some(Ok(ClientMsg::Text(ref t))) if t.contains("\"kind\":\"ack\""))
        );
        let bcast_msg = ws_b.next().await;
        assert!(matches!(bcast_msg, Some(Ok(ClientMsg::Text(ref t))) if t.contains("Rectangle")));

        let (get_st, get_body) = http_call(
            addr,
            "GET",
            "/api/v1/projects/proj-a",
            Some("tok-alice"),
            None,
        )
        .await;
        assert_eq!(get_st, 200);
        let expected_hash = format!("{:016x}", alice_doc.state_hash());
        assert!(get_body.contains(&expected_hash));
        assert!(get_body.contains("\"save_status\":\"Saved\""));
        // Catch-up: detail carries the persisted op log and head seq.
        assert!(get_body.contains("\"head_seq\":1"));
        assert!(get_body.contains("\"ops\":[{"));
        assert!(get_body.contains("Rectangle"));

        let (snap_st, snap_body) = http_call(
            addr,
            "POST",
            "/api/v1/projects/proj-a/snapshots",
            Some("tok-alice"),
            Some(r#"{"label":"v1"}"#),
        )
        .await;
        assert_eq!(snap_st, 201);
        assert!(snap_body.contains(&expected_hash));
    }

    #[tokio::test]
    async fn compaction_endpoint_prunes_ops_and_preserves_hash() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };
        assert!(state.store.create_project("proj-a", "Alpha").is_ok());
        register_user(
            &state,
            "tok-alice",
            "alice",
            10,
            vec![("proj-a", Role::Owner)],
        );
        let Some(pid) = ProjectId::parse("proj-a") else {
            return;
        };
        let mut doc = Document::new(ClientId(10));
        let Ok(op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 20.0,
            y: 30.0,
            width: 100.0,
            height: 60.0,
            z_index: 1,
        }) else {
            return;
        };
        assert!(state
            .store
            .append_op(&ProjectEnvelope {
                project_id: pid,
                op,
            })
            .is_ok());
        let expected_hash = format!("{:016x}", doc.state_hash());

        let (compact_st, compact_body) = http_call(
            addr,
            "POST",
            "/api/v1/projects/proj-a/compact",
            Some("tok-alice"),
            Some(r#"{"label":"compact-v1"}"#),
        )
        .await;
        assert_eq!(compact_st, 201);
        assert!(compact_body.contains(&expected_hash));
        assert!(compact_body.contains("\"at_op_seq\":1"));
        assert!(compact_body.contains("\"pruned_ops\":1"));

        let (get_st, get_body) = http_call(
            addr,
            "GET",
            "/api/v1/projects/proj-a",
            Some("tok-alice"),
            None,
        )
        .await;
        assert_eq!(get_st, 200);
        assert!(get_body.contains(&expected_hash));
        assert!(get_body.contains("\"head_seq\":1"));
        assert!(get_body.contains("\"ops\":[]"));
        // T027: detail also carries the snapshot a pruned-out client needs.
        assert!(get_body.contains("\"snapshot\":{\"at_seq\":1"));
        assert!(get_body.contains("\"nodes\":[{"));
    }

    #[tokio::test]
    async fn unauthenticated_and_cross_project_calls_rejected() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };
        assert!(state.store.create_project("proj-a", "A").is_ok());
        assert!(state.store.create_project("proj-b", "B").is_ok());
        register_user(
            &state,
            "tok-alice",
            "alice",
            10,
            vec![("proj-a", Role::Owner)],
        );

        // Unauthenticated REST -> 401
        let (st_unauth, _) = http_call(addr, "GET", "/api/v1/projects", None, None).await;
        assert_eq!(st_unauth, 401);
        let (st_sess_unauth, _) = http_call(addr, "GET", "/api/v1/session", None, None).await;
        assert_eq!(st_sess_unauth, 401);

        // Unauthenticated WS -> handshake rejected
        if let Some(req) = ws_request(&format!("ws://{addr}/ws/v1/projects/proj-a"), None, None) {
            assert!(tokio_tungstenite::connect_async(req).await.is_err());
        }

        // Cross-project GET / snapshot / WS on proj-b -> 403 and zero state leakage
        let (st_cross_get, body_cross) = http_call(
            addr,
            "GET",
            "/api/v1/projects/proj-b",
            Some("tok-alice"),
            None,
        )
        .await;
        assert_eq!(st_cross_get, 403);
        assert!(body_cross.contains("cross_project_forbidden"));

        let (st_cross_snap, _) = http_call(
            addr,
            "POST",
            "/api/v1/projects/proj-b/snapshots",
            Some("tok-alice"),
            Some(r#"{"label":"theft"}"#),
        )
        .await;
        assert_eq!(st_cross_snap, 403);

        let (st_cross_compact, _) = http_call(
            addr,
            "POST",
            "/api/v1/projects/proj-b/compact",
            Some("tok-alice"),
            Some(r#"{"label":"theft"}"#),
        )
        .await;
        assert_eq!(st_cross_compact, 403);

        if let Some(req) = ws_request(
            &format!("ws://{addr}/ws/v1/projects/proj-b"),
            Some("tok-alice"),
            None,
        ) {
            assert!(tokio_tungstenite::connect_async(req).await.is_err());
        }
    }

    #[tokio::test]
    async fn viewer_write_and_client_id_spoofing_rejected_without_mutating_hash() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };
        assert!(state.store.create_project("proj-a", "A").is_ok());
        register_user(
            &state,
            "tok-viewer",
            "viewer",
            30,
            vec![("proj-a", Role::Viewer)],
        );
        register_user(
            &state,
            "tok-editor",
            "editor",
            40,
            vec![("proj-a", Role::Editor)],
        );

        let Some(pid_a) = ProjectId::parse("proj-a") else {
            return;
        };
        let initial_hash = state
            .store
            .load_project(&pid_a)
            .map_or(0, |e| e.doc.state_hash());

        let ws_url = format!("ws://{addr}/ws/v1/projects/proj-a");
        let (Some(req_v), Some(req_e)) = (
            ws_request(&ws_url, Some("tok-viewer"), None),
            ws_request(&ws_url, Some("tok-editor"), None),
        ) else {
            return;
        };

        let Ok((mut ws_v, _)) = tokio_tungstenite::connect_async(req_v).await else {
            return;
        };
        let Ok((mut ws_e, _)) = tokio_tungstenite::connect_async(req_e).await else {
            return;
        };

        // Viewer attempts write -> rejected
        let mut viewer_doc = Document::new(ClientId(30));
        if let Ok(op) = viewer_doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Ellipse,
            x: 0.0,
            y: 0.0,
            width: 20.0,
            height: 20.0,
            z_index: 1,
        }) {
            if let Ok(json) = serde_json::to_string(&op) {
                assert!(ws_v.send(ClientMsg::Text(json)).await.is_ok());
                let resp = ws_v.next().await;
                assert!(
                    matches!(resp, Some(Ok(ClientMsg::Text(ref t))) if t.contains("viewer_read_only"))
                );
            }
        }

        // Viewer attempts REST snapshot -> 403
        let (snap_st, _) = http_call(
            addr,
            "POST",
            "/api/v1/projects/proj-a/snapshots",
            Some("tok-viewer"),
            Some(r#"{"label":"bad"}"#),
        )
        .await;
        assert_eq!(snap_st, 403);

        // Editor (ClientId(40)) spoofs Op claiming ClientId(99) -> rejected
        let mut spoofed_doc = Document::new(ClientId(99));
        if let Ok(op) = spoofed_doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 5.0,
            y: 5.0,
            width: 30.0,
            height: 30.0,
            z_index: 1,
        }) {
            if let Ok(json) = serde_json::to_string(&op) {
                assert!(ws_e.send(ClientMsg::Text(json)).await.is_ok());
                let resp = ws_e.next().await;
                assert!(
                    matches!(resp, Some(Ok(ClientMsg::Text(ref t))) if t.contains("client_id_spoofed"))
                );
            }
        }

        let final_hash = state
            .store
            .load_project(&pid_a)
            .map_or(0, |e| e.doc.state_hash());
        assert_eq!(final_hash, initial_hash);
    }

    #[tokio::test]
    async fn disallowed_origin_and_oversized_or_malformed_frames_handled_cleanly() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };
        assert!(state.store.create_project("proj-a", "A").is_ok());
        register_user(
            &state,
            "tok-alice",
            "alice",
            10,
            vec![("proj-a", Role::Owner)],
        );

        // Evil Origin header -> rejected
        if let Some(req) = ws_request(
            &format!("ws://{addr}/ws/v1/projects/proj-a"),
            Some("tok-alice"),
            Some("https://evil.example"),
        ) {
            assert!(tokio_tungstenite::connect_async(req).await.is_err());
        }

        // Valid WS connection sends malformed JSON + >64 KiB frame -> server rejects & stays healthy
        if let Some(req) = ws_request(
            &format!("ws://{addr}/ws/v1/projects/proj-a"),
            Some("tok-alice"),
            Some("http://127.0.0.1:4173"),
        ) {
            if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(req).await {
                assert!(ws
                    .send(ClientMsg::Text("{bad-json".to_string()))
                    .await
                    .is_ok());
                let err1 = ws.next().await;
                assert!(
                    matches!(err1, Some(Ok(ClientMsg::Text(ref t))) if t.contains("invalid_op_json"))
                );

                let huge = "x".repeat(MAX_WS_FRAME_BYTES + 128);
                let _ = ws.send(ClientMsg::Text(huge)).await;
            }
        }

        let (health_st, health_body) = http_call(addr, "GET", "/health", None, None).await;
        assert_eq!(health_st, 200);
        assert!(health_body.contains("\"status\":\"ok\""));
    }

    async fn spawn_file_test_server(
    ) -> Option<(tempfile::TempDir, std::path::PathBuf, SocketAddr, AppState)> {
        let dir = tempfile::tempdir().ok()?;
        let db_path = dir.path().join("presence_test.db");
        let store = ProjectStore::open_file(&db_path).ok()?;
        let auth = AuthRegistry::new(vec!["http://127.0.0.1:4173".to_string()]);
        let state = new_app_state(store, auth);
        let app = build_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.ok()?;
        let addr = listener.local_addr().ok()?;
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Some((dir, db_path, addr, state))
    }

    async fn next_text_within<S>(stream: &mut S, millis: u64) -> Option<String>
    where
        S: StreamExt<Item = Result<ClientMsg, tokio_tungstenite::tungstenite::Error>> + Unpin,
    {
        let msg = tokio::time::timeout(std::time::Duration::from_millis(millis), stream.next())
            .await
            .ok()??;
        match msg {
            Ok(ClientMsg::Text(text)) => Some(text),
            _ => None,
        }
    }

    #[tokio::test]
    async fn cursor_presence_is_ephemeral_viewer_aware_and_isolated() {
        let Some((_dir, db_path, addr, state)) = spawn_file_test_server().await else {
            return;
        };
        assert!(state.store.create_project("proj-a", "Alpha").is_ok());
        assert!(state.store.create_project("proj-b", "Beta").is_ok());
        register_user(
            &state,
            "tok-editor",
            "editor",
            10,
            vec![("proj-a", Role::Editor)],
        );
        register_user(
            &state,
            "tok-viewer",
            "viewer",
            20,
            vec![("proj-a", Role::Viewer)],
        );
        register_user(
            &state,
            "tok-other",
            "other",
            30,
            vec![("proj-b", Role::Owner)],
        );

        let Some(pid_a) = ProjectId::parse("proj-a") else {
            return;
        };
        let initial_hash = state
            .store
            .load_project(&pid_a)
            .map_or(0, |e| e.doc.state_hash());

        let ws_url_a = format!("ws://{addr}/ws/v1/projects/proj-a");
        let ws_url_b = format!("ws://{addr}/ws/v1/projects/proj-b");
        let (Some(req_e), Some(req_v), Some(req_b)) = (
            ws_request(&ws_url_a, Some("tok-editor"), Some("http://127.0.0.1:4173")),
            ws_request(&ws_url_a, Some("tok-viewer"), Some("http://127.0.0.1:4173")),
            ws_request(&ws_url_b, Some("tok-other"), Some("http://127.0.0.1:4173")),
        ) else {
            return;
        };
        let (Ok((mut ws_e, _)), Ok((mut ws_v, _)), Ok((mut ws_b, _))) = (
            tokio_tungstenite::connect_async(req_e).await,
            tokio_tungstenite::connect_async(req_v).await,
            tokio_tungstenite::connect_async(req_b).await,
        ) else {
            return;
        };

        // Editor sends cursor + selection presence -> Viewer receives it; proj-b stays isolated.
        let editor_presence =
            r#"{"kind":"presence","x":120.5,"y":240.25,"selected_id":{"client":10,"seq":1}}"#;
        assert!(ws_e
            .send(ClientMsg::Text(editor_presence.to_string()))
            .await
            .is_ok());
        let v_text = next_text_within(&mut ws_v, 2000).await.unwrap_or_default();
        assert!(v_text.contains("\"kind\":\"presence\""));
        assert!(v_text.contains("\"project_id\":\"proj-a\""));
        assert!(v_text.contains("\"client_id\":10"));
        assert!(v_text.contains("\"user_id\":\"editor\""));
        assert!(v_text.contains("\"selected_id\":{\"client\":10,\"seq\":1}"));

        // Viewer sends cursor awareness -> Editor receives it without mutating state_hash.
        let viewer_presence = r#"{"kind":"presence","x":42.0,"y":84.0,"selected_id":null}"#;
        assert!(ws_v
            .send(ClientMsg::Text(viewer_presence.to_string()))
            .await
            .is_ok());
        let e_text = next_text_within(&mut ws_e, 2000).await.unwrap_or_default();
        assert!(e_text.contains("\"kind\":\"presence\""));
        assert!(e_text.contains("\"client_id\":20"));
        assert!(e_text.contains("\"user_id\":\"viewer\""));

        // Disconnecting Viewer emits presence_leave to Editor.
        let _ = ws_v.close(None).await;
        let leave_text = next_text_within(&mut ws_e, 2000).await.unwrap_or_default();
        assert!(leave_text.contains("\"kind\":\"presence_leave\""));
        assert!(leave_text.contains("\"client_id\":20"));

        // Project B receives zero frames from Project A.
        assert!(next_text_within(&mut ws_b, 120).await.is_none());

        // Verify SQLite project_ops has 0 rows, state_hash is unchanged, and SaveStatus is Saved.
        if let Ok(conn) = rusqlite::Connection::open(&db_path) {
            let op_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM project_ops WHERE project_id = ?1",
                    rusqlite::params!["proj-a"],
                    |row| row.get(0),
                )
                .unwrap_or(-1);
            assert_eq!(op_count, 0);
        }
        if let Ok(entry) = state.store.load_project(&pid_a) {
            assert_eq!(entry.doc.state_hash(), initial_hash);
            assert_eq!(entry.save_status, SaveStatus::Saved);
            assert!(entry.doc.applied_ops.is_empty());
        } else {
            assert_eq!(initial_hash, u64::MAX);
        }
    }

    #[tokio::test]
    async fn presence_rejects_spoofed_client_id_and_preserves_viewer_op_restriction() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };
        assert!(state.store.create_project("proj-a", "Alpha").is_ok());
        register_user(
            &state,
            "tok-viewer",
            "viewer",
            20,
            vec![("proj-a", Role::Viewer)],
        );
        let Some(pid_a) = ProjectId::parse("proj-a") else {
            return;
        };
        let initial_hash = state
            .store
            .load_project(&pid_a)
            .map_or(0, |e| e.doc.state_hash());

        let ws_url = format!("ws://{addr}/ws/v1/projects/proj-a");
        let Some(req_v) = ws_request(&ws_url, Some("tok-viewer"), Some("http://127.0.0.1:4173"))
        else {
            return;
        };
        let Ok((mut ws_v, _)) = tokio_tungstenite::connect_async(req_v).await else {
            return;
        };

        // Spoofed client_id in presence frame -> rejected.
        let spoof = r#"{"kind":"presence","client_id":99,"x":1.0,"y":2.0}"#;
        assert!(ws_v.send(ClientMsg::Text(spoof.to_string())).await.is_ok());
        let err1 = next_text_within(&mut ws_v, 2000).await.unwrap_or_default();
        assert!(err1.contains("client_id_spoofed"));

        // Malformed presence frame -> rejected cleanly.
        let bad_presence = r#"{"kind":"presence","x":"bad","y":2.0}"#;
        assert!(ws_v
            .send(ClientMsg::Text(bad_presence.to_string()))
            .await
            .is_ok());
        let err2 = next_text_within(&mut ws_v, 2000).await.unwrap_or_default();
        assert!(err2.contains("invalid_presence"));

        // Viewer Op mutation is still rejected without mutating state_hash.
        let mut viewer_doc = Document::new(ClientId(20));
        if let Ok(op) = viewer_doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 10.0,
            width: 50.0,
            height: 50.0,
            z_index: 1,
        }) {
            if let Ok(op_json) = serde_json::to_string(&op) {
                assert!(ws_v.send(ClientMsg::Text(op_json)).await.is_ok());
                let err3 = next_text_within(&mut ws_v, 2000).await.unwrap_or_default();
                assert!(err3.contains("viewer_read_only"));
            }
        }

        let final_hash = state
            .store
            .load_project(&pid_a)
            .map_or(0, |e| e.doc.state_hash());
        assert_eq!(final_hash, initial_hash);
    }

    #[tokio::test]
    async fn browser_ws_query_token_and_allowlisted_cors() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };
        assert!(state.store.create_project("proj-a", "A").is_ok());
        register_user(
            &state,
            "tok-alice",
            "alice",
            10,
            vec![("proj-a", Role::Owner)],
        );

        let Ok(mut stream) = tokio::net::TcpStream::connect(addr).await else {
            return;
        };
        let req = format!(
            "OPTIONS /api/v1/projects HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://127.0.0.1:4173\r\nAccess-Control-Request-Method: GET\r\nAccess-Control-Request-Headers: authorization\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(req.as_bytes()).await;
        let mut raw = String::new();
        let _ = stream.read_to_string(&mut raw).await;
        assert!(raw.contains("HTTP/1.1 204"));
        assert!(raw
            .to_ascii_lowercase()
            .contains("access-control-allow-origin: http://127.0.0.1:4173"));

        let Ok(mut evil) = tokio::net::TcpStream::connect(addr).await else {
            return;
        };
        let evil_req = format!(
            "OPTIONS /api/v1/projects HTTP/1.1\r\nHost: {addr}\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n"
        );
        let _ = evil.write_all(evil_req.as_bytes()).await;
        let mut evil_raw = String::new();
        let _ = evil.read_to_string(&mut evil_raw).await;
        assert!(!evil_raw
            .to_ascii_lowercase()
            .contains("access-control-allow-origin:"));

        let ws_url = format!("ws://{addr}/ws/v1/projects/proj-a?token=tok-alice");
        let Some(query_req) = ws_request(&ws_url, None, Some("http://127.0.0.1:4173")) else {
            return;
        };
        assert!(tokio_tungstenite::connect_async(query_req).await.is_ok());

        let bare_url = format!("ws://{addr}/ws/v1/projects/proj-a");
        let Some(bare_req) = ws_request(&bare_url, None, Some("http://127.0.0.1:4173")) else {
            return;
        };
        assert!(tokio_tungstenite::connect_async(bare_req).await.is_err());
    }
}
