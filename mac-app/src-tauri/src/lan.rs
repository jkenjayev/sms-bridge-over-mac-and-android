//! Local-network path: a WebSocket server the phone connects to directly, found via mDNS.
//!
//! The URL carries a tag derived from the pairing token rather than the pair id, and every
//! frame is still end-to-end encrypted, so plain `ws://` on the LAN exposes no message content.

use crate::router;
use crate::state::{AppState, Transport};
use bridge_core::frame::MAX_FRAME_LEN;
use bridge_core::protocol::{DEFAULT_LAN_PORT, MDNS_SERVICE_TYPE};
use futures_util::{SinkExt, StreamExt};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

const MAX_LAN_CONNECTIONS: usize = 4;
/// A link with no frame for this long is dead (Wi-Fi dropped, phone asleep without a socket).
/// The phone pings every 15 s and we ping every 10 s, so a live link is never this quiet.
const IDLE_TIMEOUT: Duration = Duration::from_secs(35);
const PING_INTERVAL: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

pub async fn run_server(app: AppHandle, state: Arc<AppState>) {
    let listener = match TcpListener::bind(("0.0.0.0", DEFAULT_LAN_PORT)).await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::error!(error = %e, port = DEFAULT_LAN_PORT, "Wi-Fi link unavailable; relay only");
            return;
        }
    };
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let Ok((stream, peer)) = listener.accept().await else { continue };
        if open.load(Ordering::Relaxed) >= MAX_LAN_CONNECTIONS {
            continue; // dropping the stream closes it
        }
        open.fetch_add(1, Ordering::Relaxed);
        let (app, state, open) = (app.clone(), state.clone(), open.clone());
        tauri::async_runtime::spawn(async move {
            handle_connection(app, state, stream, transport_of(peer)).await;
            open.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

/// A connection from this Mac itself is the USB path: `adb reverse` makes the phone's
/// connection arrive from the local adb server. Everything else came over the network.
pub(crate) fn transport_of(peer: SocketAddr) -> Transport {
    if is_local(peer.ip()) { Transport::Usb } else { Transport::Wifi }
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
    }
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_LEN))
        .max_frame_size(Some(MAX_FRAME_LEN))
}

/// True when `path` is the WebSocket path of the current pairing (or of the code being shown).
/// With no pairing at all nothing is allowed, and the phone is told "not found" rather than
/// being hung up on, so it can say at once that the Mac doesn't know it.
pub(crate) fn path_allowed(path: &str, expected_tag: Option<&str>) -> bool {
    expected_tag.is_some_and(|tag| path.strip_prefix("/ws/") == Some(tag))
}

async fn handle_connection(app: AppHandle, state: Arc<AppState>, stream: TcpStream, transport: Transport) {
    let expected_tag = state.current_lan_tag();
    let check_path = move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        if path_allowed(req.uri().path(), expected_tag.as_deref()) {
            Ok(resp)
        } else {
            let mut err = ErrorResponse::new(None);
            *err.status_mut() = StatusCode::NOT_FOUND;
            Err(err)
        }
    };
    let accepted = tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        tokio_tungstenite::accept_hdr_async_with_config(stream, check_path, Some(ws_config())),
    )
    .await;
    let Ok(Ok(ws)) = accepted else { return };

    let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);
    state.set_link(transport, conn_id, tx);
    tracing::info!(conn_id, link = transport.as_str(), "phone connected");
    router::emit_status(&app, &state);

    let (mut sink, mut stream) = ws.split();
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let mut last_seen = Instant::now();
    loop {
        tokio::select! {
            outgoing = rx.recv() => match outgoing {
                Some(frame) => if sink.send(Message::Binary(frame.into())).await.is_err() { break },
                None => break,
            },
            incoming = stream.next() => match incoming {
                Some(Ok(Message::Binary(bytes))) => {
                    last_seen = Instant::now();
                    router::handle_frame(&app, &state, &bytes, transport);
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => last_seen = Instant::now(),
            },
            _ = ping.tick() => {
                if last_seen.elapsed() > IDLE_TIMEOUT { break }
                if sink.send(Message::Ping(Default::default())).await.is_err() { break }
            }
        }
    }
    state.clear_link(transport, conn_id);
    tracing::info!(conn_id, link = transport.as_str(), "link closed");
    router::emit_status(&app, &state);
}

/// Advertises `_smsbridge._tcp` with the current LAN tag, re-registering whenever pairing changes.
pub async fn run_mdns(state: Arc<AppState>) {
    let daemon = match ServiceDaemon::new() {
        Ok(daemon) => daemon,
        Err(e) => {
            tracing::error!(error = %e, "mDNS unavailable; phone must use the relay");
            return;
        }
    };
    let host = format!(
        "{}.local.",
        crate::state::mac_name()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
            .collect::<String>()
    );
    let mut targets = state.subscribe_target();
    let mut registered: Option<String> = None;
    loop {
        if let Some(fullname) = registered.take() {
            let _ = daemon.unregister(&fullname);
        }
        let target = targets.borrow_and_update().clone();
        if let Some(target) = target {
            let instance = format!("SMS Bridge {}", &target.lan_tag[..6]);
            let props = [("tag", target.lan_tag.as_str())];
            match ServiceInfo::new(MDNS_SERVICE_TYPE, &instance, &host, "", DEFAULT_LAN_PORT, &props[..]) {
                Ok(info) => {
                    let info = info.enable_addr_auto();
                    let fullname = info.get_fullname().to_owned();
                    match daemon.register(info) {
                        Ok(()) => registered = Some(fullname),
                        Err(e) => tracing::warn!(error = %e, "mDNS registration failed"),
                    }
                }
                Err(e) => tracing::warn!(error = %e, "could not build mDNS record"),
            }
        }
        if targets.changed().await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_tag_is_allowed_and_nothing_without_a_pairing() {
        assert!(path_allowed("/ws/abc123", Some("abc123")));
        assert!(!path_allowed("/ws/abc12", Some("abc123")));
        assert!(!path_allowed("/ws/abc1234", Some("abc123")));
        assert!(!path_allowed("/abc123", Some("abc123")));
        assert!(!path_allowed("/ws/abc123", None));
        assert!(!path_allowed("/ws/", None));
    }

    #[test]
    fn loopback_peer_is_usb_and_network_peer_is_wifi() {
        let addr = |s: &str| s.parse::<SocketAddr>().unwrap();
        assert_eq!(transport_of(addr("127.0.0.1:5000")), Transport::Usb);
        assert_eq!(transport_of(addr("[::1]:5000")), Transport::Usb);
        assert_eq!(transport_of(addr("[::ffff:127.0.0.1]:5000")), Transport::Usb);
        assert_eq!(transport_of(addr("192.168.1.20:5000")), Transport::Wifi);
        assert_eq!(transport_of(addr("[fe80::1]:5000")), Transport::Wifi);
    }
}
