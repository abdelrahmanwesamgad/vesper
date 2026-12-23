//! What Vesper draws and writes over the screen: Item and Canvas of the Mac app. Points of one display, 0,0 = its top left.
use crate::action::FARTHEST;
use crate::os::Rect;
use std::f64::consts::PI;
use std::hash::{BuildHasher, Hasher};
use std::time::{Duration, Instant};

pub type Point = (f64, f64);
pub type Color = (u8, u8, u8);

/// Apple's colors, sampled from the pictures of the Mac app where they show.
const INKS: [(&str, Color); 8] = [
    ("yellow", (0xFC, 0xDC, 0x44)),
    ("orange", (0xF4, 0x98, 0x44)),
    ("blue", (0x38, 0x8C, 0xF8)),
    ("green", (0x32, 0xD7, 0x4B)),
    ("red", (0xFF, 0x45, 0x3A)),
    ("white", (0xFF, 0xFF, 0xFF)),
    ("purple", (0xBF, 0x5A, 0xF2)),
    ("pink", (0xFF, 0x37, 0x5F)),
];

fn ink(name: &str) -> Option<Color> {
    let name = name.to_lowercase();
    INKS.iter().find(|i| i.0 == name).map(|i| i.1)
}

/// The named color, else one by the number of the stroke.
pub fn draw_color(name: &str, index: usize) -> Color {
    ink(name).unwrap_or(INKS[index % 6].1)
}

/// "arrow x,y x,y …" to (has a head, points); fewer than 2 good points are none.
pub fn parse_draw(text: &str) -> (bool, Vec<Point>) {
    let trimmed = text.trim();
    let arrow = trimmed.get(..6).is_some_and(|s| s.eq_ignore_ascii_case("arrow "));
    let body = if arrow { &trimmed[6..] } else { trimmed };
    let far = FARTHEST as f64;
    let points: Vec<Point> = body
        .split_whitespace()
        .filter_map(|token| {
            let (x, y) = token.split_once(',')?;
            let (x, y) = (x.parse::<f64>().ok()?, y.parse::<f64>().ok()?);
            // also drops nan and inf
            (x.abs() <= far && y.abs() <= far).then_some((x, y))
        })
        .collect();
    if points.len() >= 2 { (arrow, points) } else { (false, vec![]) }
}

pub fn path_length(p: &[Point]) -> f64 {
    p.windows(2).map(|s| (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1)).sum()
}

/// Rounds gentle bends so a 12-point circle looks round; sharp corners (over 70 degrees) stay sharp.
pub fn smooth(p: &[Point]) -> Vec<Point> {
    let n = p.len();
    if n <= 2 {
        return p.to_vec();
    }
    let closed = p[0] == p[n - 1];
    let tangent = |k: usize| -> Point {
        if !closed && (k == 0 || k == n - 1) {
            return (0.0, 0.0);
        }
        let (a, b, c) = (p[if k == 0 { n - 2 } else { k - 1 }], p[k], p[if k == n - 1 { 1 } else { k + 1 }]);
        let (u, v) = ((b.0 - a.0, b.1 - a.1), (c.0 - b.0, c.1 - b.1));
        let turn = (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).abs();
        if turn > 70.0 * PI / 180.0 { (0.0, 0.0) } else { ((c.0 - a.0) / 2.0, (c.1 - a.1) / 2.0) }
    };
    let mut out = vec![p[0]];
    for k in 0..n - 1 {
        let (a, b) = (p[k], p[k + 1]);
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        // a long neighbour must not make a short segment loop
        let limited = |t: Point| {
            let size = t.0.hypot(t.1);
            let f = if size > length { length / size } else { 1.0 };
            (t.0 * f, t.1 * f)
        };
        let (m, q) = (limited(tangent(k)), limited(tangent(k + 1)));
        for step in 1..=8 {
            let t = step as f64 / 8.0;
            let (t2, t3) = (t * t, t * t * t);
            let (h1, h2, h3, h4) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, 3.0 * t2 - 2.0 * t3, t3 - t2);
            out.push((h1 * a.0 + h2 * m.0 + h3 * b.0 + h4 * q.0, h1 * a.1 + h2 * m.1 + h3 * b.1 + h4 * q.1));
        }
    }
    out
}

/// 0 to 6.28; std has no other source of chance.
fn chance() -> f64 {
    let n = std::collections::hash_map::RandomState::new().build_hasher().finish();
    (n % 6281) as f64 / 1000.0
}

/// A drawn line is never quite straight: short steps that drift slowly to the side and back. The ends stay where they are, so shapes still meet.
pub fn by_hand(p: &[Point]) -> Vec<Point> {
    let long = path_length(p);
    if long <= 12.0 {
        return p.to_vec();
    }
    let (drift, a, b) = ((long / 70.0).min(2.6), chance(), chance());
    let (mut out, mut gone) = (vec![p[0]], 0.0);
    for s in p.windows(2) {
        let (from, to) = (s[0], s[1]);
        let d = (to.0 - from.0).hypot(to.1 - from.1);
        if d == 0.0 {
            continue;
        }
        let steps = ((d / 7.0) as usize).max(1);
        for k in 1..=steps {
            let f = k as f64 / steps as f64;
            let at = gone + d * f;
            let calm = (at.min(long - at) / 25.0).min(1.0);
            let side = drift * calm * (0.7 * (at / 47.0 + a).sin() + 0.3 * (at / 17.0 + b).sin());
            out.push((from.0 + (to.0 - from.0) * f - (to.1 - from.1) / d * side, from.1 + (to.1 - from.1) * f + (to.0 - from.0) / d * side));
        }
        gone += d;
    }
    out
}

/// Belongs to the letter before it (accents, Arabic vowel marks, parts of an emoji): never counted or cut off alone.
fn joins(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{610}'..='\u{61A}' | '\u{64B}'..='\u{65F}' | '\u{670}' | '\u{6D6}'..='\u{6DC}' | '\u{6DF}'..='\u{6E4}' | '\u{200D}' | '\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}')
}

/// Byte position after each letter as people count them.
fn letter_ends(s: &str) -> impl Iterator<Item = usize> + '_ {
    let mut chars = s.char_indices().peekable();
    std::iter::from_fn(move || {
        let (mut at, mut c) = chars.next()?;
        while let Some(&(i, next)) = chars.peek() {
            if !joins(next) && c != '\u{200D}' {
                break;
            }
            (at, c) = (i, next);
            chars.next();
        }
        Some(at + c.len_utf8())
    })
}

pub fn letters(s: &str) -> usize {
    letter_ends(s).count()
}

/// The first `n` letters.
pub fn prefix(s: &str, n: usize) -> &str {
    if n == 0 {
        return "";
    }
    letter_ends(s).nth(n - 1).map_or(s, |end| &s[..end])
}

/// Lines of at most `limit` letters; a longer word is cut.
pub fn split_reply(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    let mut lines = vec![];
    for raw in text.split(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']) {
        let (mut cur, mut long) = (String::new(), 0);
        for word in raw.split_whitespace() {
            let n = letters(word);
            if n > limit {
                if !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                }
                let (mut rest, mut left) = (word, n);
                while left > limit {
                    let head = prefix(rest, limit);
                    lines.push(head.to_string());
                    rest = &rest[head.len()..];
                    left -= limit;
                }
                (cur, long) = (rest.to_string(), left);
            } else if cur.is_empty() {
                (cur, long) = (word.to_string(), n);
            } else if long + 1 + n <= limit {
                cur.push(' ');
                cur.push_str(word);
                long += 1 + n;
            } else {
                lines.push(std::mem::replace(&mut cur, word.to_string()));
                long = n;
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

fn grow(r: Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}
fn intersects(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}
fn inside(outer: Rect, r: Rect) -> bool {
    r.x >= outer.x && r.y >= outer.y && r.x + r.w <= outer.x + outer.w && r.y + r.h <= outer.y + outer.h
}
pub fn union(a: Option<Rect>, b: Rect) -> Rect {
    let Some(a) = a else { return b };
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y)
}
fn around(points: &[Point]) -> Option<Rect> {
    points.iter().fold(None, |all, p| Some(union(all, Rect::new(p.0, p.1, 0.0, 0.0))))
}

/// Where a label goes for `r`: beside its window on the nearer side if there is room, else beside `r` itself.
/// Returns (top left of the label, start of the arrow, its end at `r`).
pub fn place_label(r: Rect, size: (f64, f64), window: Rect, all: Rect, taken: &[Rect]) -> (Point, Point, Point) {
    let (gap, room, mid) = (48.0, grow(all, -8.0), r.mid());
    let near = mid.0 < window.mid().0;
    // a bit higher than the thing, so arrows to one row do not run through each other; lower if another label is there
    for (b, left) in [(window, near), (window, !near), (r, true), (r, false)] {
        let x = if left { b.x - gap - size.0 } else { b.x + b.w + gap };
        for step in 0..6 {
            let y = (mid.1 - 70.0 - size.1 / 2.0).max(room.y) + step as f64 * (size.1 + 10.0);
            let label = Rect::new(x, y, size.0, size.1);
            if !inside(room, label) || taken.iter().any(|t| intersects(*t, label)) {
                continue;
            }
            let start = (if left { x + size.0 + 4.0 } else { x - 4.0 }, label.mid().1);
            let a = ((start.1 - mid.1) / r.h).atan2((start.0 - mid.0) / r.w);
            return ((x, y), start, (mid.0 + r.w / 2.0 * a.cos(), mid.1 + r.h / 2.0 * a.sin()));
        }
    }
    let below = ((mid.0 - size.0 / 2.0).max(room.x).min(room.x + room.w - size.0), (r.y + r.h + gap).min(room.y + room.h - size.1));
    (below, (below.0 + size.0 / 2.0, below.1 - 4.0), (mid.0, r.y + r.h))
}

/// Where a box covers nothing that is drawn: the usual place, else the closest free one, else where it covers least.
pub fn free_spot(size: (f64, f64), usual: Point, all: Rect, taken: &[Rect]) -> Point {
    let covered = |p: Point| {
        let b = grow(Rect::new(p.0, p.1, size.0, size.1), 12.0);
        taken.iter().fold(0.0, |sum, t| {
            let w = (b.x + b.w).min(t.x + t.w) - b.x.max(t.x);
            let h = (b.y + b.h).min(t.y + t.h) - b.y.max(t.y);
            if w >= 0.0 && h >= 0.0 { sum + w * h + 1.0 } else { sum }
        })
    };
    let mut best = (usual, covered(usual), 0.0);
    // below the menu bar
    let mut y = all.y + 44.0;
    while y <= all.y + all.h - size.1 - 16.0 {
        let mut x = all.x + 16.0;
        while x <= all.x + all.w - size.0 - 16.0 {
            let (c, far) = (covered((x, y)), (x - usual.0).hypot(y - usual.1));
            if c < best.1 || (c == best.1 && far < best.2) {
                best = ((x, y), c, far);
            }
            x += 24.0;
        }
        y += 24.0;
    }
    best.0
}

/// One thing on the layer: a stroke (points) or a text box (lines). Drawn in order, one at a time.
pub struct Item {
    pub points: Vec<Point>,
    pub color: Color,
    pub arrow: bool,
    pub origin: Point,
    pub lines: Vec<String>,
    pub reply: bool,
    /// of the finished text box
    pub size: (f64, f64),
    /// seconds
    pub duration: f64,
    pub began: Option<Instant>,
    /// the number of the thing: a circle, its arrow and its label belong together
    pub group: i64,
}

impl Item {
    fn stroke(raw: &[Point], color: Color, arrow: bool) -> Item {
        let points = by_hand(&smooth(raw));
        let duration = (0.15 + path_length(&points) / 2200.0).min(0.7);
        Item { points, color, arrow, origin: (0.0, 0.0), lines: vec![], reply: false, size: (0.0, 0.0), duration, began: None, group: 0 }
    }

    pub fn bounds(&self) -> Rect {
        if !self.lines.is_empty() {
            return Rect::new(self.origin.0, self.origin.1, self.size.0, self.size.1);
        }
        around(&self.points).unwrap_or_default()
    }

    /// On the text box, or close to the line itself: the inside of a circle belongs to the app below.
    pub fn under(&self, p: Point) -> bool {
        if !self.lines.is_empty() {
            return self.bounds().contains(p.0, p.1);
        }
        self.points.windows(2).any(|s| {
            let (a, dx, dy) = (s[0], s[1].0 - s[0].0, s[1].1 - s[0].1);
            let long = dx * dx + dy * dy;
            let along = if long == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0) };
            (p.0 - a.0 - along * dx).hypot(p.1 - a.1 - along * dy) < 8.0
        })
    }

    /// Everything its picture can touch: line width, arrow head, the pen's dot beside a text box.
    fn paint_area(&self) -> Rect {
        grow(self.bounds(), if self.lines.is_empty() { 20.0 } else { 16.0 })
    }

    fn shift(&mut self, dx: f64, dy: f64) {
        for p in &mut self.points {
            *p = (p.0 + dx, p.1 + dy);
        }
        self.origin = (self.origin.0 + dx, self.origin.1 + dy);
    }

    /// `shape`: the strokes of the whole thing. Words keep their size and their distance to it.
    fn scale(&mut self, f: f64, shape: Rect) {
        let mid = shape.mid();
        if self.lines.is_empty() {
            for p in &mut self.points {
                *p = (mid.0 + (p.0 - mid.0) * f, mid.1 + (p.1 - mid.1) * f);
            }
            return;
        }
        let edge = |from: f64, half: f64| from.max(-half).min(half) * (f - 1.0);
        let own = self.bounds().mid();
        self.shift(edge(own.0 - mid.0, shape.w / 2.0), edge(own.1 - mid.1, shape.h / 2.0));
    }

    /// How far a stroke's pen is after `t` seconds, in segments.
    pub fn reach(&self, t: f64) -> f64 {
        let part = (t / self.duration).clamp(0.0, 1.0);
        self.points.len().saturating_sub(1) as f64 * part * part * (3.0 - 2.0 * part)
    }

    /// Letters typed after `t` seconds (after the pen has arrived).
    pub fn typed(&self, t: f64) -> usize {
        let total: usize = self.lines.iter().map(|l| letters(l)).sum();
        total.min(((t - 0.25).max(0.0) * 90.0) as usize)
    }

    /// What has to be painted again when the time goes from `t0` (None: not there yet) to `t1`.
    fn grown(&self, t0: Option<f64>, t1: f64) -> Option<Rect> {
        if !self.lines.is_empty() {
            let look = |t: f64| (t >= 0.25, self.typed(t), t >= self.duration);
            return (t0.map(look) != Some(look(t1))).then(|| self.paint_area());
        }
        let last = self.points.len().saturating_sub(1);
        let from = self.reach(t0.unwrap_or(0.0));
        let to = self.reach(t1);
        let finished = t1 >= self.duration && t0.is_none_or(|t| t < self.duration);
        let mut area = (to > from).then(|| around(&self.points[from as usize..=(to.ceil() as usize).min(last)]).map(|r| grow(r, 4.0))).flatten();
        if finished && self.arrow && !self.points.is_empty() {
            let tip = self.points[last];
            area = Some(union(area, Rect::new(tip.0 - 20.0, tip.1 - 20.0, 40.0, 40.0)));
        }
        area
    }
}

/// Everything drawn on one display.
#[derive(Default)]
pub struct Canvas {
    size: (f64, f64),
    measure: Option<fn(&str) -> f64>,
    items: Vec<Item>,
    /// It is from an earlier command: an answer alone makes room for a drawing, a drawing stays until Vesper works in an app.
    old: bool,
    /// The last answer came without a drawing of its own.
    aside: bool,
    strokes: usize,
    /// how long the answer stays, and when that ends (set by the first tick)
    fade: Option<(Duration, Option<Instant>)>,
    /// areas that changed since the last tick, and before it with the time of the tick that saw them
    pending: Vec<Rect>,
    log: Vec<(Instant, Rect)>,
}

impl Canvas {
    /// The display it lies on, in points; `text_width` measures one line of label text.
    pub fn new(size: (f64, f64), text_width: fn(&str) -> f64) -> Canvas {
        Canvas { size, measure: Some(text_width), ..Default::default() }
    }
    /// The next drawing takes the place of this one (called when a new command starts).
    pub fn age(&mut self) {
        self.old = true;
    }
    /// Clears it if it is from an earlier command.
    pub fn put_away(&mut self) {
        if self.old {
            self.clear();
        }
    }
    pub fn clear(&mut self) {
        self.remove(|_| true);
        self.old = false;
        self.fade = None;
        self.strokes = 0;
    }
    /// `text` is the draw action's "arrow x,y x,y …". None = drawn, Some(what is wrong).
    pub fn draw(&mut self, text: &str, color: &str, thing: i64) -> Option<String> {
        let (arrow, points) = parse_draw(text);
        if points.is_empty() {
            return Some("draw needs text like \"x1,y1 x2,y2\"".into());
        }
        self.stroke(&points, arrow, color, thing);
        None
    }
    pub fn label(&mut self, text: &str, at: Point, thing: i64) {
        let mut item = self.text_item(text, at, false);
        let thing_box = self.strokes_box(thing);
        let all = self.display();
        // an AI that leaves out the height sends 0, and that is the menu bar
        if !item.lines.is_empty() && all.contains(at.0, at.1) && all.y == at.1 {
            let size = item.size;
            let x = match thing_box {
                Some(b) if at.0 <= all.x => b.mid().0 - size.0 / 2.0,
                _ => at.0,
            };
            let y = thing_box.map_or(at.1, |b| b.mid().1 - size.1 / 2.0);
            let wish = (x.min(all.x + all.w - size.0 - 16.0).max(all.x + 16.0), y.min(all.y + all.h - size.1 - 16.0).max(all.y + 44.0));
            let to = free_spot(size, wish, all, &self.items.iter().map(Item::bounds).collect::<Vec<_>>());
            item.shift(to.0 - at.0, to.1 - at.1);
        }
        self.add(item, None, thing);
    }
    /// Circle, arrow and label for something at x,y,w,h; `window` is the front window, whose sides the label keeps clear.
    pub fn highlight(&mut self, area: (f64, f64, f64, f64), text: &str, window: (f64, f64, f64, f64)) {
        let r = grow(Rect::new(area.0, area.1, area.2, area.3), 8.0);
        let window = if window.2 > 0.0 && window.3 > 0.0 { Rect::new(window.0, window.1, window.2, window.3) } else { r };
        let all = if self.size.0 > 0.0 { self.display() } else { r };
        let mid = r.mid();
        // a pen starts a bit outside and goes past its start
        let oval: Vec<Point> = (0..28)
            .map(|k| {
                let (turn, out) = (k as f64 * PI / 12.0 - 2.0, 1.03 - k as f64 * 0.002);
                (mid.0 + r.w / 2.0 * out * turn.cos(), mid.1 + r.h / 2.0 * out * turn.sin())
            })
            .collect();
        let n = self.items.iter().filter(|i| !i.lines.is_empty()).count();
        let color = ["orange", "blue", "green", "red", "yellow"][n % 5];
        let circle = self.stroke(&oval, false, color, 0);
        if text.is_empty() {
            return;
        }
        let size = self.box_size(std::slice::from_ref(&text.to_string()));
        let taken: Vec<Rect> = self.items.iter().filter(|i| !i.lines.is_empty()).map(Item::bounds).collect();
        let (label, start, end) = place_label(r, size, window, all, &taken);
        self.stroke(&[start, end], true, color, circle);
        let item = self.text_item(text, label, false);
        self.add(item, Some(circle), 0);
    }
    /// A reply takes the place of the one before. It fades away, but not next to the drawing that came with it.
    pub fn reply(&mut self, text: &str, usual: Point) {
        self.aside = self.old;
        self.remove(|i| i.reply);
        let mut item = self.text_item(text, usual, true);
        let all = self.display();
        if all.contains(usual.0, usual.1) {
            let mut taken: Vec<Rect> = self.items.iter().map(Item::bounds).collect();
            taken.push(Rect::new(usual.0 + 188.0, usual.1 - 100.0, 64.0, 64.0)); // the avatar
            taken.push(Rect::new(usual.0 + 60.0, usual.1 - 34.0, 320.0, 20.0)); // there it says what it does
            item.origin = free_spot(item.size, usual, all, &taken);
        }
        self.add(item, None, 0);
        self.fade = Some((Duration::from_secs_f64(8.0 + text.chars().count() as f64 / 15.0), None));
    }
    /// A window opened here: an answer below it goes.
    pub fn drop_answer(&mut self, under: (f64, f64, f64, f64)) {
        let under = Rect::new(under.0, under.1, under.2, under.3);
        self.remove(|i| i.reply && intersects(i.bounds(), under));
    }
    /// thing None = all. None = changed, Some(what is wrong).
    pub fn change(&mut self, thing: Option<i64>, what: &str, to: Option<Point>) -> Option<String> {
        let what = what.trim_start_matches(' ');
        let (how, value) = what.split_once(' ').unwrap_or((what, ""));
        let (how, value) = (how.to_lowercase(), value.trim());
        let parts: Vec<usize> = (0..self.items.len())
            .filter(|&k| match thing {
                None => how == "erase" || !self.items[k].reply,
                Some(n) => self.items[k].group == n,
            })
            .collect();
        if parts.is_empty() {
            return (how != "erase").then(|| "nothing in DRAWN has this number".into());
        }
        let strokes: Vec<usize> = parts.iter().copied().filter(|&k| self.items[k].lines.is_empty()).collect();
        let answer = parts.iter().any(|&k| self.items[k].reply);
        let before: Vec<Rect> = parts.iter().map(|&k| self.items[k].paint_area()).collect();
        match how.as_str() {
            "" => {}
            "erase" => {
                let mut k = 0;
                self.items.retain(|_| {
                    k += 1;
                    !parts.contains(&(k - 1))
                });
                self.pending.extend(before);
                self.old = false;
                return None;
            }
            "color" | "colour" => {
                let Some(color) = ink(value) else { return Some(format!("there is no color {value}")) };
                for &k in &strokes {
                    self.items[k].color = color;
                }
            }
            "text" => {
                let found = parts.iter().copied().find(|&k| !self.items[k].lines.is_empty());
                let Some(k) = found.filter(|_| !split_reply(value, 50).is_empty()) else { return Some("it has no text".into()) };
                let mut new = self.text_item(value, self.items[k].origin, self.items[k].reply);
                new.group = self.items[k].group;
                self.items[k] = new;
            }
            "size" => {
                let number: String = value.chars().filter(|c| c.is_numeric() || *c == '.').collect();
                let Some(f) = number.parse::<f64>().ok().filter(|f| (0.1..=10.0).contains(f) && !strokes.is_empty()) else {
                    return Some("size needs strokes and a number from 0.1 to 10".into());
                };
                let shape = strokes.iter().fold(None, |all, &k| Some(union(all, self.items[k].bounds()))).unwrap_or_default();
                if f > 1.0 && shape.w.max(shape.h) * f > FARTHEST as f64 {
                    return Some("that is bigger than any screen".into());
                }
                for &k in &parts {
                    self.items[k].scale(f, shape);
                }
            }
            _ => return Some("change knows size, color, text and erase".into()),
        }
        self.pending.extend(before);
        self.old = false;
        if thing.is_some() && answer {
            self.aside = false; // an answer somebody works with stays
        }
        let display = grow(self.display(), -8.0);
        let belongs = |i: &Item| match thing {
            None => !i.reply,
            Some(n) => i.group == n,
        };
        let b = self.items.iter().filter(|i| belongs(i)).fold(None, |all, i| Some(union(all, i.bounds())))?;
        let mut to = to.unwrap_or((b.x, b.y));
        // whole on the screen
        if self.size.0 > 0.0 && intersects(display, Rect::new(to.0, to.1, b.w, b.h)) {
            to = (to.0.min(display.x + display.w - b.w).max(display.x), to.1.min(display.y + display.h - b.h).max(display.y));
        }
        for i in &mut self.items {
            if belongs(i) {
                i.shift(to.0 - b.x, to.1 - b.y);
                self.pending.push(i.paint_area());
            }
        }
        None
    }
    /// The drawing for the AI, "nothing" if empty.
    pub fn in_words(&self) -> String {
        if self.items.is_empty() {
            return "nothing".into();
        }
        let mut groups: Vec<i64> = self.items.iter().map(|i| i.group).collect();
        groups.sort_unstable();
        groups.dedup();
        let lines: Vec<String> = groups
            .iter()
            .map(|&n| {
                let parts: Vec<&Item> = self.items.iter().filter(|i| i.group == n).collect();
                let b = parts.iter().fold(None, |all, i| Some(union(all, i.bounds()))).unwrap_or_default();
                let mut what: Vec<String> = vec![];
                if parts.iter().any(|i| i.reply) {
                    what.push("your last answer".into());
                }
                what.extend(parts.iter().filter(|i| !i.lines.is_empty()).map(|i| format!("“{}”", prefix(&i.lines.join(" "), 60))));
                let strokes: Vec<&&Item> = parts.iter().filter(|i| i.lines.is_empty()).collect();
                if !strokes.is_empty() {
                    let mut colors: Vec<&str> = strokes.iter().filter_map(|s| INKS.iter().find(|i| i.1 == s.color).map(|i| i.0)).collect();
                    colors.sort_unstable();
                    colors.dedup();
                    what.push(format!("{} {} strokes", strokes.len(), colors.join(" and ")));
                }
                format!("{n}: {}, box {},{} to {},{}", what.join(", "), b.x as i64, b.y as i64, (b.x + b.w) as i64, (b.y + b.h) as i64)
            })
            .collect();
        format!("\n{}", lines.join("\n"))
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// Starts what is due, ends what has faded. true = something still moves, paint again.
    pub fn tick(&mut self, now: Instant) -> bool {
        match self.fade {
            Some((stays, None)) => self.fade = Some((stays, Some(now + stays))),
            Some((_, Some(end))) if now >= end => {
                self.fade = None;
                if !self.items.iter().any(|i| !i.reply) {
                    self.clear();
                } else if self.aside && !self.old {
                    // old: the next command is counting on it
                    self.remove(|i| i.reply);
                }
            }
            _ => {}
        }
        let mut before = true; // the one before has finished
        for i in &mut self.items {
            if i.began.is_none() && before {
                i.began = Some(now);
            }
            before = i.began.is_some_and(|b| now.saturating_duration_since(b).as_secs_f64() >= i.duration);
        }
        let changed = !self.pending.is_empty();
        self.log.extend(self.pending.drain(..).map(|r| (now, r)));
        // merged, not forgotten: whoever painted long ago still hears of it
        while self.log.len() > 64 {
            let first = self.log.remove(0);
            self.log[0] = (self.log[0].0.max(first.0), union(Some(first.1), self.log[0].1));
        }
        changed || !before
    }
    /// Closes the thing under the mouse, if any.
    pub fn dismiss_at(&mut self, p: Point) -> bool {
        let Some((group, _)) = self.hovered(p) else { return false };
        self.remove(|i| i.group == group);
        true
    }

    /// The thing under the mouse (its number and box), for the ✕ button.
    pub fn hovered(&self, p: Point) -> Option<(i64, Rect)> {
        self.items.iter().rev().find(|i| i.began.is_some() && i.under(p)).map(|i| (i.group, i.bounds()))
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The display, in points.
    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    /// The area whose picture differs between the two times.
    pub fn changed_between(&self, before: Instant, now: Instant) -> Option<Rect> {
        let logged = self.log.iter().filter(|(at, _)| *at > before && *at <= now).map(|(_, r)| *r);
        let moving = self.items.iter().filter_map(|i| {
            let began = i.began.filter(|b| *b <= now)?;
            let t0 = before.checked_duration_since(began).map(|d| d.as_secs_f64());
            i.grown(t0, (now - began).as_secs_f64())
        });
        logged.chain(self.pending.iter().copied()).chain(moving).fold(None, |all, r| Some(union(all, r)))
    }

    fn display(&self) -> Rect {
        Rect::new(0.0, 0.0, self.size.0, self.size.1)
    }

    fn remove(&mut self, gone: impl Fn(&Item) -> bool) {
        let pending = &mut self.pending;
        self.items.retain(|i| {
            let go = gone(i);
            if go {
                pending.push(i.paint_area());
            }
            !go
        });
    }

    /// The finished box.
    fn box_size(&self, lines: &[String]) -> (f64, f64) {
        let widest = self.measure.map_or(0.0, |m| lines.iter().map(|l| m(l)).fold(0.0, f64::max));
        (widest + 28.0, lines.len() as f64 * 20.0 + 18.0)
    }

    fn text_item(&self, text: &str, origin: Point, reply: bool) -> Item {
        let lines = split_reply(text, 50);
        // pen, typing at ~90 characters/s, dot
        let duration = 0.25 + lines.iter().map(|l| letters(l)).sum::<usize>() as f64 / 90.0 + 1.0;
        let size = self.box_size(&lines);
        Item { points: vec![], color: (255, 255, 255), arrow: false, origin, lines, reply, size, duration, began: None, group: 0 }
    }

    /// Returns the number of the thing it went to.
    fn stroke(&mut self, points: &[Point], arrow: bool, color: &str, thing: i64) -> i64 {
        let item = Item::stroke(points, draw_color(color, self.strokes), arrow);
        let group = self.add(item, None, thing);
        self.strokes += 1;
        group
    }

    fn strokes_box(&self, thing: i64) -> Option<Rect> {
        self.items.iter().filter(|i| i.group == thing && i.lines.is_empty()).fold(None, |all, i| Some(union(all, i.bounds())))
    }

    /// `with`: the thing it belongs to; `thing`: the number the AI gave it.
    fn add(&mut self, mut item: Item, with: Option<i64>, thing: i64) -> i64 {
        if item.lines.is_empty() && item.points.is_empty() {
            return 0; // a text of nothing but spaces
        }
        if !self.items.iter().any(|i| !i.reply) {
            self.put_away();
        }
        self.old = false;
        item.group = with.unwrap_or_else(|| if thing > 0 { thing } else { self.items.iter().map(|i| i.group).max().unwrap_or(0).saturating_add(1) });
        let group = item.group;
        self.items.push(item);
        group
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(line: &str) -> f64 {
        line.chars().count() as f64 * 7.0
    }
    fn paper() -> Canvas {
        Canvas::new((1000.0, 800.0), width)
    }
    /// without a display, as the Mac's tests without sheets
    fn loose() -> Canvas {
        Canvas::new((0.0, 0.0), width)
    }

    #[test]
    fn an_answer_does_not_cover_what_the_avatar_says() {
        let mut c = Canvas::new((1024.0, 768.0), width);
        c.reply("Warm water rises.", (292.0, 98.0));
        assert_eq!(c.items()[0].origin, (292.0, 98.0));
        c.stroke(&[(300.0, 140.0), (300.0, 180.0)], false, "yellow", 1);
        c.reply("Warm water rises.", (292.0, 98.0));
        let b = c.items().iter().find(|i| i.reply).unwrap().bounds();
        assert!(b.y > 84.0 || b.x > 672.0 || b.x + b.w < 352.0, "{b:?}");
    }

    #[test]
    fn draw_text() {
        assert_eq!(parse_draw("arrow 10,20 30,40.5 x,y 5 1,2,3"), (true, vec![(10.0, 20.0), (30.0, 40.5)]));
        let p = parse_draw("10,10 20,20 30,5");
        assert!(!p.0 && p.1.len() == 3);
        assert!(parse_draw("Arrow 1,1 2,2").0 && parse_draw("  1,1   2,2 ").1.len() == 2);
        for none in ["1,2", "", "arrow ", "nan,1 1,nan inf,2 3,4", "1e9,1e9 2,2", "ارسم خطا"] {
            assert!(parse_draw(none).1.is_empty(), "{none}");
        }
        assert!(parse_draw("-5,0 10,-7").1.len() == 2 && parse_draw("1,1 1e300,5 2,2").1.len() == 2);
        assert!(draw_color("Red", 0) == INKS[4].1 && draw_color("", 1) == INKS[1].1 && draw_color("nope", 6) == INKS[0].1);
        assert!(paper().draw("1,1", "", 0).is_some());
    }

    #[test]
    fn lines_and_shapes() {
        assert_eq!(split_reply("one two three", 7), ["one two", "three"]);
        assert_eq!(split_reply(&"a".repeat(9), 4).len(), 3);
        assert_eq!(split_reply("مَرْحَبًا", 5), ["مَرْحَبًا"], "vowel marks are not letters of their own");
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (0.0, 0.0)];
        assert!(smooth(&square).iter().all(|p| p.0.abs().min((p.0 - 10.0).abs()).min(p.1.abs()).min((p.1 - 10.0).abs()) < 0.01), "corners stay sharp");
        assert_eq!(smooth(&[(0.0, 0.0), (5.0, 5.0)]).len(), 2);
        let line = by_hand(&[(0.0, 0.0), (700.0, 0.0)]);
        assert!(line[0] == (0.0, 0.0) && line[line.len() - 1].0 == 700.0 && line[line.len() - 1].1.abs() < 0.01 && line.iter().all(|p| p.1.abs() <= 2.6));
    }

    #[test]
    fn the_mouse_and_one_close() {
        let mut c = loose();
        let ring = c.stroke(&[(50.0, 50.0), (150.0, 50.0), (150.0, 150.0), (50.0, 150.0), (50.0, 50.0)], false, "", 0);
        let item = c.text_item("here", (300.0, 80.0), false);
        c.add(item, Some(ring), 0);
        c.stroke(&[(0.0, 0.0), (100.0, 0.0)], false, "", 0);
        let i = c.items();
        assert!(i[0].under((150.0, 103.0)) && !i[0].under((100.0, 100.0)) && i[1].under((310.0, 90.0)));
        assert!(i[2].under((50.0, 5.0)) && !i[2].under((120.0, 0.0)) && (i[0].bounds().x - 50.0).abs() < 3.0);
        assert!(!c.dismiss_at((150.0, 103.0)), "not shown yet");
        let mut now = Instant::now();
        while c.tick(now) {
            now += Duration::from_millis(100);
        }
        assert!(c.dismiss_at((150.0, 103.0)));
        assert!(c.items().len() == 1 && c.items()[0].group != ring);
    }

    #[test]
    fn one_after_the_other() {
        let mut c = paper();
        c.draw("0,0 300,0", "", 1);
        c.draw("0,50 300,50", "", 1);
        let t = Instant::now();
        assert!(c.tick(t) && c.items()[0].began == Some(t) && c.items()[1].began.is_none());
        let later = t + Duration::from_secs_f64(c.items()[0].duration + 0.001);
        assert!(c.tick(later) && c.items()[1].began == Some(later));
        assert!(!c.tick(later + Duration::from_secs(1)));
    }

    #[test]
    fn changing_a_drawing() {
        let mut art = loose();
        art.stroke(&[(200.0, 200.0), (300.0, 300.0)], false, "yellow", 1);
        let sun = art.text_item("Sun", (320.0, 240.0), false);
        art.add(sun, None, 1);
        art.stroke(&[(500.0, 500.0), (600.0, 500.0)], false, "blue", 2);
        let (sea, word) = (art.items()[2].bounds(), art.items()[1].bounds());
        assert!(art.change(Some(1), "size 2", None).is_none() && art.items()[0].bounds().w > 180.0);
        let now = art.items()[1].bounds();
        assert!((now.x - word.x - 50.0).abs() < 5.0 && (now.w, now.h) == (word.w, word.h));
        assert!(art.change(Some(1), "", Some((10.0, 20.0))).is_none() && (art.items()[0].bounds().x - 10.0).abs() < 0.01);
        assert!(art.change(Some(1), "color red", None).is_none() && art.change(Some(1), "text Big sun", None).is_none());
        assert!(art.items()[1].lines == ["Big sun"] && art.items()[2].bounds() == sea && art.items().len() == 3);
        assert!(art.in_words().contains("1: “Big sun”, 1 red strokes, box 10,20 to "), "{}", art.in_words());
        assert!(art.in_words().contains("2: 1 blue strokes, box 5"));
        for (n, what) in [(9, "size 2"), (2, "text x"), (1, "size 0"), (1, "paint"), (1, "color mud")] {
            assert!(art.change(Some(n), what, None).is_some(), "{what}");
        }
        art.age();
        art.stroke(&[(0.0, 0.0), (9.0, 9.0)], false, "", 0);
        assert!(art.items().len() == 4 && art.items()[3].group == 3, "the next command adds to it");
        art.reply("why", (0.0, 0.0));
        art.reply("because", (0.0, 0.0));
        assert!(art.items().len() == 5 && art.items()[4].lines == ["because"]);
        for _ in 0..30 {
            art.change(Some(2), "size 10", None);
        }
        assert!(art.in_words().contains("2: ") && art.items()[2].bounds().w <= FARTHEST as f64);
        assert!(art.change(Some(3), "erase", None).is_none() && art.items().len() == 4);
        assert!(art.change(None, "", Some((0.0, 0.0))).is_none());
        let drawn = art.items().iter().filter(|i| !i.reply).fold(None, |all, i| Some(union(all, i.bounds()))).unwrap();
        assert!(drawn.x.abs() < 0.01 && drawn.y.abs() < 0.01);
        let blank = art.text_item("  ", (0.0, 0.0), false);
        art.add(blank, None, 0);
        assert!(art.items().len() == 4 && art.change(Some(1), "text   ", None).is_some());
        art.age();
        art.put_away();
        assert!(art.is_empty() && art.in_words() == "nothing" && art.change(None, "erase", None).is_none());
        art.reply("Paris", (0.0, 0.0));
        art.age();
        art.stroke(&[(0.0, 0.0), (9.0, 9.0)], false, "", 1);
        assert_eq!(art.items().len(), 1, "an answer alone makes room");
    }

    #[test]
    fn labels_find_their_places() {
        let mut heart = paper();
        heart.stroke(&[(300.0, 300.0), (500.0, 320.0)], false, "red", 1);
        for (text, x, y, n) in [("Right half", 510.0, 0.0, 1), ("Left half", 150.0, 0.0, 1), ("The heart", 400.0, 0.0, 9), ("Blood", 20.0, 50.0, 1)] {
            heart.label(text, (x, y), n);
        }
        let spots: Vec<Rect> = heart.items()[1..].iter().map(Item::bounds).collect();
        assert!(spots[0].x > 500.0 && spots[1].x + spots[1].w < 300.0 && spots[..2].iter().all(|r| (r.mid().1 - 310.0).abs() < 40.0), "each on its side");
        assert!(spots[2].y == 44.0 && (spots[3].x, spots[3].y) == (20.0, 50.0));
        heart.stroke(&[(700.0, 900.0), (990.0, 1200.0)], false, "red", 3);
        heart.label("Roots", (990.0, 0.0), 3);
        assert!(inside(heart.display(), heart.items().last().unwrap().bounds()), "whole on the screen, although its thing is not");
        heart.reply("It pumps", (0.0, 0.0));
        assert!(!heart.aside);
        heart.age();
        heart.reply("It is 3:45", (0.0, 0.0));
        assert!(heart.aside);
        let group = heart.items().last().unwrap().group;
        assert!(heart.change(Some(group), "text Quarter to four", None).is_none() && !heart.aside);
        heart.age();
        heart.stroke(&[(0.0, 0.0), (9.0, 9.0)], false, "", 0);
        heart.reply("Look", (0.0, 0.0));
        assert!(!heart.aside);
    }

    #[test]
    fn answers_fade() {
        let (t, s) = (Instant::now(), Duration::from_secs);
        let mut alone = paper();
        alone.reply("Paris", (100.0, 100.0));
        alone.tick(t);
        alone.tick(t + s(8));
        assert!(!alone.is_empty());
        assert!(alone.tick(t + s(9)) && alone.is_empty());
        // an answer beside an older drawing goes, the drawing stays; one that came with its drawing stays too
        for (aside, left) in [(true, 1), (false, 2)] {
            let mut c = paper();
            c.draw("0,0 300,0", "", 1);
            if aside {
                c.age();
            }
            c.reply("Here", (100.0, 100.0));
            c.tick(t);
            c.tick(t + s(20));
            assert_eq!(c.items().len(), left);
        }
        let mut c = paper();
        c.reply("Here", (100.0, 100.0));
        c.drop_answer((600.0, 600.0, 50.0, 50.0));
        assert!(!c.is_empty());
        c.drop_answer((0.0, 0.0, 200.0, 200.0));
        assert!(c.is_empty());
    }

    #[test]
    fn pointing() {
        let all = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let (key, tag) = (Rect::new(420.0, 300.0, 40.0, 40.0), (100.0, 38.0));
        let at = |r: Rect, window: Rect, taken: &[Rect]| {
            let p = place_label(r, tag, window, all, taken).0;
            Rect::new(p.0, p.1, tag.0, tag.1)
        };
        assert_eq!(at(key, Rect::new(400.0, 200.0, 200.0, 400.0), &[]).x, 252.0);
        let first = at(key, all, &[]);
        assert!(!intersects(first, at(key, all, &[first])) && inside(all, first) && inside(all, at(all, all, &[])));
        let note = (300.0, 100.0);
        let sketch = Rect::new(300.0, 100.0, 400.0, 500.0);
        assert_eq!(free_spot(note, (350.0, 130.0), all, &[]), (350.0, 130.0));
        let p = free_spot(note, (350.0, 130.0), all, &[sketch]);
        let free = Rect::new(p.0, p.1, note.0, note.1);
        assert!(!intersects(free, sketch) && inside(all, free));
        let mut c = paper();
        c.highlight((420.0, 300.0, 40.0, 40.0), "Percent", (400.0, 200.0, 200.0, 400.0));
        c.highlight((470.0, 300.0, 40.0, 40.0), "Divide", (400.0, 200.0, 200.0, 400.0));
        assert_eq!(c.items().len(), 6);
        assert!(c.items()[..3].iter().all(|i| i.group == 1) && c.items()[3..].iter().all(|i| i.group == 2));
        assert!(c.items()[0].color == INKS[1].1 && c.items()[3].color == INKS[2].1 && c.items()[1].arrow);
        assert!(!intersects(c.items()[2].bounds(), c.items()[5].bounds()));
        c.highlight((10.0, 10.0, 40.0, 40.0), "", (0.0, 0.0, 0.0, 0.0));
        assert_eq!(c.items().len(), 7);
        // the avatar is at the top, a drawing below it
        c.draw("200,120 800,120 800,700 200,700 200,120", "", 1);
        c.reply("Warm water rises and becomes rain.", (280.0, 132.0));
        let answer = c.items().last().unwrap();
        assert!(answer.reply && !intersects(answer.bounds(), Rect::new(468.0, 32.0, 64.0, 64.0)), "{:?}", answer.bounds());
    }

    #[test]
    fn says_what_to_paint_again() {
        let (mut c, t, ms) = (paper(), Instant::now(), Duration::from_millis);
        c.draw("100,100 800,100", "", 1);
        assert_eq!(c.changed_between(t, t), None);
        c.tick(t);
        c.tick(t + ms(100));
        let part = c.changed_between(t + ms(100), t + ms(130)).unwrap();
        assert!(part.w < 200.0 && part.x > 100.0, "only the new piece: {part:?}");
        c.tick(t + ms(2000));
        assert_eq!(c.changed_between(t + ms(2000), t + ms(2100)), None);
        c.clear();
        assert!(c.tick(t + ms(3000)), "the empty picture has to be shown");
        assert!(c.changed_between(t + ms(2100), t + ms(3000)).unwrap().w > 700.0);
        assert!(!c.tick(t + ms(3100)) && c.changed_between(t + ms(3000), t + ms(3100)).is_none());
    }
}
