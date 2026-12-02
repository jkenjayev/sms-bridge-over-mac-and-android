use futures_util::{SinkExt, StreamExt};
use relay::{router, Limits, RelayState};
use std::time::Duration;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

const PID: &str = "AAAAAAAAAAAAAAAAAAAAAA";

async fn start(limits: Limits) -> (String, RelayState) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state = RelayState::new(limits);
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("ws://{addr}"), state)
}

async fn connect(base: &str, pid: &str, role: &str) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let (ws, _) = tokio_tungstenite::connect_async(format!("{base}/ws/{pid}?role={role}")).await.unwrap();
    ws
}

async fn next_binary<S>(ws: &mut S) -> Option<Vec<u8>>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match timeout(Duration::from_millis(500), ws.next()).await {
            Ok(Some(Ok(Message::Binary(b)))) => return Some(b.to_vec()),
            Ok(Some(Ok(_))) => continue,
            _ => return None,
        }
    }
}

#[tokio::test]
async fn forwards_between_phone_and_mac() {
    let (base, _) = start(Limits::default()).await;
    let mut mac = connect(&base, PID, "mac").await;
    let mut phone = connect(&base, PID, "phone").await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    phone.send(Message::Binary(vec![0x02, 1, 2, 3].into())).await.unwrap();
    assert_eq!(next_binary(&mut mac).await, Some(vec![0x02, 1, 2, 3]));

    mac.send(Message::Binary(vec![0x02, 9].into())).await.unwrap();
    assert_eq!(next_binary(&mut phone).await, Some(vec![0x02, 9]));
}

#[tokio::test]
async fn drops_unknown_frame_kinds_and_isolates_rooms() {
    let (base, _) = start(Limits::default()).await;
    let mut mac = connect(&base, PID, "mac").await;
    let mut other_mac = connect(&base, "BBBBBBBBBBBBBBBBBBBBBB", "mac").await;
    let mut phone = connect(&base, PID, "phone").await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    phone.send(Message::Binary(vec![0x7f, 1].into())).await.unwrap();
    assert_eq!(next_binary(&mut mac).await, None);
    phone.send(Message::Binary(vec![0x02, 5].into())).await.unwrap();
    assert_eq!(next_binary(&mut mac).await, Some(vec![0x02, 5]));
    assert_eq!(next_binary(&mut other_mac).await, None);
}

#[tokio::test]
async fn rejects_bad_role_and_pid() {
    let (base, _) = start(Limits::default()).await;
    assert!(tokio_tungstenite::connect_async(format!("{base}/ws/{PID}?role=admin")).await.is_err());
    assert!(tokio_tungstenite::connect_async(format!("{base}/ws/short?role=mac")).await.is_err());
}

#[tokio::test]
async fn enforces_room_limit_and_cleans_up() {
    let (base, state) = start(Limits { max_rooms: 1, ..Limits::default() }).await;
    let mac = connect(&base, PID, "mac").await;
    let mut refused = connect(&base, "CCCCCCCCCCCCCCCCCCCCCC", "mac").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(state.room_count(), 1);
    // The refused socket is closed by the server right after the upgrade.
    assert!(matches!(timeout(Duration::from_millis(500), refused.next()).await, Ok(None) | Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_)))));
    drop(mac);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(state.room_count(), 0);
}

#[tokio::test]
async fn rate_limit_drops_excess_frames() {
    let (base, _) = start(Limits { frames_per_second: 0.0001, burst: 2.0, ..Limits::default() }).await;
    let mut mac = connect(&base, PID, "mac").await;
    let mut phone = connect(&base, PID, "phone").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    for i in 0..5u8 {
        phone.send(Message::Binary(vec![0x02, i].into())).await.unwrap();
    }
    assert_eq!(next_binary(&mut mac).await, Some(vec![0x02, 0]));
    assert_eq!(next_binary(&mut mac).await, Some(vec![0x02, 1]));
    assert_eq!(next_binary(&mut mac).await, None);
}
