//! Commands that need no AI.
use crate::action::Action;

/// An action to do now and what to say after it. `front`: the app in front, `apps`: names of all installed apps.
pub fn instant(_command: &str, _front: &str, _apps: &[String]) -> Option<(Action, String)> {
    None
}
/// "put Chrome on the left and Notepad on the right"
pub fn side_by_side(_command: &str, _apps: &[String]) -> Option<Vec<Action>> {
    None
}
/// The installed app a person means: exact, or the only one that ends with it ("chrome").
pub fn pick_app<'a>(_name: &str, _apps: &'a [String], _ending: bool) -> Option<&'a str> {
    None
}
pub fn is_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c))
}
/// Vesper's own sentences in the language of the command.
pub fn in_language(_command: &str, reply: &str) -> String {
    reply.into()
}
