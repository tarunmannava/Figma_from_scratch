//! Multiplayer synchronization server powered by `axum` and [`canvas_core`].
//!
//! Boundary rule: authoritative state validation delegates to `canvas_core::Document`.

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use canvas_core::{ClientId, Document, Op};
use collab_server::store::ProjectStore;
use serde::Serialize;
use tokio::sync::{broadcast, Mutex};
use tracing::{info, warn};

#[derive(Clone)]
struct AppState {
    doc: Arc<Mutex<Document>>,
    store: Arc<ProjectStore>,
    tx: broadcast::Sender<String>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    state_hash: String,
    node_count: usize,
    project_count: usize,
}

fn new_app_state(store: ProjectStore) -> AppState {
    let (tx, _rx) = broadcast::channel(1024);
    AppState {
        doc: Arc::new(Mutex::new(Document::new(ClientId(0)))),
        store: Arc::new(store),
        tx,
    }
}

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ws", get(ws_handler))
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
    let state = new_app_state(store);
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
    let doc = state.doc.lock().await;
    let project_count = state.store.list_projects().map_or(0, |p| p.len());
    Json(HealthResponse {
        status: "ok",
        state_hash: format!("{:016x}", doc.state_hash()),
        node_count: doc.scene.visible_nodes().len(),
        project_count,
    })
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut rx = state.tx.subscribe();

    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(op) = serde_json::from_str::<Op>(&text) {
                            let accepted = {
                                let mut doc = state.doc.lock().await;
                                doc.apply_op(&op).unwrap_or(false)
                            };
                            if accepted {
                                let _ = state.tx.send(text);
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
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

#[cfg(test)]
mod tests {
    use super::*;
    use canvas_core::{Command, NodeKind};
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_tungstenite::tungstenite::Message as ClientMsg;

    async fn spawn_test_server() -> Option<(SocketAddr, AppState)> {
        let store = ProjectStore::open_in_memory().ok()?;
        let state = new_app_state(store);
        let app = build_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.ok()?;
        let addr = listener.local_addr().ok()?;
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Some((addr, state))
    }

    #[tokio::test]
    async fn health_and_ws_broadcast_sync() {
        let Some((addr, state)) = spawn_test_server().await else {
            return;
        };

        let ws_url = format!("ws://{addr}/ws");
        let conn1 = tokio_tungstenite::connect_async(&ws_url).await;
        let conn2 = tokio_tungstenite::connect_async(&ws_url).await;
        assert!(conn1.is_ok() && conn2.is_ok());

        if let (Ok((mut ws1, _)), Ok((mut ws2, _))) = (conn1, conn2) {
            let mut client_doc = Document::new(ClientId(42));
            let op = client_doc.dispatch(&Command::CreateNode {
                kind: NodeKind::Rectangle,
                x: 15.0,
                y: 25.0,
                width: 90.0,
                height: 60.0,
                z_index: 1,
            });
            assert!(op.is_ok());

            if let Ok(op) = op {
                if let Ok(json) = serde_json::to_string(&op) {
                    assert!(ws1.send(ClientMsg::Text(json)).await.is_ok());
                }
            }

            let received = ws2.next().await;
            assert!(matches!(received, Some(Ok(ClientMsg::Text(_)))));

            // Verify /health reflects the synced node count and matching state_hash.
            if let Ok(mut stream) = tokio::net::TcpStream::connect(addr).await {
                let req =
                    format!("GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(req.as_bytes()).await;
                let mut buf = String::new();
                let _ = stream.read_to_string(&mut buf).await;
                assert!(buf.contains("200 OK"));
                assert!(buf.contains("\"node_count\":1"));
                let expected_hash = format!("{:016x}", client_doc.state_hash());
                assert!(buf.contains(&expected_hash));
            }

            let server_hash = {
                let doc = state.doc.lock().await;
                doc.state_hash()
            };
            assert_eq!(server_hash, client_doc.state_hash());
        }
    }
}
