//! What an agent's step needs the owner's yes for, on top of risk.rs. Asking is the default: only what is listed here as
//! harmless goes through. Plain functions of what was seen; the owner's own tasks never come here.
use crate::action::Action;
use crate::os::{Focus, Front, Part, Target, Written};
use crate::risk::{self, ALT, CTRL, SHIFT, SUPER, named, parse_key};
use regex::Regex;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ops::Range;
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
    "arduino", "thonny", "idle", "codeblocks", "spyder", "rstudio", "positron", "matlab", "octave", "mathematica", "void", "wolfram", "wolframnb", "godot", "unity", "blender", "robloxstudiobeta", "shortcuts", "automator", "macro", "autohotkey",
    "dbeaver", "pgadmin", "pgadmin4", "heidisql", "ssms", "tableplus", "beekeeper", "navicat", "redisinsight", "robo3t", "gemini", "perplexity", "jan", "gpt4all", "msty", "grok", "deepseek", "mistral", "poe", "anythingllm", "goose", "opencode", "duet", "bellhop",
    "mstsc", "msrdc", "anydesk", "teamviewer", "rustdesk", "remmina", "vinagre", "connections", "gnome-connections", "krdc", "parsec", "nomachine", "nxplayer", "moonlight", "putty", "mobaxterm", "winscp", "filezilla", "termius", "boxes", "gnome-boxes", "vmconnect", "virt-manager", "virt-viewer",
    "atlas", "comet",
    "wallet", "exodus", "electrum", "ledger", "trezor", "metamask", "bitcoin", "bitcoin-qt", "monero", "wasabi", "sparrow", "atomic", "daedalus", "phantom",
    "rufus", "ventoy", "etcher", "gparted", "partitionmanager", "gnome-disks", "disks", "rpi-imager", "imager", "popsicle", "mediawriter", "usb-creator-gtk", "usb-creator-kde", "win32diskimager", "diskpart",
    "mamp", "xampp", "wamp", "wampmanager", "wampserver", "laragon", "orbstack", "podman", "podman-desktop", "rancher", "rancher-desktop",
    "st", "wave", "rio", "apps", "nova", "utm", "gnome-software", "discover", "plasma-discover", "winstore.app", "microsoft store", "app store", "software",
    "gnome-shell", "plasmashell", "xfce4-panel", "xfdesktop", "msiexec", "setup"];
/// And parts of names.
#[rustfmt::skip]
const POWERFUL_PARTS: &[&str] = &["terminal", "powershell", "visual studio", "visual-studio", "jetbrains", "android studio", "sublime", "jupyter", "script", "sql", "mongodb", "database", "claude", "chatgpt", "openai", "codex", "antigravity", "copilot", "ollama", "lm studio", "lmstudio", "lm-studio",
    "remote desktop", "vnc", "virtualbox", "vmware", "qemu", "docker", "wallet", "etcher", "launcher", "run dialog",
    "iterm", "warp", "ghostty", "kitty", "alacritty", "wezterm", "tabby", "termius", "ssh", "spotlight", "raycast", "alfred", "launch", "quicksilver", "missioncontrol", "siri", "shortcuts", "automator", "keyboardmaestro", "bettertouchtool", "hammerspoon", "macro", "clicker",
    "vscode", "vscodium", "xcode", "panic.nova", "bbedit", "textmate", "coteditor", "eclipse", "netbeans", "emacs", "arduino", "rstudio", "godot", "unity", "blender", "roblox", "playground", "instruments", "sequel", "tableplus", "dbeaver", "postico", "pgadmin", "redis",
    "anthropic", "cursor", "todesktop", "windsurf", "gemini", "perplexity", "grok", "mistral", "deepseek", "teamviewer", "anydesk", "rustdesk", "screensharing", "remotedesktop", "parsec", "nomachine", "parallels", "cyberduck", "filezilla", "transmit", "forklift", "path finder", "commander", "doublecmd", "totalcmd",
    "exodus", "binance", "coinbase", "metamask", "ledger", "trezor", "electrum", "monero", "bitcoin", "ethereum", "unstoppable", "imager", "ventoy", "diskmaker", "mamp", "xampp", "orbstack", "podman", "rancher", "kiro", "trae", "voideditor", "positron", "mathematica", "wolfram", "matlab",
    "devin", "postman", "gitkraken", "waveterm", "contour", "cool-retro-term", "black box", "blackbox", "karabiner", "streamdeck", "stream deck", "xdg-desktop-portal"];

/// "/usr/bin/gedit" and "C:\Windows\notepad.exe" as "gedit" and "notepad".
pub fn stem(program: &str) -> String {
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
    named(name, POWERFUL) || (!cfg!(target_os = "linux") && named(name, &["dia"])) || POWERFUL_PARTS.iter().any(|p| low.contains(p))
}
/// By the name and by the program: a name alone is free for everybody.
pub fn trust(front: &Front) -> Trust {
    let file = stem(&front.program);
    let place = Front { app: file.clone(), window: String::new(), ..Default::default() };
    let known = |f: &Front| risk::is_risky_place(f) || risk::is_launcher(f) || risk::is_desktop(f) || risk::is_settings_app(&f.app) || powerful(&f.app);
    // the frame of a Store app that is still starting or was put to sleep: what will be in it is not told yet
    if file.is_empty() || file == "applicationframehost" || front.app.trim().is_empty() || known(front) || known(&place) {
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
    /// What it lands on in a browser; elsewhere only the role of what is clicked.
    pub target: Target,
    /// The hosts of the page and its frames, and that of the address this step leads to, are out on the internet.
    pub page_out: bool,
    pub goal_out: bool,
    /// Something is selected that this task did not write into this field, or nothing tells; also when the last key selected
    /// something and the app says that nothing is selected.
    pub foreign: bool,
    /// What a delete key or undo reaches there is of this task alone.
    pub only_own: bool,
    /// A menu is open.
    pub menu: bool,
    /// The menu bar of a menu step is proven English.
    pub english: bool,
    /// The task opened this window.
    pub opened: bool,
    /// The whole text of the field that has the keyboard.
    pub value: Option<String>,
    /// The clipboard holds what this task copied.
    pub own_copy: bool,
}

impl Meets {
    /// The app that the step reaches, as Vesper read it.
    fn place(&self) -> &str {
        self.other.as_deref().unwrap_or(if self.front.app.is_empty() { crate::os::UNKNOWN } else { &self.front.app })
    }
    /// The same with the site, for the question.
    pub fn place_and_site(&self) -> String {
        [first(self.place(), 60), self.site()].iter().filter(|p| !p.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" · ")
    }
    /// The page and the frames in it, the outer ones first.
    fn pages(&self) -> impl Iterator<Item = &String> {
        let page = if let Part::Page(address) = &self.target.part { Some(address) } else { None };
        page.into_iter().chain(&self.target.frames)
    }
    /// Their hosts, each once.
    fn hosts(&self) -> Vec<String> {
        let mut all = vec![];
        for host in self.pages().map(|p| named_by(p)).filter(|h| !h.is_empty()) {
            if !all.contains(&host) {
                all.push(host);
            }
        }
        all
    }
    /// The same for a question. With many frames each gets less room, so that the innermost is still in it.
    pub fn site(&self) -> String {
        let hosts = self.hosts();
        let most = (150 / hosts.len().max(1)).saturating_sub(3).clamp(10, 70);
        hosts.iter().map(|h| end_of(h, most)).collect::<Vec<_>>().join(" · ")
    }
}

/// Whose a host is stands at its end.
pub fn end_of(host: &str, most: usize) -> String {
    let n = host.chars().count();
    if n > most { format!("…{}", host.chars().skip(n + 1 - most).collect::<String>()) } else { host.into() }
}
fn named_by(address: &str) -> String {
    if address.to_lowercase().starts_with(crate::os::NOBODY) {
        return "a part of the page without an address".into();
    }
    host_of(address).filter(|h| !h.is_empty()).unwrap_or_else(|| first(address, 60))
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

/// Ctrl+V and Ctrl+Shift+V, and Shift+Insert, which nearly every app takes as well.
fn pastes(key: &str, held: u8) -> bool {
    (key == "v" && held & CTRL != 0) || (key == "insert" && held & SHIFT != 0)
}

/// Keys that open, save, print, paste, switch, search and launch nothing.
fn free_key(text: &str, browser: bool, files: bool, own_copy: bool) -> bool {
    let Some((key, held)) = parse_key(text) else { return true }; // a sign to type, see readable_key
    let moves = matches!(key, "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "tab");
    let function = key.len() > 1 && key.starts_with('f') && !(browser && key == "f5" && held == 0);
    if files && (matches!(key, "return" | "space") || (moves && held & (CTRL | ALT) != 0)) {
        return false;
    }
    if function || held & SUPER != 0 {
        return false;
    }
    if held & ALT != 0 {
        return browser && held == ALT && matches!(key, "left" | "right" | "d");
    }
    if pastes(key, held) {
        return own_copy;
    }
    if held & CTRL == 0 {
        return key != "insert"; // alone it makes the next letters replace others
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
/// Words of an English menu that ask: the one list of agent-control.md. In every other language all items ask.
static MENU_ASKS: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\b(open|save|export|print|import|share|send|developer|console|inspect|source|downloads?|extensions?|javascript|services|scripts?|macros?|terminal|run|go to|plugins?|preferences|settings|speech|clipboard|power off|end task|clear|revert|autofill|eject|force quit|install|update|restart|shut down|burn|record|dictation|cast|always open with|connect to server|export browsing data|close all)\b|print$")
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
        return six.parse::<Ipv6Addr>().map_or(true, |a| private(a.into()));
    }
    match address_of(host) {
        Some(a) => private(a.into()),
        None => !host.contains('.') || host.ends_with(".ts.net") || ["localhost", "local", "internal", "lan", "home", "intranet", "arpa"].contains(&host.rsplit('.').next().unwrap_or("")),
    }
}
/// No address of the internet.
pub fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let b = a.octets();
            a.is_private() || a.is_loopback() || a.is_link_local() || b[0] == 0 || b[0] >= 224 || (b[0] == 100 && b[1] & 0xc0 == 64) || (b[0] == 198 && b[1] & 0xfe == 18)
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            let inside = a.to_ipv4().or((s[0] == 0x64 && s[1] == 0xff9b).then(|| Ipv4Addr::from((s[6] as u32) << 16 | s[7] as u32)));
            inside.is_some_and(|a| private(a.into())) || s[0] & 0xfe00 == 0xfc00 || s[0] >= 0xfe80
        }
    }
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
/// Where a text leads that is sent off from an address bar, or opened.
#[derive(Debug, PartialEq)]
pub enum Goal {
    Search,
    Web(String),
    Unknown,
}
pub fn goal(text: &str) -> Goal {
    // browsers leave line breaks and tabs out
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    if text.contains('\\') || text.chars().any(crate::agents::unseen) {
        return Goal::Unknown;
    }
    let low = text.to_lowercase();
    let whole = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://"));
    let rest = whole.unwrap_or(&low);
    let head = rest.split(['/', '?', '#']).next().unwrap_or("");
    let web = |head: &str| Goal::Web(if head.starts_with('[') { head } else { head.split(':').next().unwrap_or("") }.into());
    let spaces = head.contains(char::is_whitespace);
    if head.contains('@') {
        Goal::Unknown
    } else if whole.is_some() {
        if spaces || head.is_empty() { Goal::Unknown } else { web(head) }
    } else if SCHEME.is_match(text) && !PORT.is_match(text) {
        Goal::Unknown
    } else if spaces || head.is_empty() || (head == low && !head.contains('.') && head != "localhost" && head.contains(char::is_alphabetic) && !head.starts_with("0x")) {
        Goal::Search
    } else {
        web(head)
    }
}
/// The words after a search there ask nothing: "how to delete a file". Exactly these hosts: anybody can write a page on script.google.com.
static SEARCH_SITE: LazyLock<Regex> = LazyLock::new(|| regex(r"^((www\.)?(google\.(com|de|fr|es|it|nl|pl|ru|pt|ae|co\.uk|com\.(sa|eg|tr|ua|br))|bing\.com|duckduckgo\.com|youtube\.com)|([a-z]{2,3}\.|www\.)?wikipedia\.org)$"));
static PROGRAM_AT_END: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\.(exe|msi|msix|msixbundle|appx|appxbundle|appinstaller|application|bat|cmd|com|pif|ps1|psm1|vbs|vbe|js|jse|wsf|jar|scr|lnk|url|reg|hta|iso|img|vhdx?|appimage|deb|rpm|flatpak|flatpakref|snap|run|bin|sh|bash|zsh|py|rb|pl|desktop|dmg|pkg|mpkg|app|command|crx|xpi|vsix|apk)[. /]*$")
});
/// Whether going there needs a yes. `out`: its host was looked up and is on the internet.
fn leads(text: &str, out: bool) -> bool {
    let Goal::Web(host) = goal(text) else { return goal(text) == Goal::Unknown };
    let low = text.trim().to_lowercase();
    let rest = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://")).unwrap_or(&low);
    let path = rest.split(['?', '#']).next().unwrap_or("").split_once('/').map_or("", |p| p.1);
    let plain = risk::percent_decode(path);
    !out || is_local(&host) || PROGRAM_AT_END.is_match(&plain) || (path.contains('%') && plain == path) || (!SEARCH_SITE.is_match(&host) && risk::is_risky(&risk::percent_decode(text)))
}
/// A page of the web by its address, or an empty tab.
fn harmless_page(address: &str) -> bool {
    WEB_PAGE.is_match(address)
}
/// The host whose place on the internet counts for this address; None: an empty tab, or a search, which goes to the browser's own search page.
pub fn host_of(address: &str) -> Option<String> {
    match goal(address) {
        Goal::Web(host) => Some(host),
        Goal::Search => None,
        Goal::Unknown => (!harmless_page(address)).then(String::new),
    }
}

/// What is really typed: only a text area takes line breaks, and tabs outside a browser. Elsewhere they go to the next field, send or run.
pub fn typed(text: &str, role: &str, browser: bool) -> String {
    let (text, area) = (risk::plain_text(text), role == "TextArea");
    let text = if area { text } else { text.replace('\n', " ") };
    if area && !browser { text } else { text.replace('\t', " ") }
}
/// Keys that only move or look.
fn moves(text: &str) -> bool {
    let Some((key, held)) = parse_key(text) else { return false };
    matches!(key, "f5" | "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown")
        || if held & CTRL != 0 {
            matches!(key, "a" | "c" | "f" | "g" | "l" | "n" | "t" | "w" | "r" | "=" | "-" | "tab") || (key.len() == 1 && key.as_bytes()[0].is_ascii_digit())
        } else {
            matches!(key, "esc" | "tab")
        }
}
/// Whether a step changes text: typing, and every key or menu item that does not only move or look.
fn edits(a: &Action) -> bool {
    match a.kind.as_str() {
        "type" => true,
        "key" => !moves(&a.text),
        "menu" => !["View", "Window", "File"].contains(&a.text.split('>').next().unwrap_or("").trim()),
        _ => false,
    }
}
/// Takes text away: the last sign, the selection, or whatever was done last.
pub fn removes(a: &Action) -> bool {
    static NAMES: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(undo|redo|cut|delete|clear|erase|remove)\b"));
    match a.kind.as_str() {
        "menu" => NAMES.is_match(&a.text),
        "key" => match parse_key(&a.text) {
            Some(("backspace" | "delete" | "del", _)) => true,
            Some((key, held)) => held & CTRL != 0 && matches!(key, "x" | "y" | "z"),
            None => false,
        },
        _ => false,
    }
}
/// It goes back to anything that was there before.
pub fn undoes(a: &Action) -> bool {
    static NAMES: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(undo|redo)\b"));
    match a.kind.as_str() {
        "menu" => NAMES.is_match(&a.text),
        "key" => matches!(parse_key(&a.text), Some(("y" | "z", held)) if held & CTRL != 0),
        _ => false,
    }
}
/// The keys and the menu item that select, and those that leave a selection as it is.
pub fn selects(a: &Action, before: bool) -> bool {
    match a.kind.as_str() {
        "menu" => a.text.to_lowercase().contains("select"),
        "key" => match parse_key(&a.text) {
            Some(("a", held)) => held & CTRL != 0,
            Some(("left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown", held)) => held & SHIFT != 0,
            Some(("c" | "b" | "i" | "u", CTRL)) => before,
            _ => false,
        },
        _ => false,
    }
}
/// Closes one tab, not the window with all of them.
pub fn closes_a_tab(a: &Action) -> bool {
    static MORE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(window|all|others?|tabs|left|right|quit|exit)\b"));
    a.kind == "key" || !MORE.is_match(&a.text)
}
pub fn closes(a: &Action) -> bool {
    static NAMES: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(close|quit|exit)\b"));
    match a.kind.as_str() {
        "menu" => NAMES.is_match(&a.text),
        "key" => matches!(parse_key(&a.text), Some(("w", held)) if held & CTRL != 0),
        _ => false,
    }
}
/// Whether a menu can be open after this step, for all that Vesper knows of it. `field`: it was clicked in a text field, or the
/// keys went to one. `link`: what was clicked leads to another page.
pub fn may_open_menu(a: &Action, field: bool, link: bool) -> bool {
    match a.kind.as_str() {
        "scroll" | "window" => false,
        "type" => !field,
        "key" => match parse_key(&a.text) {
            Some(("left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "tab" | "esc" | "backspace" | "delete" | "del", held)) => held & (ALT | SUPER) != 0,
            Some(("a" | "c" | "x" | "v" | "z" | "y" | "n" | "t" | "w" | "l" | "f" | "s", held)) if held & CTRL != 0 => held & (ALT | SUPER) != 0,
            Some((key, held)) if held & !SHIFT == 0 && (key.len() == 1 || matches!(key, "return" | "space")) => !field,
            Some(_) => true,
            None => !field, // a sign to type
        },
        _ => !field && !link,
    }
}
/// Goes to the next menu, or into the one of an item.
pub fn is_arrow(a: &Action) -> bool {
    a.kind == "key" && matches!(parse_key(&a.text), Some(("left" | "right" | "up" | "down", _)))
}
/// The command for a new document, whose title is often selected, or a new tab.
pub fn makes_new(a: &Action) -> bool {
    static NEW: LazyLock<Regex> = LazyLock::new(|| regex(r"^File > New\b"));
    match a.kind.as_str() {
        "menu" => NEW.is_match(&a.text),
        "key" => matches!(parse_key(&a.text), Some(("n" | "t", CTRL))),
        _ => false,
    }
}
/// A link that a page uses as a button: it leads nowhere.
fn is_button(link: &str, page: &str) -> bool {
    link.ends_with('#') || link.contains("#!") || Some(link) == page.split('#').next()
}
/// Whether it puts something else, or nothing, in the place of what is selected.
fn replaces(a: &Action, focus: &Focus) -> bool {
    static HARMLESS: LazyLock<Regex> = LazyLock::new(|| regex(r"^(Edit > (Copy|Select All|Find\b.*)|(View|Window|File) > .*)$"));
    match a.kind.as_str() {
        "type" => true,
        "menu" => !HARMLESS.is_match(&a.text),
        "key" => match parse_key(&a.text) {
            // in a field of one line it goes to the next one
            Some(("tab", held)) if held & CTRL == 0 => focus.writing && !matches!(focus.role.as_str(), "TextField" | "ComboBox"),
            Some((key, held)) if held & CTRL != 0 => matches!(key, "x" | "v" | "insert" | "backspace" | "delete" | "del" | "return"),
            _ => !moves(&a.text),
        },
        _ => false,
    }
}
/// Whether what was typed is there, however the app breaks its lines.
pub fn shows(typed: &str, all: &str) -> bool {
    let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    plain(all).contains(&plain(typed))
}

// What a task typed into a field is known by its place there, not by its words: the owner may have written the same ones.
// The same as ownPlaces, isOwn, reach and pieces in AgentRules.swift.

/// Which letters of a text the task typed, and the pieces that are not to be found: one that is there more often than it was
/// typed may be the owner's.
fn own_places(pieces: &[String], text: &[char]) -> (Vec<bool>, Vec<String>) {
    let mut times = std::collections::BTreeMap::new();
    for p in pieces.iter().filter(|p| !p.is_empty()) {
        *times.entry((std::cmp::Reverse(p.chars().count()), p)).or_insert(0usize) += 1;
    }
    let (mut own, mut lost) = (vec![false; text.len()], vec![]);
    for ((_, piece), times) in times {
        let letters: Vec<char> = piece.chars().collect();
        let mut found = vec![];
        for (at, there) in text.windows(letters.len()).enumerate() {
            if there == letters && own[at..at + letters.len()].contains(&false) {
                found.push(at);
                if found.len() > times {
                    break;
                }
            }
        }
        if found.is_empty() || found.len() > times {
            lost.extend(std::iter::repeat_n(piece.clone(), times));
        } else {
            found.iter().for_each(|at| own[*at..at + letters.len()].fill(true));
        }
    }
    (own, lost)
}
/// Also what stands for a picture or another object.
fn blank(c: char) -> bool {
    c == '\u{fffc}' || c.is_whitespace()
}
/// Whether the task typed all that lies there. Spaces around that do not count, but only blanks are never its own: a picture
/// looks like that.
pub fn is_own(there: Range<usize>, w: &Written, pieces: &[String]) -> bool {
    let own = own_places(pieces, &w.text).0;
    let words = there.clone().any(|i| own[i] && !blank(w.text[i])) && there.clone().all(|i| w.text[i] != '\u{fffc}' && (own[i] || blank(w.text[i])));
    words || (w.from == w.to && there.clone().all(|i| own[i]))
}
/// What a step that takes text away can change, rather too much than too little.
pub fn reach(a: &Action, w: &Written) -> Range<usize> {
    let all = 0..w.text.len();
    let Some((key, held)) = (if a.kind == "key" { parse_key(&a.text) } else { None }) else {
        return if undoes(a) || w.from == w.to { all } else { w.from..w.to };
    };
    if undoes(a) {
        return all;
    }
    if w.from < w.to {
        return w.from..w.to;
    }
    let (back, at) = (key == "backspace", w.from);
    let next = |i: usize| if back { i.checked_sub(1).map(|i| w.text[i]) } else { w.text.get(i).copied() };
    let step = |i: usize| if back { i - 1 } else { i + 1 };
    let go = |mut i: usize, on: fn(char) -> bool| {
        while next(i).is_some_and(on) {
            i = step(i);
        }
        i
    };
    let to = match (key, held) {
        ("backspace" | "delete" | "del", _) if next(at).is_none() => at,
        ("backspace", 0 | SHIFT) | ("delete" | "del", 0) if next(at).is_some_and(|c| c.is_ascii()) => step(at),
        // a sign can have several parts
        ("backspace", 0 | SHIFT | CTRL) | ("delete" | "del", 0 | CTRL) => go(go(at, |c| !c.is_alphanumeric()), |c| !blank(c)),
        _ => return all,
    };
    to.min(at)..to.max(at)
}
/// The pieces after something was taken out of the text, and something typed there.
pub fn pieces_after(before: &[String], w: &Written, gone: Range<usize>, typed: &str) -> Vec<String> {
    let (own, mut all) = own_places(before, &w.text);
    let mut now = String::new();
    for i in 0..=w.text.len() {
        if i == gone.start {
            now += typed;
        }
        if gone.contains(&i) {
            continue;
        }
        if i < w.text.len() && own[i] {
            now.push(w.text[i]);
        } else if !now.is_empty() {
            all.push(std::mem::take(&mut now));
        }
    }
    all
}
/// The sites for the question of the first change on them, outside a search field.
pub fn first_change(a: &Action, m: &Meets) -> Option<String> {
    match &m.target.part {
        Part::Page(_) if !m.target.search && edits(a) => Some(m.hosts().join(" ")).filter(|h| !h.is_empty()),
        _ => None,
    }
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
        "open_url" => return leads(&a.text, m.goal_out).then(|| format!("open {}", first(&a.text, 300))),
        _ if !acts(a) => return None,
        _ => {}
    }
    let place = m.place();
    let ask = || Some(if place.is_empty() { step.to_owned() } else { format!("{step} in {place}") });
    let browser = browses(&m.front.app, &m.front.program);
    if m.other.is_some() || trust(&m.front) == Trust::Each || in_file_dialog(&m.front) || m.focus.label.to_lowercase().contains("terminal") {
        return ask();
    }
    let click = kind.starts_with("click");
    if kind == "window" {
        return None;
    }
    if click && m.menu {
        return ask(); // the text or the picture in an item is the item
    }
    let key = if kind == "key" { parse_key(&a.text) } else { None };
    // an address that is not known is not an empty tab. These two keys lead out of every page
    let in_page = matches!(m.target.part, Part::Page(_));
    let harmless = match &m.target.part {
        _ if !browser => true,
        Part::Around => true,
        // about:blank can be a window that a page has opened and filled
        Part::Page(address) => m.page_out && harmless_page(address) && host_of(address).is_some() && m.target.frames.iter().all(|f| harmless_page(f)),
        Part::Unknown => false,
    };
    if !harmless && !matches!(key, Some(("l" | "t", CTRL))) {
        return ask();
    }
    if kind == "scroll" {
        return None;
    }
    let files = risk::is_file_manager(&m.front.app) || risk::is_file_manager(&stem(&m.front.program));
    let around = m.target.part == Part::Around;
    if !around && ((m.foreign && replaces(a, &m.focus)) || (!m.only_own && removes(a))) {
        return ask();
    }
    if closes(a) && !m.opened {
        return ask();
    }
    if kind == "menu" {
        return if m.english && free_menu(&a.text) && (m.own_copy || !PASTES.is_match(step)) { None } else { ask() };
    }
    let breaks = kind == "type" && risk::plain_text(&a.text).contains('\n');
    // a line break can send and run, and nobody knows what an app does with it that is not known
    if (breaks || matches!(key, Some(("return", _)))) && m.focus.writing && trust(&m.front) == Trust::Once {
        return ask();
    }
    // a menu that is open takes letters too
    let menu = m.menu || m.focus.role.starts_with("Menu");
    if kind == "type" {
        // a line break outside a text area is Return, a tab leaves it
        let odd = breaks && (m.focus.role != "TextArea" || browser) || (a.text.contains('\t') && m.focus.role != "TextArea");
        return if odd || menu || (in_page && !m.focus.writing) { ask() } else { None };
    }
    if !click && !free_key(&a.text, browser, files, m.own_copy) {
        return ask();
    }
    if !click && menu && !matches!(key, Some(("esc" | "left" | "right" | "up" | "down", _))) {
        return ask();
    }
    let enter = matches!(key, Some(("return" | "space", _)));
    let presses = click || (enter && !m.focus.writing);
    let (role, label) = if click { (m.target.role.as_str(), step) } else { (m.focus.role.as_str(), m.focus.label.as_str()) };
    if browser {
        if presses && DOWNLOADS.is_match(&m.front.window) {
            return ask();
        }
        if in_page {
            // whatever a button is called, the page decides what it does
            if click && m.target.link.is_none() && matches!(role, "TextField" | "TextArea" | "ComboBox") {
                return None;
            }
            if presses {
                return match &m.target.link {
                    Some(to) if !to.is_empty() && !m.pages().any(|page| is_button(to, page)) && risk::step_risk(&Action::new("click", ""), label, &m.front, &m.focus).is_none() => leads(to, m.goal_out).then(|| format!("open {}", first(to, 300))),
                    _ => ask(),
                };
            }
            let sends = matches!(key, Some(("return", _))) && !m.target.search;
            return if sends || (!m.focus.writing && edits(a)) { ask() } else { None };
        }
        // a download, "Open Shortcuts?" and the other questions of a browser are not in the page
        if presses && !(click && matches!(role, "TextField" | "ComboBox" | "RadioButton")) {
            return ask();
        }
        if matches!(key, Some(("return", _))) {
            let Some(value) = &m.value else { return ask() };
            return leads(value, m.goal_out).then(|| format!("open {}", first(value, 300)));
        }
    } else if presses && (role == "MenuItem" || (click && role.is_empty()) || FILES.is_match(label) || PROGRAM.is_match(label)) {
        return ask();
    } else if presses && let Some(to) = &m.target.link {
        return if to.is_empty() || is_button(to, "") { ask() } else { leads(to, m.goal_out).then(|| format!("open {}", first(to, 300))) };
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

    /// Sixth review, 5 and 7.
    #[test]
    fn pages_without_the_web_and_words_in_menus() {
        let front = || front("Google Chrome", "/opt/google/chrome/chrome");
        let focus = Focus { role: "TextArea".into(), writing: true, ..Default::default() };
        for page in ["about:blank", "about:srcdoc", "data:text/html,x", "file:///home/o/a.html", "chrome://newtab/", "chrome-extension://abc/x.html", "ftp://a.org/", "blob:null/1", "view-source:https://a.org/", ""] {
            let m = || Meets { front: front(), focus: focus.clone(), page_out: true, only_own: true, english: true, target: Target { part: Part::Page(page.into()), role: "TextArea".into(), ..Default::default() }, ..Default::default() };
            for step in [Action::new("type", "x"), Action::new("key", "x"), Action::new("key", "backspace"), Action::new("key", "ctrl+b"), Action::new("menu", "Edit > Undo")] {
                assert!(asks(&step, "it", &m()).is_some(), "{page}: {step:?}");
            }
        }
        for word in ["Preferences", "Settings…", "Plugins", "Plugin Manager", "Macros", "New from Clipboard", "Speech", "Open…", "Save", "Export", "Print", "Import", "Share", "Send", "Developer", "Console", "Inspect", "Source", "Downloads", "Extensions", "JavaScript", "Services", "Script", "Terminal", "Run", "Go to", "Power Off", "End Task", "Clear", "Revert to", "AutoFill", "Eject", "Force Quit", "Install", "Update", "Restart", "Shut Down", "Burn", "Record", "Dictation", "Cast…",
            "Always Open With", "Connect to Server", "Export Browsing Data", "Close All", "Blueprint"] {
            for menu in ["File > New", "Edit", "View", "Format"] {
                assert!(!free_menu(&format!("{menu} > {word}")), "{menu} > {word}");
            }
        }
        assert!(!free_menu("File > New from Clipboard") && !free_menu("File > New From Clipboard") && free_menu("File > New Window") && free_menu("Edit > Undo"));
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
            ("ChatGPT Atlas", "/opt/x/x", Each), ("Comet", "/opt/comet/comet", Each), ("Exodus", "/usr/lib/exodus/exodus", Each), ("My Wallet", "/usr/bin/x", Each), ("balenaEtcher", "/opt/x/x", Each), ("Raspberry Pi Imager", "/usr/bin/rpi-imager", Each), ("Disks", "/usr/bin/gnome-disks", Each), ("MAMP", "/opt/x/x", Each), ("OrbStack", "/opt/x/x", Each),
            ("Kiro", "/usr/share/kiro/kiro", Each), ("Trae", "/opt/x/x", Each), ("Void", "/opt/x/x", Each), ("Positron", "/opt/x/x", Each), ("Mathematica", "/opt/x/x", Each),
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
    fn its_own_letters() {
        let at = |text: &str, from: usize, to: usize| Written { text: text.chars().collect(), from, to };
        let all = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let own = |w: &Written, pieces: &[&str]| is_own(w.from..w.to, w, &all(pieces));
        assert!(own(&at("his tidy up", 4, 11), &["tidy up"]) && !own(&at("his tidy up", 3, 3 + 1), &["tidy up"]) && !own(&at("his tidy up", 0, 11), &["tidy up"]));
        assert!(!own(&at("milk milk", 5, 9), &["milk"]) && own(&at("milk milk", 5, 9), &["milk", "milk"]), "once more than it was typed");
        assert!(own(&at("a b", 0, 3), &["a", "b"]) && !own(&at("a\u{fffc}b", 0, 3), &["a", "b"]));
        let gone = |k: &str, w: &Written| reach(&Action::new("key", k), w);
        for (k, text, from, there) in [("backspace", "one two", 7, 6..7), ("ctrl+backspace", "one two", 7, 4..7), ("ctrl+delete", "one two", 0, 0..3), ("delete", "one", 3, 3..3), ("shift+delete", "one two", 2, 0..7), ("ctrl+x", "one", 1, 0..3), ("ctrl+z", "one", 3, 0..3), ("backspace", "a \u{1f468}\u{200d}\u{1f469}", 5, 1..5)] {
            let there = if there == (1..5) { 0..5 } else { there };
            assert_eq!(gone(k, &at(text, from, from)), there, "{k} {text}");
        }
        assert_eq!((gone("backspace", &at("one two", 1, 3)), gone("ctrl+z", &at("one two", 1, 3))), (1..3, 0..7));
        assert_eq!(pieces_after(&all(&["tidy up"]), &at("x tidy up", 9, 9), 8..9, ""), ["tidy u"]);
        assert_eq!(pieces_after(&all(&["Mlk"]), &at("Mlk", 1, 2), 1..2, "il"), ["Milk"]);
        assert_eq!(pieces_after(&all(&["Milk"]), &at("his Milk", 0, 0), 0..0, "Oh "), ["Oh ", "Milk"]);
    }

    #[test]
    fn names_of_the_common_list() {
        for name in ["iTerm2", "Warp", "Termius", "Raycast", "Xcode", "Nova", "BBEdit", "Sequel Ace", "Postico", "Parallels Desktop", "Cyberduck", "Path Finder", "Total Commander", "Binance", "Coinbase", "Unstoppable", "UTM", "st", "Rio", "Black Box", "Contour", "cool-retro-term", "Wave", "waveterm", "Devin", "Postman", "GitKraken", "Stream Deck", "Karabiner-Elements", "Microsoft Store"] {
            assert_eq!(trust(&front(name, "/usr/bin/x")), Trust::Each, "{name}");
        }
        for name in ["st", "blackbox", "contour", "cool-retro-term", "waveterm", "wezterm-gui", "totalcmd64", "gnome-software"] {
            assert_eq!(trust(&front("Tool", &format!("/usr/bin/{name}"))), Trust::Each, "{name}");
        }
        // a frame that does not tell its app, whatever its title says, and Windows' settings in any language
        for (name, program) in [("Einstellungen", "ApplicationFrameHost.exe"), ("Calculator", "ApplicationFrameHost.exe"), ("Einstellungen", "SystemSettings.exe"), ("Einstellungen", "")] {
            let place = if program.is_empty() { String::new() } else { format!(r"C:\Windows\System32\{program}") };
            let m = Meets { front: front(name, &place), ..Default::default() };
            assert!(asks(&Action::new("key", "tab"), "press tab", &m).is_some(), "{name} {program}");
        }
    }

    #[test]
    fn browsers_of_the_common_list() {
        for name in ["Zen", "LibreWolf", "Tor Browser", "Comet", "DuckDuckGo", "Orion", "Vivaldi", "Opera", "Brave", "Arc", "Chromium", "Microsoft Edge", "Google Chrome", "Firefox", "Safari"] {
            assert!(browses(name, ""), "{name}");
        }
        assert_eq!(browses("Dia", "/usr/bin/dia"), !cfg!(target_os = "linux"), "a program for diagrams on Linux");
        assert_eq!(trust(&front("Dia", "/usr/bin/dia")), if cfg!(target_os = "linux") { Trust::Once } else { Trust::Each });
        assert!(browses("Web App", "/opt/google/chrome/chrome") && !browses("Archive Manager", "/usr/bin/file-roller"));
    }

    #[test]
    fn keys() {
        let free = |k: &str, browser, files, copied| free_key(k, browser, files, copied);
        for k in ["a", "return", "tab", "shift+tab", "ctrl+c", "ctrl+x", "ctrl+z", "ctrl+shift+z", "ctrl+a", "ctrl+f", "ctrl+n", "ctrl+w", "ctrl+b", "ctrl+left", "ctrl+shift+right", "ctrl++", "ctrl+1", "esc", "delete", "#", "del"] {
            assert!(free(k, false, false, false), "{k}");
        }
        for k in ["super+r", "super+a", "alt+tab", "alt+space", "alt+f2", "alt+f4", "alt+f", "ctrl+esc", "ctrl+shift+esc", "ctrl+alt+t", "ctrl+alt+delete", "ctrl+space", "f1", "f10", "shift+f10", "ctrl+o", "ctrl+s", "ctrl+shift+s", "ctrl+p", "ctrl+shift+p", "ctrl+v", "ctrl+shift+v", "shift+insert", "Shift+Ins", "ctrl+shift+insert", "alt+shift+insert", "insert", "ctrl+insert", "ctrl+l", "ctrl+r", "ctrl+shift+n x"] {
            assert!(!free(k, false, false, false) || parse_key(k).is_none(), "{k}");
        }
        assert!(["ctrl+v", "ctrl+shift+v", "shift+insert"].iter().all(|k| free(k, false, false, true)) && !free("insert", false, false, true));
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
        for k in ["+return", "super++r", "ctrl++v", "ctrl+", "+", "++", "", " ", "\n", "return\n", "super", "alt", "ctrl+shift", "hyper+n", "a+b", "ctrl+a+c", "f13"] {
            assert!(!readable_key(k), "{k:?}");
        }
    }

    #[test]
    fn addresses() {
        for host in ["localhost", "localhost.", "LOCALHOST", "a.localhost", "127.0.0.1", "127.9.8.7", "127.1", "127.0.1", "2130706433", "0x7f000001", "0x7f.1", "0177.0.0.1", "0.0.0.0", "0", "127.0.0.1.", "printer.local", "nas.lan", "router", "10.0.0.1", "10.1", "172.16.0.1", "172.31.9.9",
            "192.168.1.1", "192.168.257", "169.254.169.254", "100.100.1.1", "[::1]", "[::]", "[::ffff:127.0.0.1]", "[::ffff:7f00:1]", "[64:ff9b::a00:1]", "[fc00::1]", "[fd12::1]", "[fe80::1%25eth0]", "[x]", "%31%32%37.0.0.1", "１２７.0.0.1", "127。0。0。1", "loc\u{ad}alhost", "box.ts.net", "box.tail1.ts.net.", "198.18.0.1", "224.0.0.1", ""] {
            assert!(is_local(host), "{host}");
        }
        for host in ["example.org", "example.org.", "8.8.8.8", "172.32.0.1", "172.15.0.1", "192.169.1.1", "11.0.0.1", "100.128.0.1", "[2606:4700::1111]", "localhost.example.org", "1.2.3.4.example.org", "10.example.org"] {
            assert!(!is_local(host), "{host}");
        }
        for text in ["https://example.org/a?b=c", "HTTP://example.org", "example.org", "example.org/a", "example.org:8080/a", "cat pictures", "weather", "what is 127.0.0.1", "https://www.google.com/search?q=delete+a+file", "https://google.co.uk/?q=delete", "https://en.wikipedia.org/wiki/Delete", "https://example.org/notes.html?file=a.exe", "c++ or rust", "", "3.14"] {
            assert!(!leads(text, true), "{text}");
        }
        for text in ["/etc/passwd", "~", "~/.bashrc", "./a", "../a", "file:///etc/passwd", "FILE:a", "javascript:x()", " javascript:x()", "java\tscript:x()", "javascript: x()", "data:text/html,x", "view-source:https://a.org", "chrome://settings", "about:config", "vbscript:x", "ms-settings:x", "vscode://x", "ftp://a.org",
            r"C:\Windows", r"\\server\share", r"https:\\127.1", r"http://a.org\@127.1", "http://user@example.org", "google.com@127.1", "me@example.org/a", "https://example.org/setup.exe", "https://example.org/a/setup%2Eexe?x=1", "example.org/x.dmg", "https://example.org/%ff", "https://google.evil.example/delete", "https://script.google.com/delete", "http://127.1/x", "http://[::1]:80", "http://", "http:///127.1", "localhost", "localhost:3000", "localhost/x", "127.1", "192.168.1.1/admin", "router/admin", "0x7f000001", "\u{200b}javascript:x()"] {
            assert!(leads(text, true), "{text}");
        }
    }

    #[test]
    fn what_is_typed() {
        for (text, role, browser, out) in [("a\tb\nc", "TextArea", false, "a\tb\nc"), ("a\tb\r\nc", "TextArea", true, "a b\nc"), ("a\tb\nc", "TextField", false, "a b c"), ("ls\n", "", false, "ls "), ("a\u{2028}b", "ComboBox", true, "a b")] {
            assert_eq!(typed(text, role, browser), out, "{text:?} {role}");
        }
    }

    #[test]
    fn steps_that_ask_everywhere() {
        let editor = || front("Mousepad", "/usr/bin/mousepad");
        let chrome = || front("Google Chrome", "/opt/google/chrome/chrome");
        let text = Focus { role: "TextArea".into(), writing: true, ..Default::default() };
        let one = Focus { role: "TextField".into(), writing: true, ..Default::default() };
        let on = |role: &str, label: &str| Focus { role: role.into(), label: label.into(), ..Default::default() };
        let part = |part: Part| Target { part, ..Default::default() };
        let role = |role: &str, of: &Meets| Target { role: role.into(), ..of.target.clone() };
        let ask = |kind: &str, words: &str, m: Meets| {
            let step = if kind.starts_with("click") { format!("click “{words}”") } else { format!("{kind} {words}") };
            asks(&Action::new(kind, words), &step, &m).is_some()
        };
        let at = |front: Front, focus: &Focus| Meets { front, focus: focus.clone(), english: true, ..Default::default() };
        // the free apps are free
        assert!(!ask("type", "hello\nyou", at(editor(), &text)) && !ask("key", "ctrl+a", at(editor(), &text)) && !ask("click", "Bold", Meets { target: role("Button", &Meets::default()), ..at(editor(), &text) }) && ask("click", "Bold", at(editor(), &text)) && !ask("scroll", "down", at(editor(), &text)));
        for (path, asks) in [("Edit > Copy", false), ("Edit > Select All", false), ("Format > Font…", false), ("File > New", false), ("File > Open…", true), ("File > Save", true), ("File > Print…", true), ("Edit > Paste", true), ("Edit > Preferences", true), ("Tools > External Tools", true), ("Bearbeiten > Kopieren", true), ("Copy", true)] {
            assert_eq!(ask("menu", path, at(editor(), &text)), asks, "{path}");
        }
        assert!(!ask("menu", "Edit > Paste", Meets { own_copy: true, ..at(editor(), &text) }));
        for label in ["Open", "Save", "Print…", "Speichern", "Открыть", "حفظ", "Paste", "setup.exe"] {
            assert!(ask("click", label, Meets { target: role("Button", &Meets::default()), ..at(editor(), &text) }), "{label}");
        }
        assert!(ask("click", "Word Wrap", Meets { target: role("MenuItem", &Meets::default()), ..at(editor(), &text) }) && ask("key", "s", at(editor(), &on("MenuItem", "File"))));
        assert!(ask("key", "return", at(editor(), &on("Button", "Save"))) && !ask("key", "return", at(editor(), &on("Button", "Bold"))));
        assert!(ask("type", "a\tb", at(editor(), &one)) && !ask("type", "a\tb", at(editor(), &text)) && ask("type", "a\n", at(editor(), &Focus::default())));
        // a dialog, by itself or by its title
        assert!(ask("key", "down", at(Front { dialog: true, ..editor() }, &text)));
        for title in ["Open", "Open File", "Save As", "Print", "Datei öffnen", "Enregistrer sous", "Сохранение", "حفظ باسم"] {
            assert!(ask("key", "down", at(Front { window: title.into(), ..editor() }, &text)), "{title}");
        }
        assert!(!ask("key", "down", at(Front { window: "Open letter.txt - Mousepad".into(), ..editor() }, &text)));
        // what the task did not write
        let chosen = Meets { foreign: true, ..at(editor(), &text) };
        for (kind, words) in [("type", "x"), ("key", "x"), ("key", "delete"), ("key", "return"), ("key", "ctrl+x"), ("menu", "Edit > Cut"), ("menu", "Edit > Delete"), ("key", "tab")] {
            assert!(ask(kind, words, Meets { foreign: true, ..at(editor(), &text) }), "{kind} {words}");
        }
        assert!(!ask("key", "ctrl+c", Meets { foreign: true, ..at(editor(), &text) }) && !ask("key", "left", chosen) && !ask("type", "x", Meets { foreign: true, target: part(Part::Around), ..at(chrome(), &one) }));
        assert!(shows("b\n  c", "a b c d") && !shows("b d", "a b c d"));
        for (words, asks) in [("Edit > Transformations > Make Upper Case", true), ("Format > Font", true), ("Edit > Paste", true), ("Edit > Copy", false), ("Edit > Find", false), ("View > Zoom", false)] {
            assert_eq!(ask("menu", words, Meets { foreign: true, own_copy: true, ..at(editor(), &text) }), asks, "{words}");
        }
        assert!(ask("type", "x", Meets { menu: true, ..at(editor(), &text) }) && ask("type", "x", at(editor(), &on("Menu", ""))));
        // in an app that is asked about once Return can send; in a menu it chooses
        let chat = || front("Tool", "/usr/bin/tool");
        assert!(ask("key", "return", at(chat(), &text)) && ask("type", "a\nb", at(chat(), &text)) && !ask("type", "a", at(chat(), &text)) && !ask("key", "return", at(editor(), &text)));
        assert!(ask("key", "return", at(editor(), &on("Menu", ""))) && ask("key", "space", at(editor(), &on("MenuItem", "x"))) && !ask("key", "down", at(editor(), &on("Menu", ""))));
        // the app under the click counts, not the one in front
        assert_eq!(asks(&Action::new("click", ""), "click “x”", &Meets { other: Some("Terminal".into()), ..at(editor(), &text) }).unwrap(), "click “x” in Terminal");

        // the browser: its page is free, what is around it is not
        let page = |focus: &Focus| Meets { target: part(Part::Page("https://example.org/".into())), page_out: true, goal_out: true, ..at(chrome(), focus) };
        let around = |focus: &Focus| Meets { target: part(Part::Around), goal_out: true, ..at(chrome(), focus) };
        // whatever a control of the page is called
        for (role_, label) in [("Button", "Next"), ("StaticText", "a word"), ("CheckBox", "Dark"), ("Cell", "row"), ("", ""), ("PopUpButton", "Menu"), ("Image", "cat")] {
            assert!(ask("click", label, Meets { target: role(role_, &page(&text)), ..page(&text) }) && ask("key", "return", page(&on(role_, label))) && ask("key", "space", page(&on(role_, label))), "{role_}");
        }
        assert!(ask("key", "return", page(&one)) && ask("key", "return", page(&text)) && !ask("key", "return", Meets { target: Target { search: true, ..page(&one).target }, ..page(&one) }));
        for field in ["TextField", "TextArea", "ComboBox"] {
            assert!(!ask("click", "Name", Meets { target: role(field, &page(&text)), ..page(&text) }), "{field}");
        }
        let link = |to: &str, out| Meets { target: Target { role: "Link".into(), link: Some(to.into()), ..page(&text).target }, goal_out: out, ..page(&text) };
        assert!(!ask("click", "More", link("https://example.net/more", true)) && !ask("key", "return", Meets { focus: on("Link", "More"), ..link("https://example.net/more", true) }));
        for (to, out) in [("javascript:x()", true), ("", true), ("https://example.net/", false), ("http://127.1/", true), ("https://example.net/account/delete", true), ("https://example.net/setup.exe", true), ("https://script.google.com/delete", true), ("mailto:a@b.c", true), ("vscode://x", true)] {
            assert!(ask("click", "More", link(to, out)), "{to}");
        }
        assert!(ask("click", "x", Meets { page_out: false, ..link("https://example.net/", true) }), "a page at home");
        // keys outside a field
        let body = on("Document", "");
        for key in ["a", "space", "delete", "#", "ctrl+z", "enter", "ctrl+b"] {
            assert!(ask("key", key, page(&body)), "{key}");
        }
        for key in ["up", "down", "left", "pagedown", "home", "end", "esc", "tab", "shift+tab", "f5", "ctrl+r", "alt+left", "alt+right", "ctrl+tab", "ctrl+3", "ctrl+t", "ctrl+l"] {
            assert!(!ask("key", key, page(&body)), "{key}");
        }
        // in a page with a focus that nothing tells
        assert!(ask("key", "a", page(&Focus::default())) && ask("type", "a", page(&Focus::default())) && !ask("key", "down", page(&Focus::default())));
        assert!(ask("type", "a\nb", page(&text)) && !ask("type", "a b", page(&text)));
        // the site
        let change = |kind: &str, words: &str, m: &Meets| first_change(&Action::new(kind, words), m);
        for (kind, words) in [("type", "x"), ("key", "a"), ("key", "backspace"), ("key", "ctrl+x"), ("key", "return")] {
            assert_eq!(change(kind, words, &page(&one)).as_deref(), Some("example.org"), "{kind} {words}");
        }
        assert!(change("key", "ctrl+a", &page(&one)).is_none() && change("click", "", &page(&one)).is_none() && change("type", "x", &around(&one)).is_none() && change("type", "x", &at(editor(), &text)).is_none());
        assert!(change("type", "x", &Meets { target: Target { search: true, ..page(&one).target }, ..page(&one) }).is_none());
        assert_eq!((page(&text).place_and_site(), at(editor(), &text).place_and_site()), ("Google Chrome · example.org".into(), "Mousepad".into()));
        assert!(ask("click", "Open xdg-open", around(&text)) && ask("key", "return", around(&on("Button", "Open"))) && ask("click", "Back", around(&text)));
        assert!(!ask("click", "Address", Meets { target: role("TextField", &around(&text)), ..around(&text) }) && !ask("click", "Tab", Meets { target: role("RadioButton", &around(&text)), ..around(&text) }));
        assert!(ask("type", "javascript:x()\n", around(&one)), "no Return without a look at the value");
        for (value, asks) in [(Some("example.org"), false), (Some("cat pictures"), false), (Some("file:///etc"), true), (Some("https://example.org/account/delete"), true), (None, true)] {
            assert_eq!(ask("key", "return", Meets { value: value.map(Into::into), ..around(&one) }), asks, "{value:?}");
        }
        for address in ["chrome://downloads/", "chrome://flags", "about:config", "file:///home/o/a.html", "view-source:https://a.org", "devtools://x"] {
            assert!(ask("click", "x", Meets { target: part(Part::Page(address.into())), ..page(&text) }), "{address}");
        }
        // not known is not an empty tab
        for at in [Part::Page(String::new()), Part::Unknown] {
            for (kind, words) in [("click", "x"), ("key", "a"), ("key", "tab"), ("type", "x"), ("scroll", "down")] {
                assert!(ask(kind, words, Meets { target: part(at.clone()), ..page(&one) }), "{kind} {words} {at:?}");
            }
            assert!(!ask("key", "ctrl+l", Meets { target: part(at.clone()), ..page(&one) }) && !ask("key", "ctrl+t", Meets { target: part(at), ..page(&one) }));
        }
        for (kind, words) in [("type", "javascript"), ("key", "ctrl+a"), ("key", "backspace"), ("key", "left"), ("key", "ctrl+c")] {
            assert!(!ask(kind, words, around(&one)), "{kind} {words} in the address bar");
        }
        assert!(ask("key", "down", Meets { target: part(Part::Page("chrome://newtab/".into())), ..page(&text) }) && !ask("scroll", "down", page(&text)));

        // files, and everything that opens something
        let files = || front("Files", "/usr/bin/nautilus");
        assert!(ask("click", "holiday", at(files(), &text)) && ask("key", "return", at(files(), &text)) && !ask("key", "down", at(files(), &text)));
        assert!(ask("open_place", "Downloads", Meets::default()) && ask("open_url", "http://127.1/", Meets::default()) && !ask("open_url", "https://example.org", Meets { goal_out: true, ..Default::default() }) && ask("open_url", "https://example.org", Meets::default()));
        assert!(!ask("wait", "", Meets::default()) && !ask("key", "volume up", Meets::default()) && ask("scroll", "down", Meets::default()));
    }
}
