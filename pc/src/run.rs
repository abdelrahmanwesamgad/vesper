//! One command from the words to the answer: run() of the Mac app.
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn set(&self) {
        self.0.store(true, Ordering::SeqCst)
    }
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// A plan started before the user has finished speaking: nothing is done on the screen until `decide(true)`.
pub struct Gate;

/// What run() shows and asks. The app and the tests implement it.
pub trait Stage: Sync {
    /// "thinking…", "clicked Save"
    fn status(&self, what: &str);
    /// Blocks until the user answers.
    fn confirm(&self, what: &str) -> bool;
    /// Physical pixels; the pointer glides there. true = a click.
    fn point(&self, x: f64, y: f64, click: bool);
    /// Runs `f` on the canvas of the front display.
    fn canvas(&self, f: &mut dyn FnMut(&mut crate::canvas::Canvas));
    /// The user is writing a correction: wait. false when there was nothing to wait for.
    fn drafting(&self) -> bool;
}

/// Returns the answer for the user, "…" for talk that was not meant for Vesper, "" when `gate` was dropped.
pub fn run(_command: &str, _cancel: &Cancel, _gate: Option<&Gate>, _stage: &dyn Stage) -> String {
    String::new()
}
/// Something the user said while a command runs; the running plan takes it in.
pub fn add(_words: &str) {}
