//! Fallback path: an outbound WebSocket to the self-hosted relay, reconnecting with backoff.

use crate::router;
use crate::state::{AppState, Transport};
use bridge_core::frame::MAX_FRAME_LEN;
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

const PING_INTERVAL: Duration = Duration::from_secs(25);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

pub async fn run_client(app: AppHandle, state: Arc<AppState>) {
    let mut targets = state.subscribe_target();
    let mut backoff = Duration::from_secs(1);
    loop {
        let target = targets.borrow_and_update().clone();
        let Some(target) = target.filter(|t| !t.relay_url.is_empty()) else {
            if targets.changed().await.is_err() {
                return;
            }
            continue;
        };
        let url = format!("{}/ws/{}?role=mac", target.relay_url.trim_end_matches('/'), target.pid);
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_FRAME_LEN))
            .max_frame_size(Some(MAX_FRAME_LEN));
        let connected = tokio::time::timeout(
            CONNECT_TIMEOUT,
            tokio_tungstenite::connect_async_with_config(url.as_str(), Some(config), false),
        )
        .await;
        match connected {
            Ok(Ok((ws, _))) => {
                backoff = Duration::from_secs(1);
                tracing::info!("connected to relay");
                let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);
                state.set_relay(Some(tx));
                let (mut sink, mut stream) = ws.split();
                let mut ping = tokio::time::interval(PING_INTERVAL);
                loop {
                    tokio::select! {
                        outgoing = rx.recv() => match outgoing {
                            Some(frame) => if sink.send(Message::Binary(frame.into())).await.is_err() { break },
                            None => break,
                        },
                        incoming = stream.next() => match incoming {
                            Some(Ok(Message::Binary(bytes))) => router::handle_frame(&app, &state, &bytes, Transport::Relay),
                            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                            Some(Ok(_)) => {}
                        },
                        _ = ping.tick() => if sink.send(Message::Ping(Default::default())).await.is_err() { break },
                        changed = targets.changed() => { if changed.is_err() { return } break }
                    }
                }
                state.set_relay(None);
                tracing::info!("relay link closed");
                router::emit_status(&app, &state);
            }
            Ok(Err(e)) => tracing::warn!(error = %e, "relay connection failed"),
            Err(_) => tracing::warn!("relay connection timed out"),
        }
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            changed = targets.changed() => if changed.is_err() { return },
        }
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}
