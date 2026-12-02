//! Blind relay. It pairs one `phone` and one `mac` connection per room (pair id)
//! and forwards binary frames between them. It never sees plaintext: payloads are
//! end-to-end encrypted by the clients, and the relay does not hold any keys.
//!
//! Abuse limits: pair-id format check, room cap, frame size cap, per-connection
//! rate limit, idle timeout. TLS is terminated by a reverse proxy in front of it.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use bridge_core::frame::{KIND_PAIR_REQUEST, KIND_SEALED, MAX_FRAME_LEN};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

#[derive(Clone, Debug)]
pub struct Limits {
    pub max_rooms: usize,
    pub frames_per_second: f64,
    pub burst: f64,
    pub idle_timeout: Duration,
    pub ping_interval: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_rooms: 10_000,
            frames_per_second: 10.0,
            burst: 40.0,
            idle_timeout: Duration::from_secs(90),
            ping_interval: Duration::from_secs(25),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Phone,
    Mac,
}

struct Peer {
    conn_id: u64,
    tx: mpsc::Sender<Vec<u8>>,
}

#[derive(Default)]
struct Room {
    phone: Option<Peer>,
    mac: Option<Peer>,
}

impl Room {
    fn slot(&mut self, role: Role) -> &mut Option<Peer> {
        match role {
            Role::Phone => &mut self.phone,
            Role::Mac => &mut self.mac,
        }
    }
    fn is_empty(&self) -> bool {
        self.phone.is_none() && self.mac.is_none()
    }
}

#[derive(Clone)]
pub struct RelayState {
    rooms: Arc<Mutex<HashMap<String, Room>>>,
    limits: Arc<Limits>,
}

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

impl RelayState {
    pub fn new(limits: Limits) -> Self {
        Self { rooms: Arc::default(), limits: Arc::new(limits) }
    }

    /// Registers a connection. A newer connection for the same role replaces the
    /// older one (phones reconnect often); dropping the old sender closes it.
    fn register(&self, pid: &str, role: Role, conn_id: u64, tx: mpsc::Sender<Vec<u8>>) -> bool {
        let mut rooms = self.rooms.lock().expect("rooms lock poisoned");
        if !rooms.contains_key(pid) && rooms.len() >= self.limits.max_rooms {
            return false;
        }
        *rooms.entry(pid.to_owned()).or_default().slot(role) = Some(Peer { conn_id, tx });
        true
    }

    fn unregister(&self, pid: &str, role: Role, conn_id: u64) {
        let mut rooms = self.rooms.lock().expect("rooms lock poisoned");
        if let Some(room) = rooms.get_mut(pid) {
            let slot = room.slot(role);
            if slot.as_ref().is_some_and(|p| p.conn_id == conn_id) {
                *slot = None;
            }
            if room.is_empty() {
                rooms.remove(pid);
            }
        }
    }

    /// Forwards to the other side. Drops the frame if the peer is absent or slow;
    /// the phone keeps its own outbox and retries, so the relay stores nothing.
    fn forward(&self, pid: &str, from: Role, frame: Vec<u8>) {
        let to = match from {
            Role::Phone => Role::Mac,
            Role::Mac => Role::Phone,
        };
        let mut rooms = self.rooms.lock().expect("rooms lock poisoned");
        if let Some(peer) = rooms.get_mut(pid).and_then(|r| r.slot(to).as_ref()) {
            let _ = peer.tx.try_send(frame);
        }
    }

    pub fn room_count(&self) -> usize {
        self.rooms.lock().expect("rooms lock poisoned").len()
    }
}

pub fn router(state: RelayState) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/ws/{pid}", get(ws_handler))
        .with_state(state)
}

#[derive(Deserialize)]
struct RoleQuery {
    role: String,
}

/// Pair ids are 16 random bytes in base64url (22 chars). Allow a little slack.
pub fn valid_pid(pid: &str) -> bool {
    (16..=64).contains(&pid.len()) && pid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

async fn ws_handler(
    Path(pid): Path<String>,
    Query(query): Query<RoleQuery>,
    State(state): State<RelayState>,
    ws: WebSocketUpgrade,
) -> Response {
    let role = match query.role.as_str() {
        "phone" => Role::Phone,
        "mac" => Role::Mac,
        _ => return (StatusCode::BAD_REQUEST, "role must be phone or mac").into_response(),
    };
    if !valid_pid(&pid) {
        return (StatusCode::BAD_REQUEST, "invalid pair id").into_response();
    }
    ws.max_message_size(MAX_FRAME_LEN)
        .max_frame_size(MAX_FRAME_LEN)
        .on_upgrade(move |socket| handle_socket(socket, state, pid, role))
}

struct TokenBucket {
    tokens: f64,
    rate: f64,
    burst: f64,
    last: Instant,
}

impl TokenBucket {
    fn new(rate: f64, burst: f64) -> Self {
        Self { tokens: burst, rate, burst, last: Instant::now() }
    }
    fn take(&mut self) -> bool {
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.last).as_secs_f64() * self.rate).min(self.burst);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

async fn handle_socket(socket: WebSocket, state: RelayState, pid: String, role: Role) {
    let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);
    // Log only a short prefix of the pair id; it is a room name, not a secret, but keep logs lean.
    let room = &pid[..6.min(pid.len())];
    if !state.register(&pid, role, conn_id, tx) {
        tracing::warn!(room, "room limit reached, connection refused");
        return;
    }
    tracing::info!(room, ?role, conn_id, "connected");

    let limits = state.limits.clone();
    let (mut sink, mut stream) = socket.split();
    let mut bucket = TokenBucket::new(limits.frames_per_second, limits.burst);
    let mut ping = tokio::time::interval(limits.ping_interval);
    let mut last_seen = Instant::now();

    loop {
        tokio::select! {
            outgoing = rx.recv() => match outgoing {
                Some(frame) => {
                    if sink.send(Message::Binary(frame.into())).await.is_err() { break; }
                }
                None => break, // replaced by a newer connection for this role
            },
            incoming = stream.next() => match incoming {
                Some(Ok(Message::Binary(frame))) => {
                    last_seen = Instant::now();
                    let kind_ok = matches!(frame.first(), Some(&KIND_PAIR_REQUEST) | Some(&KIND_SEALED));
                    if kind_ok && bucket.take() {
                        state.forward(&pid, role, frame.to_vec());
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => last_seen = Instant::now(), // ping/pong/text keep the connection alive
            },
            _ = ping.tick() => {
                if last_seen.elapsed() > limits.idle_timeout { break; }
                if sink.send(Message::Ping(Default::default())).await.is_err() { break; }
            }
        }
    }

    state.unregister(&pid, role, conn_id);
    tracing::info!(room, ?role, conn_id, "disconnected");
}
