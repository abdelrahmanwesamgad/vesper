//! All that Vesper needs from the computer. `windows.rs`, `linux.rs` and `stub.rs` (for tests elsewhere) have the same
//! public functions; nothing outside this folder calls the system. Rectangles and points here are physical pixels of the
//! whole desktop, 0,0 = top left of the main display. Every function may be called from any thread, never blocks longer
//! than its comment says and never panics: what cannot be done comes back as an error in words the user understands.
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(all(target_os = "linux", not(feature = "pretend")), path = "linux.rs")]
#[cfg_attr(any(all(target_os = "linux", feature = "pretend"), not(any(windows, target_os = "linux"))), path = "stub.rs")]
mod system;
pub use system::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn mid(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// `scale` physical pixels are one point. The AI and the canvas think in points of one display.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Display {
    pub area: Rect,
    /// without the taskbar or panels
    pub work: Rect,
    pub scale: f64,
}

/// Wayland: what has the keyboard tells nothing about itself. It may be a terminal and is treated as one.
pub const UNKNOWN: &str = "an app that cannot be read";

/// The window that has the keyboard. `id` is 0 when there is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Front {
    /// as people call it: "Notepad", "Google Chrome", "Files"
    pub app: String,
    pub window: String,
    pub id: u64,
    pub area: Rect,
}

/// What has the keyboard inside the front window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Focus {
    /// "edit", "document", "button", "list item", … (the same words as in `Screen::text`)
    pub role: String,
    pub label: String,
    /// text can be typed here
    pub writing: bool,
    /// a password field
    pub secret: bool,
}

#[derive(Clone, Debug)]
pub struct Element {
    /// what a person reads on it, on one line
    pub label: String,
    pub role: String,
    pub area: Rect,
    pub handle: Handle,
}

/// One line per control in `text`: its number in `elements`, role, label in quotes, value or state, and its middle in points
/// of the front display, as in the Mac app's readScreen(). At most 400 visible controls, off-screen ones left out.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    pub text: String,
    pub elements: Vec<Element>,
}

/// An installed app: `name` as the start menu shows it, `id` whatever `open_app` needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub name: String,
    pub id: String,
}
