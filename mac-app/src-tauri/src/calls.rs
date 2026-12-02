//! Call control rules. The phone carries the call and the voice; the Mac only shows the state
//! and sends answer, decline, hang up or dial. Nothing here logs numbers or names.

use bridge_core::protocol::{CallCommand, CallPhase};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

static PHONE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\+?[0-9]{3,20}$").expect("valid regex"));

const MAX_FIELD_CHARS: usize = 120;

/// The call the phone last told us about, as the UI shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UiCall {
    pub call_id: String,
    pub phase: CallPhase,
    pub incoming: bool,
    pub address: Option<String>,
    pub contact_name: Option<String>,
    /// Phone clock is not used; this is the Mac time the state last changed.
    pub updated_at: i64,
}

impl UiCall {
    pub fn new(
        call_id: String,
        phase: CallPhase,
        incoming: bool,
        address: Option<String>,
        contact_name: Option<String>,
        now: i64,
    ) -> Self {
        let clip = |s: String| s.chars().take(MAX_FIELD_CHARS).collect::<String>();
        Self {
            call_id: clip(call_id),
            phase,
            incoming,
            address: address.map(clip),
            contact_name: contact_name.map(clip),
            updated_at: now,
        }
    }
}

/// True while the call with `call_id` is still ringing (so the ring sound and banner stay).
pub fn keeps_ringing(current: Option<&UiCall>, call_id: &str) -> bool {
    current.is_some_and(|c| c.call_id == call_id && c.phase == CallPhase::Ringing)
}

/// Checks a command from the UI against the current call. Returns the cleaned number for `Dial`.
pub fn check_action(
    action: CallCommand,
    address: Option<&str>,
    current: Option<&UiCall>,
) -> Result<Option<String>, String> {
    let phase = current.map(|c| c.phase);
    match action {
        CallCommand::Answer => match (phase, current) {
            (Some(CallPhase::Ringing), Some(c)) if c.incoming => Ok(None),
            _ => Err("There is no incoming call to answer.".into()),
        },
        CallCommand::Decline => match phase {
            Some(CallPhase::Ringing) => Ok(None),
            _ => Err("There is no ringing call to decline.".into()),
        },
        CallCommand::Hangup => match phase {
            Some(p) if p.is_live() => Ok(None),
            _ => Err("There is no call to hang up.".into()),
        },
        CallCommand::Dial => {
            if phase.is_some_and(CallPhase::is_live) {
                return Err("Finish the current call first.".into());
            }
            let number = address.unwrap_or("").trim().replace([' ', '-', '(', ')'], "");
            if PHONE_NUMBER.is_match(&number) {
                Ok(Some(number))
            } else {
                Err("That is not a phone number.".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(phase: CallPhase, incoming: bool) -> UiCall {
        UiCall::new("c".into(), phase, incoming, Some("+1234".into()), None, 0)
    }

    #[test]
    fn answer_and_decline_need_a_ringing_call() {
        let ringing = call(CallPhase::Ringing, true);
        assert!(check_action(CallCommand::Answer, None, Some(&ringing)).is_ok());
        assert!(check_action(CallCommand::Decline, None, Some(&ringing)).is_ok());
        let active = call(CallPhase::Active, true);
        assert!(check_action(CallCommand::Answer, None, Some(&active)).is_err());
        assert!(check_action(CallCommand::Decline, None, None).is_err());
        assert!(check_action(CallCommand::Answer, None, None).is_err());
    }

    #[test]
    fn ringing_stops_when_the_call_changes() {
        let ringing = call(CallPhase::Ringing, true);
        assert!(keeps_ringing(Some(&ringing), "c"));
        assert!(!keeps_ringing(Some(&ringing), "other"));
        assert!(!keeps_ringing(Some(&call(CallPhase::Active, true)), "c"));
        assert!(!keeps_ringing(None, "c"));
    }

    #[test]
    fn hangup_needs_a_live_call() {
        assert!(check_action(CallCommand::Hangup, None, Some(&call(CallPhase::Active, false))).is_ok());
        assert!(check_action(CallCommand::Hangup, None, Some(&call(CallPhase::Ringing, true))).is_ok());
        assert!(check_action(CallCommand::Hangup, None, Some(&call(CallPhase::Ended, true))).is_err());
        assert!(check_action(CallCommand::Hangup, None, None).is_err());
    }

    #[test]
    fn dial_validates_the_number_and_the_call_state() {
        assert_eq!(check_action(CallCommand::Dial, Some(" +998 90-123 45 67 "), None).unwrap(), Some("+998901234567".into()));
        assert_eq!(check_action(CallCommand::Dial, Some("1234"), Some(&call(CallPhase::Ended, true))).unwrap(), Some("1234".into()));
        for bad in ["", "Bellissimo", "+99", "123;456", "*21#", "tel:123"] {
            assert!(check_action(CallCommand::Dial, Some(bad), None).is_err(), "{bad}");
        }
        assert!(check_action(CallCommand::Dial, Some("1234"), Some(&call(CallPhase::Active, false))).is_err());
        assert!(check_action(CallCommand::Dial, None, None).is_err());
    }
}
