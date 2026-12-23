//! The AIs that can plan: Claude Code, Codex, Antigravity, or any with an OpenAI-style web address.
use crate::action::{Action, Plan};

/// Why no plan came. `last`: asking again cannot help (not installed, not signed in, limit reached).
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub why: String,
    pub last: bool,
}

/// What one command keeps between its rounds: the program or the thread that already knows the task.
#[derive(Default)]
pub struct Talk(pub Option<Box<dyn std::any::Any + Send>>);

pub trait Planner: Send + Sync {
    fn name(&self) -> &str;
    fn sees_pictures(&self) -> bool;
    /// Starts ahead what the first command needs; returns at once.
    fn warm(&self);
    /// Lets go of what warm() started.
    fn cool(&self);
    /// `act` gets each action as soon as it is written; false from it, or true from `abandoned`, ends the plan with Ok(None).
    /// `image` is a JPEG.
    fn plan(&self, prompt: &str, image: Option<&[u8]>, talk: &mut Talk, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed>;
}

/// (key in the settings, name for people, is it installed)
pub fn all() -> Vec<(&'static str, &'static str, bool)> {
    vec![]
}
/// The one in the settings, else the first one installed.
pub fn chosen() -> std::sync::Arc<dyn Planner> {
    unimplemented!()
}
/// Another installed one, if the user allowed that; not one of `tried` (names).
pub fn stand_in(_tried: &[String]) -> Option<std::sync::Arc<dyn Planner>> {
    None
}
