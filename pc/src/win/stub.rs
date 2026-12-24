//! Windows that exist only in memory: tests look at what was asked for.
use super::*;
use tiny_skia::Pixmap;

#[derive(Clone, Default)]
pub struct Waker(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Waker {
    /// Event::Woken follows soon, once for several calls.
    pub fn wake(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst)
    }
}

#[derive(Default)]
pub struct Windows {
    pub did: Vec<String>,
    pub pictures: Vec<Option<(i32, i32, Pixmap)>>,
    /// which layer lies above which, the lowest first
    pub order: Vec<usize>,
    pub bar: Option<String>,
    waker: Waker,
}

/// Takes Vesper's windows out of the picture while os::screenshot looks, and brings them back. Any thread may call it.
pub fn cover(_hidden: bool) {}

/// Runs until quit(). `make` is called once when everything is ready. A second copy of Vesper only wakes the first one
/// (Event::Called; with `listen` = started as "vesper listen": Event::Shortcut down and up) and returns at once.
pub fn run(_listen: bool, _make: impl FnOnce(&mut Windows) -> Box<dyn App>) -> Result<(), String> {
    Err("Vesper has windows on Windows and Linux only".into())
}

impl Windows {
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }
    /// Hidden until the first show(). `clicks` false: the mouse goes through to the window below.
    pub fn layer(&mut self, _clicks: bool) -> Layer {
        self.pictures.push(None);
        Layer(self.pictures.len() - 1)
    }
    /// Shows the picture (premultiplied RGBA) with its top left corner at x,y. `changed` (x, y, w, h): only this part differs
    /// from the last picture of this layer; None: everything.
    pub fn show(&mut self, l: Layer, x: i32, y: i32, picture: &Pixmap, _changed: Option<(u32, u32, u32, u32)>) {
        if self.pictures[l.0].is_none() {
            self.raise(l);
        }
        self.pictures[l.0] = Some((x, y, picture.clone()));
    }
    /// Moves it without painting.
    pub fn place(&mut self, l: Layer, x: i32, y: i32) {
        if let Some(p) = &mut self.pictures[l.0] {
            (p.0, p.1) = (x, y);
        }
    }
    /// Above all other layers.
    pub fn raise(&mut self, l: Layer) {
        self.order.retain(|o| *o != l.0);
        self.order.push(l.0);
    }
    pub fn hide(&mut self, l: Layer) {
        self.pictures[l.0] = None;
    }
    /// Lets the mouse through a layer that takes clicks, or not any more.
    pub fn let_through(&mut self, _l: Layer, _on: bool) {}
    /// The box to type in, empty, with the keyboard in it: a dark rounded box, white text of 18 points, `hint` in grey while it
    /// is empty, right to left when the text is Arabic; copy, paste, select all and moving the cursor work as everywhere.
    pub fn open_bar(&mut self, _x: i32, _y: i32, _w: u32, _h: u32, _scale: f64, _hint: &str) {
        self.bar = Some(String::new());
    }
    /// Gives the keyboard back to the window that had it.
    pub fn close_bar(&mut self) {
        self.bar = None;
    }
    /// Ends with Event::Menu, or with nothing when the user clicks elsewhere.
    pub fn open_menu(&mut self, items: &[MenuItem], _x: i32, _y: i32) {
        self.did.push(format!("menu {}", items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    /// The icon next to the clock, where the system has such a place; a click on it opens this menu.
    pub fn tray(&mut self, _icon: &Pixmap, _tip: &str, _items: &[MenuItem]) {}
    /// "ctrl+alt+space". The error says that another program has it.
    pub fn shortcut(&mut self, keys: &str) -> Result<(), String> {
        self.did.push(format!("shortcut {keys}"));
        Ok(())
    }
    pub fn watch_escape(&mut self, _on: bool) {}
    /// Whether screen recordings and shared screens show Vesper's layers. Its own screenshots never do.
    pub fn in_recordings(&mut self, _on: bool) {}
    pub fn quit(&mut self) {
        self.did.push("quit".into());
    }
}
