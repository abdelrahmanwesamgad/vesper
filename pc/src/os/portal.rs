//! Wayland lets no program press keys or move the mouse on its own. The desktop does it for a program the user allowed
//! to (xdg-desktop-portal, "remote desktop"): it asks once, and a token in the data folder keeps the yes.
use super::clip::{self, Clip};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const CAST: &str = "org.freedesktop.portal.ScreenCast";
const CLIPBOARD: &str = "org.freedesktop.portal.Clipboard";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
/// The kinds under which apps ask for a text.
const TEXT: [&str; 3] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

const NO_KEYS: &str = "I may not use the keyboard and the mouse yet: your desktop's question has a switch “Allow Remote Interaction”, turn it on before you press “Share”. Ask me again and the question comes back.";
const REFUSED: &str = "I may not use the keyboard and the mouse: your desktop asked, and the answer was no. Ask me again and it will ask once more.";
pub const KEPT: &str = "I typed nothing: that needs the clipboard, and what is on it cannot be saved. Copy something else first.";
const ENDED: &str = "Your desktop took the keyboard and the mouse away from me. Ask me again to give them back.";

type Options = HashMap<&'static str, Value<'static>>;
type Answer = HashMap<String, OwnedValue>;

/// The permission, as long as it lasts.
pub struct Door {
    conn: zbus::Connection,
    session: OwnedObjectPath,
    /// None if the desktop does not share it
    board: Option<Arc<Board>>,
    /// They end with it, and with the connection the desktop lets go of keys that are still down.
    _tasks: tokio::task::JoinSet<()>,
}

/// The monitor the user shared: its number, and its place and size in the units the mouse is moved in.
#[derive(Clone, Copy)]
pub struct Monitor {
    stream: u32,
    at: (i32, i32),
    size: (i32, i32),
}

impl Monitor {
    /// The X server may count in finer units, the same for all monitors.
    pub fn is(&self, area: &super::Rect) -> bool {
        let fine = area.w / self.size.0 as f64;
        (self.at.0 as f64 * fine - area.x).abs() < 2.0 && (self.at.1 as f64 * fine - area.y).abs() < 2.0
    }
}

type Named = (String, String, String, String);
type About = HashMap<String, OwnedValue>;
/// A monitor with its modes: name, width, height, ...
type Modes = (Named, Vec<(String, i32, i32, f64, f64, Vec<f64>, About)>, About);
/// Where monitors are: x, y, enlargement, how it is turned, ...
type Placed = (i32, i32, f64, u32, bool, Vec<Named>, About);

/// GNOME moves the mouse in the pixels of a monitor, whatever it says about its size. None on other desktops.
async fn pixels(conn: &zbus::Connection, at: (i32, i32)) -> Option<(i32, i32)> {
    let name = "org.gnome.Mutter.DisplayConfig";
    let state = conn.call_method(Some(name), "/org/gnome/Mutter/DisplayConfig", Some(name), "GetCurrentState", &()).await.ok()?;
    let (_, monitors, placed, _): (u32, Vec<Modes>, Vec<Placed>, About) = state.body().deserialize().ok()?;
    let here = placed.iter().find(|p| (p.0, p.1) == at)?;
    let modes = &monitors.iter().find(|m| Some(&m.0) == here.5.first())?.1;
    let (_, w, h, ..) = *modes.iter().find(|m| m.6.contains_key("is-current"))?;
    Some(if here.3 % 2 == 1 { (h, w) } else { (w, h) })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// what it writes: the desktop looks for it in the layout that is on
    Sym(u32),
    /// where it is, as the kernel counts the keys
    Place(u32),
}

/// What lies on a clipboard: the same thing in several kinds.
pub type Content = HashMap<String, Arc<[u8]>>;

/// The clipboard, for letters that the keyboard does not have.
#[derive(Default)]
struct Board {
    /// what Vesper has put there
    ours: Mutex<Content>,
    /// what was there before Vesper started to type, and the number of the last piece that went in
    before: Mutex<(Option<Content>, u32)>,
    /// the kinds that another app has put there
    theirs: Mutex<Vec<String>>,
    /// that is on its way back, and the desktop copies it
    returning: AtomicBool,
    /// how often an app has fetched ours
    fetched: AtomicU32,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// GNOME hands out pipes that do not wait: a read before the app has answered would be an error, and what the user has copied lost.
pub fn waiting(pipe: zbus::zvariant::OwnedFd) -> std::fs::File {
    let pipe = std::os::fd::OwnedFd::from(pipe);
    let _ = rustix::io::ioctl_fionbio(&pipe, false);
    pipe.into()
}

/// What an app hands over within a second, up to 50 MB. The pipe is closed in any case: while it is open, the next read is
/// an error for GNOME, over which its portal (up to 49) crashes and takes every permission with it.
fn read_all(mut from: std::fs::File) -> Option<Vec<u8>> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let (until, mut content, mut piece) = (Instant::now() + Duration::from_secs(1), vec![], [0; 1 << 16]);
    while content.len() < 50_000_000 {
        let left = until.checked_duration_since(Instant::now())?;
        let left = Timespec { tv_sec: left.as_secs() as _, tv_nsec: left.subsec_nanos() as _ };
        if poll(&mut [PollFd::new(&from, PollFlags::IN)], Some(&left)).is_ok_and(|n| n > 0) {
            match std::io::Read::read(&mut from, &mut piece).ok()? {
                0 => return Some(content),
                n => content.extend_from_slice(&piece[..n]),
            }
        }
    }
    None
}

/// Answers the apps that paste, as long as the permission lasts.
async fn serve(conn: zbus::Connection, session: OwnedObjectPath, board: Arc<Board>, mut signals: zbus::proxy::SignalStream<'static>) {
    while let Some(message) = signals.next().await {
        match message.header().member().map(|m| m.as_str()) {
            Some("SelectionOwnerChanged") => {
                let Ok((_, mut about)) = message.body().deserialize::<(OwnedObjectPath, Answer)>() else { continue };
                if about.remove("session_is_owner").and_then(|o| bool::try_from(o).ok()) != Some(true) {
                    // it is another app's now, or somebody has emptied it: what was there before must not come back
                    lock(&board.ours).clear();
                    lock(&board.before).0 = None;
                    let kinds = about.remove("mime_types").map(|k| k.try_clone().ok().and_then(|k| k.try_into().ok()).or_else(|| <(Vec<String>,)>::try_from(k).ok().map(|k| k.0)));
                    *lock(&board.theirs) = kinds.flatten().unwrap_or_default();
                }
            }
            Some("SelectionTransfer") => {
                let Ok((_, kind, serial)) = message.body().deserialize::<(OwnedObjectPath, String, u32)>() else { continue };
                let content = lock(&board.ours).get(&kind).cloned();
                let (conn, session, board) = (conn.clone(), session.clone(), board.clone());
                // on its own: an app that does not read to the end must not hold up the others
                tokio::spawn(async move {
                    let to = conn.call_method(Some(NAME), PATH, Some(CLIPBOARD), "SelectionWrite", &(&session, serial)).await;
                    let to = to.ok().and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedFd>().ok());
                    let mut done = false;
                    if let (Some(content), Some(to)) = (content, to) {
                        let mut to = waiting(to);
                        done = tokio::task::spawn_blocking(move || std::io::Write::write_all(&mut to, &content).is_ok()).await.unwrap_or(false);
                    }
                    let _ = conn.call_method(Some(NAME), PATH, Some(CLIPBOARD), "SelectionWriteDone", &(&session, serial, done)).await;
                    board.fetched.fetch_add(done as u32, Ordering::SeqCst);
                });
            }
            _ => {}
        }
    }
}

enum State {
    Closed,
    Asking(Instant),
    Open(Arc<Door>),
    /// With what to tell the user.
    Refused(Instant, String),
}

static STATE: Mutex<State> = Mutex::new(State::Closed);
static CHANGED: Condvar = Condvar::new();

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}
fn set(new: State) {
    *state() = new;
    CHANGED.notify_all();
}

/// Sends a request that the user may have to answer in a dialog. REFUSED: the answer was no.
async fn request<B: serde::Serialize + DynamicType>(conn: &zbus::Connection, interface: &str, method: &str, mut options: Options, body: impl FnOnce(Options) -> B) -> Result<Answer, String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let failed = |e: zbus::Error| format!("{method}: {e}");
    let token = format!("vesper{}", COUNT.fetch_add(1, Ordering::Relaxed));
    let me = conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let request = zbus::Proxy::new(conn, NAME, format!("{PATH}/request/{me}/{token}"), "org.freedesktop.portal.Request").await.map_err(failed)?;
    let mut answers = request.receive_signal("Response").await.map_err(failed)?;
    options.insert("handle_token", token.into());
    conn.call_method(Some(NAME), PATH, Some(interface), method, &body(options)).await.map_err(failed)?;
    let message = answers.next().await.ok_or_else(|| format!("{method}: no answer"))?;
    match message.body().deserialize().map_err(failed)? {
        (0u32, answer) => Ok(answer),
        (1, _) => Err(REFUSED.into()),
        (code, _) => Err(format!("{method}: {code}")),
    }
}

async fn create(conn: &zbus::Connection, interface: &str) -> Result<OwnedObjectPath, String> {
    let mut made = request(conn, interface, "CreateSession", Options::from([("session_handle_token", "vesper".into())]), |o| (o,)).await?;
    let session = made.remove("session_handle").and_then(|s| String::try_from(s).ok()).and_then(|s| OwnedObjectPath::try_from(s).ok());
    session.ok_or_else(|| "CreateSession: no session".into())
}

/// `token`: the permission from last time; with an empty one the desktop asks.
async fn open(token: &str) -> Result<Door, String> {
    let conn = zbus::Connection::session().await.map_err(|e| e.to_string())?;
    let session = create(&conn, REMOTE).await?;
    // 3: the keyboard and the mouse, 2: until the user takes it back
    let mut wanted = Options::from([("types", 3u32.into()), ("persist_mode", 2u32.into())]);
    if !token.is_empty() {
        wanted.insert("restore_token", token.to_owned().into());
    }
    request(&conn, REMOTE, "SelectDevices", wanted, |o| (&session, o)).await?;
    // the mouse can only be put at a place of a monitor that is shared
    request(&conn, CAST, "SelectSources", Options::from([("types", 1u32.into())]), |o| (&session, o)).await?;
    let signals = async {
        conn.call_method(Some(NAME), PATH, Some(CLIPBOARD), "RequestClipboard", &(&session, Options::new())).await.ok()?;
        zbus::Proxy::new(&conn, NAME, PATH, CLIPBOARD).await.ok()?.receive_all_signals().await.ok()
    }
    .await;
    let mut got = request(&conn, REMOTE, "Start", Options::new(), |o| (&session, "", o)).await?;
    let devices = got.remove("devices").and_then(|d| u32::try_from(d).ok()).unwrap_or(0);
    // each token works once, and one without the keyboard would keep the desktop from ever asking again
    let token = got.remove("restore_token").and_then(|t| String::try_from(t).ok()).filter(|_| devices & 1 != 0);
    let _ = crate::settings::write_private(&kept(), &token.unwrap_or_default());
    if devices & 1 == 0 {
        return Err(NO_KEYS.into());
    }
    let streams: Vec<(u32, Answer)> = got.remove("streams").and_then(|s| s.try_into().ok()).unwrap_or_default();
    *lock(&SHARED) = streams.into_iter().next().filter(|_| devices & 2 != 0).and_then(|(stream, mut about)| {
        let at = about.remove("position").and_then(|p| p.try_into().ok()).unwrap_or_default();
        Some(Monitor { stream, at, size: about.remove("size")?.try_into().ok()? })
    });
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(watch(conn.clone(), session.clone()));
    let shared = got.remove("clipboard_enabled").and_then(|b| bool::try_from(b).ok()).unwrap_or(false);
    let board = signals.filter(|_| shared).map(|signals| {
        let board = Arc::new(Board::default());
        if super::kde() {
            *lock(&board.theirs) = vec![String::new()]; // it does not tell what is there already
        }
        tasks.spawn(serve(conn.clone(), session.clone(), board.clone(), signals));
        board
    });
    let door = Door { conn, session, board, _tasks: tasks };
    if super::gnome() {
        door.free_shift().await;
    }
    Ok(door)
}

/// The permission from last time. In a file of its own: "vesper do" uses it up and leaves a new one while the app runs.
fn kept() -> std::path::PathBuf {
    super::data_dir().join("permission")
}
pub fn token() -> String {
    std::fs::read_to_string(kept()).unwrap_or_default()
}

/// The desktop ends the permission when the user stops it in the top bar, and when the screen is locked.
async fn watch(conn: zbus::Connection, session: OwnedObjectPath) {
    let Ok(about) = zbus::Proxy::new(&conn, NAME, session.clone(), "org.freedesktop.portal.Session").await else { return };
    let Ok(mut closed) = about.receive_signal("Closed").await else { return };
    if closed.next().await.is_some() && matches!(&*state(), State::Open(d) if d.session == session) {
        crate::run::log("the desktop ended the permission for the keyboard and the mouse");
        ended();
    }
}

/// Not opened again at once: the command that runs must not take back what the user has just taken away.
fn ended() {
    set(State::Refused(Instant::now(), ENDED.into()));
}

static SHARED: Mutex<Option<Monitor>> = Mutex::new(None);

/// The monitor that Vesper may use the mouse on, or was the last one.
pub fn monitor() -> Option<Monitor> {
    *lock(&SHARED)
}

/// Asks for the permission in the background unless it is there; the dialog comes only the first time.
pub fn begin() {
    let mut now = state();
    if matches!(*now, State::Asking(_) | State::Open(_)) {
        return;
    }
    *now = State::Asking(Instant::now());
    drop(now);
    let Some(bus) = super::bus() else { return set(State::Closed) };
    bus.rt.spawn(async {
        let ask = async {
            let mut tries = 0;
            loop {
                let token = token();
                match open(&token).await {
                    // for some seconds after the lock screen the desktop takes no sessions
                    Err(why) if why.starts_with("CreateSession") => {
                        tries += 1;
                        if tries == 9 {
                            return Err(why);
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                    // an old permission that no longer works must not stand in the way of a new one
                    Err(why) if !token.is_empty() && ![REFUSED, NO_KEYS].contains(&why.as_str()) => {
                        crate::run::log(&format!("the desktop's old permission does not work: {why}"));
                        return open("").await;
                    }
                    done => return done,
                }
            }
        };
        let door = tokio::time::timeout(Duration::from_secs(180), ask).await.unwrap_or_else(|_| Err(REFUSED.into()));
        set(door.map_or_else(
            |why| {
                crate::run::log(&format!("no permission for the keyboard and the mouse: {why}"));
                let text = if [REFUSED, NO_KEYS].contains(&why.as_str()) { why } else { format!("Your desktop does not give me the keyboard and the mouse ({why}).") };
                State::Refused(Instant::now(), text)
            },
            |d| State::Open(Arc::new(d)),
        ));
    });
}

/// What the user reads while the desktop asks.
pub fn question() -> String {
    let press = if super::kde() { "Press “Approve”" } else { "Turn on “Allow Remote Interaction” if it is there, press “Share”" };
    format!("Your desktop is asking whether Vesper may use the keyboard and the mouse. {press}, then ask me again.")
}

/// The permission, or in words for the user why there is none. Waits up to 3 s for it, and longer when the desktop has
/// nothing to ask.
pub fn door() -> Result<Arc<Door>, String> {
    if !offered() {
        return Err(super::WAYLAND.into());
    }
    // one no counts for the whole command, or each of its steps would ask again
    if !matches!(*state(), State::Refused(when, _) if when.elapsed() < Duration::from_secs(20)) {
        begin();
    }
    let wait = Duration::from_secs(if token().is_empty() { 3 } else { 10 });
    let (now, _) = CHANGED.wait_timeout_while(state(), wait, |s| matches!(s, State::Asking(_))).unwrap_or_else(|e| e.into_inner());
    match &*now {
        State::Open(door) => Ok(door.clone()),
        State::Asking(_) => Err(question()),
        State::Refused(_, why) => Err(why.clone()),
        State::Closed => Err(super::NO_A11Y.into()),
    }
}

/// A dialog of the desktop is open: only the user may answer that. With a permission there is none, and the answer comes at once.
pub fn asking() -> bool {
    let long = |since: Instant| since.elapsed() > Duration::from_secs(1);
    matches!(*state(), State::Asking(since) if long(since)) || lock(&LOOKING).is_some_and(long)
}

/// Since when the desktop is taking a picture for Vesper.
static LOOKING: Mutex<Option<Instant>> = Mutex::new(None);

/// A picture of all monitors, as PNG. The first time the desktop asks the user, for up to 30 s.
pub fn picture() -> Option<Vec<u8>> {
    let bus = super::bus()?;
    *lock(&LOOKING) = Some(Instant::now());
    let answer = bus.rt.block_on(async {
        let ask = async {
            let conn = zbus::Connection::session().await.ok()?;
            request(&conn, "org.freedesktop.portal.Screenshot", "Screenshot", Options::from([("interactive", false.into())]), |o| ("", o)).await.inspect_err(|e| crate::run::log(&format!("no picture of the screen: {e}"))).ok()
        };
        tokio::time::timeout(Duration::from_secs(30), ask).await.ok().flatten()
    });
    *lock(&LOOKING) = None;
    let file = path(&String::try_from(answer?.remove("uri")?).ok()?)?;
    let picture = std::fs::read(&file).ok();
    // the desktop has just made this file for Vesper alone
    let _ = std::fs::remove_file(file);
    picture
}

/// file:///home/me/A%20picture.png -> /home/me/A picture.png
fn path(uri: &str) -> Option<std::path::PathBuf> {
    let text = uri.strip_prefix("file://")?.as_bytes();
    let (mut out, mut at) = (vec![], 0);
    while at < text.len() {
        let code = (text[at] == b'%').then(|| std::str::from_utf8(text.get(at + 1..at + 3)?).ok().and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(text[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    Some(std::os::unix::ffi::OsStringExt::from_vec(out)).map(|s: std::ffi::OsString| s.into())
}

/// The shortcut to talk. The desktop asks the user once and lists it in its keyboard settings; a new call replaces the
/// last one. false: this desktop cannot do that.
pub fn shortcut(keys: &str, tapped: impl Fn() + Send + Sync + 'static) -> bool {
    static HELD: Mutex<Option<tokio::task::JoinHandle<()>>> = Mutex::new(None);
    let Some(bus) = super::bus().filter(|_| brings("GlobalShortcuts")) else { return false };
    if crate::settings::text("no_shortcut") == keys {
        return true; // the user said no: not again at every start
    }
    let keys = keys.to_owned();
    let new = bus.rt.spawn(async move {
        while matches!(*state(), State::Asking(_)) {
            tokio::time::sleep(Duration::from_millis(300)).await; // one question at a time
        }
        if let Err(why) = hold(&keys, tapped).await {
            crate::run::log(&format!("no shortcut: {why}"));
            if why == REFUSED {
                crate::settings::set("no_shortcut", keys.into());
            }
        }
    });
    if let Some(old) = lock(&HELD).replace(new) {
        old.abort(); // its connection closes, and the desktop lets the old shortcut go
    }
    true
}

async fn hold(keys: &str, tapped: impl Fn()) -> Result<(), String> {
    let conn = zbus::Connection::session().await.map_err(|e| e.to_string())?;
    // shortcuts belong to an app, and the desktop knows only those by name that were started from its menu
    let _ = conn.call_method(Some(NAME), PATH, Some("org.freedesktop.host.portal.Registry"), "Register", &("vesper", Options::new())).await;
    let session = create(&conn, SHORTCUTS).await?;
    let portal = zbus::Proxy::new(&conn, NAME, PATH, SHORTCUTS).await.map_err(|e| e.to_string())?;
    let mut signals = portal.receive_all_signals().await.map_err(|e| e.to_string())?;
    let names = keys.replace("ctrl", "CTRL").replace("alt", "ALT").replace("shift", "SHIFT").replace("super", "LOGO");
    let about = Options::from([("description", "Talk to Vesper".into()), ("preferred_trigger", names.into())]);
    // the desktop keeps what the user chose under this id: with the keys in it, a new choice in Vesper's menu counts
    let asked = Instant::now();
    let answer = request(&conn, SHORTCUTS, "BindShortcuts", Options::new(), |o| (&session, vec![(keys, about)], "", o)).await;
    // GNOME calls it an error too when the user closes the question; one that it cannot even show comes at once
    answer.map_err(|why| if asked.elapsed() > Duration::from_secs(1) { REFUSED.into() } else { why })?;
    crate::run::log(&format!("the desktop has the shortcut {keys}"));
    crate::settings::set("no_shortcut", "".into());
    // Only taps: GNOME does not tell of the release when ctrl or alt come up before the last key, and it repeats held keys.
    let mut last: Option<Instant> = None;
    while let Some(signal) = signals.next().await {
        match signal.header().member().map(|m| m.as_str()) {
            Some("Activated") => {
                if last.replace(Instant::now()).is_none_or(|t| t.elapsed() > Duration::from_millis(700)) {
                    tapped();
                }
            }
            Some("Deactivated") => last = None,
            _ => {}
        }
    }
    Err("the desktop ended it".into())
}

/// Before the program ends: gives the clipboard back first, and the desktop needs a moment to copy it.
pub fn settle() {
    let owes = || matches!(&*state(), State::Open(d) if d.board.as_ref().is_some_and(|b| b.returning.load(Ordering::SeqCst) || lock(&b.before).0.is_some()));
    for _ in 0..30 {
        if owes() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Whether the user can give the permission for good: GNOME and KDE bring that, some small desktops do not, and older ones
/// (Ubuntu 22.04, Debian 12) would ask at every start.
pub fn offered() -> bool {
    static LASTS: Mutex<Option<bool>> = Mutex::new(None);
    if !brings("RemoteDesktop") {
        return false;
    }
    let mut known = lock(&LASTS);
    if known.is_none()
        && let Some(bus) = super::bus()
    {
        let version = async {
            let conn = zbus::Connection::session().await.ok()?;
            zbus::Proxy::new(&conn, NAME, PATH, REMOTE).await.ok()?.get_property::<u32>("version").await.ok()
        };
        match bus.rt.block_on(async { tokio::time::timeout(Duration::from_secs(5), version).await }) {
            Ok(Some(version)) => *known = Some(version >= 2),
            Ok(None) => return false, // the files are there, but this desktop does not use them
            Err(_) => {}
        }
    }
    known.unwrap_or(true)
}

fn brings(what: &str) -> bool {
    let name = format!("org.freedesktop.impl.portal.{what}");
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let files = dirs.split(':').filter_map(|d| std::fs::read_dir(std::path::Path::new(d).join("xdg-desktop-portal/portals")).ok()).flatten().flatten();
    files.filter_map(|f| std::fs::read_to_string(f.path()).ok()).any(|text| text.contains(&name))
}

impl Door {
    async fn send<B: serde::Serialize + DynamicType>(&self, method: &str, body: B) -> Result<(), String> {
        let sent = self.conn.call_method(Some(NAME), PATH, Some(REMOTE), method, &body).await;
        sent.map(drop).map_err(|_| {
            ended();
            ENDED.into()
        })
    }
    async fn key(&self, key: Key, down: bool) -> Result<(), String> {
        let (method, number) = match key {
            Key::Sym(sym) => ("NotifyKeyboardKeysym", sym),
            Key::Place(code) => ("NotifyKeyboardKeycode", code),
        };
        self.send(method, (&self.session, Options::new(), number as i32, down as u32)).await
    }
    /// GNOME presses shift itself for a capital, and forgets to let it go when the permission ends right then: from there on
    /// every ":" is a ";". Only the release of a character that needs shift lets it go. This key has one, and types nothing.
    async fn free_shift(&self) {
        const PAUSE: u32 = 0xff13;
        const BREAK: u32 = 0xff6b;
        // GNOME counts: it takes one release for every time that this happened since the login
        for (sym, down) in [(PAUSE, true), (BREAK, false), (PAUSE, false)].repeat(4) {
            let _ = self.key(Key::Sym(sym), down).await;
        }
    }
    fn run<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
        let bus = super::bus().ok_or(super::NO_A11Y)?;
        bus.rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), work).await }).unwrap_or_else(|_| {
            set(State::Closed);
            Err("your desktop does not take keys at the moment".into())
        })
    }

    /// Presses a key with these held; they are let go also after an error.
    pub fn stroke(&self, mods: &[u32], key: Key) -> Result<(), String> {
        Self::run(async {
            let mut done = Ok(());
            let mods = mods.iter().map(|m| Key::Sym(*m));
            for key in mods.clone().chain([key]) {
                if done.is_ok() {
                    done = self.key(key, true).await;
                }
            }
            done = self.key(key, false).await.and(done);
            for m in mods.rev() {
                done = self.key(m, false).await.and(done);
            }
            done
        })
    }

    /// Holds a key for as long as the work takes; it is let go also after an error.
    pub fn held<T>(&self, key: Key, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let done = Self::run(self.key(key, true)).and_then(|()| work());
        Self::run(self.key(key, false)).and(done)
    }

    async fn put(&self, board: &Board, content: Content) -> Result<(), String> {
        let kinds: Vec<String> = content.keys().cloned().collect();
        *lock(&board.ours) = content;
        let about = Options::from([("mime_types", kinds.into())]);
        let sent = self.conn.call_method(Some(NAME), PATH, Some(CLIPBOARD), "SetSelection", &(&self.session, about)).await;
        sent.map(drop).map_err(|_| "your desktop does not let me use the clipboard".into())
    }

    /// What another app has put on the clipboard, so that it can be put back; None if it cannot be read.
    async fn theirs(&self, board: &Board) -> Option<Content> {
        let own = if super::kde() { Some(Clip::open()?) } else { None };
        let kinds = own.as_ref().map_or_else(|| lock(&board.theirs).clone(), |c| c.kinds.clone());
        let (mut all, until) = (Content::new(), Instant::now() + Duration::from_secs(4));
        for kind in &kinds {
            if Instant::now() > until {
                break;
            }
            let from = if let Some(clip) = &own {
                clip.read(kind)
            } else {
                let from = self.conn.call_method(Some(NAME), PATH, Some(CLIPBOARD), "SelectionRead", &(&self.session, kind)).await;
                from.ok().and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedFd>().ok()).map(waiting)
            };
            let Some(from) = from else { continue };
            if let Ok(Some(content)) = tokio::task::spawn_blocking(move || read_all(from)).await {
                all.insert(kind.clone(), content.into());
            }
        }
        if all.is_empty() && !kinds.is_empty() {
            return None;
        }
        lock(&board.theirs).clear();
        Some(all)
    }

    /// The user can keep the clipboard back in the desktop's dialog, and some desktops do not have it to give.
    pub fn pastes(&self) -> bool {
        self.board.is_some()
    }

    /// Puts a text in with the paste keys of the app. What was on the clipboard comes back once no more text follows.
    pub fn paste(self: &Arc<Self>, text: &str, mods: &[u32], key: Key) -> Result<(), String> {
        let board = self.board.as_ref().ok_or("your desktop takes only the letters of the keyboard layout that is on from me. If others worked before, log out and in again")?;
        let content: Arc<[u8]> = text.as_bytes().into();
        let fetched = || board.fetched.load(Ordering::SeqCst);
        // while the old content goes back, the desktop would take that for the newer one
        let piece = loop {
            let mut before = lock(&board.before);
            if !board.returning.load(Ordering::SeqCst) {
                before.1 += 1;
                break before.1;
            }
            drop(before);
            std::thread::sleep(Duration::from_millis(10));
        };
        Self::run(async {
            // what lies there now is Vesper's own from the last time, or something new from another app
            let new = if lock(&board.theirs).is_empty() { None } else { Some(self.theirs(board).await.ok_or(KEPT)?) };
            let ours = lock(&board.ours).clone();
            {
                let mut before = lock(&board.before);
                before.0 = new.or(before.0.take()).or(Some(ours));
            }
            self.put(board, TEXT.iter().map(|k| (k.to_string(), content.clone())).collect()).await
        })?;
        // GNOME and KDE keep a copy of what is new on the clipboard: that is not the app
        std::thread::sleep(Duration::from_millis(60));
        let sent = fetched();
        let pressed = self.stroke(mods, key);
        let until = Instant::now() + Duration::from_secs(2);
        while pressed.is_ok() && fetched() == sent && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let (door, board) = (self.clone(), board.clone());
        super::bus().ok_or(super::NO_A11Y)?.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            let old = {
                let before = lock(&board.before);
                let old = before.0.clone().filter(|_| before.1 == piece);
                board.returning.fetch_or(old.is_some(), Ordering::SeqCst);
                old
            };
            if let Some(old) = old {
                if !super::kde() || clip::offer(old.clone()).is_none() {
                    let _ = door.put(&board, old).await;
                }
                tokio::time::sleep(Duration::from_millis(300)).await; // the desktop copies it, settle() waits for that
                let mut before = lock(&board.before);
                if before.1 == piece {
                    before.0 = None;
                }
                board.returning.store(false, Ordering::SeqCst);
            }
        });
        pressed?;
        let taken = self.board.as_ref().is_some_and(|b| b.fetched.load(Ordering::SeqCst) != sent);
        // the text is still on its way through the desktop when Vesper has handed it over
        std::thread::sleep(Duration::from_millis(40));
        if taken { Ok(()) } else { Err("this app did not take the text".into()) }
    }

    /// x and y are parts of the shared monitor, 0 to 1.
    pub fn click(&self, x: f64, y: f64) -> Result<(), String> {
        let Monitor { stream, at, size } = monitor().ok_or("I may not use the mouse: no monitor is shared with me.")?;
        Self::run(async {
            let (w, h) = pixels(&self.conn, at).await.unwrap_or(size);
            let (x, y) = (x * w as f64, y * h as f64);
            // The portal ends the permission over a place beyond the size it tells of, which on an enlarged screen may be less
            // than the pixels: the rest of the way is a move, and those count like that size.
            let near = (x.clamp(0.0, size.0 as f64 - 1.0), y.clamp(0.0, size.1 as f64 - 1.0));
            let rest = ((x - near.0) * size.0 as f64 / w as f64, (y - near.1) * size.1 as f64 / h as f64);
            // Down first: a pointer that leaves GNOME's top corner slantwise presses against it, which opens the overview.
            self.send("NotifyPointerMotion", (&self.session, Options::new(), 0.0, 90.0)).await?;
            // twice: at any other edge that holds the pointer the first move goes only along it
            for _ in 0..2 {
                self.send("NotifyPointerMotionAbsolute", (&self.session, Options::new(), stream, near.0, near.1)).await?;
            }
            if rest != (0.0, 0.0) {
                self.send("NotifyPointerMotion", (&self.session, Options::new(), rest.0, rest.1)).await?;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            // the left button, as the kernel counts them
            let down = self.send("NotifyPointerButton", (&self.session, Options::new(), 272i32, 1u32)).await;
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.send("NotifyPointerButton", (&self.session, Options::new(), 272i32, 0u32)).await.and(down)
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_the_shared_monitor() {
        let area = |x: f64, y: f64, w: f64, h: f64| crate::os::Rect::new(x, y, w, h);
        let second = super::Monitor { stream: 1, at: (1280, 0), size: (1024, 768) };
        assert!(second.is(&area(1280.0, 0.0, 1024.0, 768.0)) && !second.is(&area(0.0, 0.0, 1280.0, 800.0)));
        assert!(second.is(&area(2560.0, 0.0, 2048.0, 1536.0))); // counted twice as fine
    }

    #[test]
    fn lets_go_of_an_app_that_does_not_answer() {
        let read = |from: std::io::PipeReader| super::read_all(std::os::fd::OwnedFd::from(from).into());
        let (from, mut to) = std::io::pipe().unwrap();
        std::io::Write::write_all(&mut to, b"half").unwrap();
        assert_eq!(read(from), None);
        assert!(std::io::Write::write_all(&mut to, b"the rest").is_err()); // closed
        let (from, mut to) = std::io::pipe().unwrap();
        std::io::Write::write_all(&mut to, b"all of it").unwrap();
        drop(to);
        assert_eq!(read(from).unwrap(), b"all of it");
    }

    #[test]
    fn finds_the_file_of_a_picture() {
        assert_eq!(super::path("file:///home/me/Bilder/Foto%20%C3%A9%25.png").unwrap(), std::path::Path::new("/home/me/Bilder/Foto é%.png"));
        assert_eq!(super::path("file:///a/100%").unwrap(), std::path::Path::new("/a/100%"));
        assert!(super::path("https://example.org/a.png").is_none());
    }
}
