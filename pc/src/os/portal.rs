//! Wayland lets no program press keys or move the mouse on its own. The desktop does it for a program the user allowed
//! to (xdg-desktop-portal, "remote desktop"): it asks once, and a token in the settings keeps the yes.
use futures_util::StreamExt;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const CAST: &str = "org.freedesktop.portal.ScreenCast";

const ASKING: &str = "Your desktop is asking whether Vesper may use the keyboard and the mouse. Answer it, then ask me again.";
const REFUSED: &str = "I may not use the keyboard and the mouse: your desktop asked, and the answer was no. Ask me again and it will ask once more.";
const ENDED: &str = "Your desktop took the keyboard and the mouse away from me. Ask me again to give them back.";

type Options = HashMap<&'static str, Value<'static>>;
type Answer = HashMap<String, OwnedValue>;

/// The permission, as long as it lasts.
pub struct Door {
    conn: zbus::Connection,
    session: OwnedObjectPath,
    /// the monitor the user shared: its number, and its size in the units the mouse is moved in
    monitor: Option<(u32, (i32, i32))>,
}

enum State {
    Closed,
    Asking(Instant),
    Open(Arc<Door>),
    Refused(Instant),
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

/// Sends a request that the user may have to answer in a dialog. None: the answer was no, or there is no such portal.
async fn request<B: serde::Serialize + DynamicType>(conn: &zbus::Connection, interface: &str, method: &str, mut options: Options, body: impl FnOnce(Options) -> B) -> Option<Answer> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let token = format!("vesper{}", COUNT.fetch_add(1, Ordering::Relaxed));
    let me = conn.unique_name()?.trim_start_matches(':').replace('.', "_");
    let request = zbus::Proxy::new(conn, NAME, format!("{PATH}/request/{me}/{token}"), "org.freedesktop.portal.Request").await.ok()?;
    let mut answers = request.receive_signal("Response").await.ok()?;
    options.insert("handle_token", token.into());
    conn.call_method(Some(NAME), PATH, Some(interface), method, &body(options)).await.ok()?;
    let message = answers.next().await?;
    let (code, answer): (u32, Answer) = message.body().deserialize().ok()?;
    (code == 0).then_some(answer)
}

async fn open() -> Option<Door> {
    let conn = zbus::Connection::session().await.ok()?;
    let made = request(&conn, REMOTE, "CreateSession", Options::from([("session_handle_token", "vesper".into())]), |o| (o,)).await?;
    let session = String::try_from(made.get("session_handle")?.try_clone().ok()?).ok()?;
    let session = OwnedObjectPath::try_from(session).ok()?;
    // 3: the keyboard and the mouse, 2: until the user takes it back
    let mut wanted = Options::from([("types", 3u32.into()), ("persist_mode", 2u32.into())]);
    let token = crate::settings::text("portal");
    if !token.is_empty() {
        wanted.insert("restore_token", token.into());
    }
    request(&conn, REMOTE, "SelectDevices", wanted, |o| (&session, o)).await?;
    // the mouse can only be put at a place of a monitor that is shared
    request(&conn, CAST, "SelectSources", Options::from([("types", 1u32.into())]), |o| (&session, o)).await?;
    let mut got = request(&conn, REMOTE, "Start", Options::new(), |o| (&session, "", o)).await?;
    // each token works once
    let token = got.remove("restore_token").and_then(|t| String::try_from(t).ok()).unwrap_or_default();
    crate::settings::set("portal", token.into());
    let devices = got.remove("devices").and_then(|d| u32::try_from(d).ok()).unwrap_or(0);
    if devices & 1 == 0 {
        return None;
    }
    let streams: Vec<(u32, Answer)> = got.remove("streams").and_then(|s| s.try_into().ok()).unwrap_or_default();
    let monitor = streams.into_iter().next().and_then(|(n, mut about)| Some((n, about.remove("size")?.try_into().ok()?)));
    Some(Door { conn, session, monitor: monitor.filter(|_| devices & 2 != 0) })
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
        let door = tokio::time::timeout(Duration::from_secs(180), open()).await.ok().flatten();
        set(door.map_or_else(|| State::Refused(Instant::now()), |d| State::Open(Arc::new(d))));
    });
}

/// The permission, or in words for the user why there is none. Waits up to 3 s for it.
pub fn door() -> Result<Arc<Door>, String> {
    // one no counts for the whole command, or each of its steps would ask again
    if !matches!(*state(), State::Refused(when) if when.elapsed() < Duration::from_secs(20)) {
        begin();
    }
    let (now, _) = CHANGED.wait_timeout_while(state(), Duration::from_secs(3), |s| matches!(s, State::Asking(_))).unwrap_or_else(|e| e.into_inner());
    match &*now {
        State::Open(door) => Ok(door.clone()),
        State::Asking(_) => Err(ASKING.into()),
        State::Refused(_) | State::Closed => Err(REFUSED.into()),
    }
}

/// Its dialog is open: only the user may answer that. With a token there is none, and the answer comes at once.
pub fn asking() -> bool {
    matches!(*state(), State::Asking(since) if since.elapsed() > Duration::from_secs(1))
}

/// Whether something on this computer can give the permission: GNOME and KDE bring it, some small desktops do not.
pub fn offered() -> bool {
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let files = dirs.split(':').filter_map(|d| std::fs::read_dir(std::path::Path::new(d).join("xdg-desktop-portal/portals")).ok()).flatten().flatten();
    files.filter_map(|f| std::fs::read_to_string(f.path()).ok()).any(|text| text.contains("org.freedesktop.impl.portal.RemoteDesktop"))
}

impl Door {
    async fn send<B: serde::Serialize + DynamicType>(&self, method: &str, body: B) -> Result<(), String> {
        let sent = self.conn.call_method(Some(NAME), PATH, Some(REMOTE), method, &body).await;
        sent.map(drop).map_err(|_| {
            set(State::Closed);
            ENDED.into()
        })
    }
    async fn key(&self, sym: u32, down: bool) -> Result<(), String> {
        self.send("NotifyKeyboardKeysym", (&self.session, Options::new(), sym as i32, down as u32)).await
    }
    fn run<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
        let bus = super::bus().ok_or(super::NO_A11Y)?;
        bus.rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), work).await.unwrap_or_else(|_| Err("your desktop does not take keys at the moment".into())) })
    }

    /// Presses a key with these held; they are let go also after an error.
    pub fn stroke(&self, mods: &[u32], sym: u32) -> Result<(), String> {
        Self::run(async {
            let mut done = Ok(());
            for m in mods {
                done = done.and(self.key(*m, true).await);
            }
            done = done.and(self.key(sym, true).await);
            done = self.key(sym, false).await.and(done);
            for m in mods.iter().rev() {
                done = self.key(*m, false).await.and(done);
            }
            done
        })
    }

    /// x and y are parts of the shared monitor, 0 to 1.
    pub fn click(&self, x: f64, y: f64) -> Result<(), String> {
        let (n, (w, h)) = self.monitor.ok_or("I may not use the mouse: no monitor is shared with me.")?;
        Self::run(async {
            self.send("NotifyPointerMotionAbsolute", (&self.session, Options::new(), n, x * w as f64, y * h as f64)).await?;
            tokio::time::sleep(Duration::from_millis(20)).await;
            // the left button, as the kernel counts them
            let down = self.send("NotifyPointerButton", (&self.session, Options::new(), 272i32, 1u32)).await;
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.send("NotifyPointerButton", (&self.session, Options::new(), 272i32, 0u32)).await.and(down)
        })
    }
}
