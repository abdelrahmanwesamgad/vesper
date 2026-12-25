//! Linux: X11 sessions through EWMH and XTest, Wayland sessions through the desktop's portal, both read by AT-SPI.
use super::*;
use atspi::connection::{AccessibilityConnection, set_session_accessibility};
use atspi::events::{ObjectEvents, WindowEvents, object::StateChangedEvent, window::ActivateEvent};
use atspi::proxy::{
    accessible::AccessibleProxy, action::ActionProxy, application::ApplicationProxy, collection::CollectionProxy,
    component::ComponentProxy, document::DocumentProxy, editable_text::EditableTextProxy, hyperlink::HyperlinkProxy, registry::RegistryProxy, text::TextProxy,
};
use atspi::{CoordType, Event, Interface, InterfaceSet, MatchType, ObjectMatchRule, ObjectRefOwned, Role, ScrollType, SortOrder, State, StateSet};
use futures_util::StreamExt;
use futures_util::future::{join, join_all, join3};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{self, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, ImageFormat};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

/// An element of another app, and how its coordinates become pixels of the desktop.
#[derive(Clone, Debug)]
pub struct Handle {
    node: ObjectRefOwned,
    coords: Coords,
}

/// GTK4 and Wayland only know places inside the window; `scale` is GTK's own, which it leaves out of what it reports.
#[derive(Clone, Copy, Debug)]
struct Coords {
    window: bool,
    scale: f64,
    shift: (f64, f64),
    /// false on Wayland, unless the window fills the screen: nothing says where the others are
    placed: bool,
}

mod clip;
mod portal;
use portal::Key;
pub use portal::shortcut;

const WAYLAND: &str = "This is a Wayland session, and this desktop lets no program press keys or click: Vesper can open apps, read windows and press their buttons. For the rest, log out and choose an “X11” or “Xorg” session on the login screen.";
const NO_A11Y: &str = "I can't read or click: accessibility is not available. Install at-spi2-core (sudo apt install at-spi2-core), then log out and in again.";

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}
fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

// ---------------------------------------------------------------- start

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW, _NET_CLIENT_LIST, _NET_CLIENT_LIST_STACKING, _NET_WM_NAME, _NET_WM_PID, _NET_WM_STATE, _NET_WM_STATE_FULLSCREEN,
        _NET_WM_STATE_HIDDEN, _NET_WM_STATE_MAXIMIZED_VERT, _NET_WM_STATE_MAXIMIZED_HORZ, _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_WINDOW_TYPE, _NET_WM_WINDOW_TYPE_DIALOG, _NET_WM_WINDOW_TYPE_MENU, _NET_WM_WINDOW_TYPE_POPUP_MENU, _NET_WM_WINDOW_TYPE_DROPDOWN_MENU, CLIPBOARD, _NET_MOVERESIZE_WINDOW, _NET_WORKAREA, _NET_CURRENT_DESKTOP, _NET_FRAME_EXTENTS, _GTK_FRAME_EXTENTS, WM_CHANGE_STATE,
    }
}

struct X {
    conn: RustConnection,
    root: u32,
    atoms: Atoms,
}

/// The X server, also the one that a Wayland desktop runs for older apps: it knows the monitors and Vesper's own windows.
fn server() -> Option<&'static X> {
    static X_SERVER: OnceLock<Option<X>> = OnceLock::new();
    X_SERVER
        .get_or_init(|| {
            std::env::var_os("DISPLAY")?;
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
            Some(X { conn, root, atoms })
        })
        .as_ref()
}

/// The X server of an X11 session, which gives every program the keys, the mouse and all windows.
fn x() -> Option<&'static X> {
    server().filter(|_| !wayland())
}

/// The permission for keys and clicks on Wayland, or why there is none.
fn need_door() -> Result<std::sync::Arc<portal::Door>, String> {
    if wayland() { portal::door() } else { Err("There is no X display to work on.".into()) }
}

struct Bus {
    rt: tokio::runtime::Runtime,
    a11y: zbus::Connection,
}

#[derive(Default)]
struct Seen {
    focused: Option<ObjectRefOwned>,
    activated: Option<ObjectRefOwned>,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen { focused: None, activated: None });

fn seen() -> std::sync::MutexGuard<'static, Seen> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The first try can fail within a moment although all is there: up to a second for more. While the computer is still starting that
/// is not enough: there is another one ten seconds later, and nobody waits for that.
fn bus() -> Option<&'static Bus> {
    static BUS: OnceLock<Bus> = OnceLock::new();
    static TRIED: Mutex<Option<Instant>> = Mutex::new(None);
    fn attempt() {
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else { return };
        let patient = async {
            let start = Instant::now();
            loop {
                match connect().await {
                    None if start.elapsed() < ms(1000) => tokio::time::sleep(ms(200)).await,
                    done => return done,
                }
            }
        };
        match rt.block_on(async { tokio::time::timeout(ms(3000), patient).await.ok().flatten() }) {
            Some(a11y) => drop(BUS.set(Bus { rt, a11y })),
            None => rt.shutdown_background(),
        }
    }
    if BUS.get().is_none() {
        let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
        match *tried {
            None => attempt(),
            Some(at) if at.elapsed() > ms(10_000) => drop(std::thread::spawn(attempt)),
            Some(_) => return BUS.get(),
        }
        *tried = Some(Instant::now());
    }
    BUS.get()
}

/// Switches accessibility on and keeps a listener registered: newer systems switch it off again without one.
async fn connect() -> Option<zbus::Connection> {
    let _ = set_session_accessibility(true).await;
    let a11y = AccessibilityConnection::new().await.ok()?;
    let conn = a11y.connection().clone();
    let registry = RegistryProxy::new(&conn).await.ok()?;
    registry.register_event("object:state-changed:focused").await.ok()?;
    registry.register_event("window:activate").await.ok()?;
    let _ = a11y.add_match_rule::<StateChangedEvent>().await;
    let _ = a11y.add_match_rule::<ActivateEvent>().await;
    // the stream must be drained all the time, or the connection stops reading
    tokio::spawn(async move {
        let mut events = std::pin::pin!(a11y.event_stream());
        while let Some(event) = events.next().await {
            match event {
                Ok(Event::Object(ObjectEvents::StateChanged(e))) if e.state == State::Focused && e.enabled => seen().focused = Some(e.item),
                Ok(Event::Window(WindowEvents::Activate(e))) => seen().activated = Some(e.item),
                _ => {}
            }
        }
    });
    Some(conn)
}

/// Runs accessibility questions from any thread, never longer than `limit`: an app that hangs must not hold Vesper.
fn ask<T>(limit: u64, work: impl AsyncFnOnce(&zbus::Connection) -> Option<T>) -> Option<T> {
    let bus = bus()?;
    bus.rt.block_on(async { tokio::time::timeout(ms(limit), work(&bus.a11y)).await.ok().flatten() })
}

/// Once at the start: scaling awareness, connections. The error is shown to the user.
pub fn start() -> Result<(), String> {
    if !wayland() && x().is_none() {
        return Err("I can't reach the screen: DISPLAY is not set or the X server does not answer.".into());
    }
    bus().ok_or(NO_A11Y)?;
    if wayland() && !portal::offered() { Err(WAYLAND.into()) } else { Ok(()) }
}

/// Only for the app itself: on Wayland the desktop asks for the keyboard and the mouse now, not in the middle of the first
/// command. A program that ends while this is going on would lose the permission. Returns what to tell the user about it.
pub fn ask_early() -> Option<String> {
    if !wayland() || !portal::offered() {
        return None;
    }
    portal::begin();
    portal::token().is_empty().then(portal::question)
}

/// false when clicks and keys cannot reach other apps; the text says what the user must allow, and where.
pub fn allowed() -> Result<(), String> {
    bus().map(|_| ()).ok_or_else(|| NO_A11Y.into())
}

// ---------------------------------------------------------------- displays and windows

fn prop(x: &X, win: u32, atom: u32) -> Vec<u32> {
    let reply = x.conn.get_property(false, win, atom, AtomEnum::ANY, 0, 4096).ok().and_then(|c| c.reply().ok());
    reply.and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
}
fn prop_bytes(x: &X, win: u32, atom: u32) -> Vec<u8> {
    let reply = x.conn.get_property(false, win, atom, AtomEnum::ANY, 0, 16384).ok().and_then(|c| c.reply().ok());
    reply.map(|r| r.value).unwrap_or_default()
}

/// left, right, top, bottom
type Edges = [f64; 4];

fn edges(x: &X, win: u32, atom: u32) -> Edges {
    let v = prop(x, win, atom);
    if v.len() < 4 { [0.0; 4] } else { [v[0] as f64, v[1] as f64, v[2] as f64, v[3] as f64] }
}

#[derive(Clone, Default)]
struct Win {
    id: u32,
    title: String,
    pid: u32,
    /// WM_CLASS: instance and class
    class: (String, String),
    /// what the user sees of it, frame included, shadow not
    area: Rect,
    frame: Edges,
    shadow: Edges,
    dialog: bool,
}
impl Win {
    fn front(self) -> Front {
        let app = front_name(app_name(&self.class, self.pid), &self.class);
        Front { app, window: self.title, id: self.id as u64, area: self.area, program: program_path(self.pid), dialog: self.dialog }
    }
}
/// Where the program of a process is. "" also for one in a Flatpak that names its number inside of it.
/// shortcut: the window itself says which process it is, ask the X server (XRes) if programs should lie less easily or Flatpaks ask less.
fn program_path(pid: u32) -> String {
    std::fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn win(x: &X, id: u32) -> Option<Win> {
    if id == 0 {
        return None;
    }
    let size = x.conn.get_geometry(id).ok()?.reply().ok()?;
    let at = x.conn.translate_coordinates(id, x.root, 0, 0).ok()?.reply().ok()?;
    let mut title = prop_bytes(x, id, x.atoms._NET_WM_NAME);
    if title.is_empty() {
        title = prop_bytes(x, id, AtomEnum::WM_NAME.into());
    }
    let class = prop_bytes(x, id, AtomEnum::WM_CLASS.into());
    let mut class = class.split(|b| *b == 0).map(|s| String::from_utf8_lossy(s).into_owned());
    let pid = prop(x, id, x.atoms._NET_WM_PID).first().copied().unwrap_or(0);
    // Vesper's own field is no app
    let class = if pid == std::process::id() { Default::default() } else { (class.next().unwrap_or_default(), class.next().unwrap_or_default()) };
    let (frame, shadow) = (edges(x, id, x.atoms._NET_FRAME_EXTENTS), edges(x, id, x.atoms._GTK_FRAME_EXTENTS));
    let client = Rect::new(at.dst_x as f64, at.dst_y as f64, size.width as f64, size.height as f64);
    Some(Win {
        id,
        title: String::from_utf8_lossy(&title).into_owned(),
        pid,
        class,
        area: visible(client, frame, shadow),
        frame,
        shadow,
        dialog: prop(x, id, x.atoms._NET_WM_WINDOW_TYPE).contains(&x.atoms._NET_WM_WINDOW_TYPE_DIALOG) || prop(x, id, AtomEnum::WM_TRANSIENT_FOR.into()).first().is_some_and(|w| *w != 0),
    })
}

fn visible(client: Rect, frame: Edges, shadow: Edges) -> Rect {
    Rect::new(
        client.x - frame[0] + shadow[0],
        client.y - frame[2] + shadow[2],
        client.w + frame[0] + frame[1] - shadow[0] - shadow[1],
        client.h + frame[2] + frame[3] - shadow[2] - shadow[3],
    )
}

/// The place and client size to ask the window manager for, so that what is seen fills `goal`.
fn request(goal: Rect, frame: Edges, shadow: Edges) -> (i32, i32, u32, u32) {
    let w = goal.w - frame[0] - frame[1] + shadow[0] + shadow[1];
    let h = goal.h - frame[2] - frame[3] + shadow[2] + shadow[3];
    ((goal.x - shadow[0]).round() as i32, (goal.y - shadow[2]).round() as i32, w.max(1.0).round() as u32, h.max(1.0).round() as u32)
}

fn active_id(x: &X) -> u32 {
    prop(x, x.root, x.atoms._NET_ACTIVE_WINDOW).first().copied().unwrap_or(0)
}
fn active(x: &X) -> Option<Win> {
    win(x, active_id(x))
}
/// Whether this window holds the keyboard. A new one counts as active before its app has taken it, and keys sent then are lost.
fn has_keyboard(x: &X, window: u32) -> bool {
    let mut at = x.conn.get_input_focus().ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.focus);
    // toolkits give it to a small window inside theirs
    for _ in 0..8 {
        if at == window {
            return true;
        }
        if at <= 1 || at == x.root {
            break;
        }
        at = x.conn.query_tree(at).ok().and_then(|c| c.reply().ok()).map_or(0, |t| t.parent);
    }
    false
}
fn wait_for_keyboard(x: &X, limit: u64) {
    wait_until(limit, || has_keyboard(x, active_id(x)));
}
/// Every window the window manager knows, the top one last. xfwm4 writes their order only once there are two.
fn clients(x: &X) -> Vec<u32> {
    let (order, mut all) = (prop(x, x.root, x.atoms._NET_CLIENT_LIST_STACKING), prop(x, x.root, x.atoms._NET_CLIENT_LIST));
    all.retain(|w| !order.contains(w));
    all.extend(order);
    all
}

fn scale(x: &X) -> f64 {
    let resources = prop_bytes(x, x.root, AtomEnum::RESOURCE_MANAGER.into());
    dpi_scale(&String::from_utf8_lossy(&resources))
}
fn dpi_scale(resources: &str) -> f64 {
    let dpi = resources.lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok());
    dpi.map_or(1.0, |d| (d / 96.0).clamp(1.0, 4.0))
}

pub fn displays() -> Vec<Display> {
    let fallback = || {
        let area = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        vec![Display { area, work: area, scale: 1.0 }]
    };
    let Some(x) = server() else { return fallback() };
    let scale = scale(x);
    let desktop = prop(x, x.root, x.atoms._NET_CURRENT_DESKTOP).first().copied().unwrap_or(0) as usize;
    let works = prop(x, x.root, x.atoms._NET_WORKAREA);
    let work = works.chunks_exact(4).nth(desktop).or_else(|| works.chunks_exact(4).next());
    let work = work.map(|w| Rect::new(w[0] as f64, w[1] as f64, w[2] as f64, w[3] as f64));
    let mut monitors = x.conn.randr_get_monitors(x.root, true).ok().and_then(|c| c.reply().ok()).map(|r| r.monitors).unwrap_or_default();
    monitors.sort_by_key(|m| !m.primary);
    let mut areas: Vec<Rect> = monitors.iter().map(|m| Rect::new(m.x as f64, m.y as f64, m.width as f64, m.height as f64)).collect();
    if areas.is_empty() {
        let Some(size) = x.conn.get_geometry(x.root).ok().and_then(|c| c.reply().ok()) else { return fallback() };
        areas.push(Rect::new(0.0, 0.0, size.width as f64, size.height as f64));
    }
    areas.into_iter().map(|area| Display { area, work: work.and_then(|w| overlap(area, w)).unwrap_or(area), scale }).collect()
}

fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (left, top) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = ((a.x + a.w).min(b.x + b.w) - left, (a.y + a.h).min(b.y + b.h) - top);
    (w > 0.0 && h > 0.0).then(|| Rect::new(left, top, w, h))
}

/// The smallest area with both in it.
fn around(a: Rect, b: Rect) -> Rect {
    let (left, top) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(left, top, (a.x + a.w).max(b.x + b.w) - left, (a.y + a.h).max(b.y + b.h) - top)
}

fn display_at(at: (f64, f64)) -> Display {
    let all = displays();
    all.iter().find(|d| d.area.contains(at.0, at.1)).or(all.first()).copied().unwrap_or_default()
}

/// The one with the front window. On Wayland only KDE tells where that is: elsewhere it is the monitor that the user shared.
pub fn display() -> Display {
    if wayland() && kde() {
        return display_at(front().area.mid());
    }
    if let Some(shared) = portal::monitor() {
        return displays().into_iter().find(|d| shared.is(&d.area)).unwrap_or_else(|| display_at((0.0, 0.0)));
    }
    display_at(x().and_then(active).map_or((0.0, 0.0), |w| w.area.mid()))
}

pub fn pointer() -> (f64, f64) {
    let reply = server().and_then(|x| x.conn.query_pointer(x.root).ok()?.reply().ok());
    reply.map_or((0.0, 0.0), |p| (p.root_x as f64, p.root_y as f64))
}

// ---------------------------------------------------------------- accessibility basics

const REGISTRY: &str = "org.a11y.atspi.Registry";
const ROOT: &str = "/org/a11y/atspi/accessible/root";

async fn proxy_at<'a, P: From<zbus::Proxy<'a>> + zbus::proxy::Defaults>(conn: &zbus::Connection, name: &str, path: &str) -> Option<P> {
    zbus::proxy::Builder::<P>::new(conn)
        .destination(name.to_owned())
        .ok()?
        .path(path.to_owned())
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .ok()
}
async fn proxy<'a, P: From<zbus::Proxy<'a>> + zbus::proxy::Defaults>(conn: &zbus::Connection, node: &ObjectRefOwned) -> Option<P> {
    if node.is_null() {
        return None;
    }
    proxy_at(conn, node.name_as_str()?, node.path_as_str()).await
}

#[derive(Default)]
struct Info {
    role: Option<Role>,
    name: String,
    description: String,
    states: StateSet,
    faces: Option<InterfaceSet>,
}

impl Info {
    fn is(&self, state: State) -> bool {
        self.states.contains(state)
    }
    fn has(&self, face: Interface) -> bool {
        self.faces.is_some_and(|f| f.contains(face))
    }
}

async fn info(conn: &zbus::Connection, node: &ObjectRefOwned) -> Info {
    let work = async {
        let p: AccessibleProxy = proxy(conn, node).await?;
        let texts = join3(p.get_role(), p.name(), p.description());
        let ((role, name, description), (states, faces)) = join(texts, join(p.get_state(), p.get_interfaces())).await;
        Some(Info {
            role: role.ok(),
            name: name.unwrap_or_default(),
            description: description.unwrap_or_default(),
            states: states.unwrap_or_default(),
            faces: faces.ok(),
        })
    };
    tokio::time::timeout(ms(150), work).await.ok().flatten().unwrap_or_default()
}

/// A table can have a million cells, so of those only the first are asked for.
async fn children(conn: &zbus::Connection, node: &ObjectRefOwned, huge: bool) -> Vec<ObjectRefOwned> {
    told_children(conn, node, huge).await.unwrap_or_default()
}
/// None: no answer.
async fn told_children(conn: &zbus::Connection, node: &ObjectRefOwned, huge: bool) -> Option<Vec<ObjectRefOwned>> {
    let work = async {
        let p: AccessibleProxy = proxy(conn, node).await?;
        if huge {
            let n = p.child_count().await.ok()?.min(100);
            Some(join_all((0..n).map(|i| p.get_child_at_index(i))).await.into_iter().flatten().collect())
        } else {
            p.get_children().await.ok()
        }
    };
    let mut all: Vec<ObjectRefOwned> = tokio::time::timeout(ms(150), work).await.ok().flatten()?;
    all.retain(|c| !c.is_null());
    Some(all)
}

async fn extents(conn: &zbus::Connection, node: &ObjectRefOwned, coords: Coords) -> Option<Rect> {
    let p: ComponentProxy = proxy(conn, node).await?;
    let kind = if coords.window { CoordType::Window } else { CoordType::Screen };
    let (x, y, w, h) = p.get_extents(kind).await.ok()?;
    Some(Rect::new(
        x as f64 * coords.scale + coords.shift.0,
        y as f64 * coords.scale + coords.shift.1,
        w as f64 * coords.scale,
        h as f64 * coords.scale,
    ))
}

/// The text of an element, its first `limit` characters. Never call this for a password field.
async fn text_of(conn: &zbus::Connection, node: &ObjectRefOwned, limit: i32) -> String {
    let Some(p) = proxy::<TextProxy>(conn, node).await else { return String::new() };
    let count = p.character_count().await.unwrap_or(0).min(limit);
    if count <= 0 {
        return String::new();
    }
    p.get_text(0, count).await.unwrap_or_default()
}

/// The window in front as accessibility sees it.
#[derive(Clone)]
struct Top {
    node: ObjectRefOwned,
    app_name: String,
    title: String,
    coords: Coords,
    pid: u32,
    gtk4: bool,
}

/// GNOME and Cinnamon themselves: their screen always says that it is active.
const SHELLS: [&str; 2] = ["gnome-shell", "cinnamon"];
/// Draws the frames around X11 windows on GNOME's Wayland desktop: never the app itself.
const FRAMES: &str = "mutter-x11-frames";

/// Whether something in the desktop's own screen has the keyboard, for example its search.
async fn shell_focused(conn: &zbus::Connection, shell: &ObjectRefOwned) -> bool {
    let last = seen().focused.clone().filter(|n| n.name_as_str() == shell.name_as_str());
    let Some(node) = last else { return false };
    let i = info(conn, &node).await;
    i.is(State::Focused) && !matches!(i.role, Some(Role::Frame | Role::Window))
}

/// Finds the frame of the front window: by process and title on X11, the active one on Wayland.
async fn top(conn: &zbus::Connection, front: Option<(&Win, f64)>) -> Option<Top> {
    let registry: AccessibleProxy = proxy_at(conn, REGISTRY, ROOT).await?;
    let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
    let apps = registry.get_children().await.ok()?;
    let found = join_all(apps.iter().map(|app| {
        let dbus = &dbus;
        async move {
            let work = async {
                if front.is_none() {
                    let name = info(conn, app).await.name;
                    if name == FRAMES || SHELLS.contains(&name.as_str()) && !shell_focused(conn, app).await {
                        return None;
                    }
                }
                let owner = zbus::names::BusName::try_from(app.name_as_str()?).ok()?;
                let pid = dbus.get_connection_unix_process_id(owner).await.unwrap_or(0);
                let mut best: Option<(u32, ObjectRefOwned, String)> = None;
                for frame in children(conn, app, false).await {
                    let i = info(conn, &frame).await;
                    let same_pid = front.is_some_and(|(w, _)| w.pid != 0 && w.pid == pid);
                    let same_title = front.is_some_and(|(w, _)| !i.name.is_empty() && w.title == i.name);
                    let last = seen().activated.as_ref() == Some(&frame);
                    // without X only the state and the last activation tell
                    let score = same_pid as u32 * 4 + i.is(State::Active) as u32 * 2 + same_title as u32 + (front.is_none() && last) as u32;
                    if best.as_ref().is_none_or(|b| score > b.0) {
                        best = Some((score, frame, i.name));
                    }
                }
                let (score, frame, title) = best?;
                (score >= if front.is_some() { 3 } else { 2 }).then_some((score, app.clone(), frame, title, pid))
            };
            tokio::time::timeout(ms(150), work).await.ok().flatten()
        }
    }))
    .await;
    let (_, app, node, title, pid) = found.into_iter().flatten().max_by_key(|f| f.0)?;
    let toolkit: Option<ApplicationProxy> = proxy(conn, &app).await;
    let (kit, version) = match &toolkit {
        Some(p) => (p.toolkit_name().await.unwrap_or_default(), p.version().await.unwrap_or_default()),
        None => Default::default(),
    };
    let gtk = kit.eq_ignore_ascii_case("gtk");
    let gtk4 = gtk && version.starts_with('4');
    let coords = match front {
        Some((w, scale)) => Coords {
            window: gtk4,
            scale: if gtk { scale.floor() } else { 1.0 },
            shift: if gtk4 { (w.area.x + w.frame[0], w.area.y + w.frame[2]) } else { (0.0, 0.0) },
            placed: true,
        },
        None => {
            let inside = Coords { window: true, scale: 1.0, shift: (0.0, 0.0), placed: false };
            let size = extents(conn, &node, inside).await.unwrap_or_default();
            // the app counts in points of the enlarged screen; larger text only makes the scale a broken number
            let same = |a: f64, b: f64, scale: f64| (a - b * scale).abs() < 2.0 * scale;
            // and an old one, for X11, in pixels
            let kinds = |d: Display| [d.work, d.area].into_iter().flat_map(move |a| [(a, d.scale.floor()), (a, 1.0)]);
            let mut areas = displays().into_iter().flat_map(kinds);
            let full = if kde() {
                plasma_place(&title, size).await
            } else {
                areas.find(|(a, scale)| same(a.w, size.w, *scale) && same(a.h, size.h, *scale))
            };
            full.map_or(inside, |(a, scale)| Coords { scale, shift: (a.x, a.y), placed: true, ..inside })
        }
    };
    let app_name = info(conn, &app).await.name;
    Some(Top { node, app_name, title, coords, pid, gtk4 })
}

/// The X window in front with its accessibility frame.
async fn front_top(conn: &zbus::Connection) -> Option<Top> {
    let w = x().and_then(|x| active(x).map(|w| (w, scale(x))));
    if x().is_some() && w.is_none() {
        return None;
    }
    top(conn, w.as_ref().map(|(w, s)| (w, *s))).await
}

/// The same, and which page of GNOME's settings is open: their window is called "Settings" on every one. It stays empty if the
/// page cannot be read, and Vesper asks. KDE writes the page into the title, "Benutzer  — Systemeinstellungen".
pub fn front_page() -> Front {
    let mut front = front();
    if ["system settings", "systemsettings"].contains(&front.app.to_lowercase().as_str())
        && let Some((page, _)) = front.window.rsplit_once(" — ")
    {
        let files = std::fs::read_dir("/usr/share/applications").into_iter().flatten().flatten();
        let pages = files.filter(|f| f.file_name().to_string_lossy().starts_with("kcm_"));
        let texts = pages.filter_map(|f| std::fs::read_to_string(f.path()).ok());
        front.window = kde_page(page.trim(), texts, &languages(&language())).unwrap_or(front.window);
    }
    if ["settings", "gnome-control-center"].contains(&front.app.to_lowercase().as_str()) {
        front.window = ask(800, async |conn| selected_page(conn, &front_top(conn).await?.node).await).unwrap_or_default();
    }
    front
}

/// The English name of a page of KDE's settings, from the files of all pages. Two pages with one name become "A > B", so both
/// must be harmless.
fn kde_page(page: &str, files: impl Iterator<Item = String>, languages: &[String]) -> Option<String> {
    let mut found: Vec<String> = files
        .filter_map(|text| {
            let get = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(str::trim);
            let shown = languages.iter().find_map(|l| get(&format!("Name[{l}]"))).or_else(|| get("Name"))?;
            (shown == page).then(|| get("Name").map(str::to_owned)).flatten()
        })
        .collect();
    found.sort();
    found.dedup();
    (!found.is_empty()).then(|| found.join(" > "))
}

/// The selected row of the first long list, which is the list of pages. GNOME 42 selects none.
async fn selected_page(conn: &zbus::Connection, window: &ObjectRefOwned) -> Option<String> {
    let mut level = vec![window.clone()];
    for _ in 0..30 {
        let mut next = vec![];
        for list in join_all(level.iter().map(|n| children(conn, n, false))).await {
            let infos = join_all(list.iter().map(|n| info(conn, n))).await;
            let selected: Vec<&Info> = infos.iter().filter(|i| i.is(State::Selected)).collect();
            if list.len() >= 8 && selected.len() == 1 && !selected[0].name.is_empty() {
                return Some(selected[0].name.clone());
            }
            next.extend(list.into_iter().zip(&infos).filter(|(_, i)| i.is(State::Visible)).map(|(n, _)| n));
        }
        if next.is_empty() || next.len() > 1000 {
            return None;
        }
        level = next;
    }
    None
}
pub fn front() -> Front {
    if let Some(x) = x() {
        return active(x).map(Win::front).unwrap_or_default();
    }
    let read = ask(500, async |conn| {
        let t = front_top(conn).await?;
        let area = extents(conn, &t.node, t.coords).await.filter(|_| t.coords.placed).unwrap_or_default();
        let id = window_id(&t.node);
        let dialog = matches!(info(conn, &t.node).await.role, Some(Role::Dialog | Role::Alert | Role::FileChooser));
        let app = front_name(known_name(&t.app_name), &(t.app_name.clone(), t.app_name));
        Some(Front { app, window: t.title, id, area, program: program_path(t.pid), dialog })
    });
    // X11 apps run on a Wayland desktop too, and their X server knows which of them is in front. A window without a class is
    // the desktop's own: GNOME 50 calls it active while a Wayland app is in front.
    match (server().and_then(active).filter(|w| !w.class.1.is_empty()), read) {
        (Some(w), read) => {
            let app = front_name(said_name(&app_name(&w.class, w.pid)), &w.class);
            Front { app, area: read.map(|f| f.area).unwrap_or_default(), ..w.front() }
        }
        (None, Some(read)) => read,
        (None, None) => Front { app: UNKNOWN.into(), ..Default::default() },
    }
}

/// Wayland has no numbers for windows.
fn window_id(node: &ObjectRefOwned) -> u64 {
    let mut hash = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&(node.name_as_str(), node.path_as_str()), &mut hash);
    std::hash::Hasher::finish(&hash).max(1)
}
/// Every window, on Wayland those of the app in front, to know a new one later. None: nothing tells.
pub fn windows() -> Option<Vec<u64>> {
    let mut all: Vec<u64> = server().map(|x| clients(x).into_iter().map(u64::from).collect()).unwrap_or_default();
    if x().is_none() {
        let its = ask(700, async |conn| {
            let app = proxy::<AccessibleProxy>(conn, &front_top(conn).await?.node).await?.parent().await.ok()?;
            told_children(conn, &app, false).await
        });
        all.extend(its?.iter().map(window_id));
    }
    // a list without the window in front is an old one
    Some(all).filter(|all| !all.is_empty() && x().is_none_or(|x| all.contains(&active_id(x).into())))
}

// ---------------------------------------------------------------- Plasma

fn kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"))
}

/// A window as KWin, the window manager, knows it.
struct PlasmaWindow {
    /// what raises it
    id: String,
    title: String,
    class: (String, String),
    /// with its title bar
    area: Rect,
    maximized: bool,
}

async fn kwin(path: &str, interface: &str, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Option<zbus::Message> {
    static SESSION: OnceLock<zbus::Connection> = OnceLock::new();
    if SESSION.get().is_none() {
        let _ = SESSION.set(zbus::Connection::session().await.ok()?);
    }
    let call = SESSION.get()?.call_method(Some("org.kde.KWin"), path, Some(interface), method, body);
    tokio::time::timeout(ms(200), call).await.ok()?.ok()
}

/// KWin tells of every window that belongs to an app, the newest last: KRunner, Plasma's search, asks it like this.
async fn plasma_windows() -> Option<Vec<PlasmaWindow>> {
    type Found = (String, String, String, i32, f64, HashMap<String, zbus::zvariant::OwnedValue>);
    let found: Vec<Found> = kwin("/WindowsRunner", "org.kde.krunner1", "Match", &"").await?.body().deserialize().ok()?;
    let mut seen = HashSet::new(); // each desktop lists them again
    let ids = found.into_iter().map(|f| f.0).filter(|id| seen.insert(id.clone()));
    let windows = join_all(ids.map(|id| async move {
        let about = kwin("/KWin", "org.kde.KWin", "getWindowInfo", &id.split_once('_')?.1).await?;
        let about: HashMap<String, zbus::zvariant::OwnedValue> = about.body().deserialize().ok()?;
        let text = |key| about.get(key).and_then(|v| <&str>::try_from(v).ok()).unwrap_or_default().to_owned();
        let number = |key| about.get(key).and_then(|v| f64::try_from(v).ok());
        let area = Rect::new(number("x")?, number("y")?, number("width")?, number("height")?);
        let maximized = ["maximizeHorizontal", "maximizeVertical"].iter().all(|key| about.get(*key).is_some_and(|v| i32::try_from(v).is_ok_and(|n| n != 0)));
        Some(PlasmaWindow { title: text("caption"), class: (text("resourceName"), text("resourceClass")), area, maximized, id })
    }))
    .await;
    Some(windows.into_iter().flatten().collect())
}

/// Brings the newest window of an app to the front; None if it has none.
async fn plasma_raise(e: &Entry) -> Option<()> {
    let window = plasma_windows().await?.into_iter().rev().find(|w| owns(e, &w.class))?;
    kwin("/WindowsRunner", "org.kde.krunner1", "Run", &(window.id, "")).await.map(drop)
}

async fn plasma_titled(title: &str) -> Vec<PlasmaWindow> {
    let mut all = plasma_windows().await.unwrap_or_default();
    all.retain(|w| w.title.split_whitespace().eq(title.split_whitespace()));
    all
}

/// Where the content of the window with this title and size is, and the scale: KWin counts like the apps, the X server in the
/// finer pixels of the monitor. None: two could be meant.
async fn plasma_place(title: &str, size: Rect) -> Option<(Rect, f64)> {
    let mut places = plasma_titled(title).await.into_iter().filter_map(|w| content(w.area, size));
    let (at, fine) = (places.next()?, server().map_or(1.0, scale));
    places.next().is_none().then(|| (Rect::new(at.x * fine, at.y * fine, at.w * fine, at.h * fine), fine))
}

/// What is left of a window below its title bar and between its borders, if that has this size.
fn content(window: Rect, size: Rect) -> Option<Rect> {
    let side = (window.w - size.w) / 2.0;
    let bar = window.h - size.h - side;
    let fits = size.w > 1.0 && (-1.0..=20.0).contains(&side) && (-1.0..=100.0).contains(&bar);
    fits.then(|| Rect::new(window.x + side, window.y + bar, size.w, size.h))
}

/// KWin tells which keyboard layout is on, its settings the variants: "LayoutList=us,rs" and "VariantList=,latin".
fn plasma_layout() -> (Layout, Vec<String>) {
    let told = dbus(async {
        let ask = async |method| kwin("/Layouts", "org.kde.KeyboardLayouts", method, &()).await;
        let on: u32 = ask("getLayout").await?.body().deserialize().ok()?;
        let all: Vec<(String, String, String)> = ask("getLayoutsList").await?.body().deserialize().ok()?;
        Some((on, all.into_iter().map(|l| l.0).collect::<Vec<_>>()))
    });
    let settings = std::fs::read_to_string(config().join("kxkbrc")).unwrap_or_default();
    told.map_or((Layout::Latin, vec![]), |(on, all)| layout_of(on as usize, &all, &settings))
}

fn layout_of(on: usize, all: &[String], settings: &str) -> (Layout, Vec<String>) {
    let read = |key: &str| settings.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default().split(',');
    let ours = read("LayoutList").eq(all); // the settings are of the layouts that are there
    let variants = read("VariantList").filter(|_| ours).chain(std::iter::repeat(""));
    let all: Vec<_> = all.iter().zip(variants).map(|(l, v)| if v.is_empty() { l.clone() } else { format!("{l}+{v}") }).collect();
    let english = |id: &&String| !letter_places(id).is_empty();
    let layout = match all.get(on) {
        Some(id) if !english(&id) => Layout::Other(all.iter().find(english).map_or("us".into(), String::clone)),
        _ => Layout::Latin,
    };
    (layout, all.get(on).cloned().into_iter().collect())
}

// ---------------------------------------------------------------- reading the screen

const VISIBLE_LIMIT: usize = 400;
const LINE_LIMIT: usize = 180;

/// The Mac app's role words, which the rules and tests know.
fn role_word(role: Role, editable: bool, multiline: bool) -> Option<&'static str> {
    let field = if multiline { "TextArea" } else { "TextField" };
    Some(match role {
        Role::Button | Role::ToggleButton => "Button",
        Role::Entry | Role::Editbar | Role::PasswordText | Role::SpinButton => field,
        Role::Text | Role::Paragraph if editable => field,
        Role::Text | Role::Paragraph | Role::Label | Role::Static | Role::Heading => "StaticText",
        Role::Terminal => "TextArea",
        Role::CheckBox => "CheckBox",
        Role::RadioButton | Role::PageTab => "RadioButton",
        Role::ComboBox if editable => "ComboBox",
        Role::ComboBox => "PopUpButton",
        Role::Link => "Link",
        Role::MenuItem | Role::Menu | Role::CheckMenuItem | Role::RadioMenuItem => "MenuItem",
        Role::TableCell | Role::ListItem | Role::TreeItem => "Cell",
        Role::Slider => "Slider",
        Role::PushButtonMenu => "MenuButton",
        Role::Image | Role::Icon => "Image",
        _ => return None,
    })
}

const WANTED: &[Role] = &[
    Role::Button, Role::ToggleButton, Role::Entry, Role::Editbar, Role::PasswordText, Role::SpinButton, Role::Text,
    Role::Paragraph, Role::Label, Role::Static, Role::Heading, Role::Terminal, Role::CheckBox, Role::RadioButton, Role::PageTab,
    Role::ComboBox, Role::Link, Role::MenuItem, Role::Menu, Role::CheckMenuItem, Role::RadioMenuItem, Role::TableCell, Role::ListItem,
    Role::TreeItem, Role::Slider, Role::PushButtonMenu, Role::Image, Role::Icon,
];

/// One line break or control character in a label could pass for a line of the prompt.
fn one_line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{fffc}') { ' ' } else { c }).collect()
}

/// title | description | value | placeholder, at most 100 characters.
fn label(parts: &[&str], secret: bool) -> String {
    let mut kept: Vec<String> = vec![];
    for part in parts {
        let part = one_line(part).trim().to_owned();
        if !part.is_empty() && !kept.contains(&part) {
            kept.push(part);
        }
    }
    if secret {
        kept.push("password field".into());
    }
    kept.join(" | ").chars().take(100).collect()
}

struct Item {
    role: &'static str,
    label: String,
    area: Option<Rect>,
    node: ObjectRefOwned,
    showing: bool,
}

/// What the list shows of one element; None if it is not one a person would pick.
async fn item(conn: &zbus::Connection, node: &ObjectRefOwned, i: &Info, coords: Coords) -> Option<Item> {
    let secret = i.role == Some(Role::PasswordText);
    let role = role_word(i.role?, i.is(State::Editable), i.is(State::MultiLine))?;
    let showing = i.is(State::Showing);
    // the items of closed menus are not "further down the page"
    if role == "MenuItem" && !showing {
        return None;
    }
    let writes = matches!(role, "TextField" | "TextArea" | "ComboBox");
    let mut value = String::new();
    if !secret && i.has(Interface::Text) && (writes || (i.name.is_empty() && matches!(role, "StaticText" | "Cell"))) {
        value = text_of(conn, node, 100).await;
    }
    let mut placeholder = String::new();
    if writes && let Some(p) = proxy::<AccessibleProxy>(conn, node).await {
        placeholder = p.get_attributes().await.ok().and_then(|mut a| a.remove("placeholder-text")).unwrap_or_default();
    }
    let label = label(&[&i.name, &i.description, &value, &placeholder], secret);
    // without a label only text fields count
    if label.is_empty() && !writes {
        return None;
    }
    let area = if i.has(Interface::Component) { extents(conn, node, coords).await } else { None };
    Some(Item { role, label, area, node: node.clone(), showing })
}

/// Fast path: the app searches itself (GTK3, Firefox, Chrome, LibreOffice, new Qt).
async fn matches(conn: &zbus::Connection, root: &ObjectRefOwned, roles: &[Role], limit: i32) -> Option<Vec<ObjectRefOwned>> {
    let p: CollectionProxy = proxy(conn, root).await?;
    let rule = ObjectMatchRule::builder().states([State::Visible], MatchType::All).roles(roles, MatchType::Any).build();
    let hits = tokio::time::timeout(ms(200), p.get_matches(rule, SortOrder::Canonical, limit, true)).await.ok()?.ok()?;
    (!hits.is_empty()).then_some(hits)
}

/// The controls in reading order, each with the label of the control around it.
async fn walk(conn: &zbus::Connection, top: &Top, deadline: tokio::time::Instant) -> Vec<(Item, String)> {
    let root = info(conn, &top.node).await;
    if root.has(Interface::Collection)
        && let Some(hits) = matches(conn, &top.node, WANTED, 600).await
    {
        let mut all = futures_util::stream::iter(&hits)
            .map(|n| async move { item(conn, n, &info(conn, n).await, top.coords).await })
            .buffered(64);
        let mut out: Vec<(Item, String)> = vec![];
        while let Ok(Some(next)) = tokio::time::timeout_at(deadline, all.next()).await {
            let Some(next) = next else { continue };
            // a flat list: what surrounds a text is found by its place
            let around = next.area.and_then(|a| {
                let (x, y) = a.mid();
                out.iter().rev().find(|(o, _)| o.role != "Cell" && o.role != "StaticText" && o.area.is_some_and(|r| r.contains(x, y)))
            });
            let around = around.map(|(o, _)| o.label.clone()).unwrap_or_default();
            out.push((next, around));
        }
        return out;
    }
    // level by level, all questions of a level at once; put back into tree order afterwards
    let mut tree: Vec<(Option<Item>, Vec<usize>)> = vec![(None, vec![])];
    let mut level = vec![(0, top.node.clone(), false)];
    let mut visited = 1;
    for _ in 0..30 {
        let lists = join_all(level.iter().map(|(_, node, huge)| children(conn, node, *huge)));
        let Ok(lists) = tokio::time::timeout_at(deadline, lists).await else { break };
        let next: Vec<(usize, ObjectRefOwned)> =
            level.iter().zip(lists).flat_map(|((at, ..), c)| c.into_iter().map(|c| (*at, c))).take(6000 - visited).collect();
        visited += next.len();
        let mut reads = futures_util::stream::iter(&next)
            .map(|(_, node)| async move {
                let i = info(conn, node).await;
                (item(conn, node, &i, top.coords).await, i)
            })
            .buffered(64);
        level = vec![];
        for (parent, node) in &next {
            let Ok(Some((found, i))) = tokio::time::timeout_at(deadline, reads.next()).await else { break };
            let at = tree.len();
            tree.push((found, vec![]));
            tree[*parent].1.push(at);
            let closed_menu = i.role == Some(Role::Menu) && !i.is(State::Showing);
            if i.is(State::Visible) && !closed_menu {
                level.push((at, node.clone(), i.is(State::ManagesDescendants)));
            }
        }
        if level.is_empty() {
            break;
        }
    }
    let mut out = vec![];
    let mut stack = vec![(0, String::new())];
    while let Some((at, around)) = stack.pop() {
        let (found, kids) = std::mem::take(&mut tree[at]);
        let inside = match &found {
            Some(f) if f.role != "Cell" => f.label.clone(),
            _ => around.clone(),
        };
        if let Some(f) = found {
            out.push((f, around));
        }
        stack.extend(kids.into_iter().rev().map(|k| (k, inside.clone())));
    }
    out
}

/// Puts what is seen first, then what is further down, and writes the lines.
fn listing(app: &str, items: Vec<(Item, String)>, window: Option<Rect>, display: Display, coords: Coords) -> Screen {
    let (mut visible, mut hidden) = (vec![], vec![]);
    for (i, around) in items {
        // the text inside a link or button repeats its label
        if i.role == "StaticText" && around.contains(&i.label) {
            continue;
        }
        // a sign from an icon font, which says nothing: VS Code has one in every button
        if i.role == "StaticText" && i.label.chars().all(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)) {
            continue;
        }
        let outside = i.area.is_some_and(|a| a.w < 2.0 || a.h < 2.0 || window.is_some_and(|w| overlap(a, w).is_none()));
        if !i.showing || outside {
            hidden.push(i);
        } else if visible.len() < VISIBLE_LIMIT {
            visible.push(i);
        }
    }
    hidden.truncate(LINE_LIMIT.saturating_sub(visible.len()));
    let shown = visible.len();
    let mut screen = Screen { text: format!("front app: {app}\n"), elements: vec![] };
    let mut lines = vec![];
    for (n, i) in visible.into_iter().chain(hidden).enumerate() {
        let place = match i.area {
            _ if n >= shown => " (not visible, scroll to it)".into(),
            Some(a) if coords.placed => {
                let (x, y) = a.mid();
                format!(" ({},{})", ((x - display.area.x) / display.scale).round(), ((y - display.area.y) / display.scale).round())
            }
            _ => String::new(),
        };
        lines.push(format!("{n} {} \"{}\"{place}", i.role, i.label));
        let area = i.area.filter(|_| coords.placed).unwrap_or_default();
        screen.elements.push(Element { label: i.label, role: i.role.into(), area, handle: Handle { node: i.node, coords } });
    }
    screen.text += &lines.join("\n");
    screen
}

/// Under 0.3 s for an ordinary window; what is not read by then is left out.
pub fn read_screen() -> Screen {
    let app = front().app;
    let display = display();
    let screen = ask(900, async |conn| {
        let deadline = tokio::time::Instant::now() + ms(350);
        let t = front_top(conn).await?;
        let window = extents(conn, &t.node, t.coords).await.filter(|r| r.w > 1.0);
        let items = walk(conn, &t, deadline).await;
        Some(listing(&app, items, window, display, t.coords))
    });
    screen.unwrap_or_else(|| {
        let text = if app.is_empty() { "no app in front".into() } else { format!("front app: {app}\n") };
        Screen { text, elements: vec![] }
    })
}

// ---------------------------------------------------------------- focus and texts

/// The element with the keyboard: the one last announced, else looked for in the front window.
async fn focused(conn: &zbus::Connection) -> Option<(ObjectRefOwned, Info, Top)> {
    let top = front_top(conn).await?;
    let last = seen().focused.clone();
    if let Some(node) = last
        && node.name_as_str() == top.node.name_as_str()
    {
        let i = info(conn, &node).await;
        if i.is(State::Focused) {
            return Some((node, i, top));
        }
    }
    let mut level = vec![(top.node.clone(), false)];
    let mut visited = 0;
    while !level.is_empty() && visited < 2000 {
        let kids: Vec<ObjectRefOwned> = join_all(level.iter().map(|(n, huge)| children(conn, n, *huge))).await.concat();
        visited += kids.len();
        let infos: Vec<Info> = futures_util::stream::iter(&kids).map(|n| info(conn, n)).buffered(64).collect().await;
        level = vec![];
        for (node, i) in kids.into_iter().zip(infos) {
            if i.is(State::Focused) {
                return Some((node, i, top));
            }
            if i.is(State::Showing) {
                level.push((node, i.is(State::ManagesDescendants)));
            }
        }
    }
    None
}

fn to_focus(i: &Info) -> Focus {
    let Some(role) = i.role else { return Focus::default() };
    let secret = role == Role::PasswordText;
    let word = role_word(role, i.is(State::Editable), i.is(State::MultiLine)).unwrap_or("");
    let writing = matches!(word, "TextField" | "TextArea" | "ComboBox") || (i.is(State::Editable) && role != Role::DocumentWeb);
    let label = one_line(format!("{} {}", i.name, i.description).trim());
    Focus { role: word.into(), label, writing, secret }
}

pub fn focus() -> Focus {
    ask(700, async |conn| Some(to_focus(&focused(conn).await?.1))).unwrap_or_default()
}

/// The whole text of the field that has the keyboard, never of one for a password.
pub fn field() -> Option<String> {
    ask(700, async |conn| {
        let (node, i, _) = focused(conn).await?;
        if i.role == Some(Role::PasswordText) || !i.has(Interface::Text) {
            return None;
        }
        Some(text_of(conn, &node, 10_000).await)
    })
}

pub fn selected_text() -> String {
    selection().unwrap_or_default()
}
/// What is selected where the keyboard is; None if that cannot be told.
pub fn selection() -> Option<String> {
    if secrets_in_front() {
        return None;
    }
    ask(1000, async |conn| {
        let (node, i, _) = focused(conn).await?;
        if i.role == Some(Role::PasswordText) || !i.has(Interface::Text) {
            return None;
        }
        let p: TextProxy = proxy(conn, &node).await?;
        if p.get_n_selections().await.ok()? < 1 {
            return Some(String::new());
        }
        let (from, to) = p.get_selection(0).await.ok()?;
        if from == to {
            return Some(String::new());
        }
        // a selection of pictures has no words, and is one
        p.get_text(from, to).await.ok().filter(|t| !t.is_empty())
    })
}

/// The web page or document inside the front window.
async fn document(conn: &zbus::Connection, top: &Top) -> Option<ObjectRefOwned> {
    let mut level = vec![top.node.clone()];
    let mut visited = 0;
    while !level.is_empty() && visited < 400 {
        let kids: Vec<ObjectRefOwned> = join_all(level.iter().map(|n| children(conn, n, false))).await.concat();
        visited += kids.len();
        let infos: Vec<Info> = futures_util::stream::iter(&kids).map(|n| info(conn, n)).buffered(64).collect().await;
        level = vec![];
        for (node, i) in kids.into_iter().zip(infos) {
            if !i.is(State::Showing) {
                continue;
            }
            if matches!(i.role, Some(Role::DocumentWeb | Role::DocumentFrame | Role::DocumentEmail | Role::DocumentText)) {
                return Some(node);
            }
            level.push(node);
        }
    }
    None
}

/// All text below a node. A U+FFFC in a text stands for the next child, whose text goes there.
async fn all_text(conn: &zbus::Connection, root: &ObjectRefOwned) -> String {
    let deadline = tokio::time::Instant::now() + ms(1500);
    let mut nodes: Vec<(String, Vec<usize>)> = vec![Default::default()];
    let mut level = vec![(0, root.clone())];
    while !level.is_empty() && nodes.len() < 4000 {
        let reads = join_all(level.iter().map(|(at, node)| async move {
            let i = info(conn, node).await;
            let secret = i.role == Some(Role::PasswordText);
            let text = if i.has(Interface::Text) && !secret { text_of(conn, node, 100_000).await } else { String::new() };
            let kids = if secret { vec![] } else { children(conn, node, i.is(State::ManagesDescendants)).await };
            (*at, text, kids)
        }));
        let Ok(reads) = tokio::time::timeout_at(deadline, reads).await else { break };
        level = vec![];
        for (at, text, kids) in reads {
            nodes[at].0 = text;
            for kid in kids {
                let n = nodes.len();
                nodes.push(Default::default());
                nodes[at].1.push(n);
                level.push((n, kid));
            }
        }
    }
    join_text(&nodes, 0, 0)
}

fn join_text(nodes: &[(String, Vec<usize>)], at: usize, depth: u32) -> String {
    let (text, kids) = &nodes[at];
    if depth > 30 {
        return String::new();
    }
    let mut kids = kids.iter().map(|k| join_text(nodes, *k, depth + 1));
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\u{fffc}' => out += &kids.next().unwrap_or_else(|| " ".into()),
            c => out.push(c),
        }
    }
    for rest in kids.filter(|r| !r.is_empty()) {
        if !out.is_empty() {
            out.push('\n');
        }
        out += &rest;
    }
    out
}

/// The longer texts of a window without a web page: a message, a note.
async fn window_text(conn: &zbus::Connection, top: &Top) -> Option<String> {
    let deadline = tokio::time::Instant::now() + ms(1000);
    let mut found = vec![];
    for (i, _) in walk(conn, top, deadline).await {
        if matches!(i.role, "StaticText" | "TextArea") {
            let text = text_of(conn, &i.node, 100_000).await;
            if text.chars().count() > 40 {
                found.push(text);
            }
        }
    }
    (!found.is_empty()).then(|| found.join("\n"))
}

/// The text of the whole web page or document in front, also what is scrolled away. None if there is none. Up to 2 s.
pub fn page_text() -> Option<String> {
    if secrets_in_front() {
        return None;
    }
    ask(2000, async |conn| {
        let top = front_top(conn).await?;
        if let Some(page) = document(conn, &top).await {
            let text = all_text(conn, &page).await;
            return (!text.trim().is_empty()).then_some(text);
        }
        if let Some((node, i, _)) = focused(conn).await
            && to_focus(&i).role == "TextArea"
        {
            let text = text_of(conn, &node, 100_000).await;
            if text.chars().count() > 200 {
                return Some(text);
            }
        }
        window_text(conn, &top).await
    })
}

/// None: links cannot be searched here. Some(vec): every link of the web page in front.
pub fn links() -> Option<Vec<Element>> {
    ask(1500, async |conn| {
        let top = front_top(conn).await?;
        let page = document(conn, &top).await?;
        let hits = matches(conn, &page, &[Role::Link], 1000).await?;
        let coords = top.coords;
        let mut all = futures_util::stream::iter(&hits)
            .map(|node| async move {
                let i = info(conn, node).await;
                let mut name = label(&[&i.name, &i.description], false);
                if name.is_empty() && i.has(Interface::Text) {
                    name = label(&[&text_of(conn, node, 100).await], false);
                }
                let area = extents(conn, node, coords).await.unwrap_or_default();
                (!name.is_empty()).then(|| Element { label: name, role: "Link".into(), area, handle: Handle { node: node.clone(), coords } })
            })
            .buffered(64);
        let deadline = tokio::time::Instant::now() + ms(1100);
        let mut out = vec![];
        while let Ok(Some(link)) = tokio::time::timeout_at(deadline, all.next()).await {
            out.extend(link);
        }
        Some(out)
    })
}

async fn address(conn: &zbus::Connection, page: &ObjectRefOwned) -> Option<String> {
    let p: DocumentProxy = proxy(conn, page).await?;
    let url = p.get_attribute_value("DocURL").await.unwrap_or_default();
    if url.is_empty() { p.get_attribute_value("URI").await.ok() } else { Some(url) } // Chrome has the second
}

/// The address of the web page in front and whether it has finished loading, if the browser tells.
pub fn web_page() -> Option<(String, Option<bool>)> {
    ask(400, async |conn| {
        let top = front_top(conn).await?;
        let page = document(conn, &top).await?;
        Some((address(conn, &page).await?, Some(!info(conn, &page).await.is(State::Busy))))
    })
}

/// All a control says about itself, and of the button or link around it: that says what a click does.
async fn meaning(conn: &zbus::Connection, node: &ObjectRefOwned) -> String {
    let own = info(conn, node).await;
    let mut text = label(&[&own.name, &own.description], false);
    let mut up = node.clone();
    for _ in 0..5 {
        let Some(p) = proxy::<AccessibleProxy>(conn, &up).await else { break };
        let Ok(parent) = p.parent().await else { break };
        if parent.is_null() {
            break;
        }
        up = parent;
        let i = info(conn, &up).await;
        if matches!(i.role, Some(Role::Button | Role::ToggleButton | Role::Link | Role::MenuItem | Role::PushButtonMenu)) {
            let outer = label(&[&i.name, &i.description], false);
            if !text.contains(&outer) {
                text = if text.is_empty() { outer } else { format!("{text} | {outer}") };
            }
            break;
        }
    }
    text
}

async fn label_under(conn: &zbus::Connection, x: f64, y: f64) -> Option<String> {
    Some(meaning(conn, &node_under(conn, x, y).await?).await)
}
async fn node_under(conn: &zbus::Connection, x: f64, y: f64) -> Option<ObjectRefOwned> {
    let top = front_top(conn).await?;
    let c = top.coords;
    let kind = if c.window { CoordType::Window } else { CoordType::Screen };
    let (px, py) = (((x - c.shift.0) / c.scale) as i32, ((y - c.shift.1) / c.scale) as i32);
    let mut node = top.node.clone();
    // some toolkits answer with the child only, not the deepest one
    for _ in 0..30 {
        let Some(p) = proxy::<ComponentProxy>(conn, &node).await else { break };
        let Ok(next) = p.get_accessible_at_point(px, py, kind).await else { break };
        if next.is_null() || next == node {
            break;
        }
        node = next;
    }
    (node != top.node).then_some(node)
}

/// The words on what is at this place, "" if unknown.
pub fn label_at(at_x: f64, at_y: f64) -> String {
    // Vesper's own windows and other apps' windows are not the front one
    let inside = match x() {
        Some(x) => active(x).is_some_and(|w| w.area.contains(at_x, at_y) && w.pid != std::process::id()),
        None => front().area.contains(at_x, at_y),
    };
    if !inside {
        return String::new();
    }
    ask(700, async |conn| label_under(conn, at_x, at_y).await).unwrap_or_default()
}

/// The window that a click at this place reaches; a menu counts as the window it belongs to. None: nothing tells, as on Wayland.
pub fn under(at_x: f64, at_y: f64) -> Option<Front> {
    let x = x()?;
    let (own, me) = (active(x)?, std::process::id());
    let top = x.conn.translate_coordinates(x.root, x.root, at_x as i16, at_y as i16).ok()?.reply().ok()?.child;
    // the window manager puts a frame around a window
    let inside = |mut w: u32| {
        while w != top && w != 0 && w != x.root {
            w = x.conn.query_tree(w).ok().and_then(|c| c.reply().ok()).map_or(0, |t| t.parent);
        }
        w == top
    };
    let there = |w: &Win| w.pid != me && w.area.contains(at_x, at_y);
    let all = clients(x);
    let found = match all.iter().rev().copied().find(|w| top != 0 && inside(*w)) {
        Some(w) => win(x, w)?,
        None => match win(x, top) {
            // the avatar lets clicks through
            Some(w) if w.pid == me => all.iter().rev().filter_map(|w| win(x, *w)).find(there)?,
            Some(w) if w.pid != 0 && w.pid == own.pid => return Some(own.front()),
            Some(w) if w.pid != 0 => w,
            _ => return None,
        },
    };
    Some(if found.id == own.id { own } else { found }.front())
}

/// What a step in a browser lands on: from the control up to its window.
pub fn target(of: Spot) -> Target {
    let found = ask(900, async |conn| {
        let mut node = match of {
            Spot::On(e) => e.handle.node.clone(),
            Spot::At(x, y) => node_under(conn, x, y).await?,
            Spot::Keyboard => focused(conn).await?.0,
        };
        let own = to_focus(&info(conn, &node).await);
        let words = proxy::<AccessibleProxy>(conn, &node).await?.get_attributes().await.unwrap_or_default();
        let says = |name: &str, what: &str| words.get(name).is_some_and(|v| v.split_whitespace().any(|w| w == what));
        let mut to = Target { role: own.role, search: own.writing && (says("xml-roles", "searchbox") || says("text-input-type", "search")), ..Default::default() };
        // the middle of a link can be a button of its own
        let (mut pages, mut pressed) = (vec![], own_link(conn, &node).await && holds_button(conn, &node).await);
        for _ in 0..200 {
            let p: AccessibleProxy = proxy(conn, &node).await?;
            let role = p.get_role().await.ok()?;
            if role_word(role, false, false) == Some("MenuItem") {
                to.role = "MenuItem".into(); // the text or the picture in it is the item
            }
            match role {
                Role::DocumentWeb => pages.push(address(conn, &node).await.unwrap_or_default()),
                Role::Link if !pressed && pages.is_empty() => {
                    let link: Option<HyperlinkProxy> = proxy(conn, &node).await;
                    to.link = Some(match link {
                        Some(l) => l.get_uri(0).await.unwrap_or_default(),
                        None => String::new(),
                    });
                    pressed = true;
                }
                Role::Button | Role::ToggleButton | Role::PushButtonMenu | Role::MenuItem | Role::CheckBox | Role::RadioButton | Role::ComboBox => pressed = true,
                _ => {}
            }
            let up = p.parent().await.ok()?;
            if is_window(role, info(conn, &up).await.role) {
                (to.part, to.frames) = part_of_pages(&pages);
                return Some(to);
            }
            node = up;
        }
        None
    });
    found.unwrap_or_default()
}
/// A real window, by its role and the one of what it is in. Chrome and Firefox call a dialog inside a page a dialog too, and
/// never call anything in a page an application.
fn is_window(role: Role, parent: Option<Role>) -> bool {
    matches!(role, Role::Frame | Role::Window | Role::Dialog) && parent == Some(Role::Application)
}
async fn own_link(conn: &zbus::Connection, node: &ObjectRefOwned) -> bool {
    info(conn, node).await.role == Some(Role::Link)
}
/// Three levels deep; more than 60 parts count as one, and so does no answer.
async fn holds_button(conn: &zbus::Connection, node: &ObjectRefOwned) -> bool {
    let (mut level, mut seen) = (vec![node.clone()], 0);
    for _ in 0..3 {
        let mut next = vec![];
        for n in &level {
            let Some(kids) = told_children(conn, n, false).await else { return true };
            next.extend(kids);
        }
        seen += next.len();
        if seen > 60 {
            return true;
        }
        for n in &next {
            if matches!(info(conn, n).await.role, None | Some(Role::Button | Role::ToggleButton | Role::PushButtonMenu | Role::CheckBox)) {
                return true;
            }
        }
        level = next;
    }
    false
}
/// A menu is open. It gets the keys, and not every app says that it has the keyboard. None: nothing tells, only on Wayland.
pub fn menu_open() -> Option<bool> {
    match x() {
        Some(x) => Some(menu_window(x).unwrap_or(true)),
        None => ask(700, async |conn| menu_shown(conn, &front_top(conn).await?).await),
    }
}
/// On X11 a menu is a window of its own that says what it is.
fn menu_window(x: &X) -> Option<bool> {
    let menus = [x.atoms._NET_WM_WINDOW_TYPE_MENU, x.atoms._NET_WM_WINDOW_TYPE_POPUP_MENU, x.atoms._NET_WM_WINDOW_TYPE_DROPDOWN_MENU];
    let shown = |w: u32| x.conn.get_window_attributes(w).ok().and_then(|c| c.reply().ok()).is_some_and(|a| a.map_state == xproto::MapState::VIEWABLE);
    let top = x.conn.query_tree(x.root).ok()?.reply().ok()?.children;
    Some(top.into_iter().any(|w| prop(x, w, x.atoms._NET_WM_WINDOW_TYPE).iter().any(|kind| menus.contains(kind)) && shown(w)))
}
/// On Wayland only the app itself tells. None: it does not. Qt leaves its context menus out of what it shows.
/// Mousepad (GTK 3) shows both kinds, but that is one app: only GTK 4 is believed when it shows none, and only if it also
/// shows what has the keyboard. An open menu takes that, and the context menu of a text is not among what GTK 4 shows.
async fn menu_shown(conn: &zbus::Connection, top: &Top) -> Option<bool> {
    let app = proxy::<AccessibleProxy>(conn, &top.node).await?.parent().await.ok()?; // a context menu can be beside the window
    let mut level = vec![(app, None)];
    let (mut seen, mut whole, mut keyboard) = (0, top.gtk4, false);
    while !level.is_empty() {
        let kids = join_all(level.iter().map(|(n, _)| told_children(conn, n, false))).await;
        let mut next = vec![];
        for ((_, parent), kids) in level.into_iter().zip(kids) {
            let Some(kids) = kids else {
                whole = false;
                continue;
            };
            seen += kids.len();
            if seen > 2000 {
                return None;
            }
            let infos = join_all(kids.iter().map(|n| info(conn, n))).await;
            whole &= infos.iter().all(|i| i.role.is_some());
            for (node, i) in kids.into_iter().zip(infos).filter(|(_, i)| i.is(State::Showing)) {
                if in_open_menu(i.role, parent) {
                    return Some(true);
                }
                keyboard |= i.is(State::Focused);
                // a page has menus of its own, a long table none
                if !matches!(i.role, Some(Role::DocumentWeb)) && !i.is(State::ManagesDescendants) {
                    next.push((node, i.role));
                }
            }
        }
        level = next;
    }
    (whole && keyboard && seen > 1).then_some(false)
}
/// Whether something that shows, by its role and the one of what it is in, belongs to an open menu. What lies in the bar always shows.
fn in_open_menu(role: Option<Role>, parent: Option<Role>) -> bool {
    parent != Some(Role::MenuBar) && matches!(role, Some(Role::Menu | Role::PopupMenu | Role::MenuItem | Role::CheckMenuItem | Role::RadioMenuItem))
}
/// The very field that has the keyboard, to be compared later. None: nothing tells.
pub type Holder = ObjectRefOwned;
pub fn holder() -> Option<Holder> {
    ask(700, async |conn| Some(focused(conn).await?.0))
}
/// Whether the keyboard is in this field. None: nothing tells.
pub fn holds(h: &Holder) -> Option<bool> {
    holder().map(|now| now == *h)
}
/// Its text and what is selected in it. None: nothing tells, or it is very long.
pub fn writing() -> Option<Written> {
    if secrets_in_front() {
        return None;
    }
    ask(1000, async |conn| {
        let (node, i, _) = focused(conn).await?;
        if i.role == Some(Role::PasswordText) || !i.has(Interface::Text) {
            return None;
        }
        let p: TextProxy = proxy(conn, &node).await?;
        let count = p.character_count().await.ok()?;
        let (from, to) = match p.get_n_selections().await.ok()? {
            0 => p.caret_offset().await.ok().map(|at| (at, at))?,
            1 => p.get_selection(0).await.ok()?,
            _ => return None,
        };
        let text: Vec<char> = match count {
            0 => vec![],
            1..=100_000 => p.get_text(0, count).await.ok()?.chars().collect(),
            _ => return None,
        };
        let (from, to) = (usize::try_from(from.min(to)).ok()?, usize::try_from(from.max(to)).ok()?);
        // some apps count other signs than they give
        if text.len() != count as usize || to > text.len() {
            return None;
        }
        let part = |s: &[char]| s.iter().collect::<String>();
        Some(Written::new(&part(&text[..from]), &part(&text[from..to]), &part(&text[to..])))
    })
}
pub type Tab = ObjectRefOwned;
/// None: too many parts to tell, or the app does not answer.
pub fn tabs() -> Option<Tabs> {
    ask(900, async |conn| tabs_in(conn, front_top(conn).await?.node).await)
}
async fn tabs_in(conn: &zbus::Connection, window: ObjectRefOwned) -> Option<Tabs> {
    let mut level = vec![window];
    let (mut found, mut shown, mut seen) = (Tabs::default(), vec![], 0);
    while !level.is_empty() {
        let kids = join_all(level.iter().map(|n| told_children(conn, n, false))).await.into_iter().collect::<Option<Vec<_>>>()?.concat();
        seen += kids.len();
        if seen > 600 {
            return None;
        }
        let infos = join_all(kids.iter().map(|n| info(conn, n))).await;
        level = vec![];
        for (node, i) in kids.into_iter().zip(infos) {
            match i.role {
                Some(Role::PageTab) => {
                    if i.is(State::Selected) {
                        shown.push(found.all.len());
                    }
                    found.all.push(node);
                }
                Some(Role::DocumentWeb | Role::DocumentFrame) => {}
                None => return None,
                _ if i.is(State::Showing) => level.push(node),
                _ => {}
            }
        }
    }
    found.front = shown.first().copied().filter(|_| shown.len() == 1);
    Some(found)
}
pub fn among(tab: &Tab, all: &[Tab]) -> Option<bool> {
    Some(all.contains(tab))
}

/// A number that is another one after every change of the clipboard. None: nothing tells, as on Wayland.
pub fn copies() -> Option<u64> {
    static CHANGES: OnceLock<Option<Arc<std::sync::atomic::AtomicU64>>> = OnceLock::new();
    x()?;
    let count = CHANGES.get_or_init(|| {
        use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
        // a line of its own: the other one does not read events
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        conn.xfixes_query_version(5, 0).ok()?.reply().ok()?;
        conn.xfixes_select_selection_input(root, server()?.atoms.CLIPBOARD, SelectionEventMask::SET_SELECTION_OWNER).ok()?.check().ok()?;
        let count = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let add = count.clone();
        std::thread::spawn(move || {
            while conn.wait_for_event().is_ok() {
                add.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            add.store(0, std::sync::atomic::Ordering::SeqCst); // it hears nothing any more
        });
        Some(count)
    });
    count.as_ref().map(|c| c.load(std::sync::atomic::Ordering::SeqCst)).filter(|n| *n > 0)
}

// ---------------------------------------------------------------- mouse

fn fake(x: &X, kind: u8, detail: u8, at: (i16, i16)) -> Result<(), String> {
    let sent = x.conn.xtest_fake_input(kind, detail, 0, x.root, at.0, at.1, 0).map(drop);
    sent.and_then(|()| x.conn.flush()).map_err(|_| "the X server does not take input".into())
}
fn move_to(x: &X, at: (f64, f64)) -> Result<(), String> {
    fake(x, xproto::MOTION_NOTIFY_EVENT, 0, (at.0 as i16, at.1 as i16))
}
fn button(x: &X, n: u8) -> Result<(), String> {
    fake(x, xproto::BUTTON_PRESS_EVENT, n, (0, 0))?;
    sleep(ms(8));
    fake(x, xproto::BUTTON_RELEASE_EVENT, n, (0, 0))
}
fn mouse_click(at: (f64, f64)) -> Result<(), String> {
    let Some(x) = x() else {
        let (door, all) = (need_door()?, displays());
        let mut area = display_at(at).area;
        if kde() {
            // it shares all monitors as one
            area = all.iter().map(|d| d.area).reduce(around).unwrap_or(area);
        } else if all.len() > 1 && portal::monitor().is_some_and(|m| !m.is(&area)) {
            return Err("that place is on a monitor that is not shared with me".into());
        }
        return door.click((at.0 - area.x) / area.w, (at.1 - area.y) / area.h);
    };
    release_modifiers(x);
    move_to(x, at)?;
    sleep(ms(8));
    button(x, 1)
}

pub fn click_at(at_x: f64, at_y: f64) -> Result<String, String> {
    mouse_click((at_x, at_y))?;
    sleep(ms(60));
    Ok(format!("clicked at {at_x:.0},{at_y:.0}"))
}

/// The index of the action that is a click.
async fn click_action(p: &ActionProxy<'_>) -> Option<i32> {
    let n = p.n_actions().await.ok()?.min(8);
    let names = join_all((0..n).map(|i| p.get_name(i))).await;
    ["click", "press", "jump", "activate"].iter().find_map(|want| {
        names.iter().position(|name| name.as_ref().is_ok_and(|s| s.eq_ignore_ascii_case(want))).map(|i| i as i32)
    })
}

/// Through accessibility if the control offers that, else a real click in its middle. Scrolls it into view first.
pub fn click(e: &Element) -> Result<String, String> {
    let (node, coords) = (&e.handle.node, e.handle.coords);
    let failed = || format!("could not click {}", e.label);
    // in a text field "activate" means Return, which may send
    let field = matches!(e.role.as_str(), "TextField" | "TextArea" | "ComboBox");
    let pressed = ask(1500, async |conn| {
        if let Some(p) = proxy::<ComponentProxy>(conn, node).await {
            let _ = tokio::time::timeout(ms(200), p.scroll_to(ScrollType::Anywhere)).await;
        }
        if field {
            return Some(false);
        }
        let Some(p) = proxy::<ActionProxy>(conn, node).await else { return Some(false) };
        let Ok(Some(i)) = tokio::time::timeout(ms(300), click_action(&p)).await else { return Some(false) };
        // a button that opens a dialog may answer only when the dialog closes: no answer counts as done, never click twice
        Some(tokio::time::timeout(ms(800), p.do_action(i)).await.map_or(true, |r| r.unwrap_or(false)))
    })
    .ok_or_else(failed)?;
    let grab = || {
        ask(400, async |conn| proxy::<ComponentProxy>(conn, node).await?.grab_focus().await.ok()).unwrap_or(false)
    };
    if !pressed {
        match coords.placed {
            true => {
                sleep(ms(30));
                let area = ask(500, async |conn| extents(conn, node, coords).await).filter(|a| a.w >= 1.0).ok_or_else(failed)?;
                let spot = area.mid();
                if !displays().iter().any(|d| d.area.contains(spot.0, spot.1)) {
                    return Err(failed());
                }
                let top = label_at(spot.0, spot.1);
                if e.role == "Link" && (top.is_empty() || !(e.label.contains(&top) || top.contains(&e.label))) {
                    return Err(failed()); // scrolled away
                }
                if crate::risk::is_risky(&top) && !crate::risk::is_risky(&e.label) {
                    return Err(format!("“{}” covers {}", top.chars().take(60).collect::<String>(), e.label)); // not what was agreed
                }
                mouse_click(spot)?;
            }
            false if grab() => {
                // what is no field takes the key instead of the click
                if !field {
                    need_door()?.stroke(&[], Key::Sym(' ' as u32))?;
                }
            }
            false => return Err(format!("{}: nothing says where it is, make the window as large as the screen first", failed())),
        }
    }
    grab();
    sleep(ms(60));
    Ok(format!("clicked {}", e.label))
}

/// One screenful of the front window.
pub fn scroll(down: bool) -> Result<String, String> {
    let Some(x) = x() else {
        // where the window is, only the desktop knows: the key goes to the right one
        need_door()?.stroke(&[], Key::Sym(if down { PAGE_DOWN } else { PAGE_UP }))?;
        return Ok(format!("scrolled {}", if down { "down" } else { "up" }));
    };
    let at = active(x).map_or_else(pointer, |w| w.area.mid());
    release_modifiers(x);
    move_to(x, at)?;
    for _ in 0..6 {
        button(x, if down { 5 } else { 4 })?;
        sleep(ms(8));
    }
    Ok(format!("scrolled {}", if down { "down" } else { "up" }))
}

// ---------------------------------------------------------------- keyboard

const RETURN: u32 = 0xff0d;
const TAB: u32 = 0xff09;
const ESCAPE: u32 = 0xff1b;
const SHIFT: u32 = 0xffe1;
const CONTROL: u32 = 0xffe3;
const ALT: u32 = 0xffe9;
const SUPER: u32 = 0xffeb;
const PAGE_UP: u32 = 0xff55;
const PAGE_DOWN: u32 = 0xff56;

/// The keysym of a character.
fn keysym(c: char) -> u32 {
    match c {
        '\n' => RETURN,
        '\t' => TAB,
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32,
        _ => 0x0100_0000 + c as u32,
    }
}

/// One kind of line break, and no control characters: they act like keys (Return, Delete) in some apps.
fn plain_text(s: &str) -> String {
    let s = s.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}', '\u{85}', '\u{b}', '\u{c}'], "\n");
    s.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

/// "ctrl+shift+t" as modifier keysyms and the key's keysym.
fn parse_key(combo: &str) -> Option<(Vec<u32>, u32)> {
    use crate::risk;
    let (key, held) = risk::parse_key(combo)?;
    let sym = match key {
        "return" => RETURN,
        "tab" => TAB,
        "space" => 0x20,
        "delete" | "backspace" => 0xff08,
        "del" => 0xffff,
        "esc" => ESCAPE,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "pageup" => PAGE_UP,
        "pagedown" => PAGE_DOWN,
        "insert" => 0xff63,
        "home" => 0xff50,
        "end" => 0xff57,
        k if k.len() == 1 => k.as_bytes()[0] as u32,
        k => 0xffbe + k.strip_prefix('f')?.parse::<u32>().ok()? - 1,
    };
    let mods = [(risk::CTRL, CONTROL), (risk::SHIFT, SHIFT), (risk::ALT, ALT), (risk::SUPER, SUPER)];
    Some((mods.iter().filter(|m| held & m.0 != 0).map(|m| m.1).collect(), sym))
}

fn letters(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect()
}
fn mute_word(text: &str) -> Option<bool> {
    match letters(text).as_str() {
        "mute" => Some(true),
        "unmute" => Some(false),
        _ => None,
    }
}
fn media_word(text: &str) -> Option<&'static str> {
    let word = letters(text);
    ["volumeup", "volumedown", "brightnessup", "brightnessdown", "playpause", "nexttrack", "previoustrack"].into_iter().find(|w| *w == word)
}

/// The keyboard layout as it is now.
struct Map {
    first: u8,
    per: usize,
    syms: Vec<u32>,
}

impl Map {
    fn read(x: &X) -> Result<Map, String> {
        let (first, last) = (x.conn.setup().min_keycode, x.conn.setup().max_keycode);
        let reply = x.conn.get_keyboard_mapping(first, last - first + 1).ok().and_then(|c| c.reply().ok());
        let reply = reply.ok_or("the keyboard layout cannot be read")?;
        let mut map = Map { first, per: (reply.keysyms_per_keycode as usize).max(1), syms: reply.keysyms };
        // borrowed keys are not part of the layout: only `borrow` may hand them out, which notes their use
        for (code, ..) in lent().iter() {
            let at = (code - first) as usize * map.per;
            if let Some(row) = map.syms.get_mut(at..at + map.per) {
                row.fill(0);
            }
        }
        Ok(map)
    }
    /// The keycode with this keysym on the first layout, and whether it needs shift.
    fn find(&self, sym: u32) -> Option<(u8, bool)> {
        (0..2.min(self.per)).find_map(|column| {
            let at = self.syms.chunks(self.per).position(|row| row[column] == sym)?;
            Some((self.first + at as u8, column == 1))
        })
    }
    /// For shortcuts while the second layout is on: its own keys where they are English, else ctrl+a would be ctrl+q on a French one.
    /// Keys of another alphabet stay: apps look for those in the first layout. shortcut: the third and fourth layout are taken
    /// for the first, the X server's table tells them apart only through XKB.
    fn on(mut self, layout: u16) -> Map {
        if layout == 1 && self.per >= 4 {
            for row in self.syms.chunks_mut(self.per).filter(|row| (0x21..0x7f).contains(&row[2])) {
                row.swap(0, 2);
                row.swap(1, 3);
            }
        }
        self
    }
    fn empty(&self) -> Vec<u8> {
        let rows = self.syms.chunks(self.per).enumerate();
        rows.filter(|(_, row)| row.iter().all(|s| *s == 0)).map(|(i, _)| self.first + i as u8).collect()
    }
}

/// Keycodes that had no key, lent to characters the layout does not have: keycode, keysym, last use.
static LENT: Mutex<Vec<(u8, u32, Instant)>> = Mutex::new(Vec::new());

fn lent() -> std::sync::MutexGuard<'static, Vec<(u8, u32, Instant)>> {
    LENT.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_key(x: &X, code: u8, sym: u32) -> Result<(), String> {
    // both levels alike, so that shift and caps lock change nothing
    let sent = x.conn.change_keyboard_mapping(1, code, 2, &[sym, sym]).map(drop);
    sent.map_err(|_| "the keyboard cannot be changed".to_string())?;
    x.conn.get_input_focus().ok().and_then(|c| c.reply().ok()).map(drop).ok_or_else(|| "the X server does not answer".into())
}

/// A keycode that types `sym`, borrowed if the layout has none.
fn borrow(x: &X, map: &Map, sym: u32) -> Result<u8, String> {
    let mut keys = lent();
    if let Some(k) = keys.iter_mut().find(|k| k.1 == sym) {
        k.2 = Instant::now();
        return Ok(k.0);
    }
    let fresh = map.empty().into_iter().find(|c| keys.iter().all(|k| k.0 != *c));
    let code = match fresh.filter(|_| keys.len() < 32) {
        Some(code) => {
            keys.push((code, sym, Instant::now()));
            code
        }
        None => {
            let oldest = keys.iter_mut().min_by_key(|k| k.2).ok_or("there is no free key to type this with")?;
            // an app that is still reading the old key would type the new character
            sleep(ms(150).saturating_sub(oldest.2.elapsed()));
            (oldest.1, oldest.2) = (sym, Instant::now());
            oldest.0
        }
    };
    set_key(x, code, sym)?;
    Ok(code)
}

/// Empties the borrowed keys again, once no app can still be reading them.
fn give_back() {
    if lent().is_empty() {
        return;
    }
    std::thread::spawn(empty_keys);
}

fn empty_keys() {
    sleep(ms(500));
    let Some(x) = x() else { return };
    lent().retain(|(code, _, used)| used.elapsed() < ms(450) || set_key(x, *code, 0).is_err());
}

/// Before the program ends: gives back what it borrowed, the clipboard too. Keys that stay borrowed are gone until the next
/// login, and with an Arabic keyboard there was soon none left.
pub fn settle() {
    if !lent().is_empty() {
        empty_keys();
    }
    portal::settle();
}

fn key_event(x: &X, code: u8, down: bool) -> Result<(), String> {
    fake(x, if down { xproto::KEY_PRESS_EVENT } else { xproto::KEY_RELEASE_EVENT }, code, (0, 0))
}

/// Keys the user still holds, the shortcut that started listening for one, would change what is typed or clicked.
fn release_modifiers(x: &X) {
    let down = x.conn.query_keymap().ok().and_then(|c| c.reply().ok());
    let mods = x.conn.get_modifier_mapping().ok().and_then(|c| c.reply().ok());
    let (Some(down), Some(mods)) = (down, mods) else { return };
    let per = mods.keycodes.len() / 8;
    for (i, &code) in mods.keycodes.iter().enumerate() {
        // the second group of eight is Caps Lock: releasing it does nothing useful
        if code != 0 && i / per.max(1) != 1 && down.keys[code as usize / 8] & (1 << (code % 8)) != 0 {
            let _ = key_event(x, code, false);
        }
    }
}

/// Presses a key with these modifiers held.
fn stroke(x: &X, map: &Map, mods: &[u32], sym: u32, shift: bool) -> Result<(), String> {
    let (code, shifted) = match map.find(sym) {
        Some(found) => found,
        None => (borrow(x, map, sym)?, false),
    };
    let mut held: Vec<u8> = mods.iter().filter_map(|m| map.find(*m).map(|f| f.0)).collect();
    if held.len() != mods.len() {
        return Err("this keyboard has no such modifier key".into());
    }
    if (shifted || shift) && !mods.contains(&SHIFT) {
        held.extend(map.find(SHIFT).map(|f| f.0));
    }
    let pressed = held.iter().try_for_each(|c| key_event(x, *c, true)).and_then(|()| key_event(x, code, true));
    // let go also after an error: a key that stays down ruins everything that follows
    let released = key_event(x, code, false);
    let let_go = held.iter().rev().map(|c| key_event(x, *c, false)).fold(Ok(()), Result::and);
    pressed.and(released).and(let_go)
}

/// Modifiers and buttons that are down; bits 13 and 14 say which layout is on.
fn pointer_state(x: &X) -> u16 {
    x.conn.query_pointer(x.root).ok().and_then(|c| c.reply().ok()).map_or(0, |p| u16::from(p.mask))
}

/// false if another window got the keyboard before the end.
fn type_keys(x: &X, text: &str, single_line: bool) -> Result<bool, String> {
    wait_for_keyboard(x, 1000);
    release_modifiers(x);
    let map = Map::read(x)?;
    let place = active_id(x);
    reaches(|| place.into())?;
    let state = pointer_state(x);
    // the table above describes the first layout
    let (other_layout, caps) = (state & 0x6000 != 0, state & 0x2 != 0);
    let mut done = Ok(true);
    for (n, c) in text.chars().enumerate() {
        if n % 8 == 7 && active_id(x) != place {
            done = Ok(false);
            break;
        }
        let c = if c == '\n' && single_line { ' ' } else { c };
        let sym = keysym(c);
        let sent = if c == '\n' {
            stroke(x, &map, &[], RETURN, true) // shift+return does not send in chats
        } else if c != '\t' && (other_layout || (caps && c.is_alphabetic()) || map.find(sym).is_none()) {
            borrow(x, &map, sym).and_then(|code| key_event(x, code, true).and(key_event(x, code, false)))
        } else {
            stroke(x, &map, &[], sym, false)
        };
        if let Err(e) = sent {
            done = Err(e);
            break;
        }
        sleep(ms(4));
    }
    give_back();
    done
}

/// What GNOME does with an English letter from Vesper: it presses only what the layout that is on has.
#[derive(Clone, Debug, PartialEq)]
enum Layout {
    Latin,
    /// Arabic, Russian ... is on, or may be: it presses nothing. Apps find a shortcut in the user's other layouts, here one with English letters.
    Other(String),
    /// an input method makes words of another language of it
    Method,
}

fn gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("GNOME"))
}

/// The layout that is on, and those that may be: GNOME does not always tell.
fn layout_now(door: &portal::Door) -> (Layout, Vec<String>) {
    if kde() {
        return plasma_layout();
    }
    if !gnome() {
        return (Layout::Latin, vec![]);
    }
    // GNOME starts ibus wherever it is installed
    let ibus = || std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|p| std::fs::read(p.path().join("comm")).is_ok_and(|name| name == b"ibus-daemon\n"));
    let out = command("gsettings").args(["list-recursively", "org.gnome.desktop.input-sources"]).stdout(Stdio::piped()).output();
    let settings = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let all = pairs(&settings, "sources").into_iter().filter(|s| s.0 == "xkb").map(|s| s.1).collect();
    (layout_in(&settings, ibus(), door.pastes()), all)
}

fn setting<'a>(settings: &'a str, key: &str) -> &'a str {
    settings.lines().find_map(|l| l.split_once(' ')?.1.strip_prefix(key)?.strip_prefix(' ')).unwrap_or_default()
}

/// "[('xkb', 'us'), ('xkb', 'rs+latin')]"
fn pairs(settings: &str, key: &str) -> Vec<(String, String)> {
    let words: Vec<&str> = setting(settings, key).split('\'').skip(1).step_by(2).collect();
    words.chunks_exact(2).map(|w| (w[0].to_owned(), w[1].to_owned())).collect()
}

/// "org.gnome.desktop.input-sources sources [('xkb', 'us'), ('xkb', 'rs+latin')]", and the like for the other settings.
/// GNOME writes down which one the user has switched to, but only while ibus runs, and not when each window has its own.
/// Otherwise any may be on: what works with all of them needs the clipboard; without that the likely one has to do.
fn layout_in(settings: &str, ibus: bool, pastes: bool) -> Layout {
    let all = pairs(settings, "sources");
    let english = |s: &&(String, String)| s.0 == "xkb" && !letter_places(&s.1).is_empty();
    let last: Vec<_> = pairs(settings, "mru-sources").into_iter().filter(|s| all.contains(s)).collect();
    let mut places = all.iter().filter(english).map(|s| letter_places(&s.1));
    let first = places.next();
    let alike = places.all(|p| Some(p) == first); // a wrong guess between QWERTY and AZERTY makes ctrl+q of ctrl+a
    let other = || Layout::Other(last.iter().chain(&all).find(english).map_or("us".into(), |s| s.1.clone()));
    match last.first().or(all.first()) {
        _ if pastes && alike && (!ibus || setting(settings, "per-window") == "true") && all.len() > 1 && !all.iter().all(|s| english(&s)) => other(),
        Some((kind, _)) if kind == "ibus" => Layout::Method,
        Some(s) if !english(&s) => other(),
        _ => Layout::Latin,
    }
}

/// Where the letters a to z are in this layout, as the kernel counts the keys; nothing if it has another alphabet.
fn letter_places(id: &str) -> Vec<(char, u32)> {
    keys_of(id).iter().filter(|k| k.2 == 0 && k.0.is_ascii_lowercase()).map(|k| (k.0, k.1)).collect()
}

/// GNOME takes the first key that has the character on any level. On the fourth (AltGr and shift) it forgets the two and types
/// another one: "<" is "z" on a French keyboard. And what no key has, like "^" on a German one, it leaves out.
/// KDE can do the fourth, and for what no key has it changes to another layout of the user, and stays there.
fn gets_lost(text: &str, layouts: &[String], levels: usize) -> bool {
    let typed = |id: &String, c| keys_of(id).iter().find(|k| k.0 == c).is_some_and(|k| k.2 < levels);
    let latin = layouts.iter().filter(|id| !letter_places(id).is_empty());
    latin.into_iter().any(|id| text.chars().any(|c| c.is_ascii_graphic() && !typed(id, c)))
}

/// Every ASCII character of a layout with its place and level, in GNOME's order.
/// xkbcomp knows all of them, and Xwayland does not run without it.
fn keys_of(id: &str) -> Arc<Vec<(char, u32, usize)>> {
    type Keys = Arc<Vec<(char, u32, usize)>>;
    static KNOWN: Mutex<Vec<(String, Keys)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = known.iter().find(|k| k.0 == id) {
        return k.1.clone();
    }
    let ask = || {
        let name = id.split_once('+').map_or(id.to_owned(), |(layout, variant)| format!("{layout}({variant})"));
        let map = format!(
            r#"xkb_keymap {{ xkb_keycodes {{ include "evdev" }}; xkb_types {{ include "complete" }}; xkb_compat {{ include "complete" }}; xkb_symbols {{ include "pc+{name}" }}; }};"#
        );
        let mut child = command("xkbcomp").args(["-w0", "-o", "-", "-xkb", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        std::io::Write::write_all(&mut child.stdin.take()?, map.as_bytes()).ok()?;
        let out = child.wait_with_output().ok().filter(|o| o.status.success())?;
        Some(places_in(&String::from_utf8_lossy(&out.stdout)))
    };
    let english = || ('!'..='~').filter_map(|c| place_of(c).map(|(at, shift)| (c, at, shift as usize))).collect();
    let found = Arc::new(ask().unwrap_or_else(english));
    known.push((id.into(), found.clone()));
    found
}

/// "<AC01> = 38;" and further down "key <AC01> { [ a, A ] };"
fn places_in(map: &str) -> Vec<(char, u32, usize)> {
    // the names of what is no letter and no digit, in the order of ASCII
    const NAMES: &str = "exclam quotedbl numbersign dollar percent ampersand apostrophe parenleft parenright asterisk plus comma minus period slash \
        colon semicolon less equal greater question at bracketleft backslash bracketright asciicircum underscore grave braceleft bar braceright asciitilde";
    let signs = || ('!'..='~').filter(char::is_ascii_punctuation).zip(NAMES.split_whitespace());
    let ascii = |name: &str| name.parse().ok().filter(char::is_ascii_alphanumeric).or_else(|| signs().find(|s| s.1 == name).map(|s| s.0));
    let words: Vec<&str> = map.split_whitespace().collect();
    let code = |name: &str| words.windows(3).find(|w| w[0] == name && w[1] == "=")?[2].strip_suffix(';')?.parse::<u32>().ok()?.checked_sub(8);
    let (mut found, mut at, mut level) = (vec![], None, None);
    for two in words.windows(2) {
        match two {
            ["key", name] => at = code(name),
            [_, "["] => level = Some(0),
            [_, "]" | "],"] => level = None,
            [_, name] => {
                if let Some(n) = &mut level {
                    found.extend(ascii(name.trim_end_matches(',')).zip(at).map(|(c, at)| (c, at, *n)));
                    *n += 1;
                }
            }
            _ => {}
        }
    }
    found.sort_by_key(|k| (k.1, k.2));
    found
}

/// Where a character is on an English keyboard, and whether it needs shift.
fn place_of(c: char) -> Option<(u32, bool)> {
    const KEYS: [&str; 2] = [r#"  1234567890-=  qwertyuiop[]  asdfghjkl;'` \zxcvbnm,./"#, r#"  !@#$%^&*()_+  QWERTYUIOP{}  ASDFGHJKL:"~ |ZXCVBNM<>?"#];
    c.is_ascii_graphic().then(|| (0..2).find_map(|shift| KEYS[shift].find(c).map(|at| (at as u32, shift == 1)))).flatten()
}

/// With another alphabet on, the key where the letter is in the user's other layout: apps take that for the shortcut, as when a person presses it.
fn key_on(layout: &Layout, sym: u32) -> (Key, bool) {
    let found = |own: &str| {
        let c = char::from_u32(sym)?;
        let letters = letter_places(own);
        let letter = letters.iter().find(|l| l.0 == c.to_ascii_lowercase()).map(|l| (l.1, c.is_ascii_uppercase()));
        // Dvorak has them elsewhere
        let usual = || own.starts_with("us") && letters.iter().all(|l| place_of(l.0) == Some((l.1, false)));
        letter.or_else(|| place_of(c).filter(|_| usual()))
    };
    match layout {
        Layout::Other(own) => found(own).map_or((Key::Sym(sym), false), |(place, shift)| (Key::Place(place), shift)),
        _ => (Key::Sym(sym), false),
    }
}

fn press_through(door: &portal::Door, mods: &[u32], sym: u32) -> Result<(), String> {
    let (key, shift) = key_on(&layout_now(door).0, sym);
    if shift && !mods.contains(&SHIFT) { door.stroke(&[mods, &[SHIFT]].concat(), key) } else { door.stroke(mods, key) }
}

/// The same on Wayland. What the keyboard does not have goes in as a whole, through the clipboard.
fn type_through(door: &std::sync::Arc<portal::Door>, text: &str) -> Result<bool, String> {
    let now = front();
    let terminal = crate::risk::is_terminal(&now.app);
    // in a terminal every line would run on its own, and some terminals take shift+return for something else
    let (layout, all) = layout_now(door);
    let lost = if kde() { door.pastes() && gets_lost(text, &all, 8) } else { gets_lost(text, &all, 3) };
    reaches(|| front().id)?;
    let whole = !text.is_ascii() || layout != Layout::Latin || lost;
    if whole || (terminal && text.contains('\n')) {
        let pasted = door.paste(text, if terminal { &[CONTROL, SHIFT] } else { &[CONTROL] }, key_on(&layout, 'v' as u32).0);
        if pasted.is_ok() || whole || pasted == Err(portal::KEPT.into()) {
            return pasted.map(|()| true);
        }
    }
    let place = now.id;
    for (n, c) in text.chars().enumerate() {
        if n % 8 == 7 && front().id != place {
            return Ok(false);
        }
        // shift+return does not send in chats
        if c == '\n' { door.stroke(&[SHIFT], Key::Sym(RETURN))? } else { door.stroke(&[], Key::Sym(keysym(c)))? }
    }
    Ok(true)
}

/// Puts long text in at once; false if this field does not take it that way.
async fn insert(conn: &zbus::Connection, node: &ObjectRefOwned, text: &str) -> Option<bool> {
    let t: TextProxy = proxy(conn, node).await?;
    let edit: EditableTextProxy = proxy(conn, node).await?;
    let app: ApplicationProxy = proxy_at(conn, node.name_as_str()?, ROOT).await?;
    // Qt counts in UTF-16 and fills a text that is shorter than announced with what lies in its memory; the others want bytes
    let qt = app.toolkit_name().await.ok()?.eq_ignore_ascii_case("qt");
    let letters = if qt { text.encode_utf16().count() } else { text.chars().count() } as i32;
    let length = if qt { letters } else { text.len() as i32 };
    let before = t.character_count().await.ok()?;
    let mut at = t.caret_offset().await.ok()?.max(0);
    let mut removed = 0;
    if t.get_n_selections().await.unwrap_or(0) > 0
        && let Ok((from, to)) = t.get_selection(0).await
        && to > from
    {
        if !edit.delete_text(from, to).await.unwrap_or(false) {
            return Some(false);
        }
        (at, removed) = (from, to - from);
    }
    if !edit.insert_text(at, text, length).await.unwrap_or(false) {
        return Some(false);
    }
    let _ = t.set_caret_offset(at + letters).await;
    // some apps say yes and do nothing
    Some(t.character_count().await.ok()? != before - removed)
}

/// How many letters `type_text` should get at a time: between two pieces Vesper can be stopped.
pub fn piece() -> usize {
    if wayland() { 400 } else { 16 }
}

/// Any Unicode text into what has the keyboard; line breaks are Return only in a field with several lines.
pub fn type_text(text: &str) -> Result<String, String> {
    let text = plain_text(text);
    let now = ask(700, async |conn| {
        let (node, i, _) = focused(conn).await?;
        Some((node, i.role, i.has(Interface::EditableText), i.is(State::MultiLine)))
    });
    reaches(|| front().id)?;
    let secret = now.as_ref().is_some_and(|n| n.1 == Some(Role::PasswordText));
    if secret {
        return Err("that is a password field: please type your password yourself".into());
    }
    let single = now.as_ref().is_some_and(|n| matches!(n.1, Some(Role::Entry | Role::Text)) && !n.3);
    let typed = format!("typed {}", text.chars().take(60).collect::<String>());
    let text = if single { text.replace('\n', " ") } else { text };
    if let Some((node, _, true, _)) = &now
        && (text.chars().count() > 60 || x().is_none())
        && ask(1500, async |conn| insert(conn, node, &text).await) == Some(true)
    {
        return Ok(typed);
    }
    let all = match x() {
        Some(x) => type_keys(x, &text, single)?,
        None => {
            let door = need_door()?;
            type_through(&door, &text)?
        }
    };
    if !all {
        return Err("typing was interrupted, only the start of the text is there".into());
    }
    sleep(ms(40));
    Ok(typed)
}

/// "ctrl+shift+t", "return", "volumeup", "mute": the names in the rules. Unknown ones are an error that names them.
pub fn press(keys: &str) -> Result<String, String> {
    let pressed = || Ok(format!("pressed {keys}"));
    if let Some(on) = mute_word(keys) {
        set_muted(on)?;
        return pressed();
    }
    if let Some(word) = media_word(keys) {
        media(word)?;
        sleep(ms(50));
        return pressed();
    }
    let parsed = parse_key(keys);
    if parsed.is_none() && keys.chars().count() == 1 {
        return type_text(keys); // * ( ? ...
    }
    let (mods, sym) = parsed.ok_or_else(|| format!("unknown key {keys}"))?;
    let Some(x) = x() else {
        let door = need_door()?;
        reaches(|| front().id)?;
        press_through(&door, &mods, sym)?;
        sleep(ms(60));
        return pressed();
    };
    wait_for_keyboard(x, 1000);
    reaches(|| active_id(x).into())?;
    release_modifiers(x);
    let sent = stroke(x, &Map::read(x)?.on(pointer_state(x) >> 13 & 3), &mods, sym, false);
    give_back();
    sent?;
    sleep(ms(60));
    pressed()
}

// ---------------------------------------------------------------- sound, media, light, battery

/// Runs a helper program and waits at most 2 s; true if it succeeded.
fn run(program: &str, args: &[&str]) -> bool {
    let child = command(program).args(args).spawn();
    let Ok(mut child) = child else { return false };
    let until = Instant::now() + ms(2000);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < until => sleep(ms(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// A child process without what an AppImage added for us: the started app would load our libraries.
fn command(program: &str) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if std::env::var_os("APPIMAGE").is_some() {
        for name in ["LD_LIBRARY_PATH", "APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
            c.env_remove(name);
        }
    }
    c
}

/// Starts a program that stays, and collects it when it ends.
fn launch(program: &str, args: &[&str]) -> bool {
    let Ok(mut child) = command(program).args(args).spawn() else { return false };
    std::thread::spawn(move || child.wait());
    true
}

const NO_SOUND: &str = "the volume cannot be changed: install wireplumber or pulseaudio-utils";

fn set_muted(on: bool) -> Result<(), String> {
    let v = if on { "1" } else { "0" };
    let done = run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", v]) || run("pactl", &["set-sink-mute", "@DEFAULT_SINK@", v]);
    done.then_some(()).ok_or_else(|| NO_SOUND.into())
}

fn media(word: &str) -> Result<(), String> {
    let done = match word {
        "volumeup" => {
            run("wpctl", &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "6%+"]) || run("pactl", &["set-sink-volume", "@DEFAULT_SINK@", "+6%"])
        }
        "volumedown" => {
            run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", "6%-"]) || run("pactl", &["set-sink-volume", "@DEFAULT_SINK@", "-6%"])
        }
        "brightnessup" => return brightness(true),
        "brightnessdown" => return brightness(false),
        "playpause" => return player("PlayPause"),
        "nexttrack" => return player("Next"),
        _ => return player("Previous"),
    };
    done.then_some(()).ok_or_else(|| NO_SOUND.into())
}

/// Runs D-Bus calls on the runtime, never longer than 1.5 s.
fn dbus<T>(work: impl Future<Output = Option<T>>) -> Option<T> {
    bus()?.rt.block_on(async { tokio::time::timeout(ms(1500), work).await.ok().flatten() })
}

fn player(method: &str) -> Result<(), String> {
    let done = dbus(async {
        let conn = zbus::Connection::session().await.ok()?;
        let names = zbus::fdo::DBusProxy::new(&conn).await.ok()?.list_names().await.ok()?;
        let mut chosen = None;
        for name in names.iter().filter(|n| n.starts_with("org.mpris.MediaPlayer2.")) {
            let p = zbus::Proxy::new(&conn, name.to_string(), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player").await.ok()?;
            let playing = p.get_property::<String>("PlaybackStatus").await.is_ok_and(|s| s == "Playing");
            if playing || chosen.is_none() {
                chosen = Some(p);
            }
            if playing {
                break;
            }
        }
        chosen?.call_method(method, &()).await.ok().map(drop)
    });
    done.ok_or_else(|| "nothing is playing that can be controlled".into())
}

fn brightness(up: bool) -> Result<(), String> {
    let none = "the brightness of this screen cannot be changed from here";
    let light = std::fs::read_dir("/sys/class/backlight").ok().and_then(|d| d.flatten().next()).ok_or(none)?;
    let read = |file: &str| std::fs::read_to_string(light.path().join(file)).ok()?.trim().parse::<u32>().ok();
    let (now, max) = (read("brightness").ok_or(none)?, read("max_brightness").ok_or(none)?);
    let step = (max / 16).max(1); // the Mac has 16 steps
    let new = if up { now.saturating_add(step).min(max) } else { now.saturating_sub(step).max(1) };
    let name = light.file_name().to_string_lossy().into_owned();
    let done = dbus(async {
        let conn = zbus::Connection::system().await.ok()?;
        let path = "/org/freedesktop/login1/session/auto";
        let p = zbus::Proxy::new(&conn, "org.freedesktop.login1", path, "org.freedesktop.login1.Session").await.ok()?;
        p.call_method("SetBrightness", &("backlight", name.as_str(), new)).await.ok().map(drop)
    });
    done.ok_or_else(|| none.into())
}

/// ", battery 80 %, charging" or "".
pub fn battery() -> String {
    dbus(async {
        let conn = zbus::Connection::system().await.ok()?;
        let path = "/org/freedesktop/UPower/devices/DisplayDevice";
        let p = zbus::Proxy::new(&conn, "org.freedesktop.UPower", path, "org.freedesktop.UPower.Device").await.ok()?;
        if !p.get_property::<bool>("IsPresent").await.ok()? {
            return None;
        }
        let level = p.get_property::<f64>("Percentage").await.ok()?;
        let state = p.get_property::<u32>("State").await.ok()?;
        Some(battery_words(level, state))
    })
    .unwrap_or_default()
}

fn battery_words(level: f64, state: u32) -> String {
    let how = match state {
        1 => "charging",
        4 | 5 => "plugged in",
        _ => "not plugged in",
    };
    format!(", battery {level:.0}%, {how}")
}

// ---------------------------------------------------------------- apps

#[derive(Default)]
struct Entry {
    path: String,
    /// the file name without ".desktop"
    stem: String,
    name: String,
    english: String,
    generic: String,
    keywords: String,
    wm_class: String,
    /// The program, if it is started without anything of its own: "steam steam://game" is not Steam.
    program: String,
    /// The whole start line, word by word, without the places for files. Empty if it has quotes or signs of the shell.
    exec: Vec<String>,
    /// started by a message to the name in `stem`
    dbus: bool,
}

/// The language codes to try, the closest first: "de_DE.UTF-8" gives "de_DE", "de".
fn languages(locale: &str) -> Vec<String> {
    let base = locale.split(['.', '@']).next().unwrap_or("");
    let mut out = vec![base.to_owned()];
    out.extend(base.split_once('_').map(|(l, _)| l.to_owned()));
    out.retain(|l| !l.is_empty() && l != "C" && l != "POSIX");
    out
}

/// One .desktop file; None if people should not see it on this desktop.
fn entry(text: &str, languages: &[String], desktops: &[&str], installed: &dyn Fn(&str) -> bool) -> Option<Entry> {
    let mut keys = HashMap::new();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with('[') {
            inside = line.trim() == "[Desktop Entry]";
        } else if inside && let Some((key, value)) = line.split_once('=') {
            keys.insert(key.trim(), value.trim());
        }
    }
    let get = |k: &str| keys.get(k).copied().unwrap_or("").to_owned();
    let local = |k: &str| languages.iter().find_map(|l| keys.get(format!("{k}[{l}]").as_str())).map_or_else(|| get(k), |v| (*v).to_owned());
    let listed = |k: &str| get(k).split(';').any(|d| !d.is_empty() && desktops.contains(&d)); // a bare window manager has no name
    let hidden = get("Type") != "Application"
        || get("NoDisplay") == "true"
        || get("Hidden") == "true"
        || (!get("OnlyShowIn").is_empty() && !listed("OnlyShowIn"))
        || listed("NotShowIn")
        || (!get("TryExec").is_empty() && !installed(&get("TryExec")));
    let name = local("Name");
    let exec = get("Exec");
    let mut words = exec.split_whitespace().filter(|w| !w.starts_with('%'));
    let program = words.next().filter(|_| words.next().is_none()).and_then(|w| w.rsplit('/').next()).unwrap_or("");
    (!hidden && !name.is_empty()).then(|| Entry {
        name,
        english: get("Name"),
        generic: local("GenericName"),
        keywords: local("Keywords"),
        wm_class: get("StartupWMClass"),
        program: program.trim_matches('"').into(),
        exec: if exec.contains(['"', '\'', '\\', '$', '`']) { vec![] } else { exec.split_whitespace().filter(|w| !w.starts_with('%')).map(Into::into).collect() },
        dbus: get("DBusActivatable") == "true",
        ..Entry::default()
    })
}

fn in_path(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).exists();
    }
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(program).is_file()))
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share"))
}

/// The language the computer speaks, "de-DE" or "de_DE.UTF-8".
pub fn language() -> String {
    // LANGUAGE is a list and wins over LANG where people choose their desktop's language
    std::env::var("LANGUAGE").ok().and_then(|l| l.split(':').next().map(str::to_string)).filter(|l| !l.is_empty()).unwrap_or_else(locale)
}

fn locale() -> String {
    let set = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()));
    set.unwrap_or_default()
}

fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let mut folders = vec![data_home()];
        folders.extend(system.split(':').map(PathBuf::from));
        folders.push(home().join(".local/share/flatpak/exports/share"));
        folders.push("/var/lib/flatpak/exports/share".into());
        folders.push("/var/lib/snapd/desktop".into());
        let languages = languages(&locale());
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let desktops: Vec<&str> = desktop.split(':').collect();
        let mut seen = HashSet::new();
        let mut all = vec![];
        for folder in folders {
            let mut todo = vec![folder.join("applications")];
            let root = todo[0].clone();
            while let Some(dir) = todo.pop() {
                for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    let path = file.path();
                    if path.is_dir() {
                        todo.push(path);
                        continue;
                    }
                    // the first file of a name wins, also when it hides the app
                    let id = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('/', "-");
                    let Some(stem) = id.strip_suffix(".desktop") else { continue };
                    if !seen.insert(stem.to_owned()) {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(&path) else { continue };
                    if let Some(found) = entry(&text, &languages, &desktops, &in_path) {
                        all.push(Entry { path: path.to_string_lossy().into_owned(), stem: stem.to_owned(), ..found });
                    }
                }
            }
        }
        all
    })
}

/// Names once each. English and general names ("Web Browser") follow, so they are found in every language.
fn app_list(entries: &[Entry]) -> Vec<App> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    let fields: [fn(&Entry) -> &String; 3] = [|e| &e.name, |e| &e.english, |e| &e.generic];
    for field in fields {
        for e in entries {
            let name = field(e);
            if !name.is_empty() && seen.insert(name.to_lowercase()) {
                out.push(App { name: name.clone(), id: e.path.clone() });
            }
        }
    }
    out
}

/// Every app a person could start, once per name. Kept in memory after the first call.
pub fn apps() -> Vec<App> {
    app_list(entries())
}

/// Where the program of an installed app is, "" if that is not plain: one that the user or a program of theirs has put into the menu,
/// a Flatpak, or a start line of several programs.
pub fn opens_program(app: &App) -> String {
    let Some(e) = entries().iter().find(|e| e.path == app.id && e.path.starts_with("/usr/share/")) else { return String::new() };
    if e.program.contains('/') {
        return e.program.clone();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path).map(|d| d.join(&e.program)).find(|p| p.is_file());
    found.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The entry an app name stands for, also by its general name or a keyword.
fn find_entry<'a>(entries: &'a [Entry], name: &str) -> Option<&'a Entry> {
    let want = name.to_lowercase();
    let is = |s: &str| s.to_lowercase() == want;
    entries
        .iter()
        .find(|e| is(&e.name) || is(&e.english))
        .or_else(|| entries.iter().find(|e| is(&e.generic) || is(e.stem.rsplit('.').next().unwrap_or(""))))
        .or_else(|| entries.iter().find(|e| e.keywords.split(';').any(is)))
}

/// Whether a window of this class belongs to this app.
fn owns(e: &Entry, class: &(String, String)) -> bool {
    let is = |s: &str| !s.is_empty() && [&class.0, &class.1].iter().any(|c| c.eq_ignore_ascii_case(s));
    let last = e.stem.rsplit('.').next().unwrap_or("");
    is(&e.wm_class) || is(&e.stem) || is(last) || is(&e.name) || e.wm_class.is_empty() && is(&e.program)
}

/// "PowerPoint", the way people say it, not "Microsoft PowerPoint".
fn said_name(app: &str) -> String {
    ["Microsoft ", "Google ", "Adobe "].iter().find_map(|p| app.strip_prefix(p)).unwrap_or(app).to_owned()
}

fn entry_of(class: &(String, String)) -> Option<&'static Entry> {
    let all = entries();
    all.iter().find(|e| !e.wm_class.is_empty() && e.wm_class.eq_ignore_ascii_case(&class.1)).or_else(|| all.iter().find(|e| owns(e, class)))
}

/// The app in front, by a name that the questions before risky steps know.
fn front_name(shown: String, class: &(String, String)) -> String {
    let Some(e) = entry_of(class) else { return shown };
    crate::risk::plain_name(shown, &[&e.english, e.stem.rsplit('.').next().unwrap_or(""), &e.program])
}

/// The name people know for the app of a window.
fn app_name(class: &(String, String), pid: u32) -> String {
    if let Some(e) = entry_of(class) {
        return e.name.clone();
    }
    let name = if class.1.is_empty() { program(pid) } else { class.1.clone() };
    let mut chars = name.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The same for the name an app gives itself to accessibility: "gnome-text-editor" is the Text Editor.
fn known_name(own: &str) -> String {
    let name = if own.is_empty() { UNKNOWN.into() } else { app_name(&(own.to_owned(), own.to_owned()), 0) };
    said_name(&name)
}

/// The file name of the program of a process.
fn program(pid: u32) -> String {
    let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let first = line.split(|b| *b == 0).next().unwrap_or_default();
    program_of(&String::from_utf8_lossy(first)).to_owned()
}
/// Chrome puts all it was started with into the first word: "/opt/google/chrome/chrome --user-data-dir=/tmp/a".
fn program_of(first: &str) -> &str {
    first.split(" --").next().unwrap_or_default().rsplit('/').next().unwrap_or_default()
}

/// Names of the apps that have a window open.
pub fn open_apps() -> Vec<String> {
    let mut names: Vec<String> = match server() {
        Some(x) => clients(x)
            .into_iter()
            .filter(|w| !prop(x, *w, x.atoms._NET_WM_STATE).contains(&x.atoms._NET_WM_STATE_SKIP_TASKBAR))
            .filter_map(|id| win(x, id))
            .filter(|w| w.pid != std::process::id())
            .map(|w| app_name(&w.class, w.pid))
            .collect(),
        None => vec![],
    };
    if wayland() {
        let read = ask(700, async |conn| {
            let registry: AccessibleProxy = proxy_at(conn, REGISTRY, ROOT).await?;
            let apps = registry.get_children().await.ok()?;
            let infos = join_all(apps.iter().map(|app| async move { (info(conn, app).await.name, children(conn, app, false).await) })).await;
            let apps = infos.into_iter().filter(|(name, windows)| !windows.is_empty() && name != FRAMES && !SHELLS.contains(&name.as_str()));
            Some(apps.map(|(name, _)| known_name(&name)).collect::<Vec<_>>())
        });
        names.extend(read.unwrap_or_default());
    }
    let mut seen = HashSet::new();
    names.iter().map(|n| said_name(n)).filter(|n| !n.is_empty() && seen.insert(n.clone())).collect()
}

fn root_message(x: &X, window: u32, kind: u32, data: [u32; 5]) -> Result<(), String> {
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    let sent = x.conn.send_event(false, x.root, mask, ClientMessageEvent::new(32, window, kind, data)).map(drop);
    sent.and_then(|()| x.conn.flush()).map_err(|_| "the window manager cannot be reached".into())
}

fn wait_until(limit: u64, mut done: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + ms(limit);
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        sleep(ms(40));
    }
}

/// Browsers made from Chromium, and Electron apps (VS Code, Slack ...), show themselves to accessibility only when they are started
/// with READABLE; the setting of the desktop is not enough. These are the ones whose start file is a script or a Snap somewhere else.
#[rustfmt::skip]
const CHROMIUM: &[&str] = &["google-chrome", "google-chrome-stable", "google-chrome-beta", "chromium", "chromium-browser", "microsoft-edge", "microsoft-edge-stable", "brave-browser", "brave-browser-stable", "vivaldi", "vivaldi-stable", "opera", "opera-stable"];
const READABLE: &str = "--force-renderer-accessibility";

fn inside(folder: PathBuf) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path())
}
/// Every program made from Chromium has "chrome_100_percent.pak" or its like in its folder.
fn has_chromium(folder: PathBuf) -> bool {
    inside(folder).any(|f| f.to_string_lossy().ends_with("_100_percent.pak"))
}
/// Whether this program is made from Chromium.
fn chromium(program: &str) -> bool {
    // a Snap is started by a link to snap itself, the program lies in the Snap's own folder
    if let Some((before, name)) = program.split_once("/snap/bin/") {
        let root = PathBuf::from(format!("{before}/snap/{}/current", name.split('.').next().unwrap_or(name)));
        let folders = ["usr/share", "usr/lib", "opt", "opt/brave.com"].into_iter().flat_map(|d| inside(root.join(d)));
        return folders.chain([root.clone()]).any(has_chromium);
    }
    let file = if program.contains('/') {
        Some(PathBuf::from(program))
    } else {
        std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join(program)).find(|f| f.is_file()))
    };
    let Some(file) = file.and_then(|f| f.canonicalize().ok()) else { return false };
    // beside it, or one folder up
    file.ancestors().skip(1).take(2).any(|d| has_chromium(d.into()))
}
/// The start line of such an app with READABLE in it.
fn readable(e: &Entry) -> Option<Vec<&str>> {
    let first = e.exec.first()?;
    let line = || e.exec.iter().map(String::as_str);
    if first.ends_with("flatpak") && e.exec.get(1)? == "run" {
        let id = line().skip(2).find(|w| !w.starts_with('-'))?;
        let roots = [PathBuf::from("/var/lib/flatpak"), data_home().join("flatpak")];
        // the box also hides from the app that somebody wants to read it
        let start = [&**first, "run", "--env=ACCESSIBILITY_ENABLED=1"];
        return chromium_flatpak(id, &roots).then(|| start.into_iter().chain(line().skip(2)).chain([READABLE]).collect());
    }
    let known = CHROMIUM.contains(&first.rsplit('/').next()?);
    (known || chromium(first)).then(|| line().chain([READABLE]).collect())
}
fn chromium_flatpak(id: &str, roots: &[PathBuf]) -> bool {
    roots.iter().map(|r| r.join("app").join(id).join("current/active/files")).any(|files| {
        let folders = ["", "extra", "lib", "share"].into_iter().flat_map(|d| inside(files.join(d)));
        folders.collect::<Vec<_>>().into_iter().any(has_chromium)
    })
}
/// Whether the app in front is made from Chromium. A Flatpak tells a process number that counts only inside its box, so its start file is asked too.
pub fn chromium_in_front() -> bool {
    let made = |pid: u32, class: &(String, String)| chromium(&format!("/proc/{pid}/exe")) || entry_of(class).and_then(readable).is_some();
    if !wayland() {
        return x().and_then(active).is_some_and(|w| made(w.pid, &w.class));
    }
    // as in `front`: older apps go through the X server, the others at least say who they are
    if let Some(w) = server().and_then(active).filter(|w| !w.class.1.is_empty()) {
        return made(w.pid, &w.class);
    }
    let found = ask(500, async |conn| {
        let top = front_top(conn).await?;
        let owner = zbus::names::BusName::try_from(top.node.name_as_str()?).ok()?;
        let pid = zbus::fdo::DBusProxy::new(conn).await.ok()?.get_connection_unix_process_id(owner).await.unwrap_or(0);
        Some(made(pid, &(top.app_name.clone(), top.app_name)))
    });
    found.unwrap_or(false)
}

/// The browser the user chose for links, if it is one of these: its start line.
/// shortcut: only the user's own choice in mimeapps.list; without one xdg-open decides, and the page may not be readable.
fn chromium_for_links() -> Option<Vec<&'static str>> {
    let list = std::fs::read_to_string(config().join("mimeapps.list")).ok()?;
    let stem = default_for_links(&list)?;
    readable(entries().iter().find(|e| e.stem == stem)?)
}
fn default_for_links(list: &str) -> Option<&str> {
    let mut lines = list.lines().skip_while(|l| l.trim() != "[Default Applications]").skip(1).take_while(|l| !l.starts_with('['));
    let value = lines.find_map(|l| l.trim().strip_prefix("x-scheme-handler/https="))?;
    value.split(';').next()?.trim().strip_suffix(".desktop")
}

/// Many apps are started by a message on the bus. gio sends that too, but it may end before the message is out.
fn start_app(e: &'static Entry) -> Result<(), String> {
    if readable(e).is_some_and(|line| launch(line[0], &line[1..])) {
        return Ok(());
    }
    let gio = || launch("gio", &["launch", &e.path]).then_some(()).ok_or("open_app failed: gio is missing (sudo apt install libglib2.0-bin)".to_string());
    let Some(bus) = bus().filter(|_| e.dbus) else { return gio() };
    bus.rt.spawn(async move {
        let asked = Instant::now();
        let path = format!("/{}", e.stem.replace('.', "/").replace('-', "_"));
        let sent = async {
            let conn = zbus::Connection::session().await?;
            let about = HashMap::<&str, zbus::zvariant::Value>::new();
            conn.call_method(Some(e.stem.as_str()), path, Some("org.freedesktop.Application"), "Activate", &(about,)).await
        };
        if let Err(why) = sent.await {
            crate::run::log(&format!("{} does not start: {why}", e.stem));
            // later nobody waits for it any more
            if asked.elapsed() < ms(5000) {
                let _ = gio();
            }
        }
    });
    Ok(())
}

/// GNOME's app switcher while it is open: the names of the apps in it, and which one is selected.
async fn switcher(conn: &zbus::Connection) -> Option<(Vec<String>, usize)> {
    let registry: AccessibleProxy = proxy_at(conn, REGISTRY, ROOT).await?;
    let apps = registry.get_children().await.ok()?;
    let infos = join_all(apps.iter().map(|app| info(conn, app))).await;
    let shell = apps.iter().zip(infos).find(|(_, i)| SHELLS.contains(&i.name.as_str()))?.0;
    // the stage, in it one group with all that is on the screen: what opened last comes last
    let stage = children(conn, shell, false).await;
    let group = children(conn, stage.first()?, false).await;
    let mut level: Vec<_> = children(conn, group.first()?, false).await.into_iter().rev().take(3).collect();
    while !level.is_empty() {
        let rows = join_all(level.iter().map(|n| children(conn, n, false))).await;
        for row in &rows {
            let infos = join_all(row.iter().map(|n| info(conn, n))).await;
            if let Some(selected) = infos.iter().position(|i| i.is(State::Selected)) {
                return Some((join_all(row.iter().map(|n| name_in(conn, n))).await, selected));
            }
        }
        level = rows.concat();
    }
    None
}

/// The first name in a part of the screen.
async fn name_in(conn: &zbus::Connection, node: &ObjectRefOwned) -> String {
    let mut level = vec![node.clone()];
    while !level.is_empty() {
        let infos = join_all(level.iter().map(|n| info(conn, n))).await;
        if let Some(i) = infos.into_iter().find(|i| !i.name.is_empty()) {
            return i.name;
        }
        level = join_all(level.iter().map(|n| children(conn, n, false))).await.concat();
    }
    String::new()
}

/// Brings an open app to the front with GNOME's app switcher; false: it is not in there.
fn switch_to(door: &portal::Door, name: &str) -> Result<bool, String> {
    door.held(Key::Sym(SUPER), || {
        door.stroke(&[], Key::Sym(TAB))?;
        let mut apps = None;
        wait_until(600, || {
            apps = ask(600, switcher);
            apps.is_some()
        });
        let there = apps.and_then(|(apps, now)| Some((apps.iter().position(|a| said_name(a) == name)? + apps.len() - now) % apps.len()));
        for _ in 0..there.unwrap_or(0) {
            door.stroke(&[], Key::Sym(TAB))?;
        }
        if there.is_none() {
            door.stroke(&[], Key::Sym(ESCAPE))?;
        }
        Ok(there.is_some())
    })
}

/// Brings its window to the front, or starts it. Returns when it has the keyboard, after 12 s at the latest.
pub fn open_app(app: &App) -> Result<String, String> {
    let all = entries();
    let found = all.iter().find(|e| e.path == app.id).or_else(|| find_entry(all, &app.name));
    let e = found.ok_or_else(|| format!("no app named {}", app.name))?;
    let opened = Ok(format!("opened {}", app.name));
    let behind = || Err(format!("{} did not come to the front", app.name));
    let Some(x) = x() else {
        let name = said_name(&e.name);
        let before = front();
        if before.app == name {
            return opened;
        }
        let raised = kde() && ask(1000, async |_| plasma_raise(e).await).is_some();
        // only the desktop itself may raise a window of an app that is open: its switcher does
        let open = gnome() && open_apps().contains(&name);
        let started = match open.then(portal::door) {
            Some(Ok(door)) => !switch_to(&door, &name)?,
            _ => true,
        };
        if started && !raised {
            start_app(e)?;
        }
        // some apps tell nothing or call themselves something else: then another window than before is in front, and stays
        let other = |now: &Front| (now.id, &now.app) != (before.id, &before.app);
        let mut since = None;
        let came = wait_until(if raised { 2000 } else { 8000 }, || {
            let now = front();
            if !started || !other(&now) {
                since = None;
            }
            now.app == name || (started && other(&now) && since.get_or_insert_with(Instant::now).elapsed() > ms(600))
        });
        if came {
            return opened;
        }
        return match front() {
            now if open_apps().contains(&name) || (now.app != UNKNOWN && !other(&now)) => behind(),
            now if now.app == UNKNOWN => Ok(format!("started {}, but I can't see whether it is in front", app.name)),
            _ => opened,
        };
    };
    let in_front = || active(x).is_some_and(|w| owns(e, &w.class));
    if in_front() {
        return opened;
    }
    let before = clients(x);
    let own = || clients(x).into_iter().rev().find(|id| win(x, *id).is_some_and(|w| owns(e, &w.class)));
    let raise = |id| root_message(x, id, x.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
    match own() {
        Some(id) => raise(id)?,
        None => start_app(e)?,
    }
    // a class that fits no name: a window that is new and has the keyboard is it
    let new = || !before.contains(&active_id(x)) && active(x).is_some_and(|w| w.pid != std::process::id());
    let mut there = None;
    let came = wait_until(12_000, || {
        // some window managers leave a new window behind the others
        if let Some(id) = own()
            && there.get_or_insert_with(Instant::now).elapsed() > ms(600)
        {
            there = Some(Instant::now());
            let _ = raise(id);
        }
        in_front() || new()
    });
    if !came {
        return behind();
    }
    wait_for_keyboard(x, 3000);
    sleep(ms(150));
    opened
}

/// Only http and https.
pub fn open_url(url: &str) -> Result<String, String> {
    if !web_address(url) {
        return Err("bad url".into());
    }
    if chromium_for_links().is_some_and(|line| launch(line[0], &[&line[1..], &[url]].concat())) {
        return Ok(format!("opened {url}"));
    }
    if !launch("xdg-open", &[url]) {
        return Err("xdg-open is missing (sudo apt install xdg-utils)".into());
    }
    Ok(format!("opened {url}"))
}

/// The program of the browser that opens links, if it can be started with an address: not one in a box of Flatpak.
pub fn browser_for_links() -> Option<String> {
    let chosen = std::fs::read_to_string(config().join("mimeapps.list")).ok().and_then(|list| default_for_links(&list).map(str::to_owned));
    let stem = chosen.or_else(|| {
        let out = Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/https"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        Some(String::from_utf8(out.stdout).ok()?.trim().strip_suffix(".desktop")?.to_owned())
    })?;
    let e = entries().iter().find(|e| e.stem == stem)?;
    // a snap is started through "env NAME=… /snap/bin/firefox"
    let program = e.exec.iter().find(|w| w.starts_with("/snap/bin/")).cloned().unwrap_or_else(|| opens_program(&App { id: e.path.clone(), name: e.name.clone() }));
    (!program.is_empty() && !program.ends_with("/env") && !program.ends_with("/flatpak")).then_some(program)
}
/// In this browser and no other.
pub fn open_url_in(program: &str, url: &str) -> Result<String, String> {
    if !web_address(url) {
        return Err("bad url".into());
    }
    let snap = program.strip_prefix("/snap/").filter(|p| !p.starts_with("bin/")).and_then(|p| p.split('/').next()).map(|name| format!("/snap/bin/{name}"));
    let program = snap.as_deref().unwrap_or(program);
    let args: &[&str] = if chromium(program) { &[READABLE, url] } else { &[url] };
    if launch(program, args) { Ok(format!("opened {url}")) } else { Err(format!("could not open {url}")) }
}

fn web_address(url: &str) -> bool {
    let low = url.to_ascii_lowercase();
    (low.starts_with("http://") || low.starts_with("https://")) && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Settings pages: the word, then the panel of GNOME, the module of KDE, the program of Xfce, the module of Cinnamon.
const SETTINGS: &[(&str, [&str; 4])] = &[
    ("wi-fi", ["wifi", "kcm_networkmanagement", "nm-connection-editor", "network"]),
    ("wifi", ["wifi", "kcm_networkmanagement", "nm-connection-editor", "network"]),
    ("bluetooth", ["bluetooth", "kcm_bluetooth", "blueman-manager", "bluetooth"]),
    ("network", ["network", "kcm_networkmanagement", "nm-connection-editor", "network"]),
    ("display", ["display", "kcm_kscreen", "xfce4-display-settings", "display"]),
    ("sound", ["sound", "kcm_pulseaudio", "pavucontrol", "sound"]),
    ("battery", ["power", "kcm_powerdevilprofilesconfig", "xfce4-power-manager-settings", "power"]),
    ("keyboard", ["keyboard", "kcm_keyboard", "xfce4-keyboard-settings", "keyboard"]),
    ("trackpad", ["mouse", "kcm_touchpad", "xfce4-mouse-settings", "mouse"]),
    ("touchpad", ["mouse", "kcm_touchpad", "xfce4-mouse-settings", "mouse"]),
    ("appearance", ["background", "kcm_lookandfeel", "xfce4-appearance-settings", "themes"]),
    ("wallpaper", ["background", "kcm_wallpaper", "xfdesktop-settings", "backgrounds"]),
    ("dock", ["ubuntu", "kcm_kwindecoration", "xfce4-panel", "panel"]),
    ("taskbar", ["ubuntu", "kcm_kwindecoration", "xfce4-panel", "panel"]),
    ("notification", ["notifications", "kcm_notifications", "xfce4-notifyd-config", "notifications"]),
    ("general", ["system", "kcm_about-distro", "xfce4-settings-manager", "info"]),
    ("focus", ["notifications", "kcm_notifications", "xfce4-notifyd-config", "notifications"]),
    ("accessibility", ["universal-access", "kcm_access", "xfce4-accessibility-settings", "accessibility"]),
    ("privacy", ["privacy", "kcm_recentFiles", "xfce4-settings-manager", "privacy"]),
];

enum Place {
    Home,
    /// the name xdg-user-dir knows
    Folder(&'static str),
    Page(&'static [&'static str; 4]),
}

/// "my downloads folder" or "display settings" as something to open.
fn place(text: &str) -> Option<Place> {
    let mut name = text.to_lowercase().trim().to_owned();
    for start in ["my ", "the "] {
        name = name.strip_prefix(start).map(str::to_owned).unwrap_or(name);
    }
    if let Some(page) = name.strip_suffix(" settings") {
        let page = if page == "displays" || page == "notifications" { &page[..page.len() - 1] } else { page };
        return SETTINGS.iter().find(|s| s.0 == page).map(|s| Place::Page(&s.1));
    }
    match name.strip_suffix(" folder").unwrap_or(&name) {
        "downloads" => Some(Place::Folder("DOWNLOAD")),
        "documents" => Some(Place::Folder("DOCUMENTS")),
        "desktop" => Some(Place::Folder("DESKTOP")),
        "home" => Some(Place::Home),
        _ => None,
    }
}

fn settings_program(page: &'static [&'static str; 4]) -> Option<(&'static str, Option<&'static str>)> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let mut all = [("gnome-control-center", "gnome", 0), ("systemsettings", "kde", 1), ("xfce4-settings-manager", "xfce", 2), ("cinnamon-settings", "cinnamon", 3)];
    all.sort_by_key(|a| !desktop.contains(a.1)); // the running desktop's own first
    let (program, _, column) = all.into_iter().find(|a| in_path(a.0))?;
    let arg = page[column];
    // Xfce has one program per page
    Some(match column {
        2 if in_path(arg) => (arg, None),
        2 => (program, None),
        _ => (program, Some(arg)),
    })
}

fn folder(kind: &str) -> PathBuf {
    let out = Command::new("xdg-user-dir").arg(kind).stdin(Stdio::null()).output().ok();
    let dir = out.map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
    dir.filter(|d| d.is_dir()).unwrap_or_else(home)
}

/// "Downloads", "Documents", "Desktop", "Home", "Applications", or a settings page such as "Wi-Fi settings".
/// None: no such place.
pub fn open_place(name: &str) -> Option<Result<String, String>> {
    let found = place(name)?;
    let before = x().map(active_id);
    let (started, limit) = match found {
        Place::Page(page) => match settings_program(page) {
            Some((program, arg)) => (launch(program, arg.as_slice()), 4000),
            None => return Some(Err("there is no settings program here".into())),
        },
        Place::Home => (launch("xdg-open", &[&home().to_string_lossy()]), 2000),
        Place::Folder(kind) => (launch("xdg-open", &[&folder(kind).to_string_lossy()]), 2000),
    };
    if !started {
        return Some(Err(format!("{name} could not be opened")));
    }
    // wait for its window; if it was in front already nothing changes, which is fine too
    if let Some(x) = x() {
        wait_until(limit, || Some(active_id(x)) != before);
        sleep(ms(150));
    }
    Some(Ok(format!("opened {name}")))
}

// ---------------------------------------------------------------- moving windows

/// Where a window goes. area is the screen without the panels.
fn tile(how: &str, now: Rect, area: Rect) -> Option<Rect> {
    let (w, h) = (area.w, area.h);
    let (mid_x, mid_y) = now.mid();
    let scaled = |by: f64| {
        let (sw, sh) = (w.min((now.w * by).max(300.0)), h.min((now.h * by).max(200.0)));
        Rect::new((mid_x - sw / 2.0).max(area.x).min(area.x + w - sw), (mid_y - sh / 2.0).max(area.y).min(area.y + h - sh), sw, sh)
    };
    Some(match how {
        "left" => Rect::new(area.x, area.y, w / 2.0, h),
        "right" => Rect::new(area.x + w / 2.0, area.y, w / 2.0, h),
        "top" => Rect::new(area.x, area.y, w, h / 2.0),
        "bottom" => Rect::new(area.x, area.y + h / 2.0, w, h / 2.0),
        "maximize" => area,
        "center" => Rect::new(area.x + (w - now.w) / 2.0, area.y + (h - now.h) / 2.0, now.w, now.h),
        "bigger" => scaled(1.3),
        "smaller" => scaled(1.0 / 1.3),
        _ => return None,
    })
}

fn states(x: &X, id: u32) -> Vec<u32> {
    prop(x, id, x.atoms._NET_WM_STATE)
}

/// Adds or removes window states and reads back; false if the window manager did not do it.
fn set_state(x: &X, id: u32, first: u32, second: u32, on: bool) -> bool {
    let is = || {
        let now = states(x, id);
        now.contains(&first) && (second == 0 || now.contains(&second))
    };
    let any = || states(x, id).iter().any(|s| *s == first || *s == second);
    let done = || if on { is() } else { !any() };
    done() || (root_message(x, id, x.atoms._NET_WM_STATE, [on as u32, first, second, 2, 0]).is_ok() && wait_until(2000, done))
}

/// The same on Wayland: with the shortcuts that GNOME and KDE have for it.
fn window_by_keys(how: &str) -> Result<String, String> {
    let how = how.to_lowercase().trim().to_owned();
    let (key, done) = match how.as_str() {
        "left" => (0xff51, "window: left"),
        "right" => (0xff53, "window: right"),
        "maximize" => (if kde() { PAGE_UP } else { 0xff52 }, "window: maximize"),
        "minimize" => (if kde() { PAGE_DOWN } else { 'h' as u32 }, "window minimized"),
        "fullscreen" | "exit fullscreen" => {
            need_door()?.stroke(&[], Key::Sym(0xffc8))?; // F11
            return Ok("pressed F11 for full screen".into());
        }
        _ => return Err(format!("in a Wayland session a window can go left, right, to the whole screen or away, not “{how}”")),
    };
    let front = front();
    if front.id == 0 {
        return Err("no window in front".into());
    }
    if kde() && key == PAGE_UP {
        // there the same key makes a maximized window small again
        let same = ask(500, async |_| Some(plasma_titled(&front.window).await)).unwrap_or_default();
        if !same.is_empty() && same.iter().all(|w| w.maximized) {
            return Ok(done.into());
        }
    }
    press_through(&*need_door()?, &[SUPER], key)?;
    sleep(ms(300));
    Ok(done.into())
}

/// left, right, top, bottom, maximize, center, bigger, smaller, fullscreen, exit fullscreen, minimize.
pub fn window(how: &str) -> Result<String, String> {
    let Some(x) = x() else { return window_by_keys(how) };
    let text = how;
    let how = text.to_lowercase().trim().to_owned();
    let w = active(x).filter(|w| w.pid != std::process::id()).ok_or("no window in front")?;
    let a = x.atoms;
    let full = |on| set_state(x, w.id, a._NET_WM_STATE_FULLSCREEN, 0, on);
    let stayed = "the window stayed full screen";
    match how.as_str() {
        "fullscreen" => return if full(true) { Ok("window is full screen".into()) } else { Err("this window cannot be full screen".into()) },
        "exit fullscreen" => return if full(false) { Ok("window is no longer full screen".into()) } else { Err(stayed.into()) },
        "minimize" => {
            if !full(false) {
                return Err(stayed.into());
            }
            root_message(x, w.id, a.WM_CHANGE_STATE, [3, 0, 0, 0, 0])?; // 3 = iconic
            let gone = wait_until(1500, || states(x, w.id).contains(&a._NET_WM_STATE_HIDDEN));
            return if gone { Ok("window minimized".into()) } else { Err("this window cannot be minimized".into()) };
        }
        _ => {}
    }
    if states(x, w.id).contains(&a._NET_WM_STATE_FULLSCREEN) {
        if !full(false) {
            return Err(stayed.into());
        }
        sleep(ms(300)); // moves are ignored while it comes back
    }
    let now = win(x, w.id).ok_or("this window cannot be moved")?;
    let area = display_at(now.area.mid()).work;
    if tile(&how, now.area, area).is_none() {
        return Err(format!("unknown window change {text}"));
    }
    let max = (a._NET_WM_STATE_MAXIMIZED_VERT, a._NET_WM_STATE_MAXIMIZED_HORZ);
    if how == "maximize" {
        return if set_state(x, w.id, max.0, max.1, true) { Ok("window: maximize".into()) } else { Err("the window did not move there".into()) };
    }
    // a maximized window ignores moves
    set_state(x, w.id, max.0, max.1, false);
    let now = win(x, w.id).ok_or("this window cannot be moved")?;
    let mut goal = tile(&how, now.area, area).ok_or("this window cannot be moved")?;
    let apply = |goal: Rect| {
        let (gx, gy, gw, gh) = request(goal, now.frame, now.shadow);
        // gravity north west, all four values given, asked by a pager
        root_message(x, w.id, a._NET_MOVERESIZE_WINDOW, [1 | 0xf << 8 | 2 << 12, gx as u32, gy as u32, gw, gh])
    };
    apply(goal)?;
    sleep(ms(100));
    let mut got = win(x, w.id).ok_or("this window cannot be moved")?.area;
    if got.x + got.w > area.x + area.w + 5.0 || got.y + got.h > area.y + area.h + 5.0 {
        // wider than asked for: keep all of it on the screen
        goal.x = got.x.min(area.x + area.w - got.w).max(area.x);
        goal.y = got.y.min(area.y + area.h - got.h).max(area.y);
        apply(Rect::new(goal.x, goal.y, got.w, got.h))?;
        sleep(ms(100));
        got = win(x, w.id).map_or(got, |w| w.area);
    }
    // some apps have a smallest size, so the place counts
    if (got.x - goal.x).abs() >= 30.0 || (got.y - goal.y).abs() >= 30.0 {
        return Err("the window did not move there".into());
    }
    let same = (got.w - goal.w).abs() < 30.0 && (got.h - goal.h).abs() < 30.0;
    Ok(format!("window: {how}{}", if same { "" } else { ", but the app does not allow that size" }))
}

// ---------------------------------------------------------------- menus

/// The items under a menu bar entry or a submenu; some toolkits put a menu box in between.
async fn menu_items(conn: &zbus::Connection, node: &ObjectRefOwned) -> Vec<(ObjectRefOwned, String)> {
    let mut kids = children(conn, node, false).await;
    if let [only] = kids.as_slice() {
        let i = info(conn, only).await;
        if matches!(i.role, Some(Role::Menu | Role::PopupMenu)) && (i.name.is_empty() || i.role == Some(Role::PopupMenu)) {
            kids = children(conn, only, false).await;
        }
    }
    let names = join_all(kids.iter().map(|k| info(conn, k))).await;
    kids.into_iter().zip(names).map(|(k, i)| (k, one_line(&i.name))).collect()
}

async fn menu_bar(conn: &zbus::Connection, top: &ObjectRefOwned) -> Option<ObjectRefOwned> {
    let mut level = vec![top.clone()];
    for _ in 0..6 {
        let kids: Vec<ObjectRefOwned> = join_all(level.iter().map(|n| children(conn, n, false))).await.concat();
        let infos = join_all(kids.iter().map(|n| info(conn, n))).await;
        level = vec![];
        for (node, i) in kids.into_iter().zip(infos) {
            if i.role == Some(Role::MenuBar) {
                return Some(node);
            }
            if i.is(State::Showing) && level.len() < 50 {
                level.push(node);
            }
        }
    }
    None
}

async fn choose(conn: &zbus::Connection, path: &str, how: Menu) -> Result<String, String> {
    let none = || "this app has no menu bar".to_string();
    let top = front_top(conn).await.ok_or_else(none)?;
    let bar = menu_bar(conn, &top.node).await.ok_or_else(none)?;
    let names: Vec<&str> = path.split('>').map(str::trim).filter(|n| !n.is_empty()).collect();
    if names.len() < 2 {
        return Err("menu needs a path like “Format > Font”".into());
    }
    let mut level = menu_items(conn, &bar).await;
    let titles = |level: &[(ObjectRefOwned, String)]| level.iter().map(|l| l.1.clone()).collect::<Vec<_>>();
    let (mut chosen, mut way) = (None, MenuPath::new(how));
    for name in names {
        let i = way.take(name, &titles(&level))?;
        let (node, _) = level.swap_remove(i);
        level = menu_items(conn, &node).await;
        chosen = Some(node);
    }
    let shown = way.shown();
    if !level.is_empty() {
        return Err(way.is_menu(&titles(&level)));
    }
    let item = chosen.ok_or_else(none)?;
    let failed = || format!("could not choose {shown}");
    if !info(conn, &item).await.is(State::Sensitive) {
        return Err(format!("“{shown}” is greyed out now"));
    }
    if let Some(done) = how.ends(&shown, path) {
        return done;
    }
    let p: ActionProxy = proxy(conn, &item).await.ok_or_else(failed)?;
    let i = click_action(&p).await.unwrap_or(0);
    // an item that opens a dialog may answer only when the dialog closes
    match tokio::time::timeout(ms(1500), p.do_action(i)).await {
        Err(_) => Err(format!("chose {shown}, but the app has not answered yet: it may have opened a dialog, look at SCREEN before going on")),
        Ok(Ok(true)) => Ok(format!("chose {shown}")),
        Ok(_) => Err(failed()),
    }
}

/// "Format > Font…": an item of the menu bar of the front app. The error lists the names that exist.
pub fn menu(path: &str, how: Menu) -> Result<String, String> {
    let bus = bus().ok_or(NO_A11Y)?;
    let done = bus.rt.block_on(async { tokio::time::timeout(ms(4000), choose(&bus.a11y, path, how)).await });
    let done = done.unwrap_or_else(|_| Err("the app does not answer".into()));
    sleep(ms(120));
    done
}

// ---------------------------------------------------------------- screenshot

/// Averages blocks of pixels down to the size in points; the input has four bytes a pixel.
fn shrink(pixels: &[u8], from: (usize, usize), to: (usize, usize)) -> Vec<u8> {
    let mut out = Vec::with_capacity(to.0 * to.1 * 4);
    for y in 0..to.1 {
        let rows = y * from.1 / to.1..((y + 1) * from.1 / to.1).max(y * from.1 / to.1 + 1);
        for x in 0..to.0 {
            let left = x * from.0 / to.0;
            let columns = left..((x + 1) * from.0 / to.0).max(left + 1);
            let (mut sum, n) = ([0u32; 4], (rows.len() * columns.len()) as u32);
            for row in rows.clone() {
                for p in pixels[(row * from.0 + columns.start) * 4..(row * from.0 + columns.end) * 4].chunks_exact(4) {
                    for i in 0..4 {
                        sum[i] += p[i] as u32;
                    }
                }
            }
            out.extend(sum.map(|s| (s / n) as u8));
        }
    }
    out
}

/// JPEG of one display without Vesper's own windows, scaled so that one pixel is one point.
pub fn screenshot(of: &Display) -> Option<Vec<u8>> {
    let a = of.area;
    let Some(x) = x() else { return picture_through(of) };
    let (w, h) = (a.w as usize, a.h as usize);
    crate::win::cover(true);
    let image = x.conn.get_image(ImageFormat::Z_PIXMAP, x.root, a.x as i16, a.y as i16, w as u16, h as u16, !0).ok().and_then(|c| c.reply().ok());
    crate::win::cover(false);
    let image = image?;
    if w == 0 || h == 0 || image.data.len() != w * h * 4 {
        return None;
    }
    jpeg(image.data, (w, h), of, jpeg_encoder::ColorType::Bgra)
}

fn jpeg(pixels: Vec<u8>, from: (usize, usize), of: &Display, colors: jpeg_encoder::ColorType) -> Option<Vec<u8>> {
    let scale = of.scale.max(1.0);
    let size = ((of.area.w / scale).round() as usize, (of.area.h / scale).round() as usize);
    let pixels = if size == from { pixels } else { shrink(&pixels, from, size) };
    let mut out = vec![];
    jpeg_encoder::Encoder::new(&mut out, 70).encode(&pixels, size.0 as u16, size.1 as u16, colors).ok()?;
    Some(out)
}

/// The same on Wayland: the desktop's picture shows all monitors, cut here to one of them.
fn picture_through(of: &Display) -> Option<Vec<u8>> {
    crate::win::cover(true);
    let (done, got) = std::sync::mpsc::channel();
    std::thread::spawn(move || _ = done.send(portal::picture()));
    // the first time the desktop asks the user: Vesper is not away until they answer
    let png = got.recv_timeout(ms(1500)).or_else(|_| {
        crate::win::cover(false);
        got.recv()
    });
    crate::win::cover(false);
    let png = png.ok().flatten();
    let all = tiny_skia::Pixmap::decode_png(&png?).ok()?;
    let areas: Vec<Rect> = displays().iter().map(|d| d.area).collect();
    let (left, top) = areas.iter().fold((f64::MAX, f64::MAX), |m, a| (m.0.min(a.x), m.1.min(a.y)));
    let right = areas.iter().fold(f64::MIN, |m, a| m.max(a.x + a.w));
    let zoom = all.width() as f64 / (right - left);
    let a = of.area;
    let (x, y) = (((a.x - left) * zoom).round() as usize, ((a.y - top) * zoom).round() as usize);
    let (w, h) = (((a.w * zoom).round() as usize).min((all.width() as usize).checked_sub(x)?), ((a.h * zoom).round() as usize).min((all.height() as usize).checked_sub(y)?));
    let pixels: Vec<u8> = all.data().chunks_exact(all.width() as usize * 4).skip(y).take(h).flat_map(|row| &row[x * 4..(x + w) * 4]).copied().collect();
    (w > 0 && h > 0).then(|| jpeg(pixels, (w, h), of, jpeg_encoder::ColorType::Rgba))?
}

// ---------------------------------------------------------------- safety, start at login, folders

/// The program asks for a password or a permission.
fn is_prompt(name: &str) -> bool {
    let name = name.to_lowercase();
    // the kernel and some window classes cut or respell these names, so beginnings are enough
    [
        "polkit-gnome-au", "polkit-gnome-authentication", "xfce-polkit", "polkit-kde-auth", "polkit-mate-aut", "polkit-mate-authentication",
        "lxqt-policykit", "gcr-prompter", "pinentry", "ksecretd", "kwalletd",
    ]
    .iter()
    .any(|p| name.starts_with(p) || name.starts_with(&format!("org.kde.{p}")))
}

/// The system asks for a password or a permission: Vesper keeps its hands still.
pub fn system_prompt_open() -> bool {
    if portal::asking() {
        return true;
    }
    if let Some(x) = x() {
        let asking = |id: u32| win(x, id).is_some_and(|w| is_prompt(&w.class.0) || is_prompt(&w.class.1) || is_prompt(&program(w.pid)));
        if clients(x).into_iter().any(asking) {
            return true;
        }
    }
    // GNOME and Cinnamon draw the question inside the shell: a password field there has the keyboard
    let last = seen().focused.clone();
    let Some(node) = last else { return false };
    ask(300, async |conn| {
        let i = info(conn, &node).await;
        if i.role != Some(Role::PasswordText) || !i.is(State::Focused) {
            return Some(false);
        }
        let app = proxy::<AccessibleProxy>(conn, &node).await?.get_application().await.ok()?;
        let name = info(conn, &app).await.name.to_lowercase();
        Some(SHELLS.contains(&name.as_str()))
    })
    .unwrap_or(false)
}

/// Password managers: their texts are never read out of the window as a whole or as a selection.
fn holds_secrets(app: &str) -> bool {
    let name: String = app.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '.').collect();
    ["1password", "bitwarden", "keepass", "enpass", "seahorse", "passwordsandkeys", "kwallet", "dashlane", "lastpass", "nordpass", "protonpass", "proton.pass", "world.secrets"]
        .iter()
        .any(|p| name.contains(p))
        || name == "secrets"
}

/// The front app keeps passwords (a password manager): its words are not given to the speech recogniser.
pub fn secrets_in_front() -> bool {
    match x() {
        Some(x) => active(x).is_some_and(|w| holds_secrets(&w.class.0) || holds_secrets(&w.class.1) || holds_secrets(&app_name(&w.class, w.pid))),
        None => holds_secrets(&front().app),
    }
}

/// A desktop entry's Exec needs quotes around a path with spaces or signs.
fn autostart(program: &str) -> String {
    let mut quoted = String::new();
    for c in program.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', '\\', c]),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    format!("[Desktop Entry]\nType=Application\nName=Vesper\nExec=\"{quoted}\"\nX-GNOME-Autostart-enabled=true\n")
}

fn config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".config"))
}

/// Starts with the computer, or not.
pub fn start_at_login(on: bool) -> Result<(), String> {
    let file = config().join("autostart/vesper.desktop");
    let failed = |e: std::io::Error| format!("could not change the start at login: {e}");
    if !on {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
            _ => Ok(()),
        };
    }
    // an AppImage runs from a folder that is gone after a restart
    let program = std::env::var_os("APPIMAGE").map(PathBuf::from).map_or_else(std::env::current_exe, Ok).map_err(failed)?;
    std::fs::create_dir_all(config().join("autostart")).map_err(failed)?;
    std::fs::write(file, autostart(&program.to_string_lossy())).map_err(failed)
}

/// Where settings, the speech model and the log are kept; made if missing, readable only by the user.
pub fn data_dir() -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = data_home().join("vesper");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_apps_get_their_switch() {
        let dir = std::env::temp_dir().join(format!("vesper-chromium-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let file = dir.join("bin/tool");
        std::fs::write(&file, "").unwrap();
        let line = file.to_str().unwrap();
        let entry = |exec: &str| entry(&format!("[Desktop Entry]\nType=Application\nName=A\nExec={exec}\n"), &[], &[], &|_| true).unwrap();
        assert_eq!(readable(&entry(&format!("{line} %F"))), None);
        std::fs::write(dir.join("chrome_100_percent.pak"), "").unwrap();
        assert_eq!(readable(&entry(&format!("{line} --new %F"))), Some(vec![line, "--new", READABLE]));
        assert_eq!(readable(&entry("/usr/bin/google-chrome-stable %U")), Some(vec!["/usr/bin/google-chrome-stable", READABLE]));
        let snap = dir.join("snap/bin/some.tool").to_str().unwrap().to_owned();
        std::fs::create_dir_all(dir.join("snap/some/current/usr/share/some")).unwrap();
        assert_eq!(readable(&entry(&snap)), None);
        std::fs::write(dir.join("snap/some/current/usr/share/some/chrome_100_percent.pak"), "").unwrap();
        assert_eq!(readable(&entry(&format!("{snap} --own %F"))), Some(vec![&*snap, "--own", READABLE]));
        let files = dir.join("app/com.some.App/current/active/files/extra");
        std::fs::create_dir_all(&files).unwrap();
        assert!(!chromium_flatpak("com.some.App", &[dir.clone()]));
        std::fs::write(files.join("chrome_100_percent.pak"), "").unwrap();
        assert!(chromium_flatpak("com.some.App", &[dir.clone()]) && !chromium_flatpak("com.other.App", &[dir.clone()]));
        assert_eq!(readable(&entry("/usr/bin/flatpak run --command=x com.not.there @@u %U @@")), None);
        assert_eq!(readable(&entry("sh -c \"google-chrome $HOME\"")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn program_names() {
        assert_eq!(program_of("/opt/google/chrome/chrome --force-renderer-accessibility --user-data-dir=/tmp/a"), "chrome");
        assert_eq!((program_of("/opt/My Apps/tool"), program_of("mousepad"), program_of("")), ("tool", "mousepad", ""));
    }

    #[test]
    fn browser_for_links() {
        let list = "[Added Associations]\nx-scheme-handler/https=firefox.desktop;\n\n[Default Applications]\ntext/html=a.desktop\nx-scheme-handler/https=google-chrome.desktop;b.desktop\n";
        assert_eq!(default_for_links(list), Some("google-chrome"));
        assert_eq!(default_for_links("[Added Associations]\nx-scheme-handler/https=firefox.desktop;\n"), None);
    }

    #[test]
    fn keys() {
        assert_eq!(parse_key("cmd+shift+n"), Some((vec![CONTROL, SHIFT], 'n' as u32)));
        assert_eq!(parse_key("Return").unwrap().1, RETURN);
        assert_eq!(parse_key("Backspace").unwrap().1, 0xff08);
        assert_eq!(parse_key("cmd + Left Arrow"), Some((vec![CONTROL], 0xff51)));
        assert_eq!(parse_key("page_down").unwrap().1, 0xff56);
        assert_eq!(parse_key("cmd++"), Some((vec![CONTROL], '=' as u32)));
        assert_eq!(parse_key("cmd+plus"), parse_key("cmd++"));
        assert_eq!(parse_key("super+f12"), Some((vec![SUPER], 0xffc9)));
        assert!(parse_key("ctrl+shift+tab").is_some());
        assert!(["+", "hyper+n", "banana", "f13", "m n"].iter().all(|k| parse_key(k).is_none()));
        assert_eq!((media_word("Volume Down"), media_word("play/pause")), (Some("volumedown"), Some("playpause")));
        assert_eq!((media_word("return"), media_word("m")), (None, None));
        assert_eq!((mute_word("Mute "), mute_word("m")), (Some(true), None));
        assert_eq!((keysym('a'), keysym('é'), keysym('م'), keysym('🙂')), (0x61, 0xe9, 0x0100_0645, 0x0101_f642));
        assert_eq!(plain_text("a\r\nb\rc\u{2028}d\u{3}\u{8}\u{7f}\te 👩‍👩‍👧 مرحبا"), "a\nb\nc\nd\te 👩‍👩‍👧 مرحبا");
    }

    #[test]
    fn content_of_a_window() {
        let window = Rect::new(100.0, 50.0, 640.0, 508.0);
        let at = |w, h| content(window, Rect::new(0.0, 0.0, w, h)).map(|a| (a.x, a.y));
        assert_eq!(at(640.0, 480.0), Some((100.0, 78.0))); // a title bar of 28
        assert_eq!(at(632.0, 476.0), Some((104.0, 78.0))); // and borders of 4
        assert_eq!(at(640.0, 508.0), Some((100.0, 50.0))); // draws its own
        assert_eq!((at(700.0, 480.0), at(640.0, 300.0), at(0.0, 0.0)), (None, None, None));
    }

    #[test]
    fn shortcuts_of_the_second_layout() {
        let (a, q, sheen) = ('a' as u32, 'q' as u32, 0x05d4);
        let two = |second: [u32; 2]| Map { first: 24, per: 4, syms: vec![q, 0x51, second[0], 0, a, 0x41, second[1], 0, CONTROL, 0, 0, 0] };
        let at = |second, layout, sym| two(second).on(layout).find(sym).unwrap().0;
        assert_eq!((at([a, q], 0, a), at([a, q], 1, a), at([a, q], 1, q), at([a, q], 1, CONTROL)), (25, 24, 25, 26));
        assert_eq!(at([sheen, sheen], 1, a), 25);
    }

    #[test]
    fn layouts_of_plasma() {
        let on = |at: usize, all: &[&str], settings: &str| layout_of(at, &all.iter().map(|l| l.to_string()).collect::<Vec<_>>(), settings).0;
        let serbian = "[Layout]\nLayoutList=rs,rs,ru\nUse=true\nVariantList=latin,,\n";
        assert_eq!((on(0, &["rs", "rs", "ru"], serbian), on(1, &["rs", "rs", "ru"], serbian)), (Layout::Latin, Layout::Other("rs+latin".into())));
        assert_eq!((on(1, &["us", "ara"], ""), on(0, &["ara"], ""), on(0, &["us", "ara"], "")), (Layout::Other("us".into()), Layout::Other("us".into()), Layout::Latin));
        assert_eq!(on(0, &["rs"], serbian), Layout::Other("us".into())); // settings of other layouts
    }

    #[test]
    fn letters_on_another_keyboard() {
        let settings = |sources: &str, last: &str, own: bool| {
            let line = |key: &str, value: &str| format!("org.gnome.desktop.input-sources {key} {value}\n");
            line("mru-sources", last) + &line("per-window", &own.to_string()) + &line("sources", sources)
        };
        let on = |sources: &str, last: &str| layout_in(&settings(sources, last, false), true, true);
        let (two, none) = ("[('xkb', 'us'), ('xkb', 'ara')]", "@a(ss) []");
        let other = |own: &str| Layout::Other(own.into());
        // the user has switched to it, has not switched, or has another one now than those two
        assert_eq!((on(two, "[('xkb', 'ara'), ('xkb', 'us')]"), on(two, two), on(two, none), on(two, "[('xkb', 'fr')]")), (other("us"), Layout::Latin, Layout::Latin, Layout::Latin));
        assert_eq!((on("[('xkb', 'ara')]", none), on("[('xkb', 'us'), ('xkb', 'rs+latin')]", none), layout_in("", true, true)), (other("us"), Layout::Latin, Layout::Latin));
        assert_eq!(on("[('xkb', 'ru'), ('xkb', 'fr')]", "[('xkb', 'ru')]"), other("fr"));
        assert_eq!(on("[('xkb', 'fr'), ('xkb', 'us'), ('xkb', 'ru')]", "[('xkb', 'ru'), ('xkb', 'us')]"), other("us")); // the last one with English letters
        assert_eq!(on("[('xkb', 'us'), ('ibus', 'mozc-jp')]", "[('ibus', 'mozc-jp')]"), Layout::Method);
        // nobody has written it down: it may be the Arabic one, and what works with both is right if there is a clipboard
        let unsure = |own: bool, ibus: bool, pastes: bool| layout_in(&settings(two, two, own), ibus, pastes);
        assert_eq!((unsure(true, true, true), unsure(false, false, true), unsure(true, false, false)), (other("us"), other("us"), Layout::Latin));
        let three = |second: &str| layout_in(&settings(&format!("[('xkb', 'us'), ('xkb', '{second}'), ('xkb', 'ara')]"), none, true), true, true);
        assert_eq!((three("gb"), three("fr")), (other("us"), Layout::Latin)); // letters in the same places, and in others

        assert_eq!(places_in("<AC01> = 38; <AD01> = 24; key <AC01> { [ q, Q ] }; key <AD01> { type= \"X\", symbols[Group1]= [ a, A ] };"), [('a', 16, 0), ('A', 16, 1), ('q', 30, 0), ('Q', 30, 1)]);
        assert_eq!(places_in("<AC01> = 38; key <AC01> { [ Arabic_sheen, backslash, 7 ] };"), [('\\', 30, 1), ('7', 30, 2)]);
        let gone = |id: &str, levels| ('!'..='~').filter(|c| gets_lost(&c.to_string(), &[id.to_string()], levels)).collect::<String>();
        let lost = |id: &str| gone(id, 3);
        assert_eq!(["us", "de", "fr", "es", "pt"].map(|id| gone(id, 8)), ["", "^`", "", "^`", "^`~"]); // as measured on KDE
        // as measured on GNOME 46 and 50, where "<" came out as "z"
        assert_eq!(["us", "gb", "de", "fr", "es", "it", "pt", "br", "tr", "ara"].map(lost), ["", "<>", "^`", "$<>", "<>^`", "<>", "<>^`~", "<>^`", "", ""]);
        assert_eq!(["1", "=", "q", "a", "`", "\\", "v", "/"].map(|c| place_of(c.chars().next().unwrap()).unwrap().0), [2, 13, 16, 30, 41, 43, 47, 53]);
        assert_eq!((place_of('?'), place_of('|'), place_of(' '), place_of('é')), (Some((53, true)), Some((43, true)), None, None));
        let key = |layout: &Layout, c: char| key_on(layout, c as u32).0;
        assert_eq!((key(&other("us"), 'c'), key(&other("us"), '/'), key(&Layout::Latin, 'c')), (Key::Place(46), Key::Place(53), Key::Sym('c' as u32)));
        assert_eq!((key(&other("us+dvorak"), 'w'), key(&other("us+dvorak"), ',')), (Key::Place(51), Key::Sym(',' as u32))); // place 51 is the comma of others
        // ctrl and the English place of "a" would be ctrl+q there
        assert_eq!((key(&other("fr"), 'a'), key(&other("fr"), '/'), key_on(&other("fr"), RETURN).0), (Key::Place(16), Key::Sym('/' as u32), Key::Sym(RETURN)));
    }

    #[test]
    fn windows_go_where_asked() {
        let (desk, now) = (Rect::new(0.0, 40.0, 1000.0, 800.0), Rect::new(100.0, 100.0, 600.0, 400.0));
        assert_eq!(tile("right", now, desk), Some(Rect::new(500.0, 40.0, 500.0, 800.0)));
        let big = tile("bigger", now, desk).unwrap();
        assert!(big.x >= 0.0 && big.y >= 40.0 && big.x + big.w <= 1000.0 && big.y + big.h <= 840.0);
        assert_eq!(tile("sideways", now, desk), None);
        // a frame of the window manager, then a GTK shadow around the client
        let (frame, none) = ([2.0, 2.0, 30.0, 2.0], [0.0; 4]);
        assert_eq!(request(desk, frame, none), (0, 40, 996, 768));
        let shadow = [10.0, 10.0, 8.0, 12.0];
        assert_eq!(request(desk, none, shadow), (-10, 32, 1020, 820));
        assert_eq!(visible(Rect::new(-10.0, 32.0, 1020.0, 820.0), none, shadow), desk);
        assert_eq!(dpi_scale("*color: 1\nXft.dpi:\t192\n"), 2.0);
        assert_eq!(dpi_scale(""), 1.0);
    }

    #[test]
    fn screen_lines() {
        assert_eq!(role_word(Role::Entry, true, false), Some("TextField"));
        assert_eq!(role_word(Role::Text, true, true), Some("TextArea"));
        assert_eq!(role_word(Role::Text, false, true), Some("StaticText"));
        assert_eq!(role_word(Role::Panel, false, false), None);
        assert!(WANTED.iter().all(|r| role_word(*r, false, false).is_some()));
        assert_eq!(label(&["Name\nhere", "Name here", "", "x"], false), "Name here | x");
        assert_eq!(label(&["Password"], true), "Password | password field");
        assert_eq!(label(&[&"é".repeat(200)], false).chars().count(), 100);

        let item = |role, text: &str, x: f64, showing| {
            let item = Item { role, label: text.into(), area: Some(Rect::new(x, 20.0, 40.0, 20.0)), node: Default::default(), showing };
            (item, String::new())
        };
        let mut inside = item("StaticText", "Save", 110.0, true);
        inside.1 = "Save".into();
        let items = vec![item("Button", "Far", 2000.0, true), item("Button", "Save", 100.0, true), inside, item("Link", "Below", 0.0, false)];
        let display = Display { area: Rect::new(20.0, 0.0, 1000.0, 800.0), work: Rect::default(), scale: 2.0 };
        let coords = Coords { window: false, scale: 1.0, shift: (0.0, 0.0), placed: true };
        let screen = listing("Editor", items, Some(Rect::new(0.0, 0.0, 1000.0, 800.0)), display, coords);
        assert_eq!(
            screen.text,
            "front app: Editor\n0 Button \"Save\" (50,15)\n1 Button \"Far\" (not visible, scroll to it)\n2 Link \"Below\" (not visible, scroll to it)"
        );
        assert_eq!(screen.elements.len(), 3);

        let nodes = vec![("see \u{fffc} now".into(), vec![1, 2]), ("the link".into(), vec![]), ("after".into(), vec![])];
        assert_eq!(join_text(&nodes, 0, 0), "see the link now\nafter");
    }

    #[test]
    fn pages_of_kde() {
        let page = |shown: &str, language: &str| {
            let file = |name: &str, de: &str| format!("[Desktop Entry]\nExec=systemsettings\nName={name}\nName[de]={de}\n");
            let files = [file("Users", "Benutzer"), file("Keyboard", "Tastatur"), file("Sound", "Klang"), file("Sound Theme", "Klang")];
            kde_page(shown, files.into_iter(), &languages(language))
        };
        assert_eq!(page("Benutzer", "de_DE.UTF-8").as_deref(), Some("Users"));
        assert_eq!(page("Tastatur", "de").as_deref(), Some("Keyboard"));
        assert_eq!(page("Keyboard", "C.UTF-8").as_deref(), Some("Keyboard"));
        assert_eq!(page("Klang", "de").as_deref(), Some("Sound > Sound Theme"));
        assert_eq!(page("Etwas", "de"), None);
    }

    #[test]
    fn desktop_files() {
        let file = "[Desktop Entry]\nType=Application\nName=Calculator\nName[de]=Rechner\nGenericName=Adding machine\nKeywords=sum;math;\nNotShowIn=KDE;\n[Desktop Action new]\nName=Wrong\n";
        let read = |text: &str, desktop| entry(text, &languages("de_DE.UTF-8"), &[desktop], &|p| p == "there");
        assert!(read("[Desktop Entry]\nType=Application\nName=A\n", "").is_some(), "a desktop without a name hides nothing");
        let e = read(file, "GNOME").unwrap();
        assert_eq!((e.name.as_str(), e.english.as_str()), ("Rechner", "Calculator"));
        assert!(!e.dbus && read(&file.replace("Keywords", "DBusActivatable=true\nKeywords"), "GNOME").unwrap().dbus);
        assert!(read(file, "KDE").is_none());
        for hidden in ["NoDisplay=true", "Hidden=true", "TryExec=gone", "OnlyShowIn=XFCE;"] {
            assert!(read(&format!("[Desktop Entry]\nType=Application\nName=A\n{hidden}\n"), "GNOME").is_none(), "{hidden}");
        }
        let all = [Entry { path: "/c".into(), stem: "org.gnome.Calculator".into(), ..e }];
        let names: Vec<String> = app_list(&all).into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["Rechner", "Calculator", "Adding machine"]);
        assert!(["rechner", "calculator", "Math"].iter().all(|n| find_entry(&all, n).is_some()));
        assert!(find_entry(&all, "editor").is_none());
        assert!(owns(&all[0], &("gnome-calculator".into(), "org.gnome.Calculator".into())));
        let run = |exec: &str| read(&format!("[Desktop Entry]\nType=Application\nName=A\nExec={exec}\n"), "GNOME").unwrap();
        let class = ("gnome-calculator".to_string(), "Gnome-calculator".to_string());
        assert!(owns(&run("/usr/bin/gnome-calculator %U"), &class) && !owns(&run("gnome-calculator --solve 1+1"), &class));
        assert_eq!(languages("C.UTF-8"), Vec::<String>::new());
        assert_eq!((said_name("Google Chrome"), said_name("Google")), ("Chrome".into(), "Google".into()));
        assert_eq!(app_name(&Default::default(), 0), "", "a window without a class is no app");
    }

    #[test]
    fn an_open_menu() {
        let (bar, menu, item) = (Some(Role::MenuBar), Some(Role::Menu), Some(Role::MenuItem));
        assert!(!in_open_menu(menu, bar) && !in_open_menu(item, bar) && !in_open_menu(bar, Some(Role::Frame)) && !in_open_menu(None, None));
        assert!(in_open_menu(item, menu) && in_open_menu(item, item) && in_open_menu(Some(Role::PopupMenu), Some(Role::Frame)) && in_open_menu(menu, Some(Role::Window)));
    }

    #[test]
    fn a_dialog_in_a_page_is_no_window() {
        let app = Some(Role::Application);
        assert!([Role::Frame, Role::Window, Role::Dialog].into_iter().all(|r| is_window(r, app)));
        assert!([Some(Role::DocumentWeb), Some(Role::Section), Some(Role::Embedded), None].into_iter().all(|p| !is_window(Role::Dialog, p)));
        assert!(!is_window(Role::Panel, app));
    }

    #[test]
    fn places_menus_secrets() {
        assert!(place("nonsense").is_none());
        assert!(matches!(place("my downloads folder"), Some(Place::Folder("DOWNLOAD"))));
        assert!(matches!(place("the home folder"), Some(Place::Home)));
        assert!(matches!(place("Displays settings"), Some(Place::Page(_))));
        assert!(place("my wifi settings").is_some() && place("applications").is_none());
        assert!(web_address("https://example.org/a?b=1"));
        assert!(!["file:///etc/passwd", "example.org", "https://a b", "javascript:alert(1)"].iter().any(|u| web_address(u)));

        let titles = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(best_menu("Font", &titles(&["Font Panel", "Font"])), Some(1));
        assert_eq!(best_menu("export as pdf", &titles(&["Export", "Export as PDF…"])), Some(1));
        assert_eq!(best_menu("Ex", &titles(&["Export", "Exit"])), None);

        assert!(["1Password", "KeePassXC", "org.gnome.seahorse.Application", "kwalletmanager5", "Secrets"].iter().all(|a| holds_secrets(a)));
        assert!(!holds_secrets("Text Editor"));
        assert!(is_prompt("polkit-gnome-authentication-agent-1") && is_prompt("pinentry-gtk-2") && !is_prompt("gnome-terminal"));
        assert_eq!(battery_words(80.0, 1), ", battery 80%, charging");
        assert!(autostart("/opt/My Apps/vesper").contains("Exec=\"/opt/My Apps/vesper\"\n"));
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod desktop;
