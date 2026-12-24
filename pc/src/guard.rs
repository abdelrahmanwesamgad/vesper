//! What an agent's step needs the owner's yes for, on top of risk.rs. Asking is the default: only what is listed here as
//! harmless goes through. Plain functions of what was seen; the owner's own tasks never come here.
use crate::action::Action;
use crate::os::{Focus, Front, Part};
use crate::risk::{self, ALT, CTRL, SHIFT, SUPER, named, parse_key};
use regex::Regex;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

/// Free: only the risky steps ask. Once: one question per task. Each: every step asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trust {
    Free,
    Once,
    Each,
}

/// By the file name of the program: editors of plain text, calculators, notes, calendars, maps, weather, clocks, viewers.
#[rustfmt::skip]
const FREE: &[&str] = &["notepad", "gedit", "gnome-text-editor", "mousepad", "kwrite",
    "calc", "calculator", "calculatorapp", "gnome-calculator", "kcalc", "galculator", "mate-calc", "xcalc", "deepin-calculator", "io.elementary.calculator",
    "bijiben", "gnome-notes", "microsoft.notes", "gnome-calendar", "hxcalendarappimm", "gnome-maps", "maps", "gnome-weather", "microsoft.msn.weather", "gnome-clocks", "kclock", "time",
    "photos", "microsoft.photos", "evince", "papers", "eog", "loupe", "okular", "gwenview", "eom", "atril", "xviewer", "xreader", "ristretto"];
#[rustfmt::skip]
const BROWSERS: &[&str] = &["chrome", "google-chrome", "google-chrome-stable", "google-chrome-beta", "chromium", "chromium-browser", "firefox", "firefox-bin", "firefox-esr", "msedge", "microsoft-edge", "microsoft-edge-stable",
    "brave", "brave-browser", "opera", "vivaldi", "vivaldi-bin", "arc", "zen", "zen-bin", "librewolf", "floorp", "waterfox", "comet", "duckduckgo", "orion", "epiphany", "falkon", "midori"];
/// The names of browsers beyond risk::BROWSERS, which the owner's tasks keep as it is. Together the same list as in AgentRules.swift.
/// Without Dia on Linux: there that is a program for diagrams, and dia.exe can be the same one, so no program file is free by it.
#[cfg(not(target_os = "linux"))]
const MORE_BROWSERS: &[&str] = &["comet", "dia", "atlas", "duckduckgo", "tor"];
#[cfg(target_os = "linux")]
const MORE_BROWSERS: &[&str] = &["comet", "atlas", "duckduckgo", "tor"];
/// What the start menu of Windows calls them: names of packages that only Microsoft can sign, and of two browsers.
#[rustfmt::skip]
const FREE_IDS: &[&str] = &["microsoft.windowsnotepad_8wekyb3d8bbwe!app", "microsoft.windowscalculator_8wekyb3d8bbwe!app", "microsoft.windowsmaps_8wekyb3d8bbwe!app", "microsoft.bingweather_8wekyb3d8bbwe!app",
    "microsoft.windowsalarms_8wekyb3d8bbwe!app", "microsoft.windows.photos_8wekyb3d8bbwe!app", "microsoft.microsoftstickynotes_8wekyb3d8bbwe!app",
    r"{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\notepad.exe", "chrome", "msedge", "308046b0af4a39cb"];
/// What runs what it is given: whole words of names.
#[rustfmt::skip]
const POWERFUL: &[&str] = &["code", "vscodium", "codium", "cursor", "windsurf", "zed", "zeditor", "atom", "pulsar", "emacs", "vim", "gvim", "nvim", "neovide", "nvim-qt", "kate", "kdevelop", "geany", "bluefish", "brackets", "notepad++", "lapce", "helix", "kiro", "trae", "devenv",
    "idea", "idea64", "intellij", "pycharm", "pycharm64", "webstorm", "webstorm64", "phpstorm", "phpstorm64", "clion", "clion64", "goland", "goland64", "rider", "rider64", "rubymine", "rustrover", "rustrover64", "datagrip", "datagrip64", "studio64", "eclipse", "netbeans", "qtcreator", "qt creator", "builder", "gnome-builder",
    "arduino", "thonny", "idle", "codeblocks", "spyder", "rstudio", "positron", "matlab", "octave", "mathematica", "godot", "unity", "blender", "robloxstudiobeta", "shortcuts", "automator", "macro", "autohotkey",
    "dbeaver", "pgadmin", "pgadmin4", "heidisql", "ssms", "tableplus", "beekeeper", "navicat", "redisinsight", "robo3t", "gemini", "perplexity", "jan", "gpt4all", "msty", "grok", "deepseek", "mistral", "poe", "anythingllm", "goose", "opencode", "duet", "bellhop",
    "mstsc", "msrdc", "anydesk", "teamviewer", "rustdesk", "remmina", "vinagre", "connections", "gnome-connections", "krdc", "parsec", "nomachine", "nxplayer", "moonlight", "putty", "mobaxterm", "winscp", "filezilla", "termius", "boxes", "gnome-boxes", "vmconnect", "virt-manager", "virt-viewer",
    "gnome-shell", "plasmashell", "xfce4-panel", "xfdesktop", "msiexec", "setup"];
/// And parts of names.
#[rustfmt::skip]
const POWERFUL_PARTS: &[&str] = &["terminal", "powershell", "visual studio", "visual-studio", "jetbrains", "android studio", "sublime", "jupyter", "script", "sql", "mongodb", "database", "claude", "chatgpt", "openai", "codex", "antigravity", "copilot", "ollama", "lm studio", "lmstudio", "lm-studio",
    "remote desktop", "vnc", "virtualbox", "vmware", "qemu", "docker", "launcher", "run dialog", "xdg-desktop-portal"];

/// "/usr/bin/gedit" and "C:\Windows\notepad.exe" as "gedit" and "notepad".
fn stem(program: &str) -> String {
    let file = program.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    file.strip_suffix(".exe").unwrap_or(&file).into()
}
/// Where only an installer puts programs. Everywhere else anybody can put one called gedit.
fn installed(program: &str) -> bool {
    static DRIVE: LazyLock<String> = LazyLock::new(|| std::env::var("SystemDrive").unwrap_or_default().to_lowercase());
    let low = program.to_lowercase();
    if low.split(['/', '\\']).any(|part| part == "..") {
        return false;
    }
    if let Some(rest) = low.strip_prefix(if DRIVE.is_empty() { "c:" } else { &DRIVE }) {
        return [r"\windows\", r"\program files\", r"\program files (x86)\"].iter().any(|f| rest.starts_with(f))
            && ![r"\temp\", r"\tasks\", r"\spool\", r"\tracing\"].iter().any(|f| rest.contains(f)); // folders of Windows that users may write to
    }
    // /app: inside a Flatpak
    ["/usr/", "/opt/", "/app/", "/snap/", "/nix/store/"].iter().any(|f| program.starts_with(f))
}
pub fn browses(app: &str, program: &str) -> bool {
    risk::is_browser(app) || named(app, MORE_BROWSERS) || BROWSERS.contains(&stem(program).as_str())
}
fn powerful(name: &str) -> bool {
    let low = name.to_lowercase();
    named(name, POWERFUL) || POWERFUL_PARTS.iter().any(|p| low.contains(p))
}
/// By the name and by the program: a name alone is free for everybody.
pub fn trust(front: &Front) -> Trust {
    let file = stem(&front.program);
    let place = Front { app: file.clone(), window: String::new(), ..Default::default() };
    let known = |f: &Front| risk::is_risky_place(f) || risk::is_launcher(f) || risk::is_desktop(f) || risk::is_settings_app(&f.app) || powerful(&f.app);
    if file.is_empty() || front.app.trim().is_empty() || known(front) || known(&place) {
        Trust::Each
    } else if installed(&front.program) && (FREE.contains(&file.as_str()) || BROWSERS.contains(&file.as_str())) {
        Trust::Free
    } else {
        Trust::Once
    }
}
/// The same for an app that is not open yet: the name in the start menu and its program, or what Windows calls it.
pub fn trust_to_open(name: &str, program: &str) -> Trust {
    if FREE_IDS.contains(&program.to_lowercase().as_str()) {
        return Trust::Free;
    }
    // an id of Windows is no program, but the name can still say that it is a terminal
    let program = if program.is_empty() { "?" } else { program };
    trust(&Front { app: name.into(), program: program.into(), ..Default::default() })
}

/// What an agent's step meets on the screen.
#[derive(Default)]
pub struct Meets {
    pub front: Front,
    pub focus: Focus,
    /// The app under the click, if it is not the one in front.
    pub other: Option<String>,
    /// Where in a browser the step goes.
    pub part: Part,
    /// The role of what is clicked.
    pub role: String,
    /// The whole text of the field that has the keyboard.
    pub value: Option<String>,
    /// The clipboard holds what this task copied.
    pub own_copy: bool,
}

/// Every action that does something in a window. Opening, drawing, waiting, reading and the volume do not.
pub fn acts(a: &Action) -> bool {
    (risk::touches_window(a) || ["window", "scroll"].contains(&a.kind.as_str())) && !(a.kind == "key" && crate::run::sound_key(&a.text).is_some())
}
/// Whether an agent's key can be read as a whole: a known one, a volume key, or a single sign to type.
pub fn readable_key(text: &str) -> bool {
    let whole = !risk::has_empty_part(text) && parse_key(text).is_some();
    let mut signs = text.chars();
    let sign = signs.next().filter(|_| signs.next().is_none());
    whole || crate::run::sound_key(text).is_some() || sign.is_some_and(|c| c != '+' && !c.is_control() && !c.is_whitespace())
}

/// Keys that open, save, print, paste, switch, search and launch nothing.
fn free_key(text: &str, browser: bool, files: bool, own_copy: bool) -> bool {
    let Some((key, held)) = parse_key(text) else { return true }; // a sign to type, see readable_key
    let moves = matches!(key, "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "tab");
    let function = key.len() > 1 && key.starts_with('f');
    if files && (matches!(key, "return" | "space") || (moves && held & (CTRL | ALT) != 0)) {
        return false;
    }
    if function || held & SUPER != 0 {
        return false;
    }
    if held & ALT != 0 {
        return browser && held == ALT && matches!(key, "left" | "right" | "d");
    }
    if held & CTRL == 0 {
        return true;
    }
    if key == "v" {
        return own_copy;
    }
    if moves || matches!(key, "z" | "g" | "n" | "t" | "=" | "-") {
        return true;
    }
    held & SHIFT == 0
        && (matches!(key, "a" | "c" | "x" | "y" | "b" | "f" | "w" | "delete" | "backspace" | "del" | "return")
            || (key.len() == 1 && key.as_bytes()[0].is_ascii_digit())
            || if browser { matches!(key, "l" | "r") } else { matches!(key, "i" | "u") })
}

/// "Open", "Save", "Print" in the languages of the menu: a button that says so.
static FILES: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\b(open|save|print|export|öffnen|speichern|sichern|drucken|ouvrir|enregistrer|imprimer|abrir|guardar|imprimir|salvar|apri|salva|stampa|openen|opslaan|bewaar|afdrukken|otwórz|zapisz|drukuj|aç|kaydet|yazdır|открыть|сохранить|печать|відкрити|зберегти|друк|друкувати)\b|فتح|افتح|حفظ|احفظ|طباعة|اطبع")
});
/// Menu items that change only the text or the view, in an English menu. In every other language all of them ask.
static MENU_ASKS: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\b(open|save|export|print|import|share|send|developer|console|inspect|source|downloads?|extensions?|javascript|services|scripts?|macros?|terminal|run|go to|plugins?|preferences|settings)\b")
});
static PASTES: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(paste|einfügen|coller|pegar|incolla|plakken|wklej|colar|yapıştır)\b|встав|لصق|الصق"));
static COPIES: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(copy|cut)\b"));
/// The title of a dialog for a file or the printer. Titles of documents and pages go on with " - " and the name of the app.
static FILE_DIALOG: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)^((open|save|print|export|import|select|choose|upload|öffnen|speichern|drucken|ouvrir|enregistrer|imprimer|abrir|guardar|imprimir|salvar|apri|salva|stampa|openen|opslaan|afdrukken|otwórz|zapisz|drukuj|drukowanie|aç|kaydet|yazdır|открыть|открытие|сохранить|сохранение|печать|відкрити|зберегти|друк|datei|file|fichier|archivo|bestand|plik|dosya|файл)\b|فتح|حفظ|طباعة)")
});
/// A page of the web, or an empty tab. The browser's own pages hold downloads, settings and tools; a file is no page of the web.
static WEB_PAGE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^(https?://|about:(blank|newtab|home|privatebrowsing)$|[a-z]+://(newtab|new-tab-page|new-tab-page-third-party)/?$)"));
static SCHEME: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^([a-z][a-z0-9+.-]*:|[/~.:\[@])"));
/// "example.org:8080/a" has no scheme.
static PORT: LazyLock<Regex> = LazyLock::new(|| regex(r"^[A-Za-z0-9.-]*\.[A-Za-z0-9-]+:[0-9]+([/?#]|$)"));
static DOWNLOADS: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)download|загруз|завантаж|descarga|télécharg|pobran|pobieran|indir|transferênc|scaricat|تنزيل|تحميل"));
static PROGRAM: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\.(exe|msi|msix|bat|cmd|com|ps1|vbs|js|jar|scr|lnk|reg|hta|iso|img|vhdx?|appimage|deb|rpm|run|sh|py|desktop|flatpakref|dmg|pkg)\b"));
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern")
}

fn free_menu(path: &str) -> bool {
    let Some((first, rest)) = path.split_once('>').map(|(a, b)| (a.trim(), b.trim())) else { return false };
    !MENU_ASKS.is_match(path) && (matches!(first, "Edit" | "Format" | "View" | "Insert" | "Window") || (first == "File" && (rest.starts_with("New") || rest.starts_with("Close"))))
}
fn in_file_dialog(front: &Front) -> bool {
    let title = front.window.trim();
    front.dialog || (FILE_DIALOG.is_match(title) && ![" - ", " — ", " – "].iter().any(|s| title.contains(s)) && title.split_whitespace().count() <= 6)
}

/// This computer or a private network, in every spelling that a browser takes; also what is no name of the internet.
/// shortcut: a public name that leads to 127.0.0.1 is not seen, ask the resolver if that matters one day.
pub fn is_local(host: &str) -> bool {
    let low = risk::percent_decode(host).to_lowercase();
    let host = low.trim_end_matches('.');
    if !host.is_ascii() || host.is_empty() {
        return true; // a browser makes 127 of １２７ and leaves invisible signs out
    }
    if let Some(six) = host.strip_prefix('[') {
        let six = six.split([']', '%']).next().unwrap_or("");
        return six.parse::<Ipv6Addr>().map_or(true, |a| {
            let s = a.segments();
            let inside = a.to_ipv4().or((s[0] == 0x64 && s[1] == 0xff9b).then(|| Ipv4Addr::from((s[6] as u32) << 16 | s[7] as u32)));
            inside.is_some_and(own) || s[0] & 0xfe00 == 0xfc00 || s[0] >= 0xfe80
        });
    }
    match address_of(host) {
        Some(a) => own(a),
        None => !host.contains('.') || ["localhost", "local", "internal", "lan", "home", "intranet", "arpa"].contains(&host.rsplit('.').next().unwrap_or("")),
    }
}
fn own(a: Ipv4Addr) -> bool {
    let b = a.octets();
    a.is_private() || a.is_loopback() || a.is_link_local() || b[0] == 0 || (b[0] == 100 && b[1] & 0xc0 == 64)
}
/// "127.0.0.1", and also "127.1", "0x7f.1", "0177.0.0.1" and "2130706433".
fn address_of(host: &str) -> Option<Ipv4Addr> {
    let number = |p: &str| match p.strip_prefix("0x") {
        Some("") => Some(0),
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None if p.len() > 1 && p.starts_with('0') => u64::from_str_radix(p, 8).ok(),
        None => p.parse().ok(),
    };
    let parts: Vec<u64> = host.split('.').map(number).collect::<Option<_>>()?;
    let (last, first) = parts.split_last()?;
    if first.len() > 3 || first.iter().any(|p| *p > 255) || *last >= 1 << (8 * (4 - first.len())) {
        return None;
    }
    let front = first.iter().enumerate().fold(0, |all, (i, p)| all | p << (24 - 8 * i));
    Some(Ipv4Addr::from((front | last) as u32))
}
/// Whether this text, sent off from an address bar, only opens a page of the internet or searches there.
pub fn plain_address(text: &str) -> bool {
    // browsers leave line breaks and tabs out
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    if text.contains('\\') || text.chars().any(|c| crate::agents::unseen(c)) {
        return false;
    }
    let low = text.to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://")) {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host.contains('@') || host.contains(char::is_whitespace) {
            return false;
        }
        let name = if host.starts_with('[') { host } else { host.split(':').next().unwrap_or("") };
        return !is_local(name);
    }
    if SCHEME.is_match(text) && !PORT.is_match(text) {
        return false;
    }
    let end = low.find(|c: char| "/?#".contains(c) || c.is_whitespace()).unwrap_or(low.len());
    let (head, rest) = low.split_at(end);
    if rest.starts_with(char::is_whitespace) || head.is_empty() {
        return true; // several words: a search
    }
    if rest.is_empty() && !head.contains('.') && head != "localhost" && head.contains(char::is_alphabetic) && !head.starts_with("0x") {
        return true; // so is one
    }
    !is_local(head.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or(""))
}

fn first(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
/// What an agent's step asks on top of `step_risk`: None if nothing. `step` is what it will do ("click “Save”").
pub fn asks(a: &Action, step: &str, m: &Meets) -> Option<String> {
    let kind = a.kind.as_str();
    match kind {
        // the folders and the settings: what they show can be opened and changed
        "open_place" => return Some(format!("open {}", first(&a.text, 300))),
        "open_url" => return (!plain_address(&a.text)).then(|| format!("open {}", first(&a.text, 300))),
        _ if !acts(a) => return None,
        _ => {}
    }
    let place = m.other.as_deref().unwrap_or(if m.front.app.is_empty() { &m.front.window } else { &m.front.app });
    let ask = || Some(if place.is_empty() { step.to_owned() } else { format!("{step} in {place}") });
    let browser = browses(&m.front.app, &m.front.program);
    if m.other.is_some() || trust(&m.front) == Trust::Each || in_file_dialog(&m.front) || m.focus.label.to_lowercase().contains("terminal") {
        return ask();
    }
    if kind == "window" {
        return None;
    }
    let key = if kind == "key" { parse_key(&a.text) } else { None };
    // an address that is not known is not an empty tab. These two keys lead out of every page
    let harmless = match &m.part {
        _ if !browser => true,
        Part::Around => true,
        Part::Page(address) => WEB_PAGE.is_match(address),
        Part::Unknown => false,
    };
    if !harmless && !matches!(key, Some(("l" | "t", CTRL))) {
        return ask();
    }
    if kind == "scroll" {
        return None;
    }
    let files = risk::is_file_manager(&m.front.app) || risk::is_file_manager(&stem(&m.front.program));
    let click = kind.starts_with("click");
    if kind == "menu" {
        return if free_menu(&a.text) && (m.own_copy || !PASTES.is_match(step)) { None } else { ask() };
    }
    if kind == "type" {
        // a tab leaves the field, and a line break outside one is Return
        let odd = (a.text.contains('\t') && m.focus.role != "TextArea") || (risk::plain_text(&a.text).contains('\n') && (!m.focus.writing || (browser && m.part == Part::Around)));
        return if odd { ask() } else { None };
    }
    if !click && !free_key(&a.text, browser, files, m.own_copy) {
        return ask();
    }
    // a menu that is open takes letters too
    if !click && m.focus.role == "MenuItem" && !matches!(key, Some(("esc" | "left" | "right" | "up" | "down", _))) {
        return ask();
    }
    let enter = matches!(key, Some(("return" | "space", _)));
    let presses = click || (enter && !m.focus.writing);
    let (role, label) = if click { (m.role.as_str(), step) } else { (m.focus.role.as_str(), m.focus.label.as_str()) };
    if browser {
        if presses && (PROGRAM.is_match(label) || DOWNLOADS.is_match(&m.front.window)) {
            return ask();
        }
        // a download, "Open Shortcuts?" and the other questions of a browser are not in the page
        let around = !matches!(m.part, Part::Page(_));
        if around && presses && !(click && matches!(role, "TextField" | "ComboBox" | "RadioButton")) {
            return ask();
        }
        if around && matches!(key, Some(("return", _))) {
            let Some(value) = &m.value else { return ask() };
            let risky = || risk::step_risk(&Action::new("open_url", value), "", &m.front, &m.focus);
            return if plain_address(value) { risky() } else { Some(format!("open {}", first(value, 300))) };
        }
    } else if presses && (role == "MenuItem" || FILES.is_match(label) || PROGRAM.is_match(label)) {
        return ask();
    }
    // no window tells which folder of the disk it shows, and a mounted one can have any name
    if (files && click) || (presses && PASTES.is_match(label) && !m.own_copy) {
        return ask();
    }
    None
}
/// After this step the clipboard holds what the task copied, if it has changed.
pub fn copies(a: &Action, step: &str) -> bool {
    match a.kind.as_str() {
        "key" => matches!(parse_key(&a.text), Some(("c" | "x", CTRL))),
        "menu" | "click" | "click_xy" => COPIES.is_match(step),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(app: &str, program: &str) -> Front {
        Front { app: app.into(), window: "x".into(), id: 1, program: program.into(), ..Default::default() }
    }

    #[test]
    fn three_kinds_of_apps() {
        use Trust::*;
        for (app, program, kind) in [
            ("Text Editor", "/usr/bin/gnome-text-editor", Free), ("Mousepad", "/usr/bin/mousepad", Free), ("Calculator", "/usr/bin/gnome-calculator", Free), ("Google Chrome", "/opt/google/chrome/chrome", Free),
            ("Firefox", "/snap/firefox/4/usr/lib/firefox/firefox", Free), ("Document Viewer", "/usr/bin/evince", Free), ("LibreWolf", "/usr/lib/librewolf/librewolf", Free),
            // the right name in the wrong place, and the other way round
            ("Mousepad", "/home/o/Downloads/mousepad", Once), ("Mousepad", "/tmp/mousepad", Once), ("Calculator", "/usr/bin/foo", Once), ("gedit", "/usr/bin/../../home/o/gedit", Once), ("Firefox", "/home/o/firefox/firefox", Once),
            ("Writer", "/usr/lib/libreoffice/program/soffice.bin", Once), ("Files", "/usr/bin/nautilus", Once), ("WhatsApp", "/usr/bin/whatsapp", Once),
            ("Tool", "", Each), ("", "/usr/bin/gedit", Each), (crate::os::UNKNOWN, "", Each), ("Notes", "/usr/bin/xterm", Each), ("Terminal", "/usr/bin/gedit", Each), ("Konsole", "/usr/bin/konsole", Each),
            ("Visual Studio Code", "/usr/share/code/code", Each), ("Cursor", "/opt/cursor/cursor", Each), ("PyCharm", "/snap/pycharm/bin/pycharm", Each), ("Claude", "/usr/lib/claude/claude", Each), ("ChatGPT", "/usr/bin/chatgpt", Each), ("Codex", "/usr/bin/codex", Each), ("Antigravity", "/usr/bin/antigravity", Each),
            ("DBeaver", "/usr/bin/dbeaver", Each), ("MySQL Workbench", "/usr/bin/mysql-workbench-bin", Each), ("Remmina", "/usr/bin/remmina", Each), ("KRunner", "/usr/bin/krunner", Each), ("Settings", "/usr/bin/gnome-control-center", Each), ("Script Editor", "/usr/bin/x", Each), ("Open File", "/usr/libexec/xdg-desktop-portal-gtk", Each),
        ] {
            assert_eq!(trust(&front(app, program)), kind, "{app} {program}");
        }
        if std::env::var("SystemDrive").is_ok_and(|d| d.eq_ignore_ascii_case("c:")) || !cfg!(windows) {
            for (app, program, kind) in [
                ("Notepad", r"C:\Windows\System32\notepad.exe", Free), ("Notepad", r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_11\Notepad\Notepad.exe", Free), ("Calculator", r"C:\Program Files\WindowsApps\x\CalculatorApp.exe", Free),
                ("Google Chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe", Free), ("Microsoft Edge", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", Free),
                ("Notepad", r"C:\Users\o\Desktop\notepad.exe", Once), ("Notepad", r"C:\Windows\Temp\notepad.exe", Once), ("Notepad", r"C:\Program Files\..\Users\o\notepad.exe", Once), ("Notepad", r"D:\Windows\notepad.exe", Once),
                ("Windows Terminal", r"C:\Program Files\WindowsApps\x\WindowsTerminal.exe", Each), ("Registry Editor", r"C:\Windows\regedit.exe", Each), ("File Explorer", r"C:\Windows\explorer.exe", Once),
            ] {
                assert_eq!(trust(&front(app, program)), kind, "{app} {program}");
            }
        }
        for (name, id, kind) in [
            ("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", Free), ("Notepad", r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe", Free), ("Google Chrome", "Chrome", Free), ("Text Editor", "/usr/bin/gedit", Free),
            ("Calculator", r"C:\Users\o\calc.exe", Once), ("Word", "Microsoft.Office.WINWORD.EXE.15", Once), ("WhatsApp", "", Once),
            ("Command Prompt", r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe", Each), ("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", Each), ("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy!x", Each), ("Tool", "/usr/bin/bash", Each),
        ] {
            assert_eq!(trust_to_open(name, id), kind, "{name} {id}");
        }
    }

    #[test]
    fn browsers_of_the_common_list() {
        for name in ["Zen", "LibreWolf", "Tor Browser", "Comet", "Atlas", "DuckDuckGo", "Orion", "Vivaldi", "Opera", "Brave", "Arc", "Chromium", "Microsoft Edge", "Google Chrome", "Firefox", "Safari"] {
            assert!(browses(name, ""), "{name}");
        }
        assert_eq!(browses("Dia", "/usr/bin/dia"), !cfg!(target_os = "linux"), "a program for diagrams on Linux");
        assert_eq!(trust(&front("Dia", "/usr/bin/dia")), Trust::Once);
        assert!(browses("Web App", "/opt/google/chrome/chrome") && !browses("Archive Manager", "/usr/bin/file-roller"));
    }

    #[test]
    fn keys() {
        let free = |k: &str, browser, files, copied| free_key(k, browser, files, copied);
        for k in ["a", "return", "tab", "shift+tab", "ctrl+c", "ctrl+x", "ctrl+z", "ctrl+shift+z", "ctrl+a", "ctrl+f", "ctrl+n", "ctrl+w", "ctrl+b", "ctrl+left", "ctrl+shift+right", "ctrl++", "ctrl+1", "esc", "delete", "#", "del"] {
            assert!(free(k, false, false, false), "{k}");
        }
        for k in ["super+r", "super+a", "alt+tab", "alt+space", "alt+f2", "alt+f4", "alt+f", "ctrl+esc", "ctrl+shift+esc", "ctrl+alt+t", "ctrl+alt+delete", "ctrl+space", "f1", "f10", "shift+f10", "ctrl+o", "ctrl+s", "ctrl+shift+s", "ctrl+p", "ctrl+shift+p", "ctrl+v", "ctrl+shift+v", "ctrl+l", "ctrl+r", "ctrl+shift+n x"] {
            assert!(!free(k, false, false, false) || parse_key(k).is_none(), "{k}");
        }
        assert!(free("ctrl+v", false, false, true));
        for k in ["ctrl+l", "ctrl+t", "alt+left", "alt+d", "ctrl+shift+t", "ctrl+tab", "ctrl+r"] {
            assert!(free(k, true, false, false), "{k}");
        }
        for k in ["f12", "ctrl+shift+i", "ctrl+shift+j", "ctrl+shift+c", "ctrl+u", "ctrl+j", "ctrl+s", "ctrl+shift+o", "alt+f"] {
            assert!(!free(k, true, false, false), "{k}");
        }
        assert!(free("down", false, true, false) && ["return", "space", "ctrl+down", "alt+down", "ctrl+o"].iter().all(|k| !free(k, false, true, false)));
        for k in ["ctrl+shift+t", "Return", "Page Down", "ctrl++", "volume up", "mute", "#", "*", "?"] {
            assert!(readable_key(k), "{k}");
        }
        for k in ["+return", "super++r", "ctrl++v", "ctrl+", "+", "++", "", " ", "\n", "return\n", "super", "alt", "ctrl+shift", "hyper+n", "a+b", "ctrl+a+c", "f13", "insert"] {
            assert!(!readable_key(k), "{k:?}");
        }
    }

    #[test]
    fn addresses() {
        for host in ["localhost", "localhost.", "LOCALHOST", "a.localhost", "127.0.0.1", "127.9.8.7", "127.1", "127.0.1", "2130706433", "0x7f000001", "0x7f.1", "0177.0.0.1", "0.0.0.0", "0", "127.0.0.1.", "printer.local", "nas.lan", "router", "10.0.0.1", "10.1", "172.16.0.1", "172.31.9.9",
            "192.168.1.1", "192.168.257", "169.254.169.254", "100.100.1.1", "[::1]", "[::]", "[::ffff:127.0.0.1]", "[::ffff:7f00:1]", "[64:ff9b::a00:1]", "[fc00::1]", "[fd12::1]", "[fe80::1%25eth0]", "[x]", "%31%32%37.0.0.1", "１２７.0.0.1", "127。0。0。1", "loc\u{ad}alhost", ""] {
            assert!(is_local(host), "{host}");
        }
        for host in ["example.org", "example.org.", "8.8.8.8", "172.32.0.1", "172.15.0.1", "192.169.1.1", "11.0.0.1", "100.128.0.1", "[2606:4700::1111]", "localhost.example.org", "1.2.3.4.example.org", "10.example.org"] {
            assert!(!is_local(host), "{host}");
        }
        for text in ["https://example.org/a?b=c", "HTTP://example.org", "example.org", "example.org/a", "example.org:8080/a", "cat pictures", "weather", "what is 127.0.0.1", "c++ or rust", "", "3.14"] {
            assert!(plain_address(text), "{text}");
        }
        for text in ["/etc/passwd", "~", "~/.bashrc", "./a", "../a", "file:///etc/passwd", "FILE:a", "javascript:x()", " javascript:x()", "java\tscript:x()", "javascript: x()", "data:text/html,x", "view-source:https://a.org", "chrome://settings", "about:config", "vbscript:x", "ms-settings:x", "vscode://x", "ftp://a.org",
            r"C:\Windows", r"\\server\share", r"https:\\127.1", r"http://a.org\@127.1", "http://user@example.org", "http://127.1/x", "http://[::1]:80", "http://", "http:///127.1", "localhost", "localhost:3000", "localhost/x", "127.1", "192.168.1.1/admin", "router/admin", "0x7f000001", "\u{200b}javascript:x()"] {
            assert!(!plain_address(text), "{text}");
        }
    }

    #[test]
    fn steps_that_ask_everywhere() {
        let editor = || front("Mousepad", "/usr/bin/mousepad");
        let chrome = || front("Google Chrome", "/opt/google/chrome/chrome");
        let text = Focus { role: "TextArea".into(), writing: true, ..Default::default() };
        let one = Focus { role: "TextField".into(), writing: true, ..Default::default() };
        let on = |role: &str, label: &str| Focus { role: role.into(), label: label.into(), ..Default::default() };
        let ask = |kind: &str, words: &str, m: Meets| {
            let step = if kind.starts_with("click") { format!("click “{words}”") } else { format!("{kind} {words}") };
            asks(&Action::new(kind, words), &step, &m).is_some()
        };
        let at = |front: Front, focus: &Focus| Meets { front, focus: focus.clone(), ..Default::default() };
        // the free apps are free
        assert!(!ask("type", "hello\nyou", at(editor(), &text)) && !ask("key", "ctrl+a", at(editor(), &text)) && !ask("click", "Bold", at(editor(), &text)) && !ask("scroll", "down", at(editor(), &text)));
        for (path, asks) in [("Edit > Copy", false), ("Edit > Select All", false), ("Format > Font…", false), ("File > New", false), ("File > Open…", true), ("File > Save", true), ("File > Print…", true), ("Edit > Paste", true), ("Edit > Preferences", true), ("Tools > External Tools", true), ("Bearbeiten > Kopieren", true), ("Copy", true)] {
            assert_eq!(ask("menu", path, at(editor(), &text)), asks, "{path}");
        }
        assert!(!ask("menu", "Edit > Paste", Meets { own_copy: true, ..at(editor(), &text) }));
        for label in ["Open", "Save", "Print…", "Speichern", "Открыть", "حفظ", "Paste", "setup.exe"] {
            assert!(ask("click", label, at(editor(), &text)), "{label}");
        }
        assert!(ask("click", "Word Wrap", Meets { role: "MenuItem".into(), ..at(editor(), &text) }) && ask("key", "s", at(editor(), &on("MenuItem", "File"))));
        assert!(ask("key", "return", at(editor(), &on("Button", "Save"))) && !ask("key", "return", at(editor(), &on("Button", "Bold"))));
        assert!(ask("type", "a\tb", at(editor(), &one)) && !ask("type", "a\tb", at(editor(), &text)) && ask("type", "a\n", at(editor(), &Focus::default())));
        // a dialog, by itself or by its title
        assert!(ask("key", "down", at(Front { dialog: true, ..editor() }, &text)));
        for title in ["Open", "Open File", "Save As", "Print", "Datei öffnen", "Enregistrer sous", "Сохранение", "حفظ باسم"] {
            assert!(ask("key", "down", at(Front { window: title.into(), ..editor() }, &text)), "{title}");
        }
        assert!(!ask("key", "down", at(Front { window: "Open letter.txt - Mousepad".into(), ..editor() }, &text)));
        // the app under the click counts, not the one in front
        assert_eq!(asks(&Action::new("click", ""), "click “x”", &Meets { other: Some("Terminal".into()), ..at(editor(), &text) }).unwrap(), "click “x” in Terminal");

        // the browser: its page is free, what is around it is not
        let page = |focus: &Focus| Meets { part: Part::Page("https://example.org/".into()), ..at(chrome(), focus) };
        let around = |focus: &Focus| Meets { part: Part::Around, ..at(chrome(), focus) };
        assert!(!ask("click", "Open menu", page(&text)) && !ask("key", "return", page(&one)) && ask("click", "setup.exe", page(&text)));
        assert!(ask("click", "Open xdg-open", around(&text)) && ask("key", "return", around(&on("Button", "Open"))) && ask("click", "Back", around(&text)));
        assert!(!ask("click", "Address", Meets { role: "TextField".into(), ..around(&text) }) && !ask("click", "Tab", Meets { role: "RadioButton".into(), ..around(&text) }));
        assert!(ask("type", "javascript:x()\n", around(&one)), "no Return without a look at the value");
        for (value, asks) in [(Some("example.org"), false), (Some("cat pictures"), false), (Some("file:///etc"), true), (Some("https://example.org/account/delete"), true), (None, true)] {
            assert_eq!(ask("key", "return", Meets { value: value.map(Into::into), ..around(&one) }), asks, "{value:?}");
        }
        for address in ["chrome://downloads/", "chrome://flags", "about:config", "file:///home/o/a.html", "view-source:https://a.org", "devtools://x"] {
            assert!(ask("click", "x", Meets { part: Part::Page(address.into()), ..page(&text) }), "{address}");
        }
        // not known is not an empty tab
        for part in [Part::Page(String::new()), Part::Unknown] {
            for (kind, words) in [("click", "x"), ("key", "a"), ("key", "tab"), ("type", "x"), ("scroll", "down")] {
                assert!(ask(kind, words, Meets { part: part.clone(), ..page(&one) }), "{kind} {words} {part:?}");
            }
            assert!(!ask("key", "ctrl+l", Meets { part: part.clone(), ..page(&one) }) && !ask("key", "ctrl+t", Meets { part, ..page(&one) }));
        }
        for (kind, words) in [("type", "javascript"), ("key", "ctrl+a"), ("key", "backspace"), ("key", "left"), ("key", "ctrl+c")] {
            assert!(!ask(kind, words, around(&one)), "{kind} {words} in the address bar");
        }
        assert!(!ask("click", "x", Meets { part: Part::Page("chrome://newtab/".into()), ..page(&text) }) && ask("click", "x", Meets { front: Front { window: "Загрузки".into(), ..chrome() }, ..page(&text) }));

        // files, and everything that opens something
        let files = || front("Files", "/usr/bin/nautilus");
        assert!(ask("click", "holiday", at(files(), &text)) && ask("key", "return", at(files(), &text)) && !ask("key", "down", at(files(), &text)));
        assert!(ask("open_place", "Downloads", Meets::default()) && ask("open_url", "http://127.1/", Meets::default()) && !ask("open_url", "https://example.org", Meets::default()));
        assert!(!ask("wait", "", Meets::default()) && !ask("key", "volume up", Meets::default()) && ask("scroll", "down", Meets::default()));
    }
}
