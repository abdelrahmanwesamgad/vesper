//! What the AI is told, for the system Vesper runs on. The Mac's text is `rules` in ../../Vesper.swift; keep both in step.

/// JSON schema of a plan.
pub const SCHEMA: &str = "";
pub fn rules() -> String {
    String::new()
}
/// Added to the rules for an AI without a forced answer format.
pub fn answer_format() -> String {
    format!("\nAnswer with one JSON object only, no other text, that fits this schema:\n{SCHEMA}")
}
