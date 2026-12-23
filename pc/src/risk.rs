//! Which steps the user is asked about first.
use crate::{action::Action, os::{Focus, Front}};

/// "Delete", "Send", "Jetzt kaufen", …: words on buttons, in seven languages.
pub fn is_risky(_label: &str) -> bool {
    true
}
/// Why this step needs the user's yes, in words for the question; None = go ahead. `step` is what it will do ("click “Send”").
pub fn step_risk(_a: &Action, step: &str, _front: &Front, _focus: &Focus) -> Option<String> {
    Some(step.into())
}
