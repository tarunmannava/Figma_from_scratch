//! Multiplayer synchronization server powered by `axum`, [`canvas_core`], and SQLite.
//!
//! Boundary rule: all document invariants delegate to `canvas_core`, all SQL lives in `store`,
//! and all callers authenticate via server-derived `ClientId` and per-project roles (`T003`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use canvas_core::{Op, ProjectEnvelope, ProjectId, ProjectSummary, SaveStatus, VisibleNode};
use collab_server::auth::{
    ApiError, AuthRegistry, Role, SessionIdentity, MAX_HTTP_BODY_BYTES, MAX_WS_FRAME_BYTES,
};
use collab_server::store::ProjectStore;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tracing::{info, warn};

#[derive(Clone)]
struct AppState {
    store: Arc<ProjectStore>,
    auth: Arc<AuthRegistry>,
    rooms: Arc<Mutex<BTreeMap<ProjectId, broadcast::Sender<String>>>>,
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

#[derive(Deserialize)]
struct CreateProjectRequest {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct ProjectDetailResponse {
    project: ProjectSummaryDto,
    visible_nodes: Vec<VisibleNode>,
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

#[derive(Serialize)]
struct WsAckResponse {
    kind: &'static str,
    project_id: String,
    head_seq: u64,
    state_hash: String,
    newly_applied: bool,
}

fn new_app_state(store: ProjectStore, auth: AuthRegistry) -> AppState {
    AppState {
        store: Arc::new(store),
        auth: Arc::new(auth),
        rooms: Arc::new(Mutex::new(BTreeMap::new())),
    }
}

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/v1/projects", get(list_projects).post(create_project))
        .route("/api/v1/projects/:id", get(get_project))
        .route("/api/v1/projects/:id/snapshots", post(create_snapshot))
        .route("/ws/v1/projects/:id", get(ws_project_handler))
        .layer(DefaultBodyLimit::max(MAX_HTTP_BODY_BYTES))
        .with_state(state)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let store = match ProjectStore::open_file(Path::new("collab_projects.db")) {
        Ok(s) => s,
        Err(err) => {
            warn!("failed to open sqlite store: {err}");
            return;
        }
    };
    let auth = AuthRegistry::new(vec![
        "http://127.0.0.1:4173".to_string(),
        "http://127.0.0.1:5173".to_string(),
        "http://localhost:5173".to_string(),
    ]);
    let state = new_app_state(store, auth);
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
    Ok(Json(ProjectDetailResponse {
        project: ProjectSummaryDto::from(entry.summary()),
        visible_nodes,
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

async fn ws_project_handler(
    ws: WebSocketUpgrade,
    AxumPath(raw_id): AxumPath<String>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    state.auth.check_origin(&headers)?;
    let (_, identity) = state.auth.authenticate_headers(&headers)?;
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

async fn handle_project_socket(
    mut socket: WebSocket,
    state: AppState,
    project_id: ProjectId,
    identity: SessionIdentity,
    role: Role,
    room_tx: broadcast::Sender<String>,
) {
    let mut rx = room_tx.subscribe();

    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if text.len() > MAX_WS_FRAME_BYTES {
                            let err = ApiError::bad_request("frame_too_large", "message exceeds 64 KiB limit");
                            let _ = socket.send(Message::Text(err.to_json_string())).await;
                            break;
                        }
                        if !role.can_write() {
                            let err = ApiError::forbidden("viewer_read_only", "viewer role cannot mutate project");
                            let _ = socket.send(Message::Text(err.to_json_string())).await;
                            continue;
                        }
                        let Ok(op) = serde_json::from_str::<Op>(&text) else {
                            let err = ApiError::bad_request("invalid_op_json", "malformed op payload");
                            let _ = socket.send(Message::Text(err.to_json_string())).await;
                            continue;
                        };
                        if op.id.client != identity.client_id {
                            let err = ApiError::forbidden("client_id_spoofed", "op client_id does not match session");
                            let _ = socket.send(Message::Text(err.to_json_string())).await;
                            continue;
                        }
                        let envelope = ProjectEnvelope {
                            project_id: project_id.clone(),
                            op,
                        };
                        match state.store.append_op(&envelope) {
                            Ok(res) => {
                                let ack = WsAckResponse {
                                    kind: "ack",
                                    project_id: project_id.as_str().to_string(),
                                    head_seq: res.head_seq,
                                    state_hash: format!("{:016x}", res.state_hash),
                                    newly_applied: res.newly_applied,
                                };
                                if let Ok(ack_json) = serde_json::to_string(&ack) {
                                    let _ = socket.send(Message::Text(ack_json)).await;
                                }
                                if res.newly_applied {
                                    let _ = room_tx.send(text);
                                }
                            }
                            Err(err) => {
                                let api_err = ApiError::from(err);
                                let _ = socket.send(Message::Text(api_err.to_json_string())).await;
                            }
                        }
                    }
                    Some(Ok(Message::Binary(_))) => {
                        let err = ApiError::bad_request("unsupported_binary", "binary frames not supported");
                        let _ = socket.send(Message::Text(err.to_json_string())).await;
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    _ => {}
                }
            }
            broadcast_msg = rx.recv() => {
                if let Ok(msg) = broadcast_msg {
                    if socket.send(Message::Text(msg)).await.is_err() {
                        break;
                    }
                }
            }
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
) -> Result<broadcast::Sender<String>, ApiError> {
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
}
