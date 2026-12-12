//! Delivery that survives a dropped connection.
//!
//! A WebSocket or Bluetooth write only means the bytes were queued locally: if the link dies a
//! moment later they are gone. Messages that must not be lost (`Payload::needs_ack`) are therefore
//! kept here until the phone acknowledges them, sent again on every new connection and every
//! [`RESEND_AFTER`] while unanswered, and given up after [`GIVE_UP_AFTER`]. The phone drops
//! duplicates by message id, so sending twice is harmless.
//!
//! Only `SendSms` goes this way from the Mac. Giving up marks the message "failed" so the user can
//! decide to retry; resending for longer could send an SMS long after the user expected it.

use crate::state::AppState;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// How long an unanswered message waits before it is sent again on the current link.
pub const RESEND_AFTER: Duration = Duration::from_secs(8);
/// After this long without an acknowledgement the message is reported as failed.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(120);
const CAPACITY: usize = 200;
const TICK: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct Pending {
    /// Envelope id the phone will acknowledge.
    pub id: String,
    /// The sealed frame, sent again as is.
    pub frame: Vec<u8>,
    /// For `SendSms`: the message to mark "failed" on give-up.
    pub request_id: Option<String>,
    pub created: Instant,
    pub last_sent: Instant,
}

#[derive(Debug, Default)]
pub struct Outbox {
    items: VecDeque<Pending>,
}

impl Outbox {
    pub fn track(&mut self, pending: Pending) {
        if self.items.len() >= CAPACITY {
            self.items.pop_front();
        }
        self.items.push_back(pending);
    }

    /// Forgets an acknowledged message. Returns true if it was still waiting.
    pub fn ack(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|p| p.id != id);
        self.items.len() != before
    }

    /// Every waiting frame, oldest first, marked as sent now. Used when a new link opens.
    pub fn all(&mut self, now: Instant) -> Vec<Vec<u8>> {
        self.items.iter_mut().map(|p| { p.last_sent = now; p.frame.clone() }).collect()
    }

    /// Frames not sent for [`RESEND_AFTER`], marked as sent now.
    pub fn due(&mut self, now: Instant) -> Vec<Vec<u8>> {
        self.items
            .iter_mut()
            .filter(|p| now.duration_since(p.last_sent) >= RESEND_AFTER)
            .map(|p| { p.last_sent = now; p.frame.clone() })
            .collect()
    }

    /// Removes and returns messages older than [`GIVE_UP_AFTER`].
    pub fn expire(&mut self, now: Instant) -> Vec<Pending> {
        let (old, keep): (Vec<_>, Vec<_>) =
            self.items.drain(..).partition(|p| now.duration_since(p.created) >= GIVE_UP_AFTER);
        self.items = keep.into();
        old
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// Resends unanswered messages and reports the ones that never got through.
pub async fn run(app: AppHandle, state: Arc<AppState>) {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let now = Instant::now();
        state.resend_due(now);
        for pending in state.expire_unacked(now) {
            tracing::info!("phone did not confirm a message in time; marked failed");
            if let Some(updated) = pending.request_id.and_then(|id| state.set_message_status(&id, "failed")) {
                let _ = app.emit("message_updated", &updated);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(id: &str, at: Instant) -> Pending {
        Pending { id: id.into(), frame: id.as_bytes().to_vec(), request_id: Some(format!("r-{id}")), created: at, last_sent: at }
    }

    #[test]
    fn ack_removes_only_that_message() {
        let t = Instant::now();
        let mut o = Outbox::default();
        o.track(pending("a", t));
        o.track(pending("b", t));
        assert!(o.ack("a"));
        assert!(!o.ack("a"), "second ack is a no-op");
        assert_eq!(o.len(), 1);
        assert_eq!(o.all(t), vec![b"b".to_vec()]);
    }

    #[test]
    fn resends_only_after_the_wait_and_then_waits_again() {
        let t = Instant::now();
        let mut o = Outbox::default();
        o.track(pending("a", t));
        assert!(o.due(t + RESEND_AFTER / 2).is_empty());
        assert_eq!(o.due(t + RESEND_AFTER), vec![b"a".to_vec()]);
        assert!(o.due(t + RESEND_AFTER + Duration::from_secs(1)).is_empty());
    }

    #[test]
    fn new_link_gets_everything_in_order_and_resets_the_timer() {
        let t = Instant::now();
        let mut o = Outbox::default();
        o.track(pending("a", t));
        o.track(pending("b", t));
        let later = t + RESEND_AFTER * 2;
        assert_eq!(o.all(later), vec![b"a".to_vec(), b"b".to_vec()]);
        assert!(o.due(later).is_empty());
    }

    #[test]
    fn old_messages_are_given_up() {
        let t = Instant::now();
        let mut o = Outbox::default();
        o.track(pending("old", t));
        o.track(pending("new", t + Duration::from_secs(60)));
        let gone = o.expire(t + GIVE_UP_AFTER);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].request_id.as_deref(), Some("r-old"));
        assert_eq!(o.len(), 1);
    }

    #[test]
    fn capacity_drops_the_oldest() {
        let t = Instant::now();
        let mut o = Outbox::default();
        for i in 0..CAPACITY + 5 {
            o.track(pending(&i.to_string(), t));
        }
        assert_eq!(o.len(), CAPACITY);
        assert!(!o.ack("0"));
        assert!(o.ack(&(CAPACITY + 4).to_string()));
    }
}
