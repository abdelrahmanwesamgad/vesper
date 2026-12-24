//! Commands that need no AI.
use crate::{action::Action, risk};
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

const SETTINGS_PAGES: &[&str] = &[
    "wi-fi",
    "wifi",
    "bluetooth",
    "network",
    "display",
    "sound",
    "audio",
    "battery",
    "power",
    "keyboard",
    "trackpad",
    "touchpad",
    "mouse",
    "appearance",
    "personalization",
    "wallpaper",
    "background",
    "dock",
    "taskbar",
    "notification",
    "general",
    "about",
    "system",
    "focus",
    "accessibility",
    "privacy",
    "security",
    "account",
    "storage",
    "software update",
    "update",
    "windows update",
    "app",
    "language",
    "time",
    "printer",
];

/// Speech writes foreign names in the letters of the language.
fn arabic_app(plain: &str) -> Option<&'static str> {
    Some(match plain {
        "الحاسبه" | "حاسبه" | "الاله الحاسبه" | "اله حاسبه" => "calculator",
        "المفكره" | "مفكره" | "محرر النصوص" => "notepad",
        "الملاحظات" => "notes",
        "الملفات" | "ملفات" | "مستكشف الملفات" | "مدير الملفات" | "اكسبلورر" | "فايندر" => "files",
        "الطرفيه" | "طرفيه" | "التيرمينال" | "تيرمينال" | "موجه الاوامر" | "باورشل" => "terminal",
        "الرسام" | "رسام" => "paint",
        "الاعدادات" | "اعدادات" => "settings",
        "كروم" | "хром" | "хроме" => "chrome",
        "ايدج" => "edge",
        "فايرفوكس" => "firefox",
        "سفاري" | "сафари" | "сафаре" | "сафарі" => "safari",
        "الصور" => "photos",
        "التقويم" => "calendar",
        "الخرائط" => "maps",
        "الموسيقى" => "music",
        "البريد" => "mail",
        "الرسائل" => "messages",
        "التذكيرات" => "reminders",
        "واتساب" | "واتس" | "ватсап" | "вотсап" => "whatsapp",
        "المتجر" => "store",
        "تلغرام" | "تيليجرام" | "تليجرام" | "телеграм" => "telegram",
        "يوتيوب" | "ютуб" | "ютьюб" | "ютюб" => "youtube",
        "جوجل" | "قوقل" | "غوغل" | "гугл" | "ґуґл" => "google",
        "جيميل" => "gmail",
        "فيسبوك" => "facebook",
        "انستقرام" | "انستجرام" | "انستغرام" => "instagram",
        "تيك توك" => "tiktok",
        "نتفلكس" | "نتفليكس" => "netflix",
        "ويكيبيديا" => "wikipedia",
        _ => return None,
    })
}

pub fn plain_arabic(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            _ => c,
        })
        .collect()
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn strip_bidi(s: &str) -> String {
    s.chars().filter(|&c| !is_bidi_control(c)).collect()
}

fn before_manners_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^((hey|hi|ok|okay)[ ,]+)?(vesper[ ,]+)?((please|can you|could you|would you|will you|just|now|go and|go ahead and|من فضلك|لو سمحت|ممكن)[ ,]+)*")
            .unwrap()
    })
}

fn after_manners_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)([ ,]+(please|for me|thanks|thank you|now|من فضلك|لو سمحت))+$").unwrap()
    })
}

fn snap_window_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:put|move|snap) (?:this|the) window (?:on|to|in) the (left|right|top|bottom)(?: half| side)?(?: of the screen)?$")
            .unwrap()
    })
}

fn domain_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.(com|org|net|io|ai|sa|dev|co)(/\S*)?$")
            .unwrap()
    })
}

fn side_by_side_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:put|move|place|open|snap) (.+?) (?:on|to|in) (?:the )?(left|right|top|bottom)(?: side| half)?,? and (.+?) (?:on|to|in) (?:the )?(left|right|top|bottom)(?: side| half)?(?: of (?:the|my) screen)?$")
            .unwrap()
    })
}

/// "Hey Vesper, can you open Chrome please?" is "open Chrome".
pub fn without_manners(command: &str) -> String {
    const ENDS: &[char] = &[' ', '.', ',', '!', '?', '؟', '،'];
    let mut c = command.trim_matches(ENDS).to_owned();
    if let Some(m) = before_manners_re().find(&c) {
        c.replace_range(m.range(), "");
    }
    // spoken, "open the" sounds like "opened the"
    if c.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("opened ")) {
        c.replace_range(..7, "open ");
    }
    // the end of a search belongs to the search
    if c.to_lowercase().starts_with("google ") {
        return c;
    }
    if let Some(m) = after_manners_re().find(&c) {
        c.replace_range(m.range(), "");
    }
    c.trim_matches(ENDS).to_owned()
}

/// "my downloads folder" or "display settings" as something `open_place` understands.
pub fn is_known_place(text: &str) -> bool {
    let mut name = text.trim().to_lowercase();
    for start in ["my ", "the "] {
        if let Some(rest) = name.strip_prefix(start) {
            name = rest.to_owned();
        }
    }
    if let Some(page) = name.strip_suffix(" settings") {
        let singular = page.strip_suffix('s').unwrap_or(page);
        return SETTINGS_PAGES.contains(&page) || SETTINGS_PAGES.contains(&singular);
    }
    let folder = name.strip_suffix(" folder").unwrap_or(&name);
    matches!(folder, "downloads" | "documents" | "desktop" | "home")
}

fn url_encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len());
    for &b in q.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn alias_candidates(canonical: &str, ending: bool) -> &'static [&'static str] {
    match canonical {
        "files" | "explorer" | "file manager" | "finder" => {
            if cfg!(windows) {
                &["file explorer", "explorer", "files"]
            } else {
                &["files", "file explorer", "dolphin", "thunar", "nemo", "caja", "pcmanfm", "pcmanfm-qt", "explorer"]
            }
        }
        "notepad" | "text editor" => {
            if cfg!(windows) {
                &["notepad", "text editor", "wordpad", "notepad++"]
            } else {
                &["text editor", "gnome text editor", "gedit", "kate", "mousepad", "pluma", "kwrite", "notepad", "notepad++"]
            }
        }
        "notes" => {
            if cfg!(windows) {
                &["notes", "sticky notes", "notepad", "onenote"]
            } else {
                &["notes", "text editor", "gnome text editor", "gedit", "kate", "mousepad", "notepad"]
            }
        }
        "calculator" => &["calculator", "gnome calculator", "kcalc", "galculator", "mate calculator", "qalculate"],
        "terminal" | "command prompt" | "powershell" => {
            if cfg!(windows) {
                &["windows terminal", "terminal", "powershell", "windows powershell", "command prompt"]
            } else {
                &[
                    "terminal", "gnome terminal", "konsole", "ptyxis", "console", "xfce terminal",
                    "tilix", "alacritty", "kitty", "wezterm", "ghostty", "terminator", "foot",
                    "mate terminal", "lxterminal", "xterm", "windows terminal", "powershell", "command prompt",
                ]
            }
        }
        "chrome" if ending => &["google chrome", "chrome", "chromium"],
        "edge" if ending => &["microsoft edge", "edge"],
        "paint" => {
            if cfg!(windows) {
                &["paint", "paint 3d", "mspaint"]
            } else {
                &["paint", "drawing", "kolourpaint", "pinta", "gimp", "krita"]
            }
        }
        "mail" => &["mail", "outlook", "thunderbird", "geary", "evolution", "kmail"],
        "photos" => &["photos", "image viewer", "loupe", "gwenview", "eog", "shotwell", "ristretto"],
        "store" if ending => &["microsoft store", "software", "gnome software", "discover", "app center"],
        _ => &[],
    }
}

fn resolve_app<'a>(said: &str, apps: &'a [String], ending: bool) -> Option<&'a str> {
    let low = said.to_lowercase();
    let canonical = arabic_app(&plain_arabic(said)).unwrap_or(low.as_str());
    if canonical == "settings" {
        return None;
    }
    // on an Arabic computer the calendar is called "التقويم", on an English one "Calendar"
    if let Some(found) = pick_app(canonical, apps, ending).or_else(|| pick_app(&low, apps, ending)) {
        return Some(found);
    }
    for &cand in alias_candidates(canonical, ending) {
        if let Some(found) = pick_app(cand, apps, true) {
            return Some(found);
        }
    }
    None
}

/// The classic console of Windows takes Ctrl+Shift+V only when told to in its settings; every terminal there takes Shift+Insert.
fn paste_key(terminal: bool, windows: bool) -> &'static str {
    match (terminal, windows) {
        (false, _) => "ctrl+v",
        (true, true) => "shift+insert",
        (true, false) => "ctrl+shift+v",
    }
}

/// An action to do now and what to say after it. `front`: the app in front, `apps`: names of all installed apps.
pub fn instant(command: &str, front: &str, apps: &[String]) -> Option<(Action, String)> {
    in_words(command, front, apps).or_else(|| {
        let (action, say) = in_english(command).iter().find_map(|c| in_words(c, front, apps))?;
        Some((action, if is_arabic(command) { "تم.".into() } else { say }))
    })
}

/// ../texts/said.json: for each language what people say for a command, here all languages together.
fn said_for() -> &'static HashMap<String, Vec<String>> {
    static SAID: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    SAID.get_or_init(read_said)
}
/// These are parts of a sentence, the others whole ones.
fn is_part(command: &str) -> bool {
    ["please", "google", "go to", "switch to"].contains(&command) || command.starts_with("open")
}
fn read_said() -> HashMap<String, Vec<String>> {
    let by_language: HashMap<String, HashMap<String, Vec<String>>> = serde_json::from_str(include_str!("../../texts/said.json")).unwrap_or_default();
    let mut all = HashMap::<String, Vec<String>>::new();
    for (of, words) in by_language.into_values().flatten() {
        all.entry(of).or_default().extend(words);
    }
    all
}

/// "Alles auswählen, bitte" is "select all": ../texts/said.json has what people say for the commands below. Only the whole
/// sentence counts, and words that may also mean "cancel" are not in there.
fn in_english(command: &str) -> Vec<String> {
    let said = said_for();
    let words = |of: &str| said.get(of).into_iter().flatten().map(String::as_str);
    let mut low = without_manners(&strip_bidi(command)).to_lowercase().replace('’', "'").replace(" - ", " "); // a pause, as speech recognition writes it
    for please in words("please") {
        let rest = low.strip_prefix(please).filter(|r| r.starts_with([' ', ','])).or_else(|| low.strip_suffix(please).filter(|r| r.ends_with([' ', ','])));
        if let Some(rest) = rest {
            low = rest.trim_matches([' ', ',']).to_owned();
        }
    }
    // "busca gatos en google": the pattern that says most, with what stands where it has {}
    let search = words("google").filter_map(|p| p.split_once("{}")).filter_map(|(a, b)| low.strip_prefix(a)?.strip_suffix(b)).filter(|q| !q.trim().is_empty()).min_by_key(|q| q.len());
    if let Some(search) = search {
        return vec![format!("google {search}")];
    }
    // speech writes "Voll Bild", "Nächster TAP", "Vorheriger DAP" and an Arabic alef in four ways
    let sound = |s: &str| crate::texts::plain(&s.replace(' ', "")).replace("tap", "tab").replace("dap", "tab");
    let heard = sound(&low);
    let whole = said.iter().find(|(of, all)| !is_part(of) && all.iter().any(|one| sound(one) == heard)).map(|(of, _)| of.clone());
    if let Some(whole) = whole {
        return vec![whole];
    }
    let verbs = ["open", "go to", "switch to"].into_iter().flat_map(|verb| words(verb).map(move |w| (verb, w)));
    let first = verbs.filter_map(|(verb, w)| Some((verb, low.strip_prefix(w)?.strip_prefix(' ')?))).min_by_key(|(_, what)| what.len());
    // Turkish puts the verb last
    let last = || [("open", " aç"), ("open", " açın"), ("open", " açar mısın"), ("open", " başlat"), ("go to", " git"), ("switch to", " geç"), ("switch to", " dön")].iter().find_map(|(verb, w)| Some((*verb, low.strip_suffix(w)?)));
    first.or_else(last).map(|(verb, what)| names(what, verb)).unwrap_or_default()
}

/// "open" with the name as it was said, and without its ending: you open "музыку" and "Safari'yi", but they are called "Музыка" and "Safari".
fn names(said: &str, verb: &str) -> Vec<String> {
    static ENDINGS: OnceLock<Vec<(Regex, &str)>> = OnceLock::new();
    let endings = ENDINGS.get_or_init(|| {
        [("у$", "а"), ("ю$", "я"), ("ę$", "a"), ("ę$", "e"), ("ğ[ıiuü]$", "k"), ("[ıiuü]$", ""), ("[yn][ıiuü]$", ""), ("[ea]$", ""), ("y[ea]$", "")].into_iter().map(|(end, name)| (Regex::new(end).expect("a fixed pattern"), name)).collect()
    });
    let bare = said.rsplit_once('\'').map_or(said, |(name, _)| name); // speech also writes "makinesini'ni"
    let others = endings.iter().filter(|(end, _)| end.is_match(bare)).map(|(end, name)| end.replace(bare, *name).into_owned());
    let all: Vec<String> = [said, bare].map(str::to_owned).into_iter().chain(others).collect();
    // "open documents" and the like: what a folder or a page of the settings is called, after any word for "open"
    let sound = |s: &str| crate::texts::plain(&s.replace([' ', '-'], "")); // "Wi Fi", "wi-fi"
    let place = said_for().iter().find(|(of, words)| of.starts_with("open ") && words.iter().any(|word| all.iter().any(|one| sound(one) == sound(word))));
    place.map(|(of, _)| of.clone()).into_iter().chain(all.iter().map(|name| format!("{verb} {name}"))).collect()
}

fn in_words(command: &str, front: &str, apps: &[String]) -> Option<(Action, String)> {
    // dictated Arabic starts with an invisible direction mark
    let c = without_manners(&strip_bidi(command));
    let low = c.to_lowercase();
    let arabic = is_arabic(&c);
    let act = |kind: &str, text: &str, say: String| -> (Action, String) {
        (Action::new(kind, text), if arabic { "تم.".into() } else { say })
    };
    let rest = |verbs: &[&str]| -> Option<&str> {
        verbs
            .iter()
            .find(|&&v| low.starts_with(v))
            .and_then(|&v| c.get(v.len()..))
            .map(str::trim)
    };

    let video = matches!(low.as_str(), "full screen" | "fullscreen") && risk::is_browser(front);
    let win = match low.as_str() {
        "minimize" | "minimise" | "minimize this window" | "minimize the window" => Some("minimize"),
        "صغر النافذة" | "صغر النافذه" => Some("smaller"),
        "كبر النافذة" | "كبر النافذه" => Some("bigger"),
        "full screen" | "fullscreen" | "make this window full screen" => Some("fullscreen"),
        "exit full screen" | "leave full screen" => Some("exit fullscreen"),
        "maximize" | "maximize this window" | "maximize the window" => Some("maximize"),
        "make this window bigger" => Some("bigger"),
        "make this window smaller" => Some("smaller"),
        "center this window" | "center the window" => Some("center"),
        _ => None,
    };
    if let Some(how) = win
        && !video
    {
        return Some(act("window", how, "Done.".into()));
    }
    if let Some(caps) = snap_window_re().captures(&low) {
        return Some(act("window", &caps[1], "Done.".into()));
    }

    // ctrl+c stops a running program in a terminal on Windows/Linux
    let in_term = risk::is_terminal(front);
    let fixed = match low.as_str() {
        "scroll down" | "انزل" => Some(("scroll", "down")),
        "scroll up" | "اطلع" => Some(("scroll", "up")),
        "scroll to the bottom" | "scroll to the bottom of the page" | "scroll to the bottom of this page" => {
            Some(("key", "ctrl+end"))
        }
        "scroll to the top" | "scroll to the top of the page" | "scroll to the top of this page" => {
            Some(("key", "ctrl+home"))
        }
        "new tab" | "open a new tab" => Some(("key", "ctrl+t")),
        "close tab" | "close this tab" | "close the tab" => Some(("key", "ctrl+w")),
        "copy" => Some(("key", if in_term { "ctrl+shift+c" } else { "ctrl+c" })),
        "paste" => Some(("key", paste_key(in_term, cfg!(windows)))),
        "undo" | "undo that" | "undo it" | "تراجع" => Some(("key", "ctrl+z")),
        "redo" => Some(("key", "ctrl+y")),
        "select all" => Some(("key", "ctrl+a")),
        "volume up" | "turn it up" | "louder" | "turn up the volume" | "turn the volume up" | "ارفع الصوت" => {
            Some(("key", "volumeup"))
        }
        "volume down" | "turn it down" | "quieter" | "turn down the volume" | "turn the volume down" | "وطي الصوت" => {
            Some(("key", "volumedown"))
        }
        "mute" | "mute the sound" | "اكتم الصوت" => Some(("key", "mute")),
        "unmute" | "unmute the sound" => Some(("key", "unmute")),
        "pause" | "pause the music" => Some(("key", "playpause")),
        "next track" | "skip this song" | "next song" => Some(("key", "nexttrack")),
        "previous track" | "previous song" => Some(("key", "previoustrack")),
        _ => None,
    };
    if let Some((kind, text)) = fixed {
        return Some(act(kind, text, "Done.".into()));
    }

    let web = match low.as_str() {
        "next tab" | "go to the next tab" => Some("ctrl+tab"),
        "previous tab" | "go to the previous tab" => Some("ctrl+shift+tab"),
        "reopen the last tab" | "reopen the tab" => Some("ctrl+shift+t"),
        "refresh" | "reload" | "refresh the page" | "reload the page" | "refresh this page" | "reload this page"
        | "حدث الصفحة" | "حدث الصفحه" => Some("ctrl+r"),
        "go back" | "back" | "previous page" | "go back to the previous page" | "ارجع" => Some("alt+left"),
        "go forward" => Some("alt+right"),
        "zoom in" | "كبر الصفحة" | "كبر الصفحه" => Some("ctrl+="),
        "zoom out" | "صغر الصفحة" | "صغر الصفحه" => Some("ctrl+-"),
        "reset the zoom" | "reset zoom" => Some("ctrl+0"),
        _ => None,
    };
    if let Some(key) = web
        && risk::is_browser(front)
    {
        return Some(act("key", key, "Done.".into()));
    }

    if let Some(q) = rest(&["google "])
        && !q.is_empty()
    {
        return Some(act(
            "open_url",
            &format!("https://www.google.com/search?q={}", url_encode_query(q)),
            "Searching.".into(),
        ));
    }

    // "open music" is the app, "open my music" and "open the music folder" are not
    if let Some(said) = rest(&["open the ", "open ", "show me ", "show ", "go to "]) {
        let sl = said.to_lowercase();
        let wants_place = sl.starts_with("my ")
            || sl.ends_with(" folder")
            || sl.ends_with(" settings")
            || (sl == "downloads" && !risk::is_browser(front));
        if wants_place && is_known_place(said) {
            return Some(act("open_place", said, "Done.".into()));
        }
    }

    let said = rest(&["open the ", "open ", "launch ", "go to ", "go back to ", "switch to ", "افتح "])?;
    let back = low.starts_with("switch to ") || low.starts_with("go back to "); // to something open: no new page
    let said = said.get(..3).filter(|my| my.eq_ignore_ascii_case("my ")).map_or(said, |_| &said[3..]); // "open my notes" is the app Notes
    if said.is_empty() || (back && said.eq_ignore_ascii_case("home")) {
        return None;
    }
    let ending = !low.starts_with("go to ") && !back;
    if let Some(app) = resolve_app(said, apps, ending) {
        return Some(act("open_app", app, format!("{app} is open.")));
    }

    let sl = said.to_lowercase();
    let site = match arabic_app(&plain_arabic(said)).unwrap_or(sl.as_str()) {
        "youtube" => Some("www.youtube.com"),
        "gmail" => Some("mail.google.com"),
        "google" => Some("www.google.com"),
        "wikipedia" => Some("www.wikipedia.org"),
        "github" => Some("github.com"),
        "reddit" => Some("www.reddit.com"),
        "instagram" => Some("www.instagram.com"),
        "facebook" => Some("www.facebook.com"),
        "netflix" => Some("www.netflix.com"),
        "tiktok" => Some("www.tiktok.com"),
        "linkedin" => Some("www.linkedin.com"),
        _ => None,
    };
    if let Some(host) = site
        && !back
    {
        return Some(act("open_url", &format!("https://{host}"), format!("Opening {said}.")));
    }
    if domain_re().is_match(said) {
        return Some(act("open_url", &format!("https://{said}"), format!("Opening {said}.")));
    }
    None
}

/// "put Chrome on the left and Notepad on the right"
pub fn side_by_side(command: &str, apps: &[String]) -> Option<Vec<Action>> {
    let c = without_manners(&strip_bidi(command));
    let caps = side_by_side_re().captures(&c)?;
    let (p0, p1, p2, p3) = (
        caps[1].to_lowercase(),
        caps[2].to_lowercase(),
        caps[3].to_lowercase(),
        caps[4].to_lowercase(),
    );
    let a = instant(&format!("open {p0}"), "", apps)?.0;
    let b = instant(&format!("open {p2}"), "", apps)?.0;
    if a.kind != "open_app" || b.kind != "open_app" || a.text == b.text || p1 == p3 {
        return None;
    }
    Some(vec![a, Action::new("window", &p1), b, Action::new("window", &p3)])
}

/// The installed app a person means: exact, or the only one that ends with it ("chrome").
pub fn pick_app<'a>(name: &str, apps: &'a [String], ending: bool) -> Option<&'a str> {
    let low = name.to_lowercase();
    // "settings" may mean those of the app in front, so the AI decides
    if low == "settings" {
        return None;
    }
    if let Some(exact) = apps.iter().find(|a| a.to_lowercase() == low) {
        return Some(exact.as_str());
    }
    let tight = |s: &str| s.to_lowercase().replace([' ', '-'], ""); // speech writes "text edit" and "anti-gravity"
    let t = tight(&low);
    if let Some(exact) = apps.iter().find(|a| tight(a) == t) {
        return Some(exact.as_str());
    }
    if !ending {
        return None;
    }
    let suffix = format!(" {low}");
    let ends: HashSet<&str> = apps
        .iter()
        .filter(|a| a.to_lowercase().ends_with(&suffix))
        .map(String::as_str)
        .collect();
    if ends.len() == 1 { ends.into_iter().next() } else { None }
}

pub fn is_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c))
}

/// Vesper's own sentences in the language of the command.
pub fn in_language(command: &str, reply: &str) -> String {
    let language = if is_arabic(command) { "ar" } else { crate::texts::language() };
    // what the AI says is left alone
    let own = ["Done.", "Stopped.", "Cancelled."].contains(&reply) || ["I ", "Started ", "Moved, ", "No AI ", "Windows is ", "Your system ", "This window "].iter().any(|s| reply.starts_with(s));
    if own { crate::texts::translate(language, reply) } else { reply.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).into()).collect()
    }

    #[test]
    fn pick_app_matches_and_excludes_settings() {
        let list = apps(&[
            "File Explorer",
            "Google Chrome",
            "Settings",
            "System Settings",
            "Visual Studio Code",
            "Adobe Reader",
            "PDF Reader",
            "Chrome Remote Desktop",
            "TextEdit",
        ]);
        assert_eq!(pick_app("chrome", &list, true), Some("Google Chrome"));
        assert_eq!(pick_app("file explorer", &list, true), Some("File Explorer"));
        assert_eq!(pick_app("code", &list, true), Some("Visual Studio Code"));
        assert_eq!(pick_app("text edit", &list, true), Some("TextEdit"));
        assert_eq!(pick_app("settings", &list, true), None);
        assert_eq!(pick_app("studio", &list, true), None);
        assert_eq!(pick_app("reader", &list, true), None);
        assert_eq!(pick_app("rome", &list, true), None);
        assert_eq!(pick_app("chrome", &list, false), None);
    }

    #[test]
    fn instant_in_other_languages() {
        let list = apps(&["Notepad", "Google Chrome"]);
        let does = |said: &str, front: &str| instant(said, front, &list).map(|i| i.0.text);
        for said in ["Kopieren.", "Kopier das, bitte", "Por favor, copia esto", "Copie ça s’il te plaît", "Скопируй, пожалуйста", "انسخ", "Bunu kopyala", "Copy this", "إنسخ هذا"] {
            assert_eq!(does(said, "Notepad").as_deref(), Some("ctrl+c"), "{said}");
        }
        assert_eq!((does("Tout sélectionner", "Notepad").as_deref(), does("Lauter", "").as_deref()), (Some("ctrl+a"), Some("volumeup")));
        assert_eq!((does("Zurück", "Google Chrome").as_deref(), does("Zurück", "Notepad")), (Some("alt+left"), None));
        assert_eq!((does("Öffne Chrome", "").as_deref(), does("Abre YouTube, por favor", "").as_deref()), (Some("Google Chrome"), Some("https://www.youtube.com")));
        assert_eq!((does("Nächster TAP.", "Google Chrome").as_deref(), does("Stumm schalten", "").as_deref()), (Some("ctrl+tab"), Some("mute")));
        assert_eq!(does("İleri git", "Google Chrome"), does("ileri git", "Google Chrome"));
        assert!(does("İleri git", "Google Chrome").is_some());
        assert_eq!((does("أنزل تحت", "").as_deref(), does("Fermez l’onglet", "Google Chrome").as_deref()), (Some("down"), Some("ctrl+w")));
        assert!(["Öffne das Fenster", "annuler", "annulla", "kopieren und einfügen", "bitte", "öffne", ""].iter().all(|s| does(s, "").is_none()));
        assert_eq!(instant("انسخ", "Notepad", &list).unwrap().1, "تم.");
        // every sentence there means a command that both programs know
        let said = said_for();
        assert!(said.len() > 30);
        for (of, all) in said.iter().filter(|(of, _)| !is_part(of)) {
            let front = if of.contains("full screen") { "Notepad" } else { "Google Chrome" };
            let wanted = in_words(of, front, &list).unwrap_or_else(|| panic!("{of}")).0;
            for one in all {
                assert_eq!(instant(one, front, &list).map(|i| (i.0.kind, i.0.text)), Some((wanted.kind.clone(), wanted.text.clone())), "{one}");
            }
        }
        for (of, all) in said.iter().filter(|(of, _)| of.starts_with("open ")) {
            for one in all {
                let (go, _) = instant(&format!("öffne {one}"), "Notepad", &list).unwrap_or_else(|| panic!("{one}"));
                assert_eq!((go.kind.as_str(), go.text.as_str()), ("open_place", &of[5..]), "{one}");
            }
        }
        for one in said["google"].iter().map(|p| p.replace("{}", "xyz")) {
            assert_eq!(instant(&one, "", &list).unwrap().0.text, "https://www.google.com/search?q=xyz", "{one}");
        }
        assert!(instant("Пошук - у гоглі погода.", "", &list).unwrap().0.text.contains("google.com/search?q="));
        assert!(["busca en google", "suche bei google nach", "cerca su google"].iter().all(|s| instant(s, "", &list).is_none()));
        for (one, place) in [("Abre la carpeta de descargas", "my downloads folder"), ("Abra as configurações de Wi Fi.", "wifi settings"), ("Открой настройки вай-фай.", "wifi settings"), ("İndirilenler klasörünü aç", "my downloads folder"), ("ouvre les réglages du son", "sound settings"), ("افتح التنزيلات", "downloads")] {
            assert_eq!(instant(one, "Notepad", &list).unwrap().0.text, place, "{one}");
        }
        assert!(instant("ouvre les téléchargements", "Google Chrome", &list).is_none()); // may mean those of the browser
    }

    #[test]
    fn instant_shortcuts_and_terminal_copy() {
        let list = apps(&[
            "File Explorer",
            "Notepad",
            "Calculator",
            "Google Chrome",
            "Microsoft Edge",
            "Paint",
            "Windows Terminal",
            "Microsoft Store",
            "Settings",
        ]);

        assert_eq!(instant("Go back.", "Google Chrome", &list).unwrap().0.text, "alt+left");
        assert!(instant("go back", "Notepad", &list).is_none());
        assert_eq!(instant("go forward", "Google Chrome", &list).unwrap().0.text, "alt+right");
        assert_eq!(instant("new tab", "Google Chrome", &list).unwrap().0.text, "ctrl+t");
        assert_eq!(instant("reopen the tab", "Google Chrome", &list).unwrap().0.text, "ctrl+shift+t");
        assert_eq!(instant("zoom in", "Google Chrome", &list).unwrap().0.text, "ctrl+=");
        assert_eq!(instant("redo", "Notepad", &list).unwrap().0.text, "ctrl+y");
        assert_eq!(instant("copy", "Notepad", &list).unwrap().0.text, "ctrl+c");
        assert_eq!(instant("paste", "Notepad", &list).unwrap().0.text, "ctrl+v");
        assert_eq!(instant("copy", "Windows Terminal", &list).unwrap().0.text, "ctrl+shift+c");
        assert_eq!(instant("paste", "Konsole", &list).unwrap().0.text, paste_key(true, cfg!(windows)));
        assert_eq!([(true, true), (true, false), (false, true), (false, false)].map(|(t, w)| paste_key(t, w)), ["shift+insert", "ctrl+shift+v", "ctrl+v", "ctrl+v"]);
        assert!(["shift+insert", "ctrl+shift+v"].iter().all(|k| crate::risk::parse_key(k).is_some()));
        assert_eq!(instant("scroll to the top", "Google Chrome", &list).unwrap().0.text, "ctrl+home");
        assert_eq!(instant("scroll to the bottom", "Google Chrome", &list).unwrap().0.text, "ctrl+end");

        assert!(instant("full screen", "Google Chrome", &list).is_none());
        assert_eq!(instant("full screen", "Notepad", &list).unwrap().0.text, "fullscreen");
        assert_eq!(instant("Put this window on the left half of the screen.", "Notepad", &list).unwrap().0.text, "left");
        assert_eq!(instant("move the window to the right", "Notepad", &list).unwrap().0.text, "right");
        assert_eq!(instant("Scroll down.", "Notepad", &list).unwrap().0.kind, "scroll");
        assert_eq!(instant("Volume up.", "Notepad", &list).unwrap().0.text, "volumeup");
        assert_eq!(instant("Mute!", "Notepad", &list).unwrap().0.text, "mute");
        assert!(instant("play some jazz", "Notepad", &list).is_none());
        assert!(instant("type Hello there", "Notepad", &list).is_none());
        assert!(instant("type my email and press enter", "Notepad", &list).is_none());
        assert!(instant("scroll down to the pricing table", "Notepad", &list).is_none());
    }

    #[test]
    fn instant_apps_places_web_and_arabic() {
        let win = apps(&[
            "File Explorer",
            "Notepad",
            "Calculator",
            "Google Chrome",
            "Microsoft Edge",
            "Paint",
            "Windows Terminal",
            "Microsoft Store",
            "Settings",
        ]);

        assert_eq!(instant("Open calculator.", "", &win).unwrap().0.text, "Calculator");
        assert_eq!(instant("open the calculator", "", &win).unwrap().0.text, "Calculator");
        assert_eq!(instant("Opened the calculator.", "", &win).unwrap().0.text, "Calculator");
        assert_eq!(instant("open files", "", &win).unwrap().0.text, "File Explorer");
        assert_eq!(instant("open explorer", "", &win).unwrap().0.text, "File Explorer");
        assert_eq!(instant("open file manager", "", &win).unwrap().0.text, "File Explorer");
        assert_eq!(instant("open notepad", "", &win).unwrap().0.text, "Notepad");
        assert_eq!(instant("open text editor", "", &win).unwrap().0.text, "Notepad");
        assert_eq!(instant("open terminal", "", &win).unwrap().0.text, "Windows Terminal");
        assert_eq!(instant("open chrome", "", &win).unwrap().0.text, "Google Chrome");
        assert_eq!(instant("open edge", "", &win).unwrap().0.text, "Microsoft Edge");
        assert_eq!(instant("open paint", "", &win).unwrap().0.text, "Paint");
        assert!(instant("open settings", "", &win).is_none());
        assert!(instant("افتح الإعدادات", "", &win).is_none());
        assert!(instant("open the pod bay doors", "", &win).is_none());
        assert!(instant("open", "", &win).is_none());
        assert!(instant("go to store", "", &win).is_none());
        assert_eq!(instant("switch to Notepad", "", &win).unwrap().0.kind, "open_app");
        assert!(instant("switch to dark mode", "", &win).is_none());

        // Linux names
        if cfg!(not(windows)) {
            let lin = apps(&["Files", "Text Editor", "Calculator", "Firefox", "Terminal", "KolourPaint", "Settings"]);
            assert_eq!(instant("open explorer", "", &lin).unwrap().0.text, "Files");
            assert_eq!(instant("open notepad", "", &lin).unwrap().0.text, "Text Editor");
            assert_eq!(instant("open paint", "", &lin).unwrap().0.text, "KolourPaint");
            assert!(instant("open settings", "", &lin).is_none());
        }

        // Arabic apps & manners & bidi marks
        let calc = instant("افتح الحاسبة", "", &win).unwrap();
        assert_eq!((calc.0.text.as_str(), calc.1.as_str()), ("Calculator", "تم."));
        assert_eq!(instant("افتح الآلة الحاسبة.", "", &win).unwrap().0.text, "Calculator");
        assert_eq!(instant("\u{200F}افتح الحاسبة", "", &win).unwrap().0.text, "Calculator");
        assert_eq!(instant("من فضلك افتح الحاسبة", "", &win).unwrap().0.text, "Calculator");
        assert_eq!(instant("افتح الملفات", "", &win).unwrap().0.text, "File Explorer");
        assert_eq!(instant("افتح المفكرة", "", &win).unwrap().0.text, "Notepad");
        assert_eq!(instant("افتح الطرفية", "", &win).unwrap().0.text, "Windows Terminal");
        assert_eq!(instant("افتح الرسام", "", &win).unwrap().0.text, "Paint");
        assert_eq!(instant("افتح كروم", "", &win).unwrap().0.text, "Google Chrome");
        assert_eq!(instant("افتح إيدج", "", &win).unwrap().0.text, "Microsoft Edge");

        assert_eq!(in_language("ارجع", "Cancelled."), "تم الإلغاء.");
        assert_eq!(in_language("go back", "Cancelled."), "Cancelled.");
        assert_eq!(in_language("ارجع", "x"), "x");

        // places
        assert_eq!(instant("open my downloads folder", "", &win).unwrap().0.kind, "open_place");
        assert_eq!(instant("Open my Notepad", "", &apps(&["Notepad"])).unwrap().0.text, "Notepad");
        assert_eq!(instant("open my github", "", &win).unwrap().0.kind, "open_url");
        for go in ["Could you go and open the Notepad", "can you go back to notepad", "open note-pad"] {
            assert_eq!(instant(go, "", &apps(&["Notepad"])).unwrap().0.text, "Notepad", "{go}");
        }
        for (go, app) in [("Öffne die Notizen", "Notizen"), ("ouvre le calendrier", "Calendrier"), ("abre o safari", "Safari"), ("abre la calculadora", "Calculadora"), ("открой музыку", "Музыка"), ("Takvimi aç", "Takvim"), ("müziği aç", "Müzik"), ("otwórz muzykę", "Muzyka"), ("open de notities", "Notities"), ("відкрий нотатки", "Нотатки"), ("Hesap makinesini'ni aç", "Hesap Makinesi"), ("Safari'yi aç", "Safari"), ("Safariyi açar mısın", "Safari")] {
            assert_eq!(instant(go, "", &apps(&["Muzyka", "Notities", "Нотатки", "Notizen", "Calendrier", "Safari", "Calculadora", "Музыка", "Takvim", "Müzik", "Hesap Makinesi"])).unwrap().0.text, app, "{go}");
        }
        for go in ["Wechsle zu Safari", "retourne sur safari", "vuelve a Safari", "ve a safari", "torna su Safari", "volte para o Safari", "przyłącz się na Safari", "schakel over naar Safari", "вернись в Safari", "вернись в сафари", "Safari'ye geç", "safariye dön", "ارجع إلى Safari"] {
            assert_eq!(instant(go, "", &apps(&["Safari"])).unwrap().0.text, "Safari", "{go}");
        }
        assert_eq!(instant("اذهب إلى إنستقرام", "", &apps(&[])).unwrap().0.text, "https://www.instagram.com");
        assert_eq!(instant("Зайди на ютуб.", "", &apps(&[])).unwrap().0.text, "https://www.youtube.com");
        assert_eq!(instant("geh zu YouTube", "", &apps(&[])).unwrap().0.kind, "open_url");
        assert!(["wechsle zu youtube", "geh zum nächsten bild", "vuelve a home"].iter().all(|s| instant(s, "", &apps(&["Home"])).is_none()));
        assert_eq!(instant("افتح التقويم", "", &apps(&["التقويم"])).unwrap().0.text, "التقويم");
        assert_eq!(instant("افتح التقويم", "", &apps(&["Calendar"])).unwrap().0.text, "Calendar");
        assert!(["go back to youtube", "go back to home", "go back to the list"].iter().all(|s| instant(s, "", &apps(&["Home"])).is_none()));
        assert!(instant("open my", "", &win).is_none() && instant("open my car", "", &win).is_none());
        assert_eq!(instant("Open display settings", "", &win).unwrap().0.kind, "open_place");
        assert_eq!(instant("open updates settings", "", &win).unwrap().0.kind, "open_place");
        assert!(instant("open the settings of my car", "", &win).is_none());
        assert!(!is_known_place("nonsense"));
        assert!(is_known_place("my downloads folder"));
        assert!(is_known_place("the home folder"));
        assert!(is_known_place("my wifi settings"));
        assert!(instant("open downloads", "Google Chrome", &win).is_none());
        assert_eq!(instant("open downloads", "Notepad", &win).unwrap().0.kind, "open_place");

        // web, search, manners
        assert_eq!(instant("go to youtube.com", "", &win).unwrap().0.text, "https://youtube.com");
        assert_eq!(instant("google a&b = c", "", &win).unwrap().0.text, "https://www.google.com/search?q=a%26b%20%3D%20c");
        assert!(instant("please google gifts for me", "", &win).unwrap().0.text.ends_with("gifts%20for%20me"));
        assert!(instant("open netflix", "", &win).is_some());
        assert!(instant("can you", "", &win).is_none());
        assert!(instant("now", "", &win).is_none());
        assert!(instant("switch to reddit", "", &win).is_none());
        assert_eq!(instant("Hey Vesper, can you open Calculator please?", "", &win).unwrap().0.text, "Calculator");
        assert_eq!(instant("could you scroll down for me", "", &win).unwrap().0.kind, "scroll");
        assert_eq!(without_manners("Can you explain this page?"), "explain this page");
        assert_eq!(without_manners("nowhere"), "nowhere");
    }

    #[test]
    fn side_by_side_windows() {
        let list = apps(&["Google Chrome", "Notepad", "TextEdit"]);
        let steps = side_by_side("Put Chrome on the left and text edit on the right.", &list).unwrap();
        let texts: Vec<&str> = steps.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(texts, vec!["Google Chrome", "left", "TextEdit", "right"]);
        assert!(side_by_side("put the milk on the left and the eggs on the right", &list).is_none());
        assert!(side_by_side("move Chrome to the left and Chrome to the right", &list).is_none());
        assert!(side_by_side("put this window on the left", &list).is_none());
    }
}
