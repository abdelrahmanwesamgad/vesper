//! Vesper's own windows: see-through pictures over everything, a box to type in, the menu, the shortcut.
//! `windows.rs`, `linux.rs` and `stub.rs` (for tests elsewhere) have the same public functions. Places are physical pixels of
//! the whole desktop, as in `os`. Everything here belongs to the main thread, except `Waker`.
use std::time::Instant;

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(all(target_os = "linux", not(feature = "pretend")), path = "linux.rs")]
#[cfg_attr(any(all(target_os = "linux", feature = "pretend"), not(any(windows, target_os = "linux"))), path = "stub.rs")]
mod system;
pub use system::*;

/// A see-through picture above all other windows. It never takes the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layer(pub usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mouse {
    Down,
    Up,
    /// Also outside the layer while the button is down.
    Moved,
    RightDown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The shortcut went down or up, and when the key really moved.
    Shortcut { down: bool, at: Instant },
    /// Esc in any app, pressed by the user and not by Vesper; only after watch_escape(true). The app gets the key too.
    Escape,
    Mouse { layer: Layer, what: Mouse, x: f64, y: f64 },
    /// The text in the bar after each change.
    Typing(String),
    /// Return in the bar. It stays open.
    Enter(String),
    /// The bar was closed with Esc or because another window got the keyboard.
    BarClosed,
    /// The id of a menu item.
    Menu(u32),
    /// The icon in the tray was clicked, or Vesper was started a second time.
    Called,
    /// Displays came, went or changed their scale.
    Displays,
    /// Somebody used the Waker.
    Woken,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItem {
    /// 0 with an empty name is a dividing line
    pub id: u32,
    pub name: String,
    pub ticked: bool,
    /// not empty: a submenu
    pub inside: Vec<MenuItem>,
}

pub trait App {
    fn event(&mut self, e: Event, w: &mut Windows);
    /// After every event, and again with the next screen refresh (at most 60 a second) as long as it returns true.
    fn frame(&mut self, now: Instant, w: &mut Windows) -> bool;
}
