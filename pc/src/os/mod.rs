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
    /// where its program is, "" if the system does not tell
    pub program: String,
    /// a dialog, for a file or anything else
    pub dialog: bool,
}

pub const ANOTHER_WINDOW: &str = "Another window came to the front";
thread_local!(static ONLY: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
/// While this lives, the keys of this thread reach only this window: the systems wait for the keyboard, and another window can
/// come meanwhile.
pub struct Only;
impl Only {
    pub fn to(id: u64) -> Only {
        ONLY.set(id);
        Only
    }
}
impl Drop for Only {
    fn drop(&mut self) {
        ONLY.set(0);
    }
}
/// Asked right before keys are sent, with the window in front.
pub fn reaches(id: impl FnOnce() -> u64) -> Result<(), String> {
    if ONLY.get() == 0 || ONLY.get() == id() { Ok(()) } else { Err(ANOTHER_WINDOW.into()) }
}

/// Where in a browser something is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Part {
    /// nothing tells
    #[default]
    Unknown,
    /// the browser's own controls, such as the address bar
    Around,
    /// in the page with this address, "" if it cannot be read
    Page(String),
}

/// What a step in a browser lands on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub part: Part,
    /// of the control itself, as in `Screen::text`
    pub role: String,
    /// where it leads if it is a link, or in one and in no button; "" if the link does not tell
    pub link: Option<String>,
    /// a field that says it is for a search
    pub search: bool,
    /// the pages of the frames it lies in, the outer ones first, "" for one that cannot be read
    pub frames: Vec<String>,
}
/// What a page writes into an address itself is of no site.
pub const NOBODY: &str = "data:";
/// Whose an address is: what a page keeps in the browser is of the site named behind "blob:".
fn site_address(address: &str) -> String {
    let low = address.to_lowercase();
    match low.strip_prefix("blob:") {
        Some(rest) if rest.starts_with("http") => address[5..].into(),
        Some(_) => NOBODY.into(),
        None => address.into(),
    }
}
/// From the addresses of the pages around something, the inner one first: the outermost counts, a page can hold others. Then
/// those of the frames in it, the outer ones first; an empty frame is written by what is around it.
/// Vivaldi draws its own window as a page, which is none.
pub fn part_of_pages(pages: &[String]) -> (Part, Vec<String>) {
    let mut pages = pages.iter().filter(|p| !p.starts_with("chrome-extension://mpognobbkildjkofajifpdfhcoklimli/")).map(|p| site_address(p)).rev();
    let part = pages.next().map_or(Part::Around, Part::Page);
    let empty = |p: &String| ["about:blank", "about:srcdoc"].iter().any(|e| p.to_lowercase().starts_with(e));
    (part, pages.filter(|p| !empty(p)).collect())
}

/// The addresses of a name, none after a second. Tests look nothing up: "private.…" is at home, "silent.…" never answers.
pub fn addresses(host: &str) -> Vec<std::net::IpAddr> {
    #[cfg(test)]
    match host.split('.').next() {
        Some("private") => return vec![[10, 0, 0, 1].into()],
        Some("mixed") => return vec![[8, 8, 8, 8].into(), [127, 0, 0, 1].into()],
        Some("silent") => return vec![],
        Some("localhost") => {}
        _ => return vec![[8, 8, 8, 8].into()],
    }
    let (found, answer) = std::sync::mpsc::channel();
    let host = host.to_owned();
    std::thread::spawn(move || {
        let all = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), 443));
        let _ = found.send(all.map(|all| all.map(|a| a.ip()).collect()).unwrap_or_default());
    });
    answer.recv_timeout(std::time::Duration::from_secs(1)).unwrap_or_default()
}
/// Whether an address belongs to this computer: to reach its own one it starts from the same. Nothing is sent.
pub fn is_own(ip: std::net::IpAddr) -> bool {
    let any: std::net::IpAddr = if ip.is_ipv4() { [0, 0, 0, 0].into() } else { [0u16; 8].into() };
    let line = std::net::UdpSocket::bind((any, 0)).and_then(|s| s.connect((ip, 443)).and_then(|()| s.local_addr()));
    line.is_ok_and(|from| from.ip() == ip)
}

/// A place that a step reaches, for `target`.
#[derive(Clone, Copy)]
pub enum Spot<'a> {
    On(&'a Element),
    At(f64, f64),
    Keyboard,
}

/// The text of the field with the keyboard, and which of its letters are selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub text: Vec<char>,
    pub from: usize,
    pub to: usize,
}
impl Written {
    fn new(before: &str, selected: &str, after: &str) -> Written {
        // the systems and the apps write line breaks and spaces in their own ways
        let plain = |s: &str| s.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n").replace('\u{a0}', " ").chars().collect::<Vec<_>>();
        let (a, b, c) = (plain(before), plain(selected), plain(after));
        Written { from: a.len(), to: a.len() + b.len(), text: [a, b, c].concat() }
    }
}
/// The tabs of the front window that lie in no page. `front`: the one that shows, if one is plainly it.
#[derive(Clone, Default)]
pub struct Tabs {
    pub all: Vec<Tab>,
    pub front: Option<usize>,
}
/// Whether the keyboard is still in this very field.
pub fn still_holds(h: &Holder) -> bool {
    holds(h) == Some(true)
}

/// What to do with a menu item: the owner's steps choose it. For an agent it is found first, which gives the path in the app's
/// own words, and after they were judged only an item with exactly this path is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Menu {
    Choose,
    Find,
    Exactly,
}
impl Menu {
    /// Before the item with the path `shown` is pressed: Some if it is not to be.
    fn ends(self, shown: &str, asked: &str) -> Option<Result<String, String>> {
        match self {
            Menu::Find => Some(Ok(shown.into())),
            Menu::Exactly if shown != asked => Some(Err(format!("the menu changed, it is “{shown}” now"))),
            _ => None,
        }
    }
}
/// Which of these menu names is meant: the same name without its dots, else the only one that begins with it.
fn best_menu(name: &str, titles: &[String]) -> Option<usize> {
    let plain = |s: &str| crate::run::one_line(s).to_lowercase().replace(['.', '…', '“', '”', '"'], "").trim().to_owned();
    let want = plain(name);
    if want.is_empty() {
        return None;
    }
    let have: Vec<String> = titles.iter().map(|t| plain(t)).collect();
    let near: Vec<usize> = (0..have.len()).filter(|i| have[*i].starts_with(&want)).collect();
    have.iter().position(|h| *h == want).or_else(|| (near.len() == 1).then(|| near[0]))
}

/// The same name, whatever its capital letters and with or without the dots at its end.
fn same_name(a: &str, b: &str) -> bool {
    let whole = |s: &str| {
        let s = crate::run::one_line(s).trim().to_lowercase();
        s.strip_suffix('…').or_else(|| s.strip_suffix("...")).unwrap_or(&s).trim_end().to_owned()
    };
    whole(a) == whole(b)
}
/// Menus that list the user's own pages, windows, files or contacts: their names stay on this computer.
fn private(path: &[String]) -> bool {
    let lists = ["History", "Bookmarks", "Window", "Recent", "Open Recent", "Share", "Profiles", "Favorites", "Revert To", "Go", "Tab", "Reading List", "Develop"];
    path.iter().any(|name| lists.iter().any(|l| name.starts_with(l)))
}
/// A name as menus list the last files by: with an ending, a folder or a number in front.
fn like_a_file(name: &str) -> bool {
    static FILE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"[/\\]|\.\w|^[&_\s]*\p{N}+[^\p{L}\p{N}]").expect("a fixed pattern"));
    FILE.is_match(name)
}
fn names_of(titles: &[String]) -> String {
    titles.iter().filter(|t| !t.is_empty()).take(40).cloned().collect::<Vec<_>>().join(", ")
}
/// The menu bar in which an item was last found is proven English: "File" and "Edit" are words of other languages, too.
pub static ENGLISH_BAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The way down from the menu bar, by the titles that the app gives.
pub struct MenuPath {
    how: Menu,
    english: bool,
    taken: Vec<String>,
}
impl MenuPath {
    pub fn new(how: Menu) -> MenuPath {
        ENGLISH_BAR.store(false, std::sync::atomic::Ordering::SeqCst); // only a bar seen in this lookup proves anything
        MenuPath { how, english: false, taken: vec![] }
    }
    /// Whether the names in the menu are neither listed nor found by their beginning. For an agent only those known as harmless
    /// are, by their English titles: nothing tells the private ones in another language.
    fn hides(&self) -> bool {
        let harmless = || ["File", "Edit", "View", "Format", "Insert", "Tools", "Help"].contains(&self.taken[0].as_str());
        private(&self.taken) || (self.how != Menu::Choose && !self.taken.is_empty() && !(self.english && harmless()))
    }
    /// The titles that an error may list and a beginning may find; "" for the others, also for the last files right in the File menu.
    fn open_names(&self, titles: &[String]) -> Vec<String> {
        let files = self.how != Menu::Choose && self.taken.first().is_some_and(|t| t == "File");
        titles.iter().map(|t| if self.hides() || (files && like_a_file(t)) { String::new() } else { t.clone() }).collect()
    }
    /// The item in the menu with these titles.
    fn take(&mut self, name: &str, titles: &[String]) -> Result<usize, String> {
        if self.taken.is_empty() {
            let has = |names: &[&str]| titles.iter().any(|t| names.contains(&t.as_str()));
            ENGLISH_BAR.store(has(&["View", "Window"]), std::sync::atomic::Ordering::SeqCst);
            self.english = has(&["Edit"]) && has(&["View", "Window", "Help"]); // "File" is Italian as well, "Edit" Indonesian
        }
        let names = self.open_names(titles);
        let found = if self.how == Menu::Choose { best_menu(name, titles) } else { best_menu(name, &names) }.or_else(|| {
            let mut same = (0..titles.len()).filter(|i| same_name(&titles[*i], name));
            same.next().filter(|_| same.next().is_none())
        });
        let i = found.ok_or_else(|| {
            let place = if self.taken.is_empty() { "the menu bar".into() } else { self.shown() };
            let there = if self.hides() { String::new() } else { format!("; there is: {}", names_of(&names)) };
            format!("no “{name}” in {place}{there}")
        })?;
        self.taken.push(titles[i].clone());
        Ok(i)
    }
    fn shown(&self) -> String {
        self.taken.join(" > ")
    }
    fn is_menu(&self, titles: &[String]) -> String {
        let with = if self.hides() { String::new() } else { format!(" with: {}", names_of(&self.open_names(titles))) };
        format!("“{}” is a menu{with}", self.shown())
    }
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
