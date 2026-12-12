//! Turns raw frames from either transport into state changes, UI events and notifications.
//! Never logs message bodies, phone numbers or codes.

use crate::state::{AppState, Transport, UiMessage};
use bridge_core::crypto;
use bridge_core::frame::Frame;
use bridge_core::otp::{extract_otp, fresh_for_auto_copy};
use bridge_core::protocol::{now_ms, CallPhase, Envelope, PairRequest, Payload};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_notification::NotificationExt;

/// The clipboard is cleared this long after an auto-copy, unless the user copied something else meanwhile.
const CLIPBOARD_CLEAR_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// Upper bounds on fields coming from the phone, so a bad peer cannot bloat the UI.
const MAX_BODY_CHARS: usize = 5_000;
const MAX_FIELD_CHARS: usize = 120;

pub fn handle_frame(app: &AppHandle, state: &Arc<AppState>, bytes: &[u8], transport: Transport) {
    let frame = match Frame::decode(bytes) {
        Ok(frame) => frame,
        Err(e) => {
            tracing::debug!(error = %e, ?transport, "dropping malformed frame");
            return;
        }
    };
    match frame {
        Frame::PairRequest(req) => handle_pair_request(app, state, req, transport),
        Frame::Sealed(sealed) => {
            let Some(envelope) = state.open(&sealed) else {
                tracing::debug!(?transport, "dropping frame that failed to decrypt");
                return;
            };
            state.note_frame(transport);
            if !envelope.is_fresh(now_ms()) {
                return;
            }
            // Acknowledge before the duplicate check: a resend means our last ack was lost.
            if envelope.payload.needs_ack() {
                let _ = state.send(&Envelope::new(Payload::Ack { ack_id: envelope.id.clone() }));
            }
            if !state.first_sighting(&envelope.id) {
                return;
            }
            handle_envelope(app, state, envelope);
        }
    }
}

fn handle_pair_request(app: &AppHandle, state: &Arc<AppState>, req: PairRequest, transport: Transport) {
    let Some(token) = state.pending_token() else {
        tracing::debug!(?transport, "pair request without a pairing in progress");
        return;
    };
    let (Some(phone_pub), Some(proof)) =
        (bridge_core::b64::decode_array::<32>(&req.phone_pub), bridge_core::b64::decode(&req.proof))
    else {
        return;
    };
    if crypto::verify_pairing_proof(&token, &phone_pub, &proof).is_err() {
        tracing::warn!(?transport, "pair request with a wrong proof was rejected");
        return;
    }
    let phone_name: String = req.device_name.chars().take(MAX_FIELD_CHARS).collect();
    if let Err(e) = state.complete_pairing(phone_pub, phone_name) {
        tracing::warn!(error = %e, "pairing failed");
        let _ = app.emit("pairing_failed", e);
        return;
    }
    state.note_frame(transport);
    let _ = state.send(&Envelope::new(Payload::PairOk { mac_name: crate::state::mac_name() }));
    tracing::info!(?transport, "phone paired");
    emit_status(app, state);
}

fn handle_envelope(app: &AppHandle, state: &Arc<AppState>, envelope: Envelope) {
    match envelope.payload {
        Payload::SmsReceived { address, contact_name, body, received_at } => {
            let body: String = body.chars().take(MAX_BODY_CHARS).collect();
            let address: String = address.chars().take(MAX_FIELD_CHARS).collect();
            let contact_name = contact_name.map(|n| n.chars().take(MAX_FIELD_CHARS).collect::<String>());
            let otp = extract_otp(&body);
            let auto_copied = otp
                .as_ref()
                .filter(|_| fresh_for_auto_copy(received_at, now_ms()))
                .is_some_and(|code| copy_with_expiry(app, code.clone()));
            let message = UiMessage {
                id: envelope.id,
                address: address.clone(),
                contact_name: contact_name.clone(),
                body: body.clone(),
                at: received_at,
                direction: "in",
                otp: otp.clone(),
                status: None,
                auto_copied,
            };
            state.push_message(message.clone());
            let _ = app.emit("message", &message);
            let sender = contact_name.unwrap_or(address);
            let (title, text) = match &otp {
                Some(code) if auto_copied => (format!("Code {code} copied"), format!("{sender}: {body}")),
                Some(code) => (sender, format!("Code {code}. Use the menu bar to copy it.\n{body}")),
                None => (sender, body),
            };
            if let Err(e) = app.notification().builder().title(title).body(text).show() {
                tracing::warn!(error = %e, "could not show notification");
            }
        }
        Payload::SendResult { request_id, ok, error } => {
            let status = if ok { "sent" } else { "failed" };
            if !ok {
                tracing::info!(reason = error.as_deref().unwrap_or("unknown"), "phone could not send SMS");
            }
            if let Some(updated) = state.set_message_status(&request_id, status) {
                let _ = app.emit("message_updated", &updated);
            }
        }
        Payload::CallState { call_id, phase, incoming, address, contact_name } => {
            let call = crate::calls::UiCall::new(call_id, phase, incoming, address, contact_name, now_ms());
            let who = call.contact_name.clone().or_else(|| call.address.clone());
            let fresh_ring = state.set_call(call.clone());
            let _ = app.emit("call", &call);
            if phase != CallPhase::Ringing {
                crate::callwindow::hide(app);
            }
            if fresh_ring && incoming {
                if crate::callwindow::show(app) {
                    crate::callwindow::start_ringing(app, state, call.call_id.clone());
                } else {
                    // The banner could not be shown: fall back to a normal notification.
                    let title = format!("Incoming call: {}", who.unwrap_or_else(|| "Unknown number".into()));
                    let _ = app.notification().builder().title(title).body("Answer or decline in SMS Bridge.").show();
                }
            } else if phase == CallPhase::Missed {
                let title = format!("Missed call: {}", who.unwrap_or_else(|| "Unknown number".into()));
                let _ = app.notification().builder().title(title).show();
            }
        }
        Payload::Ping => {
            let _ = state.send(&Envelope::new(Payload::Pong));
            emit_status(app, state);
        }
        Payload::ClipboardText { text } => {
            let clip = app.state::<Arc<crate::clipsync::ClipSync>>();
            crate::clipsync::receive(app, &clip, &text);
        }
        Payload::Ack { ack_id } => state.ack(&ack_id),
        Payload::Pong | Payload::SendSms { .. } | Payload::CallAction { .. } | Payload::PairOk { .. } => {}
    }
}

/// Copies the code and schedules clearing it. Returns false if the clipboard was unavailable.
/// The code came from the phone, so it is written through `ClipSync` and not sent back.
fn copy_with_expiry(app: &AppHandle, code: String) -> bool {
    let clip = app.state::<Arc<crate::clipsync::ClipSync>>().inner().clone();
    if let Err(e) = clip.write(app, &code) {
        tracing::warn!(error = %e, "could not copy code to clipboard");
        return false;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(CLIPBOARD_CLEAR_AFTER).await;
        // Only clear if the clipboard still holds this code; never wipe something the user copied since.
        if app.clipboard().read_text().ok().as_deref() == Some(code.as_str()) {
            let _ = clip.write(&app, "");
        }
    });
    true
}

pub fn emit_status(app: &AppHandle, state: &Arc<AppState>) {
    let status = state.status();
    crate::tray::update(app, &status);
    let _ = app.emit("status", status);
}
