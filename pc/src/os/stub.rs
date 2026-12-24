//! A computer that does nothing but remember what it was told, so the rest can be tested on any system.
use super::*;
use std::sync::Mutex;

pub type Handle = ();
/// What was asked for, in order: "press ctrl+c", "type hello", "open_app Notepad".
pub static DID: Mutex<Vec<String>> = Mutex::new(vec![]);
/// What the front window shows; tests set it.
pub static SHOWS: Mutex<Option<(Front, Screen, Focus)>> = Mutex::new(None);
/// The window under every click, if it is not the front one; the text of the field with the keyboard, which gets what is typed;
/// how often the clipboard changed.
pub static UNDER: Mutex<Option<Front>> = Mutex::new(None);
pub static FIELD: Mutex<Option<String>> = Mutex::new(None);
/// What a browser tells about its page, look by look.
pub static PAGES: Mutex<Vec<Part>> = Mutex::new(vec![]);
pub static COPIES: Mutex<u64> = Mutex::new(0);
/// Where what is met leads; which field has the keyboard; what is selected.
pub static LINK: Mutex<Option<String>> = Mutex::new(None);
/// The frames around it, the inner ones first.
pub static FRAMES: Mutex<Vec<String>> = Mutex::new(vec![]);
pub static HOLDER: Mutex<u64> = Mutex::new(1);
pub static SELECTED: Mutex<Option<String>> = Mutex::new(Some(String::new()));
/// The whole paths in the menu bar; None: every one that is asked for.
pub static MENU: Mutex<Option<Vec<&str>>> = Mutex::new(None);
/// The words at every place.
pub static AT: Mutex<String> = Mutex::new(String::new());
/// The keyboard moves to another field with the first piece that is typed.
pub static JUMPS: Mutex<bool> = Mutex::new(false);
/// What is typed never comes into the field.
pub static SWALLOWS: Mutex<bool> = Mutex::new(false);

fn did(what: String) -> Result<String, String> {
    DID.lock().unwrap().push(what.clone());
    Ok(what)
}
fn shows() -> (Front, Screen, Focus) {
    SHOWS.lock().unwrap().clone().unwrap_or_default()
}

/// How many letters `type_text` should get at a time: between two pieces Vesper can be stopped.
pub fn piece() -> usize {
    16
}

/// Once at the start: scaling awareness, connections. The error is shown to the user.
pub fn start() -> Result<(), String> {
    Ok(())
}
/// false when clicks and keys cannot reach other apps; the text says what the user must allow, and where.
pub fn allowed() -> Result<(), String> {
    Ok(())
}
pub fn displays() -> Vec<Display> {
    vec![display()]
}
/// The one with the front window.
pub fn display() -> Display {
    Display { area: Rect::new(0.0, 0.0, 1440.0, 900.0), work: Rect::new(0.0, 0.0, 1440.0, 860.0), scale: 1.0 }
}
/// The same: here the window of the settings is called like its page.
pub fn front_page() -> Front {
    front()
}
pub fn front() -> Front {
    shows().0
}
/// Under 0.3 s for an ordinary window; what is not read by then is left out.
pub fn read_screen() -> Screen {
    shows().1
}
pub fn focus() -> Focus {
    shows().2
}
pub fn selected_text() -> String {
    String::new()
}
/// The text of the whole web page or document in front, also what is scrolled away. None if there is none. Up to 2 s.
pub fn page_text() -> Option<String> {
    None
}
/// None: links cannot be searched here. Some(vec): every link of the web page in front.
pub fn links() -> Option<Vec<Element>> {
    None
}
/// The address of the web page in front and whether it has finished loading, if the browser tells.
pub fn chromium_in_front() -> bool {
    false // only Linux asks
}
pub fn web_page() -> Option<(String, Option<bool>)> {
    None
}
/// The words on what is at this place, "" if unknown.
pub fn label_at(_x: f64, _y: f64) -> String {
    AT.lock().unwrap().clone()
}
/// The window that a click at this place reaches; a menu counts as the window it belongs to. None: nothing tells.
pub fn under(_x: f64, _y: f64) -> Option<Front> {
    Some(UNDER.lock().unwrap().clone().unwrap_or_else(front))
}
/// The page or not, of what has the keyboard, is clicked or lies at a place.
pub fn target(of: Spot) -> Target {
    let mut pages = PAGES.lock().unwrap();
    let next = |pages: &mut Vec<Part>| if pages.len() > 1 { pages.remove(0) } else { pages.first().cloned().unwrap_or_default() };
    let (label, role) = match of {
        Spot::On(e) => (e.label.clone(), e.role.clone()),
        Spot::At(..) => {
            let label = AT.lock().unwrap().clone();
            let role = if label.is_empty() { String::new() } else { shows().1.elements[0].role.clone() };
            (label, role)
        }
        Spot::Keyboard => (focus().label, focus().role),
    };
    // each look takes the next one, the last one stays
    let page = next(&mut pages);
    let (part, frames) = match page {
        _ if label.starts_with("Address") => (Part::Around, vec![]),
        Part::Page(address) => part_of_pages(&FRAMES.lock().unwrap().iter().cloned().chain([address]).collect::<Vec<_>>()),
        part => (part, vec![]),
    };
    Target { part, role, link: LINK.lock().unwrap().clone(), search: label == "Search the site", frames }
}
/// The very field that has the keyboard, to be compared later. None: nothing tells.
pub type Holder = u64;
pub fn holder() -> Option<Holder> {
    Some(*HOLDER.lock().unwrap()).filter(|h| *h != 0)
}
/// Whether the keyboard is in this field. None: nothing tells.
pub fn holds(h: &Holder) -> Option<bool> {
    holder().map(|now| now == *h)
}
/// Its text and what is selected in it: the last such words, or words that are only there while they are selected.
pub fn writing() -> Option<Written> {
    let (all, selected) = (field()?, selection()?);
    Some(match all.rfind(&selected) {
        Some(at) => Written::new(&all[..at], &selected, &all[at + selected.len()..]),
        None => Written::new(&all, &selected, ""),
    })
}
/// Every window, also those that are not seen.
pub fn windows() -> Option<Vec<u64>> {
    WINDOWS.lock().unwrap().clone()
}
pub static WINDOWS: Mutex<Option<Vec<u64>>> = Mutex::new(Some(vec![]));
pub type Tab = u64;
pub static TABS: Mutex<Option<(Vec<Tab>, usize)>> = Mutex::new(None);
/// The app does not answer.
pub static SILENT: Mutex<bool> = Mutex::new(false);
/// None: too many parts to tell, or the app does not answer.
pub fn tabs() -> Option<Tabs> {
    if *SILENT.lock().unwrap() {
        return None;
    }
    Some(TABS.lock().unwrap().clone().map_or_else(Tabs::default, |(all, front)| Tabs { all, front: Some(front) }))
}
pub fn among(tab: &Tab, all: &[Tab]) -> Option<bool> {
    Some(all.contains(tab))
}
/// What is selected where the keyboard is; None if that cannot be told.
pub fn selection() -> Option<String> {
    SELECTED.lock().unwrap().clone()
}
/// The whole text of the field that has the keyboard, never of one for a password.
pub fn field() -> Option<String> {
    FIELD.lock().unwrap().clone()
}
/// A number that is another one after every change of the clipboard. None: nothing tells.
pub fn copies() -> Option<u64> {
    Some(*COPIES.lock().unwrap())
}
/// Where the program of an installed app is, "" if that is not plain.
pub fn opens_program(app: &App) -> String {
    format!("/usr/bin/{}", app.id.to_lowercase().replace(' ', "-"))
}
/// Through accessibility if the control offers that, else a real click in its middle. Scrolls it into view first.
pub fn click(e: &Element) -> Result<String, String> {
    did(format!("click {}", e.label))
}
pub fn click_at(x: f64, y: f64) -> Result<String, String> {
    did(format!("click_at {x},{y}"))
}
/// Any Unicode text into what has the keyboard; line breaks are Return only in a field with several lines.
pub fn type_text(text: &str) -> Result<String, String> {
    reaches(|| front().id)?;
    if let Some(field) = FIELD.lock().unwrap().as_mut().filter(|_| !*SWALLOWS.lock().unwrap()) {
        field.push_str(text);
    }
    if *JUMPS.lock().unwrap() {
        *HOLDER.lock().unwrap() += 1;
    }
    did(format!("type {text}"))
}
/// "ctrl+shift+t", "return", "volumeup", "mute": the names in the rules. Unknown ones are an error that names them.
pub fn press(keys: &str) -> Result<String, String> {
    reaches(|| front().id)?;
    if keys == "ctrl+c" {
        *COPIES.lock().unwrap() += 1;
    }
    did(format!("press {keys}"))
}
/// One screenful of the front window.
pub fn scroll(down: bool) -> Result<String, String> {
    did(format!("scroll {}", if down { "down" } else { "up" }))
}
/// Every app a person could start, once per name. Kept in memory after the first call.
pub fn apps() -> Vec<App> {
    ["Notepad", "Calculator", "Google Chrome", "Terminal", "Tool"].map(|n| App { name: n.into(), id: n.into() }).to_vec()
}
/// Names of the apps that have a window open.
pub fn open_apps() -> Vec<String> {
    OPEN_APPS.lock().unwrap().clone()
}
pub static OPENS: Mutex<u8> = Mutex::new(0);
pub static OPEN_APPS: Mutex<Vec<String>> = Mutex::new(vec![]);
/// Brings its window to the front, or starts it. Returns when it has the keyboard, after 8 s at the latest.
pub fn open_app(app: &App) -> Result<String, String> {
    did(format!("open_app {}", app.name))?;
    // 1: its window comes, 2: the same, but it is not among the open apps
    let opens = *OPENS.lock().unwrap();
    if opens > 0 {
        SHOWS.lock().unwrap().as_mut().unwrap().0 = Front { id: 50, app: app.name.clone(), program: opens_program(app), ..front() };
    }
    if opens == 1 {
        OPEN_APPS.lock().unwrap().push(app.name.clone());
    }
    // this one tells nobody that it has a window, as some do on Linux
    Ok(if app.name == "Calculator" { "started Calculator, but I can't see whether it is in front".into() } else { format!("opened {}", app.name) })
}
/// Only http and https.
pub fn open_url(url: &str) -> Result<String, String> {
    did(format!("open_url {url}"))
}
/// The program of the browser that opens links, if it can be started with an address.
pub static BROWSER: Mutex<Option<&str>> = Mutex::new(Some("/usr/bin/firefox"));
pub fn browser_for_links() -> Option<String> {
    BROWSER.lock().unwrap().map(Into::into)
}
/// In this browser and no other.
pub fn open_url_in(program: &str, url: &str) -> Result<String, String> {
    did(format!("open_url {url} in {program}"))
}
/// A menu is open that has not taken the keyboard. None: nothing tells.
pub fn menu_open() -> Option<bool> {
    let mut open = OPEN_MENU.lock().unwrap();
    let now = *open;
    if std::mem::take(&mut *LATE.lock().unwrap()) {
        *open = Some(true);
    }
    now
}
/// The menu comes only after the next look.
pub static LATE: Mutex<bool> = Mutex::new(false);
pub static OPEN_MENU: Mutex<Option<bool>> = Mutex::new(Some(false));
/// "Downloads", "Documents", "Desktop", "Home", "Applications", or a settings page such as "Wi-Fi settings".
/// None: no such place.
pub fn open_place(name: &str) -> Option<Result<String, String>> {
    ["downloads", "documents", "desktop", "home"].contains(&name.to_lowercase().as_str()).then(|| did(format!("open_place {name}")))
}
/// left, right, top, bottom, maximize, center, bigger, smaller, fullscreen, exit fullscreen, minimize.
pub fn window(how: &str) -> Result<String, String> {
    did(format!("window {how}"))
}
/// "Format > Font…": an item of the menu bar of the front app. The error lists the names that exist.
pub fn menu(path: &str, how: Menu) -> Result<String, String> {
    ENGLISH_BAR.store(true, std::sync::atomic::Ordering::SeqCst);
    let Some(all) = MENU.lock().unwrap().clone() else { return how.ends(path, path).unwrap_or_else(|| did(format!("menu {path}"))) };
    let mut level: Vec<Vec<String>> = all.iter().map(|p| p.split(" > ").map(String::from).collect()).collect();
    let mut way = MenuPath::new(how);
    for (n, name) in path.split('>').map(str::trim).enumerate() {
        let mut titles: Vec<String> = level.iter().filter_map(|p| p.get(n).cloned()).collect();
        titles.dedup(); // items of the same menu
        let title = titles[way.take(name, &titles)?].clone();
        level.retain(|p| p.get(n) == Some(&title));
    }
    let inside: Vec<String> = level.iter().filter_map(|p| p.get(way.taken.len()).cloned()).collect();
    if !inside.is_empty() {
        return Err(way.is_menu(&inside));
    }
    let shown = way.shown();
    how.ends(&shown, path).unwrap_or_else(|| did(format!("menu {shown}")))
}
/// JPEG of one display without Vesper's own windows, scaled so that one pixel is one point.
pub fn screenshot(_of: &Display) -> Option<Vec<u8>> {
    None
}
/// ", battery 80 %, charging" or "".
pub fn battery() -> String {
    String::new()
}
/// The system asks for a password or a permission: Vesper keeps its hands still.
pub fn system_prompt_open() -> bool {
    false
}
/// The front app keeps passwords (a password manager): its words are not given to the speech recogniser.
pub fn secrets_in_front() -> bool {
    front().app == "KeePass"
}
pub fn pointer() -> (f64, f64) {
    (0.0, 0.0)
}
/// Starts with the computer, or not.
pub fn start_at_login(_on: bool) -> Result<(), String> {
    Ok(())
}
/// The language the computer speaks, "de-DE" or "de_DE.UTF-8".
pub fn language() -> String {
    "en".into()
}
/// Where settings, the speech model and the log are kept; made if missing, readable only by the user.
pub fn data_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("vesper-test");
    let _ = std::fs::create_dir_all(&dir);
    dir
}
