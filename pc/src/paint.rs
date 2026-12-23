//! Pictures of the canvas, the bat and Vesper's own boxes, made on the processor. Premultiplied RGBA.
use crate::canvas::{self, Canvas, Item, Point};
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap, fontdb};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;
use tiny_skia::{Color, FillRule, LineCap, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

mod look;
pub use look::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mood {
    #[default]
    Idle,
    Listening,
    Thinking,
    Working,
    Happy,
}

struct Fonts {
    system: FontSystem,
    cache: SwashCache,
}

fn fonts() -> MutexGuard<'static, Fonts> {
    static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();
    let all = FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        // on Linux this has read the desktop's choice from fontconfig; keep it if it is installed
        let usual: &[&str] = if cfg!(windows) {
            &["Segoe UI"]
        } else if cfg!(target_os = "linux") {
            &["", "Noto Sans", "Ubuntu", "Cantarell", "DejaVu Sans", "Liberation Sans"]
        } else {
            &["Helvetica Neue", "Helvetica"]
        };
        let chosen = db.family_name(&fontdb::Family::SansSerif).to_string();
        let installed = |name: &str| db.query(&fontdb::Query { families: &[fontdb::Family::Name(name)], ..Default::default() }).is_some();
        let sans = usual.iter().map(|&n| if n.is_empty() { chosen.as_str() } else { n }).find(|n| installed(n)).map(str::to_string);
        if let Some(sans) = sans {
            db.set_sans_serif_family(sans);
        }
        let language = std::env::var("LANG").ok().and_then(|l| l.split('.').next().map(|l| l.replace('_', "-"))).filter(|l| l.len() > 1);
        let system = FontSystem::new_with_locale_and_db(language.unwrap_or_else(|| "en-US".into()), db);
        Mutex::new(Fonts { system, cache: SwashCache::new() })
    });
    all.lock().unwrap_or_else(|e| e.into_inner())
}

/// Loads the fonts; call it on a thread at the start. Strokes never wait for it, only text does.
pub fn warm() {
    text_width("Vesper مرحبا");
}

/// One shaped line. `left` and `width`: where its letters lie, as they can start anywhere in right-to-left text.
struct Line {
    buffer: Buffer,
    left: f32,
    width: f32,
}

fn shape(f: &mut Fonts, text: &str, size: f32, weight: Weight) -> Line {
    let mut buffer = Buffer::new_empty(Metrics::new(size, 20.0));
    buffer.set_wrap(Wrap::None);
    buffer.set_text(text, &Attrs::new().family(Family::SansSerif).weight(weight), Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut f.system, false);
    let (mut left, mut right) = (f32::MAX, f32::MIN);
    for g in buffer.layout_runs().flat_map(|r| r.glyphs) {
        (left, right) = (left.min(g.x), right.max(g.x + g.w));
    }
    let (left, width) = if right > left { (left, right - left) } else { (0.0, 0.0) };
    Line { buffer, left, width }
}

/// Width of one line of label text in points.
pub fn text_width(line: &str) -> f64 {
    shape(&mut fonts(), line, 15.0, Weight::NORMAL).width as f64
}

/// Arabic and Hebrew answers read from the right: decided by the first letter of the whole text.
fn right_to_left(lines: &[String]) -> bool {
    lines.iter().flat_map(|l| l.chars()).find(|c| c.is_alphabetic()).is_some_and(|c| matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}'))
}

/// A picture being painted: `scale` pixels per point, its top left at pixel `at` of the whole.
struct Sheet<'a> {
    to: &'a mut Pixmap,
    scale: f32,
    at: (f32, f32),
}

impl Sheet<'_> {
    fn transform(&self) -> Transform {
        Transform::from_row(self.scale, 0.0, 0.0, self.scale, -self.at.0, -self.at.1)
    }

    fn fill(&mut self, path: Option<Path>, color: Color) {
        let Some(path) = path else { return };
        let t = self.transform();
        self.to.fill_path(&path, &solid(color), FillRule::Winding, t, None);
    }

    /// Can something in this box of points show up at all?
    fn sees(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        let s = self.scale as f64;
        x1 * s >= self.at.0 as f64 && y1 * s >= self.at.1 as f64 && x0 * s <= (self.at.0 + self.to.width() as f32) as f64 && y0 * s <= (self.at.1 + self.to.height() as f32) as f64
    }

    /// `origin`: where the line's left end and top go, in points.
    fn text(&mut self, f: &mut Fonts, line: &Line, origin: (f32, f32), color: cosmic_text::Color) {
        let (scale, at) = (self.scale, self.at);
        let (width, height) = (self.to.width() as i32, self.to.height() as i32);
        let data = self.to.data_mut();
        for run in line.buffer.layout_runs() {
            let offset = ((origin.0 - line.left) * scale - at.0, ((origin.1 + run.line_y) * scale - at.1).round());
            for glyph in run.glyphs {
                let g = glyph.physical(offset, scale);
                f.cache.with_pixels(&mut f.system, g.cache_key, color, |x, y, c| {
                    let (x, y, a) = (g.x + x, g.y + y, c.a() as u32);
                    if a == 0 || x < 0 || y < 0 || x >= width || y >= height {
                        return;
                    }
                    let p = &mut data[(y * width + x) as usize * 4..][..4];
                    for (old, new) in p.iter_mut().zip([c.r() as u32 * a / 255, c.g() as u32 * a / 255, c.b() as u32 * a / 255, a]) {
                        *old = (new + (*old as u32 * (255 - a) + 127) / 255).min(255) as u8;
                    }
                });
            }
        }
    }
}

fn solid(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    paint
}
fn rgb(c: (u8, u8, u8)) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, 255)
}
fn faded(c: Color, alpha: f32) -> Color {
    Color::from_rgba(c.red(), c.green(), c.blue(), alpha).unwrap_or(c)
}

/// How far the handles of a cubic reach to make a quarter circle.
const ROUND: f32 = 0.552_284_8;

fn circle(x: f32, y: f32, r: f32) -> Option<Path> {
    PathBuilder::from_circle(x, y, r)
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let (k, x1, y1) = (r * (1.0 - ROUND), x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x1 - r, y);
    p.cubic_to(x1 - k, y, x1, y + k, x1, y + r);
    p.line_to(x1, y1 - r);
    p.cubic_to(x1, y1 - k, x1 - k, y1, x1 - r, y1);
    p.line_to(x + r, y1);
    p.cubic_to(x + k, y1, x, y1 - k, x, y1 - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish()
}

/// A short run of a stroke, filled as one outline: two edges for each point, round ends only at the ends of the run.
#[derive(Default)]
struct Ribbon {
    points: Vec<(f32, f32)>,
    /// of the segment after each point but the last
    widths: Vec<f32>,
}

/// Length 1, from `a` towards `b`.
fn towards(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx.hypot(dy);
    if long > 1e-6 { (dx / long, dy / long) } else { (1.0, 0.0) }
}

impl Ribbon {
    /// false: the line turns too sharply here (or starts elsewhere) for one outline.
    fn takes(&self, a: (f32, f32), b: (f32, f32)) -> bool {
        let n = self.points.len();
        if !(2..=RUN).contains(&n) || self.points[n - 1] != a {
            return false;
        }
        let (u, v) = (towards(self.points[n - 2], a), towards(a, b));
        u.0 * v.0 + u.1 * v.1 > 0.85
    }

    fn fill(&self, sheet: &mut Sheet, color: Color) {
        let n = self.points.len();
        if n < 2 {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &self.points {
            (x0, y0, x1, y1) = (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1));
        }
        if !sheet.sees(x0 as f64 - 4.0, y0 as f64 - 4.0, x1 as f64 + 4.0, y1 as f64 + 4.0) {
            return;
        }
        // at each point: half the width, across the line
        let across: Vec<(f32, f32)> = (0..n)
            .map(|k| {
                let before = towards(self.points[k.saturating_sub(1)], self.points[k.max(1)]);
                let after = towards(self.points[k.min(n - 2)], self.points[(k + 1).min(n - 1)]);
                let u = towards((0.0, 0.0), (before.0 + after.0, before.1 + after.1));
                let r = (self.widths[k.saturating_sub(1)] + self.widths[k.min(n - 2)]) / 4.0;
                (-u.1 * r, u.0 * r)
            })
            .collect();
        // two quarter circles around an end, from `from` over `tip` to the other side
        let cap = |p: &mut PathBuilder, c: (f32, f32), from: (f32, f32)| {
            let tip = (from.1, -from.0);
            let other = (-from.0, -from.1);
            for (a, b) in [(from, tip), (tip, other)] {
                p.cubic_to(c.0 + a.0 + b.0 * ROUND, c.1 + a.1 + b.1 * ROUND, c.0 + b.0 + a.0 * ROUND, c.1 + b.1 + a.1 * ROUND, c.0 + b.0, c.1 + b.1);
            }
        };
        let side = |k: usize, s: f32| (self.points[k].0 + across[k].0 * s, self.points[k].1 + across[k].1 * s);
        let mut p = PathBuilder::new();
        p.move_to(side(0, 1.0).0, side(0, 1.0).1);
        for k in 1..n {
            p.line_to(side(k, 1.0).0, side(k, 1.0).1);
        }
        cap(&mut p, self.points[n - 1], across[n - 1]);
        for k in (0..n - 1).rev() {
            p.line_to(side(k, -1.0).0, side(k, -1.0).1);
        }
        cap(&mut p, self.points[0], (-across[0].0, -across[0].1));
        p.close();
        sheet.fill(p.finish(), color);
    }
}

/// Points in one fill: longer outlines cost much more to fill.
const RUN: usize = 24;

/// Like a felt pen: thin where it touches down and lifts, a little uneven in between, quick in the middle.
fn stroke(sheet: &mut Sheet, i: &Item, t: f64) {
    let Some(n) = i.points.len().checked_sub(1) else { return };
    let reach = i.reach(t);
    let color = rgb(i.color);
    let mut run = Ribbon::default();
    let mut line = |sheet: &mut Sheet, a: Point, b: Point, width: f64| {
        let (a, b) = ((a.0 as f32, a.1 as f32), (b.0 as f32, b.1 as f32));
        if !run.takes(a, b) {
            run.fill(sheet, color);
            run.points.clear();
            run.widths.clear();
            run.points.push(a);
        }
        run.points.push(b);
        run.widths.push(width as f32);
    };
    for k in 0..n {
        if k as f64 >= reach {
            break;
        }
        let (a, b, f) = (i.points[k], i.points[k + 1], (reach - k as f64).min(1.0));
        let ends = (0.45 + k.min(n - k) as f64 / 6.0).min(1.0);
        let uneven = 0.55 * (k as f64 / 5.0 + a.0 / 90.0).sin() + 0.35 * (k as f64 / 2.3).sin();
        line(sheet, a, (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f), (3.6 + uneven) * ends);
    }
    // two flicks; the direction comes from a longer piece, the last one wobbles
    if t >= i.duration && i.arrow {
        let (tip, from) = (i.points[n], i.points[n.saturating_sub(5)]);
        let angle = (tip.1 - from.1).atan2(tip.0 - from.0);
        for (side, long) in [(-0.55, 17.0), (0.45, 15.0)] {
            let end = (tip.0 - long * (angle + side).cos(), tip.1 - long * (angle + side).sin());
            let mid = ((tip.0 + end.0) / 2.0 + 1.5 * angle.sin(), (tip.1 + end.1) / 2.0 - 1.5 * angle.cos());
            line(sheet, tip, mid, 3.6);
            line(sheet, mid, end, 2.6);
        }
    }
    run.fill(sheet, color);
}

fn text_box(sheet: &mut Sheet, i: &Item, t: f64) {
    let (x, y) = (i.origin.0 as f32, i.origin.1 as f32);
    if !sheet.sees(i.origin.0 - 16.0, i.origin.1 - 16.0, i.origin.0 + i.size.0 + 24.0, i.origin.1 + i.size.1 + 16.0) {
        return;
    }
    // the pen arrives
    if t < 0.25 {
        sheet.fill(circle(x + 8.0, y + 14.0, 6.0), Color::BLACK);
        sheet.fill(circle(x + 8.0, y + 14.0, 4.0), Color::WHITE);
        return;
    }
    let total: usize = i.lines.iter().map(|l| canvas::letters(l)).sum();
    let typed = i.typed(t);
    let rtl = right_to_left(&i.lines);
    let mut left = typed;
    let mut shown = vec![];
    let f = &mut *fonts();
    for line in &i.lines {
        if left == 0 && !shown.is_empty() {
            break;
        }
        let part = canvas::prefix(line, left);
        left = left.saturating_sub(canvas::letters(line));
        let part = if rtl { format!("\u{200F}{part}") } else { part.to_string() };
        shown.push(shape(f, &part, 15.0, Weight::NORMAL));
    }
    let typing = typed < total;
    let pen = if typing { 12.0 } else { 0.0 };
    let w = shown.iter().map(|l| l.width).fold(0.0, f32::max) + 28.0 + pen;
    let h = shown.len() as f32 * 20.0 + 18.0;
    // a right-to-left box keeps its right edge and grows to the left
    let x = if rtl { x + i.size.0 as f32 - w } else { x };
    let radius = if shown.len() == 1 { h / 2.0 } else { 18.0 }; // one line: a pill; more: one rounded box
    sheet.fill(rounded(x, y, w, h, radius), Color::from_rgba8(0, 0, 0, 235));
    for (n, line) in shown.iter().enumerate() {
        let lx = if rtl { x + w - 14.0 - line.width } else { x + 14.0 };
        sheet.text(f, line, (lx, y + 9.0 + n as f32 * 20.0), cosmic_text::Color::rgb(255, 255, 255));
    }
    let end = y + 9.0 + (shown.len().max(1) - 1) as f32 * 20.0 + 10.0;
    // the pen is inside the box while typing, then just outside for a second
    if typing {
        sheet.fill(circle(if rtl { x + 12.0 } else { x + w - 12.0 }, end, 4.0), Color::WHITE);
    } else if t < i.duration {
        sheet.fill(circle(if rtl { x - 8.0 } else { x + w + 8.0 }, end, 4.0), Color::BLACK);
    }
}

fn items(sheet: &mut Sheet, c: &Canvas, now: Instant) {
    for i in c.items() {
        let Some(began) = i.began else { continue };
        let t = now.saturating_duration_since(began).as_secs_f64();
        if i.lines.is_empty() {
            let b = i.bounds();
            if sheet.sees(b.x - 20.0, b.y - 20.0, b.x + b.w + 20.0, b.y + b.h + 20.0) {
                stroke(sheet, i, t);
            }
        } else {
            text_box(sheet, i, t);
        }
    }
}

/// Paints the canvas as it is at `now` into `to` (cleared before). `scale` pixels per point.
pub fn canvas(c: &Canvas, to: &mut Pixmap, scale: f32, now: Instant) {
    to.fill(Color::TRANSPARENT);
    items(&mut Sheet { to, scale, at: (0.0, 0.0) }, c, now);
}

/// Clears and repaints just `clip` (pixels x, y, w, h) of the picture that canvas() makes.
pub fn canvas_part(c: &Canvas, to: &mut Pixmap, scale: f32, now: Instant, clip: (u32, u32, u32, u32)) {
    let (x, y) = (clip.0.min(to.width()), clip.1.min(to.height()));
    let (w, h) = (clip.2.min(to.width() - x), clip.3.min(to.height() - y));
    // painted on its own small sheet and copied in: no mask of the whole screen needed
    let Some(mut part) = Pixmap::new(w, h) else { return };
    items(&mut Sheet { to: &mut part, scale, at: (x as f32, y as f32) }, c, now);
    let (row, whole) = (w as usize * 4, to.width() as usize * 4);
    for (n, line) in part.data().chunks_exact(row).enumerate() {
        let from = (y as usize + n) * whole + x as usize * 4;
        to.data_mut()[from..from + row].copy_from_slice(line);
    }
}

/// The pixels (x, y, w, h) that differ between the pictures at `before` and `now`; None = nothing. Call tick(now) first.
pub fn changed(c: &Canvas, scale: f32, before: Instant, now: Instant) -> Option<(u32, u32, u32, u32)> {
    let r = c.changed_between(before, now)?;
    let (s, size) = (scale as f64, c.size());
    let (x, y) = ((r.x * s - 1.0).floor().max(0.0), (r.y * s - 1.0).floor().max(0.0));
    let x1 = ((r.x + r.w) * s + 1.0).ceil().min((size.0 * s).round());
    let y1 = ((r.y + r.h) * s + 1.0).ceil().min((size.1 * s).round());
    (x1 > x && y1 > y).then_some((x as u32, y as u32, (x1 - x) as u32, (y1 - y) as u32))
}

const MAIN: (u8, u8, u8) = (0x8B, 0x6F, 0xE8);
const SECOND: (u8, u8, u8) = (0xFF, 0xC8, 0x57);

fn hex(text: &str, usual: (u8, u8, u8)) -> (u8, u8, u8) {
    let digits = text.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()));
    match digits.and_then(|d| u32::from_str_radix(d, 16).ok()) {
        Some(n) => ((n >> 16) as u8, (n >> 8) as u8, n as u8),
        None => usual,
    }
}

fn mix(a: (u8, u8, u8), b: (u8, u8, u8), part: f32) -> Color {
    let one = |a: u8, b: u8| (a as f32 * (1.0 - part) + b as f32 * part).round() as u8;
    rgb((one(a.0, b.0), one(a.1, b.1), one(a.2, b.2)))
}

/// The avatar's 120 x 120 grid, y up.
struct Grid<'a> {
    to: &'a mut Pixmap,
    t: Transform,
}

impl Grid<'_> {
    fn fill(&mut self, path: Option<Path>, color: Color) {
        let Some(path) = path else { return };
        self.to.fill_path(&path, &solid(color), FillRule::Winding, self.t, None);
    }
    fn line(&mut self, path: Option<Path>, width: f32, color: Color) {
        let Some(path) = path else { return };
        let stroke = Stroke { width, line_cap: LineCap::Round, ..Default::default() };
        self.to.stroke_path(&path, &solid(color), &stroke, self.t, None);
    }
    /// by its middle
    fn oval(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.fill(tiny_skia::Rect::from_xywh(x - w / 2.0, y - h / 2.0, w, h).and_then(PathBuilder::from_oval), color);
    }
    /// closed, of quadratic curves (control x,y and end x,y)
    fn shape(&mut self, color: Color, start: (f32, f32), curves: &[(f32, f32, f32, f32)]) {
        let mut p = PathBuilder::new();
        p.move_to(start.0, start.1);
        for &(cx, cy, x, y) in curves {
            p.quad_to(cx, cy, x, y);
        }
        p.close();
        self.fill(p.finish(), color);
    }
}

/// Part of a circle, angles in degrees.
fn arc(x: f32, y: f32, r: f32, from: f32, to: f32) -> Option<Path> {
    let step = (to - from).to_radians() / 2.0;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let mut p = PathBuilder::new();
    let mut a = from.to_radians();
    p.move_to(x + r * a.cos(), y + r * a.sin());
    for _ in 0..2 {
        let b = a + step;
        p.cubic_to(x + r * a.cos() - k * a.sin(), y + r * a.sin() + k * a.cos(), x + r * b.cos() + k * b.sin(), y + r * b.sin() - k * b.cos(), x + r * b.cos(), y + r * b.sin());
        a = b;
    }
    p.finish()
}

/// The avatar, `size` pixels square. `look`: bat, cat or ghost; colors "#rrggbb" or "" for the usual ones; `t` seconds, for the
/// animation; `loud` 0 to 1 while listening.
pub fn avatar(look: &str, color: &str, belly: &str, mood: Mood, t: f32, loud: f32, size: u32) -> Pixmap {
    let size = size.max(1);
    let mut picture = Pixmap::new(size, size).expect("an avatar of a sensible size");
    let s = size as f32 / 120.0;
    let mut g = Grid { to: &mut picture, t: Transform::from_row(s, 0.0, 0.0, -s, 0.0, size as f32) };
    draw_avatar(&mut g, look, hex(color, MAIN), hex(belly, SECOND), mood, t, loud);
    picture
}

fn draw_avatar(g: &mut Grid, look: &str, main: (u8, u8, u8), second: (u8, u8, u8), mood: Mood, t: f32, loud: f32) {
    let (cat, ghost) = (look == "cat", look == "ghost");
    let bat = !cat && !ghost;
    let (body, gold) = (rgb(main), rgb(second));
    let dark = mix(main, (0x14, 0x0A, 0x46), 0.38);
    let light = mix(main, (255, 255, 255), 0.55);
    let ink = rgb((0x1F, 0x17, 0x40));
    let pink = rgb((0xFF, 0x9E, 0xC4));

    let busy = mood == Mood::Working;
    let bob = (t * if busy { 9.0 } else { 2.2 }).sin() * if busy { 3.0 } else { 2.0 };
    g.oval(60.0, 10.0, 46.0 - bob * 2.0, 7.0, faded(Color::BLACK, 0.18));
    g.t = g.t.pre_translate(0.0, bob);

    let lively = busy || mood == Mood::Happy;
    let speed = if busy { 18.0 } else if mood == Mood::Happy { 10.0 } else { 2.2 };
    let flap = (t * speed).sin() * if lively { 9.0 } else { 3.0 };
    if bat {
        for side in [-1.0, 1.0] {
            let x = |d: f32| 60.0 + side * d;
            let wing = [
                (x(46.0), 78.0 + flap, x(56.0), 64.0 + flap),
                (x(50.0), 56.0 + flap, x(52.0), 42.0 + flap),
                (x(45.0), 48.0 + flap / 2.0, x(40.0), 38.0 + flap / 2.0),
                (x(36.0), 46.0, x(26.0), 40.0),
            ];
            g.shape(dark, (x(26.0), 60.0), &wing);
        }
    }
    if cat {
        let mut tail = PathBuilder::new();
        tail.move_to(86.0, 30.0);
        tail.cubic_to(112.0, 24.0, 98.0, 50.0, 104.0 + flap / 2.0, 66.0);
        g.line(tail.finish(), 9.0, dark);
    }
    // the ears also move with the voice
    let listening = mood == Mood::Listening;
    let perk = if listening { 8.0 + (t * 8.0).sin() * 2.0 + loud.clamp(0.0, 1.0) * 2.0 } else { 0.0 };
    if !ghost {
        for side in [-1.0, 1.0] {
            let x = |d: f32| 60.0 + side * d;
            if cat {
                g.shape(body, (x(6.0), 80.0), &[(x(16.0), 92.0, x(27.0), 104.0 + perk), (x(33.0), 90.0, x(34.0), 66.0)]);
                g.shape(pink, (x(14.0), 80.0), &[(x(20.0), 88.0, x(26.0), 95.0 + perk), (x(29.0), 86.0, x(29.0), 74.0)]);
                continue;
            }
            g.shape(body, (x(8.0), 82.0), &[(x(18.0), 108.0 + perk, x(30.0), 108.0 + perk), (x(37.0), 92.0, x(32.0), 68.0)]);
            g.shape(pink, (x(15.0), 82.0), &[(x(21.0), 99.0 + perk, x(28.0), 100.0 + perk), (x(31.0), 89.0, x(28.0), 76.0)]);
        }
    }
    if ghost {
        // a sheet with a wavy hem
        let w = (t * 3.0).sin() * 2.0;
        let sheet = [
            (24.0, 94.0, 60.0, 94.0),
            (96.0, 94.0, 96.0, 58.0),
            (97.0, 36.0, 94.0, 18.0 + w),
            (87.0, 12.0, 80.0, 21.0 - w),
            (73.0, 28.0, 66.0, 19.0 + w),
            (60.0, 12.0, 54.0, 19.0 + w),
            (47.0, 28.0, 40.0, 21.0 - w),
            (33.0, 12.0, 26.0, 18.0 + w),
            (23.0, 36.0, 24.0, 58.0),
        ];
        g.shape(body, (24.0, 58.0), &sheet);
    } else {
        g.oval(60.0, 54.0, 70.0, 66.0, body);
        g.oval(48.0, 22.0, 11.0, 9.0, dark); // feet
        g.oval(72.0, 22.0, 11.0, 9.0, dark);
    }
    g.oval(60.0, 38.0, 38.0, 26.0, light);
    g.shape(gold, (60.0, 46.0), &[(48.0, 42.0, 55.0, 31.0), (61.0, 26.0, 68.0, 33.0), (56.0, 32.0, 60.0, 46.0)]); // crescent on the tummy

    let blink = mood == Mood::Idle && t % 4.0 > 3.85;
    let thinking = mood == Mood::Thinking;
    for side in [-1.0, 1.0] {
        let x = 60.0 + side * 15.0;
        g.oval(x + side * 7.0, 53.0, 11.0, 6.0, faded(pink, 0.75)); // cheeks
        if mood == Mood::Happy || blink {
            let happy = mood == Mood::Happy;
            let lid = if happy { arc(x, 61.0, 7.0, 20.0, 160.0) } else { arc(x, 67.0, 7.0, 200.0, 340.0) };
            g.line(lid, 3.2, ink);
            continue;
        }
        let big = if listening { 2.0 } else { 0.0 };
        g.oval(x, 64.0, 17.0 + big, 19.0 + big, ink);
        let look_x = if thinking { (t * 3.0).sin() * 2.5 } else { 0.0 };
        let look_y = if thinking { 3.0 } else { 0.0 };
        g.oval(x + 3.0 + look_x, 68.0 + look_y, 6.5, 6.5, Color::WHITE);
        g.oval(x - 3.0 + look_x, 60.0 + look_y, 3.0, 3.0, Color::WHITE);
    }
    if listening {
        let open = loud.clamp(0.0, 1.0) * 3.0;
        g.oval(60.0, 50.0 - open / 2.0, 7.0, 8.0 + open, ink);
    } else {
        // little smile with one fang
        g.shape(ink, (54.0, 52.0), &[(60.0, 44.0, 66.0, 52.0), (60.0, 49.0, 54.0, 52.0)]);
        if bat {
            g.shape(Color::WHITE, (61.5, 49.6), &[(62.5, 49.8, 65.0, 51.0), (63.5, 45.0, 63.5, 45.0)]);
        }
    }
    if cat {
        for side in [-1.0, 1.0] {
            for y in [0.0, 5.0] {
                let mut w = PathBuilder::new();
                w.move_to(60.0 + side * 25.0, 47.0 + y);
                w.line_to(60.0 + side * 41.0, 44.0 + y * 1.8);
                let stroke = Stroke { width: 1.6, ..Default::default() };
                if let Some(w) = w.finish() {
                    g.to.stroke_path(&w, &solid(faded(ink, 0.55)), &stroke, g.t, None);
                }
            }
        }
    }
    if thinking {
        for i in 0..3 {
            let i = i as f32;
            g.oval(92.0 + i * 9.0, 100.0 + (t * 6.0 - i).sin().max(0.0) * 5.0, 6.0, 6.0, gold);
        }
    }
}

/// The smooth shape behind the box to type in.
#[cfg(windows)]
pub fn plate(w: u32, h: u32, r: f32, color: [u8; 3]) -> Pixmap {
    let mut picture = Pixmap::new(w.max(1), h.max(1)).expect("a box of a sensible size");
    if let Some(shape) = rounded(0.0, 0.0, w as f32, h as f32, r) {
        picture.fill_path(&shape, &solid(Color::from_rgba8(color[0], color[1], color[2], 255)), FillRule::Winding, Transform::identity(), None);
    }
    picture
}

/// The app icon: the bat in its own colors on a night-blue tile, as on the Mac but without the margin.
pub fn icon(size: u32) -> Pixmap {
    let size = size.max(1);
    let mut picture = Pixmap::new(size, size).expect("an icon of a sensible size");
    let s = size as f32 / 824.0;
    if let Some(tile) = rounded(0.0, 0.0, 824.0, 824.0, 186.0) {
        picture.fill_path(&tile, &solid(Color::from_rgba8(26, 20, 56, 255)), FillRule::Winding, Transform::from_scale(s, s), None);
    }
    // 720 wide at 52, 40 from the bottom left
    let t = Transform::from_row(6.0 * s, 0.0, 0.0, -6.0 * s, 52.0 * s, (824.0 - 40.0) * s);
    draw_avatar(&mut Grid { to: &mut picture, t }, "bat", MAIN, SECOND, Mood::Idle, 0.0, 0.0);
    picture
}

/// Arrow and name with the arrow's tip at `tip` points; `click` 0 to 1 is the ring growing around it.
fn pointer_on(picture: &mut Pixmap, tip: f32, click: f32, scale: f32) {
    let main = rgb(hex(&crate::settings::text("color"), MAIN));
    let t = Transform::from_scale(scale, scale);
    let mut p = PathBuilder::new();
    for (n, q) in [(0.0, 0.0), (0.0, 25.0), (6.5, 19.0), (11.0, 29.0), (15.5, 27.0), (11.0, 17.5), (19.5, 17.0)].into_iter().enumerate() {
        if n == 0 { p.move_to(tip + q.0, tip + q.1) } else { p.line_to(tip + q.0, tip + q.1) }
    }
    p.close();
    if let Some(arrow) = p.finish() {
        let line = Stroke { width: 3.0, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        picture.stroke_path(&arrow, &solid(Color::WHITE), &line, t, None);
        picture.fill_path(&arrow, &solid(main), FillRule::Winding, t, None);
    }
    let mut sheet = Sheet { to: picture, scale, at: (0.0, 0.0) };
    let f = &mut *fonts();
    let name = shape(f, "Vesper", 11.0, Weight::SEMIBOLD);
    let (x, y, h) = (tip + 20.0, tip + 27.0, 19.0);
    sheet.fill(rounded(x, y, name.width + 14.0, h, h / 2.0), main);
    sheet.text(f, &name, (x + 7.0, y - 0.5), cosmic_text::Color::rgb(255, 255, 255));
    if click > 0.0 && click < 1.0
        && let Some(ring) = circle(tip, tip, 20.0 * (0.2 + click))
    {
        let line = Stroke { width: 3.0 * (0.2 + click), ..Default::default() };
        sheet.to.stroke_path(&ring, &solid(faded(main, 1.0 - click)), &line, t, None);
    }
}

/// Vesper's own pointer, its tip at the top left; `click`: the ring of a click, 0 to 1.
pub fn pointer(click: f32, scale: f32) -> Pixmap {
    let mut picture = Pixmap::new((80.0 * scale).ceil().max(1.0) as u32, (50.0 * scale).ceil().max(1.0) as u32).expect("a pointer of a sensible size");
    // 2 points in, or the white edge of the tip is cut off
    pointer_on(&mut picture, 2.0, click, scale);
    picture
}

/// The same with room for the whole click ring, as on the Mac: also returns where the tip is, in pixels from the top left.
pub fn pointer_with_ring(click: f32, scale: f32) -> (Pixmap, f32) {
    let mut picture = Pixmap::new((110.0 * scale).ceil().max(1.0) as u32, (80.0 * scale).ceil().max(1.0) as u32).expect("a pointer of a sensible size");
    pointer_on(&mut picture, 30.0, click, scale);
    (picture, 30.0 * scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    use std::time::Duration;

    fn drawing() -> Canvas {
        let mut c = Canvas::new((1440.0, 900.0), text_width);
        let ring = |x: f64, y: f64, r: f64| (0..=12).map(|k| format!("{:.0},{:.0}", x + r * (k as f64 * PI / 6.0).cos(), y + r * (k as f64 * PI / 6.0).sin())).collect::<Vec<_>>().join(" ");
        c.draw(&ring(230.0, 190.0, 70.0), "yellow", 1);
        for k in 0..8 {
            let (s, k) = (k as f64 * PI / 4.0).sin_cos();
            c.draw(&format!("{:.0},{:.0} {:.0},{:.0}", 230.0 + 90.0 * k, 190.0 + 90.0 * s, 230.0 + 130.0 * k, 190.0 + 130.0 * s), "yellow", 1);
        }
        c.draw("arrow 420,85 312,150", "yellow", 1);
        c.label("Sun", (420.0, 60.0), 1);
        for line in ["545,610 895,610", "545,610 570,655 600,672 660,678 780,678 840,672 870,655 895,610", "715,610 715,350", "700,375 700,585 580,585 700,375", "728,385 728,585 840,585 728,385"] {
            c.draw(line, "white", 2);
        }
        let waves: Vec<String> = (0..23).map(|k| format!("{},{}", 300 + k * 33, if k % 4 == 1 { 686 } else if k % 4 == 3 { 712 } else { 699 })).collect();
        c.draw(&waves.join(" "), "blue", 3);
        c.draw("arrow 955,528 848,600", "white", 2);
        c.label("Sailing boat", (936.0, 492.0), 2);
        c
    }

    /// Ticks until nothing moves; returns that time.
    fn finish(c: &mut Canvas, mut now: Instant) -> Instant {
        while c.tick(now) {
            now += Duration::from_millis(50);
        }
        now
    }

    #[test]
    fn a_part_is_the_same_as_the_whole() {
        let (mut c, t) = (drawing(), Instant::now());
        let (mut shown, mut whole) = (Pixmap::new(1440, 900).unwrap(), Pixmap::new(1440, 900).unwrap());
        let (mut before, mut now) = (t, t);
        // what the app does: paint only what changed; it must never differ from painting everything
        for step in 0..200 {
            if step == 120 {
                assert!(c.change(Some(2), "color red", None).is_none());
                c.reply("Two things are here.", (500.0, 60.0));
            }
            if step == 170 {
                assert!(c.change(Some(1), "erase", None).is_none());
            }
            c.tick(now);
            if let Some(part) = changed(&c, 1.0, before, now) {
                canvas_part(&c, &mut shown, 1.0, now, part);
            }
            before = now;
            now += Duration::from_millis(47);
            if step % 20 == 19 {
                canvas(&c, &mut whole, 1.0, before);
                let off = shown.data().iter().zip(whole.data()).filter(|(a, b)| a.abs_diff(**b) > 24).count();
                // a few edge pixels may round differently on a small sheet; a missed area would be hundreds
                assert!(off <= 40, "step {step}: {off} bytes differ");
            }
        }
    }

    #[test]
    fn text_is_measured_and_colors_read() {
        assert!(text_width("Sailing boat") > text_width("Sun") && text_width("Sun") > 10.0);
        assert!(text_width("مرحبا") > 10.0);
        assert!(right_to_left(&["123 مرحبا Word".into()]) && !right_to_left(&["Word مرحبا".into()]));
        assert_eq!((hex("#ff8000", MAIN), hex("", MAIN), hex("#éé1", MAIN)), ((255, 128, 0), MAIN, MAIN));
    }

    fn save(c: &Canvas, scale: f32, now: Instant, name: &str, dir: &std::path::Path) {
        let (w, h) = c.size();
        let mut layer = Pixmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32).unwrap();
        canvas(c, &mut layer, scale, now);
        // on the sky of the pictures in docs/
        let mut back = layer.clone();
        let rows = back.height() as usize;
        let row = back.width() as usize * 4;
        for (y, line) in back.data_mut().chunks_exact_mut(row).enumerate() {
            let f = y as f32 / rows as f32;
            let c = mix((0x2E, 0x2D, 0x6E), (0xD0, 0x99, 0x9C), f).to_color_u8();
            line.as_chunks_mut::<4>().0.iter_mut().for_each(|p| *p = [c.red(), c.green(), c.blue(), 255]);
        }
        back.draw_pixmap(0, 0, layer.as_ref(), &Default::default(), Transform::identity(), None);
        back.save_png(dir.join(name)).unwrap();
    }

    /// Writes vesper.ico (for Windows) and icon.png (for Linux) anew: cargo test icons -- --ignored
    #[test]
    #[ignore]
    fn icons() {
        let pictures: Vec<(u32, Vec<u8>)> = [16, 20, 24, 32, 40, 48, 64, 256].map(|n| (n, icon(n).encode_png().unwrap())).to_vec();
        let mut ico = [0u16, 1, pictures.len() as u16].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        let mut at = 6 + 16 * pictures.len() as u32;
        for (n, png) in &pictures {
            ico.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]); // 256 is written as 0
            ico.extend((png.len() as u32).to_le_bytes());
            ico.extend(at.to_le_bytes());
            at += png.len() as u32;
        }
        ico.extend(pictures.iter().flat_map(|p| p.1.iter()));
        std::fs::write("vesper.ico", ico).unwrap();
        std::fs::write("icon.png", &pictures[7].1).unwrap();
    }

    #[test]
    #[ignore]
    fn pictures() {
        let dir = std::env::var_os("VESPER_PICTURES").map(std::path::PathBuf::from).unwrap_or_else(|| "target/pictures".into());
        std::fs::create_dir_all(&dir).unwrap();
        let started = Instant::now();
        warm();
        println!("fonts: {:?}", started.elapsed());
        let t = Instant::now();

        let mut c = drawing();
        for k in 0..16 {
            c.tick(t + Duration::from_millis(k * 320));
        }
        save(&c, 1.0, t + Duration::from_millis(15 * 320 + 100), "half.png", &dir);
        let end = finish(&mut c, t + Duration::from_millis(5000));
        c.reply("The sun shines above a sailing boat riding the waves. Both are drawn by hand.", (500.0, 100.0));
        let done = finish(&mut c, end);
        save(&c, 1.0, done, "drawing.png", &dir);

        let mut c = Canvas::new((600.0, 340.0), text_width);
        let window = (270.0, 100.0, 116.0, 220.0);
        c.highlight((323.0, 170.0, 24.0, 24.0), "Percent", window);
        c.highlight((354.0, 170.0, 24.0, 24.0), "Divide", window);
        let done = finish(&mut c, t);
        save(&c, 2.0, done, "highlight.png", &dir);

        for (name, text) in [
            ("english.png", "The percent key converts a number to a percentage by dividing it by 100; the divide key divides one number by another.\nSupercalifragilisticexpialidocious_and_one_more_very_long_word ok 🙂"),
            ("arabic.png", "مفتاح النسبة المئوية يحوّل العدد إلى نسبة مئوية بقسمته على ١٠٠، ومفتاح القسمة يقسم عدداً على آخر. افتح Google Chrome ثم اكتب 2025 في الحقل."),
        ] {
            let mut c = Canvas::new((480.0, 180.0), text_width);
            c.reply(text, (16.0, 44.0));
            c.tick(t);
            save(&c, 2.0, t + Duration::from_millis(900), &format!("typing-{name}"), &dir);
            let done = finish(&mut c, t);
            save(&c, 2.0, done, name, &dir);
        }

        let moods = [Mood::Idle, Mood::Listening, Mood::Thinking, Mood::Working, Mood::Happy];
        for (name, back) in [("avatars-white.png", Color::WHITE), ("avatars-dark.png", Color::from_rgba8(28, 28, 28, 255))] {
            let mut sheet = Pixmap::new(128 * 5, 128 * 3).unwrap();
            sheet.fill(back);
            for (row, look) in ["bat", "cat", "ghost"].iter().enumerate() {
                for (col, mood) in moods.iter().enumerate() {
                    let one = avatar(look, "", "", *mood, 0.4, 0.6, 128);
                    sheet.draw_pixmap(col as i32 * 128, row as i32 * 128, one.as_ref(), &Default::default(), Transform::identity(), None);
                }
            }
            sheet.save_png(dir.join(name)).unwrap();
        }
        avatar("bat", "", "", Mood::Idle, 3.9, 0.0, 128).save_png(dir.join("blink.png")).unwrap();
        icon(512).save_png(dir.join("icon.png")).unwrap();
        pointer_with_ring(0.5, 3.0).0.save_png(dir.join("pointer.png")).unwrap();

        // speed: a big drawing on a big screen while its last stroke grows
        let mut c = Canvas::new((1440.0, 900.0), text_width);
        for k in 0..40 {
            let (x, y) = (40.0 + (k % 8) as f64 * 175.0, 60.0 + (k / 8) as f64 * 165.0);
            c.draw(&format!("{x},{y} {},{} {},{} {x},{}", x + 140.0, y + 20.0, x + 120.0, y + 130.0, y + 110.0), "", 0);
        }
        for k in 0..6 {
            c.label("A label of some words", (60.0 + k as f64 * 230.0, 400.0), 0);
        }
        let end = finish(&mut c, t);
        c.draw("0,0 1440,900", "", 0);
        c.tick(end);
        let mut screen = Pixmap::new(2880, 1800).unwrap();
        let begun = Instant::now();
        canvas(&c, &mut screen, 2.0, end);
        println!("whole picture: {:?}", begun.elapsed());
        let begun = Instant::now();
        canvas(&c, &mut screen, 2.0, end);
        println!("whole picture again: {:?}", begun.elapsed());
        let (mut before, mut total, mut worst, mut n) = (end, Duration::ZERO, Duration::ZERO, 0);
        for k in 1..=42 {
            let now = end + Duration::from_millis(k * 16);
            c.tick(now);
            let begun = Instant::now();
            if let Some(part) = changed(&c, 2.0, before, now) {
                canvas_part(&c, &mut screen, 2.0, now, part);
                let took = begun.elapsed();
                (total, worst, n) = (total + took, worst.max(took), n + 1);
            }
            before = now;
        }
        println!("growing stroke: {n} pictures, mean {:?}, worst {worst:?}", total / n.max(1));
    }
}
