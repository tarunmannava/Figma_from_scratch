//! Multiplayer synchronization server powered by `axum` and [`canvas_core`].
//!
//! Boundary rule: authoritative state validation delegates to `canvas_core::Document`.

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Json;
use axum::Router;
use canvas_core::{ClientId, Document, Op};
use serde::Serialize;
use tokio::sync::{broadcast, Mutex};
use tracing::{info, warn};

#[derive(Clone)]
struct AppState {
    doc: Arc<Mutex<Document>>,
    tx: broadcast::Sender<String>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    state_hash: String,
    node_count: usize,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let (tx, _rx) = broadcast::channel(1024);
    let state = AppState {
        doc: Arc::new(Mutex::new(Document::new(ClientId(0)))),
        tx,
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/ws", get(ws_handler))
        .with_state(state);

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
    Json(HealthResponse {
        status: "ok",
        state_hash: format!("{:016x}", doc.state_hash()),
        node_count: doc.scene.visible_nodes().len(),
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
