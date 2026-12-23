//! What was meant by what was heard: Vesper's name, unfinished sentences, goodbyes. No microphone here.

/// Where the name ends in `text` (byte index of the command after it), None if it was not said.
pub fn name_end(_text: &str, _learned: &[String]) -> Option<usize> {
    None
}
/// What to remember from "Hey Vesper" said by someone it did not understand.
pub fn lesson(_said: &str) -> Option<String> {
    None
}
/// Seconds of silence after which these words count as a whole command.
pub fn pause_after(_text: &str) -> f64 {
    1.5
}
pub fn is_goodbye(_text: &str) -> bool {
    false
}
