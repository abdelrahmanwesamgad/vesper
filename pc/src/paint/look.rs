//! The small boxes around the bat: status pill, question, ✕; and one line of text for the menus on Linux.
use super::*;

const BACK: (u8, u8, u8, u8) = (31, 23, 64, 240);
const WHITE: cosmic_text::Color = cosmic_text::Color::rgb(255, 255, 255);

fn sheet(to: &mut Pixmap, scale: f32) -> Sheet<'_> {
    Sheet { to, scale, at: (0.0, 0.0) }
}
fn picture(w: f32, h: f32, scale: f32) -> Pixmap {
    Pixmap::new((w * scale).ceil().max(1.0) as u32, (h * scale).ceil().max(1.0) as u32).expect("a box of a sensible size")
}

/// Draws one line in the right order also for Arabic, its top left corner at x,y in pixels, `size` in points of a line
/// 20 points high. Returns its width in pixels.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn line(to: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, color: [u8; 4], scale: f32) -> f32 {
    let f = &mut *fonts();
    let shaped = shape(f, text, size, Weight::NORMAL);
    sheet(to, scale).text(f, &shaped, (x / scale, y / scale), cosmic_text::Color::rgba(color[0], color[1], color[2], color[3]));
    shaped.width * scale
}

/// Shortened at the front until it fits: the newest words matter.
fn end_that_fits(f: &mut Fonts, text: &str, size: f32, weight: Weight, room: f32) -> Line {
    let whole = shape(f, text, size, weight);
    if whole.width <= room {
        return whole;
    }
    let starts: Vec<usize> = text.char_indices().map(|c| c.0).collect();
    let (mut no, mut yes) = (0, starts.len()); // letters dropped: too few, enough
    while yes - no > 1 {
        let n = (no + yes) / 2;
        if shape(f, &format!("…{}", &text[starts[n]..]), size, weight).width <= room { yes = n } else { no = n }
    }
    let rest = starts.get(yes).map_or("", |&at| &text[at..]);
    shape(f, &format!("…{rest}"), size, weight)
}

/// The words under the bat, one line is 30 points high; the last 34 points are the ■ that stops everything.
/// Of a text that needs more than `most` lines the end is shown.
pub fn pill(text: &str, most: usize, scale: f32) -> Pixmap {
    let f = &mut *fonts();
    let (size, weight, room) = (13.0, Weight::MEDIUM, 360.0 - 58.0);
    let mut lines = if most > 1 { wrapped(f, text, size, weight, room) } else { vec![] };
    if lines.len() > most {
        lines.drain(..lines.len() - most);
        lines[0].insert(0, '…');
    }
    let lines = match lines.len() {
        0 | 1 => vec![end_that_fits(f, text, size, weight, room)],
        _ => lines.iter().map(|l| shape(f, l, size, weight)).collect(),
    };
    let w = (lines.iter().fold(0.0, |w: f32, l| w.max(l.width)) + 58.0).clamp(120.0, 360.0);
    let h = 12.0 + 18.0 * lines.len() as f32;
    let mut picture = picture(w, h, scale);
    let mut s = sheet(&mut picture, scale);
    s.fill(rounded(0.0, 0.0, w, h, 15.0), Color::from_rgba8(BACK.0, BACK.1, BACK.2, BACK.3));
    let right = right_to_left(&[text.to_string()]);
    for (n, l) in lines.iter().enumerate() {
        s.text(f, l, (if right { w - 40.0 - l.width } else { 14.0 }, 5.0 + 18.0 * n as f32), WHITE);
    }
    s.fill(circle(w - 20.0, h / 2.0, 10.0), Color::WHITE);
    s.fill(rounded(w - 23.5, h / 2.0 - 3.5, 7.0, 7.0, 1.5), Color::from_rgba8(BACK.0, BACK.1, BACK.2, 255));
    picture
}

/// Removes a drawing: 22 points.
pub fn closer(scale: f32) -> Pixmap {
    let mut picture = picture(22.0, 22.0, scale);
    let mut s = sheet(&mut picture, scale);
    s.fill(circle(11.0, 11.0, 11.0), Color::from_rgba8(89, 89, 89, 255));
    let mut p = PathBuilder::new();
    for (x, y) in [(7.5, 7.5), (14.5, 7.5)] {
        p.move_to(x, y);
        p.line_to(22.0 - x, 22.0 - y);
    }
    if let Some(cross) = p.finish() {
        let pen = Stroke { width: 1.8, line_cap: LineCap::Round, ..Default::default() };
        picture.stroke_path(&cross, &solid(Color::WHITE), &pen, Transform::from_scale(scale, scale), None);
    }
    picture
}

fn wrapped(f: &mut Fonts, text: &str, size: f32, weight: Weight, room: f32) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for paragraph in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut now = String::new();
        for word in paragraph.split_whitespace() {
            let longer = if now.is_empty() { word.to_string() } else { format!("{now} {word}") };
            if shape(f, &longer, size, weight).width <= room {
                now = longer;
                continue;
            }
            if !now.is_empty() {
                lines.push(std::mem::take(&mut now));
            }
            for c in word.chars() {
                // an address without spaces is cut where it ends
                now.push(c);
                if now.chars().count() > 20 && shape(f, &now, size, weight).width > room {
                    now.pop();
                    lines.push(std::mem::replace(&mut now, c.into()));
                }
            }
        }
        lines.push(now);
    }
    lines
}

/// "Vesper wants to: …" with its two buttons; the areas (x, y, w, h in points) are Cancel and Allow.
pub fn question(what: &str, scale: f32) -> (Pixmap, [(f32, f32, f32, f32); 2]) {
    question_in(crate::texts::language(), what, scale)
}

fn question_in(language: &str, what: &str, scale: f32) -> (Pixmap, [(f32, f32, f32, f32); 2]) {
    let tr = |text| crate::texts::translate(language, text);
    let short: String = what.chars().take(400).collect();
    let f = &mut *fonts();
    let (w, room) = (420.0, 372.0);
    let lines = wrapped(f, &short, 14.0, Weight::NORMAL, room);
    let bottom = 58.0 + lines.len() as f32 * 20.0;
    let h = bottom + 62.0;
    let buttons = [(w - 24.0 - 200.0, bottom + 14.0, 96.0, 32.0), (w - 24.0 - 96.0, bottom + 14.0, 96.0, 32.0)];
    let mut picture = picture(w, h, scale);
    let mut s = sheet(&mut picture, scale);
    s.fill(rounded(0.0, 0.0, w, h, 18.0), Color::from_rgba8(BACK.0, BACK.1, BACK.2, 250));
    let title = shape(f, &tr("Vesper wants to:"), 15.0, Weight::BOLD);
    s.text(f, &title, (if language == "ar" { w - 24.0 - title.width } else { 24.0 }, 20.0), WHITE);
    let rtl = right_to_left(&lines);
    for (n, line) in lines.iter().enumerate() {
        let shaped = shape(f, line, 14.0, Weight::NORMAL);
        let x = if rtl { w - 24.0 - shaped.width } else { 24.0 };
        s.text(f, &shaped, (x, 48.0 + n as f32 * 20.0), WHITE);
    }
    // Cancel stands out: it is what Return and Esc do
    for ((x, y, bw, bh), name, color, ink) in [(buttons[0], tr("Cancel"), Color::WHITE, (31, 23, 64)), (buttons[1], tr("Allow"), Color::from_rgba8(92, 79, 140, 255), (255, 255, 255))] {
        s.fill(rounded(x, y, bw, bh, 9.0), color);
        let name = shape(f, &name, 13.0, Weight::SEMIBOLD);
        s.text(f, &name, (x + (bw - name.width) / 2.0, y + 6.0), cosmic_text::Color::rgb(ink.0, ink.1, ink.2));
    }
    (picture, buttons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_fit_their_words() {
        let short = pill("thinking…", 4, 1.0);
        let long = |most| pill(&"opened a very long name of an app ".repeat(20), most, 2.0);
        assert_eq!((short.width(), short.height(), long(1).height(), long(4).height()), (120, 30, 60, 168));
        assert!((640..=720).contains(&long(1).width()) && (600..=720).contains(&long(4).width()), "{} {}", long(1).width(), long(4).width());
        let (one, b) = question("click “Send”", 1.0);
        let (many, m) = question(&"delete the selection in the folder ".repeat(20), 1.0);
        assert!(many.height() > one.height() + 60 && many.height() < 420, "{} {}", one.height(), many.height());
        for ((x, y, w, h), of) in b.iter().map(|b| (*b, &one)).chain(m.iter().map(|b| (*b, &many))) {
            assert!(x > 0.0 && y > 0.0 && x + w < of.width() as f32 && y + h < of.height() as f32);
        }
        let f = &mut *fonts();
        for l in wrapped(f, &format!("https://example.com/{} and so on", "a".repeat(300)), 14.0, Weight::NORMAL, 372.0) {
            assert!(shape(f, &l, 14.0, Weight::NORMAL).width <= 373.0, "{l}");
        }
        for (l, ..) in crate::texts::LANGUAGES {
            for button in ["Cancel", "Allow"].map(|b| crate::texts::translate(l, b)) {
                let wide = shape(f, &button, 13.0, Weight::SEMIBOLD).width;
                assert!(wide <= 84.0, "{l}: {button} is {wide} wide");
            }
        }
        assert_eq!(wrapped(f, "one\n\ntwo", 14.0, Weight::NORMAL, 372.0), ["one", "two"]);
    }

    /// VESPER_PICTURES=<folder> cargo test looks -- --ignored, then look at them.
    #[test]
    #[ignore]
    fn looks() {
        let to = std::path::PathBuf::from(std::env::var("VESPER_PICTURES").expect("a folder"));
        for (name, p) in [
            ("pill", pill("opened Notepad", 1, 2.0)),
            ("pill-long", pill("typed a sentence that is much too long to be shown as a whole in here", 1, 2.0)),
            ("pill-lines", pill("The desktop now asks for the mouse and the keyboard: turn on “Allow Remote Interaction” if it is there, press “Share”, then ask me again.", 4, 2.0)),
            ("pill-arabic", pill("لم أجد أي ميكروفون. وصّل واحدًا بالكمبيوتر ثم حاول مرة أخرى، أو اضغط على الخفاش واكتب ما تريد", 4, 2.0)),
            ("closer", closer(2.0)),
            ("question", question("click “Send” in WhatsApp\n\nNext step: press Return", 2.0).0),
            ("question-arabic", question("إرسال هذه الرسالة إلى سارة: سأتأخر عشر دقائق عن الموعد اليوم", 2.0).0),
            ("bat", avatar("bat", "", "", Mood::Listening, 0.4, 0.6, 128)),
        ] {
            p.save_png(to.join(format!("{name}.png"))).unwrap();
        }
        for (l, ..) in crate::texts::LANGUAGES {
            let what = crate::texts::translate(l, "delete the selection in Firefox");
            question_in(l, &what, 2.0).0.save_png(to.join(format!("question-{l}.png"))).unwrap();
        }
    }
}
