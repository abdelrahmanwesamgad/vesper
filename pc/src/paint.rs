//! Pictures of the canvas, the bat and Vesper's own boxes, made on the processor. Premultiplied RGBA.
use crate::canvas::Canvas;
use std::time::Instant;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mood {
    #[default]
    Idle,
    Listening,
    Thinking,
    Working,
    Happy,
}

/// Width of one line of label text in points.
pub fn text_width(_line: &str) -> f64 {
    0.0
}
/// Paints the canvas as it is at `now` into `to` (cleared before). `scale` pixels per point.
pub fn canvas(_c: &Canvas, _to: &mut Pixmap, _scale: f32, _now: Instant) {}
/// The avatar, `size` pixels square. `look`: bat, cat or ghost; colors "#rrggbb" or "" for the usual ones; `t` seconds, for the
/// animation; `loud` 0 to 1 while listening.
pub fn avatar(_look: &str, _color: &str, _belly: &str, _mood: Mood, _t: f32, _loud: f32, size: u32) -> Pixmap {
    Pixmap::new(size, size).unwrap()
}
/// Vesper's own pointer, its tip at the top left; `click`: the ring of a click, 0 to 1.
pub fn pointer(_click: f32, scale: f32) -> Pixmap {
    Pixmap::new((48.0 * scale) as u32, (48.0 * scale) as u32).unwrap()
}
