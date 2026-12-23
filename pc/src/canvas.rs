//! What Vesper draws and writes over the screen: Item and Canvas of the Mac app. Points of one display, 0,0 = its top left.
use std::time::Instant;

pub type Point = (f64, f64);

#[derive(Default)]
pub struct Canvas;

impl Canvas {
    /// The display it lies on, in points; `text_width` measures one line of label text.
    pub fn new(_size: (f64, f64), _text_width: fn(&str) -> f64) -> Canvas {
        Canvas
    }
    /// The next drawing takes the place of this one (called when a new command starts).
    pub fn age(&mut self) {}
    /// Clears it if it is from an earlier command.
    pub fn put_away(&mut self) {}
    pub fn clear(&mut self) {}
    /// `text` is the draw action's "arrow x,y x,y …". None = drawn, Some(what is wrong).
    pub fn draw(&mut self, _text: &str, _color: &str, _thing: i64) -> Option<String> {
        None
    }
    pub fn label(&mut self, _text: &str, _at: Point, _thing: i64) {}
    /// Circle, arrow and label for something at x,y,w,h; `window` is the front window, whose sides the label keeps clear.
    pub fn highlight(&mut self, _area: (f64, f64, f64, f64), _text: &str, _window: (f64, f64, f64, f64)) {}
    pub fn reply(&mut self, _text: &str, _usual: Point) {}
    /// A window opened here: an answer below it goes.
    pub fn drop_answer(&mut self, _under: (f64, f64, f64, f64)) {}
    /// thing None = all. None = changed, Some(what is wrong).
    pub fn change(&mut self, _thing: Option<i64>, _what: &str, _to: Option<Point>) -> Option<String> {
        None
    }
    /// The drawing for the AI, "nothing" if empty.
    pub fn in_words(&self) -> String {
        "nothing".into()
    }
    pub fn is_empty(&self) -> bool {
        true
    }
    /// Starts what is due, ends what has faded. true = something still moves, paint again.
    pub fn tick(&mut self, _now: Instant) -> bool {
        false
    }
    /// Closes the thing under the mouse, if any.
    pub fn dismiss_at(&mut self, _p: Point) -> bool {
        false
    }
}
