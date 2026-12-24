//! Vesper's own windows on Linux: X11 and XWayland via x11rb.
use super::*;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect as SkRect, Stroke, Transform};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xfixes::{self, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_STATE_STICKY,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _MOTIF_WM_HINTS,
        _NET_WM_CM_S0,
        _NET_WM_PID,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        CLIPBOARD,
        UTF8_STRING,
        TARGETS,
        TEXT,
        VESPER_CLIP,
        RESOURCE_MANAGER,
    }
}

/// Set by the os module (milliseconds since start or Unix epoch) before injecting Esc via XTest.
pub static OWN_ESCAPE: AtomicU64 = AtomicU64::new(0);

static START_TIME: OnceLock<Instant> = OnceLock::new();

fn start_ms() -> u64 {
    START_TIME.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn own_escape_recent() -> bool {
    let t = OWN_ESCAPE.load(Ordering::Relaxed);
    if t == 0 {
        return false;
    }
    let now = if t > 1_000_000_000_000 { unix_ms() } else { start_ms() };
    now.saturating_sub(t) < 100
}

#[cfg(test)]
static TEST_IGNORE_XTEST: AtomicBool = AtomicBool::new(true);

// Global state so `cover()` can unmap/map visible layers from any thread and wait for X.
struct CoverInner {
    covered: bool,
    windows: Vec<(xproto::Window, bool, bool)>, // (window, visible, is_layer)
}

struct CoverState {
    conn: Arc<RustConnection>,
    wake_tx: UnixStream,
    main_thread: std::thread::ThreadId,
    inner: Mutex<CoverInner>,
}

static COVER: Mutex<Option<Arc<CoverState>>> = Mutex::new(None);

/// Unmaps or maps all visible layers (and open bar/menu) from any thread; returns when X has done it.
pub fn cover(hidden: bool) {
    let state = {
        let guard = COVER.lock().unwrap_or_else(|e| e.into_inner());
        guard.clone()
    };
    let Some(state) = state else { return };
    {
        let mut inner = state.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.covered == hidden {
            return;
        }
        inner.covered = hidden;
        for &(win, visible, is_layer) in &inner.windows {
            if !visible {
                continue;
            }
            if hidden {
                let _ = state.conn.unmap_window(win);
            } else {
                let _ = state.conn.map_window(win);
                if is_layer {
                    let _ = state.conn.configure_window(
                        win,
                        &xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE),
                    );
                }
            }
        }
        let _ = state.conn.sync();
        if hidden && inner.windows.iter().any(|w| w.1) {
            // the apps below and the compositor need a moment to paint what was behind
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // Wake main thread so events read by RustConnection during sync() are processed.
    if std::thread::current().id() != state.main_thread {
        let _ = (&state.wake_tx).write(&[2u8]);
    }
}

struct WakerInner {
    pending: AtomicBool,
    tx: UnixStream,
}

#[derive(Clone)]
pub struct Waker {
    inner: Arc<WakerInner>,
}

impl Waker {
    /// Event::Woken follows soon, once for several calls.
    pub fn wake(&self) {
        if !self.inner.pending.swap(true, Ordering::AcqRel) {
            let _ = (&self.inner.tx).write(&[1u8]);
        }
    }
}

fn socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR")
        && !dir.is_empty()
    {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p.join("vesper.sock");
        }
    }
    crate::os::data_dir().join("vesper.sock")
}

struct SocketGuard(PathBuf);
impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn bind_instance_socket(listen: bool) -> Result<Option<(UnixListener, SocketGuard)>, String> {
    let path = socket_path();
    let msg = if listen { b"listen\n".as_slice() } else { b"call\n".as_slice() };
    if let Ok(mut s) = UnixStream::connect(&path) {
        let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
        let _ = s.write_all(msg);
        return Ok(None);
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(_) => {
            if let Ok(mut s) = UnixStream::connect(&path) {
                let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
                let _ = s.write_all(msg);
                return Ok(None);
            }
            return Err(format!("could not bind {}", path.display()));
        }
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    listener.set_nonblocking(true).map_err(|e| format!("socket setup failed: {e}"))?;
    Ok(Some((listener, SocketGuard(path))))
}

fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
}

fn argb_visual(s: &xproto::Screen) -> Option<(u8, u32)> {
    s.allowed_depths
        .iter()
        .filter(|d| d.depth == 32)
        .flat_map(|d| &d.visuals)
        .find(|v| v.class == xproto::VisualClass::TRUE_COLOR && v.red_mask == 0xff_0000)
        .map(|v| (32, v.visual_id))
}

struct LayerData {
    win: xproto::Window,
    gc: xproto::Gcontext,
    clicks: bool,
    let_through: bool,
    visible: bool,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    bgra: Vec<u8>,
    last_input_box: Option<(i16, i16, u16, u16)>,
    has_bounding_shape: bool,
}

struct BarState {
    win: xproto::Window,
    gc: xproto::Gcontext,
    open: bool,
    had_focus: bool,
    prev_focus: Option<xproto::Window>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    scale: f64,
    hint: String,
    edit: EditBox,
    scroll_x: f32,
    pixmap: Option<Pixmap>,
    bgra: Vec<u8>,
    paste_tried_utf8: bool,
}

struct MenuPanel {
    win: xproto::Window,
    gc: xproto::Gcontext,
    items: Vec<MenuItem>,
    row_ys: Vec<(f32, f32)>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    hover: Option<usize>,
    bgra: Vec<u8>,
}

struct Keymap {
    min_keycode: u8,
    syms_per_keycode: usize,
    keysyms: Vec<u32>,
    numlock_mask: u16,
    altgr_mask: u16,
    esc_keycodes: Vec<u8>,
}

impl Keymap {
    fn fetch(conn: &RustConnection) -> Self {
        let setup = conn.setup();
        let min_kc = setup.min_keycode;
        let max_kc = setup.max_keycode;
        let count = max_kc.saturating_sub(min_kc).saturating_add(1);
        let (syms_per_keycode, keysyms) = conn
            .get_keyboard_mapping(min_kc, count)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| (r.keysyms_per_keycode as usize, r.keysyms))
            .unwrap_or((0, Vec::new()));

        let mut km = Keymap {
            min_keycode: min_kc,
            syms_per_keycode,
            keysyms,
            numlock_mask: u16::from(xproto::ModMask::M2),
            altgr_mask: u16::from(xproto::ModMask::M5),
            esc_keycodes: Vec::new(),
        };
        km.update_modifiers_and_esc(conn);
        km
    }

    fn update_modifiers_and_esc(&mut self, conn: &RustConnection) {
        self.esc_keycodes.clear();
        if self.syms_per_keycode > 0 {
            let num_kcs = self.keysyms.len() / self.syms_per_keycode;
            for i in 0..num_kcs {
                let row = &self.keysyms[i * self.syms_per_keycode..(i + 1) * self.syms_per_keycode];
                if row.first().copied() == Some(XK_ESCAPE) {
                    self.esc_keycodes.push(self.min_keycode.wrapping_add(i as u8));
                }
            }
        }
        if let Ok(Ok(modmap)) = conn.get_modifier_mapping().map(|c| c.reply()) {
            let per_mod = modmap.keycodes_per_modifier() as usize;
            if per_mod > 0 {
                let mut found_num = false;
                let mut found_altgr = false;
                for mod_idx in 3..8usize {
                    let mask = 1u16 << mod_idx;
                    let start = mod_idx * per_mod;
                    let end = (start + per_mod).min(modmap.keycodes.len());
                    for &kc in &modmap.keycodes[start..end] {
                        if kc == 0 {
                            continue;
                        }
                        let (has_num, has_altgr) = {
                            let row = self.row(kc);
                            (row.contains(&XK_NUM_LOCK), row.contains(&XK_ISO_LEVEL3_SHIFT) || row.contains(&XK_MODE_SWITCH))
                        };
                        if !found_num && has_num {
                            self.numlock_mask = mask;
                            found_num = true;
                        }
                        if !found_altgr && has_altgr {
                            self.altgr_mask = mask;
                            found_altgr = true;
                        }
                    }
                }
            }
        }
    }

    fn row(&self, keycode: u8) -> &[u32] {
        if self.syms_per_keycode == 0 || keycode < self.min_keycode {
            return &[];
        }
        let idx = (keycode - self.min_keycode) as usize;
        let start = idx * self.syms_per_keycode;
        let end = start + self.syms_per_keycode;
        self.keysyms.get(start..end).unwrap_or(&[])
    }

    fn find_keycode(&self, keysym: u32) -> Option<u8> {
        if self.syms_per_keycode == 0 {
            return None;
        }
        let num_kcs = self.keysyms.len() / self.syms_per_keycode;
        for col in 0..self.syms_per_keycode.min(4) {
            for i in 0..num_kcs {
                if self.keysyms[i * self.syms_per_keycode + col] == keysym {
                    return Some(self.min_keycode.wrapping_add(i as u8));
                }
            }
        }
        None
    }
}

struct GrabbedShortcut {
    keys: String,
    keycode: u8,
    mods: u16,
    numlock: u16,
}

pub struct Windows {
    conn: Arc<RustConnection>,
    root: xproto::Window,
    depth: u8,
    visual: u32,
    colormap: xproto::Colormap,
    owns_colormap: bool,
    atoms: Atoms,
    has_compositor: bool,
    waker: Waker,
    cover_state: Arc<CoverState>,
    layers: Vec<LayerData>,
    bar: BarState,
    menus: Vec<MenuPanel>,
    menu_scale: f64,
    keymap: Keymap,
    clipboard: String,
    shortcut: Option<GrabbedShortcut>,
    repeat_filter: RepeatFilter,
    xi2_ok: bool,
    xtest_devices: Vec<u16>,
    watching_escape: bool,
    esc_was_down: bool,
    quit: bool,
    max_req_bytes: usize,
}

impl Windows {
    fn new(conn: Arc<RustConnection>, screen_num: usize, wake_tx: UnixStream, waker: Waker) -> Result<Self, String> {
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let (depth, visual, colormap, owns_colormap) = match argb_visual(screen) {
            Some((d, v)) => {
                let cmap = conn.generate_id().map_err(|e| format!("X11 id: {e}"))?;
                conn.create_colormap(xproto::ColormapAlloc::NONE, cmap, root, v)
                    .map_err(|e| format!("X11 colormap: {e}"))?;
                (d, v, cmap, true)
            }
            None => (screen.root_depth, screen.root_visual, screen.default_colormap, false),
        };
        let atoms = Atoms::new(&*conn)
            .map_err(|e| format!("X11 atoms: {e}"))?
            .reply()
            .map_err(|e| format!("X11 atoms reply: {e}"))?;

        let has_compositor = conn
            .get_selection_owner(atoms._NET_WM_CM_S0)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| r.owner != x11rb::NONE);

        // Watch compositor changes and RandR display changes.
        let _ = conn.xfixes_query_version(5, 0).and_then(|c| Ok(c.reply()));
        let _ = conn.xfixes_select_selection_input(
            root,
            atoms._NET_WM_CM_S0,
            xfixes::SelectionEventMask::SET_SELECTION_OWNER
                | xfixes::SelectionEventMask::SELECTION_WINDOW_DESTROY
                | xfixes::SelectionEventMask::SELECTION_CLIENT_CLOSE,
        );
        let _ = conn.randr_select_input(
            root,
            randr::NotifyMask::SCREEN_CHANGE | randr::NotifyMask::CRTC_CHANGE | randr::NotifyMask::OUTPUT_CHANGE,
        );

        let (xi2_ok, xtest_devices) = init_xinput2(&conn);
        let keymap = Keymap::fetch(&conn);
        let max_req_bytes = conn.maximum_request_bytes();

        // Create the managed type-bar window (unmapped until open_bar).
        let bar_win = conn.generate_id().map_err(|e| format!("X11 id: {e}"))?;
        let bar_mask = xproto::EventMask::KEY_PRESS
            | xproto::EventMask::KEY_RELEASE
            | xproto::EventMask::BUTTON_PRESS
            | xproto::EventMask::BUTTON_RELEASE
            | xproto::EventMask::POINTER_MOTION
            | xproto::EventMask::FOCUS_CHANGE
            | xproto::EventMask::EXPOSURE
            | xproto::EventMask::STRUCTURE_NOTIFY;
        conn.create_window(
            depth,
            bar_win,
            root,
            0,
            0,
            460,
            48,
            0,
            xproto::WindowClass::INPUT_OUTPUT,
            visual,
            &xproto::CreateWindowAux::new()
                .background_pixel(0)
                .border_pixel(0)
                .colormap(colormap)
                .event_mask(bar_mask),
        )
        .map_err(|e| format!("X11 bar window: {e}"))?;
        let bar_gc = conn.generate_id().map_err(|e| format!("X11 gc: {e}"))?;
        conn.create_gc(bar_gc, bar_win, &xproto::CreateGCAux::new())
            .map_err(|e| format!("X11 bar gc: {e}"))?;

        // Borderless, always above, skipped in taskbar/pager, accepts focus.
        let _ = conn.change_property32(
            xproto::PropMode::REPLACE,
            bar_win,
            atoms._MOTIF_WM_HINTS,
            atoms._MOTIF_WM_HINTS,
            &[2, 0, 0, 0, 0],
        );
        let _ = conn.change_property32(
            xproto::PropMode::REPLACE,
            bar_win,
            atoms._NET_WM_WINDOW_TYPE,
            xproto::AtomEnum::ATOM,
            &[atoms._NET_WM_WINDOW_TYPE_DIALOG],
        );
        // Cinnamon 6 crashes when a window without a class goes; os::linux knows this one as Vesper's by its process
        let _ = conn.change_property8(xproto::PropMode::REPLACE, bar_win, xproto::AtomEnum::WM_CLASS, xproto::AtomEnum::STRING, b"vesper\0vesper\0");
        let _ = conn.change_property32(xproto::PropMode::REPLACE, bar_win, atoms._NET_WM_PID, xproto::AtomEnum::CARDINAL, &[std::process::id()]);
        let _ = conn.change_property32(
            xproto::PropMode::REPLACE,
            bar_win,
            atoms.WM_PROTOCOLS,
            xproto::AtomEnum::ATOM,
            &[atoms.WM_DELETE_WINDOW],
        );
        // WM_HINTS: flags=InputHint(1), input=1.
        let _ = conn.change_property32(
            xproto::PropMode::REPLACE,
            bar_win,
            xproto::AtomEnum::WM_HINTS,
            xproto::AtomEnum::WM_HINTS,
            &[1, 1, 0, 0, 0, 0, 0, 0, 0],
        );

        let _ = conn.flush();

        let cover_state = Arc::new(CoverState {
            conn: Arc::clone(&conn),
            wake_tx,
            main_thread: std::thread::current().id(),
            inner: Mutex::new(CoverInner { covered: false, windows: Vec::new() }),
        });

        let menu_scale = detect_xft_scale(&conn, root, atoms.RESOURCE_MANAGER);

        Ok(Windows {
            conn,
            root,
            depth,
            visual,
            colormap,
            owns_colormap,
            atoms,
            has_compositor,
            waker,
            cover_state,
            layers: Vec::new(),
            bar: BarState {
                win: bar_win,
                gc: bar_gc,
                open: false,
                had_focus: false,
                prev_focus: None,
                x: 0,
                y: 0,
                w: 460,
                h: 48,
                scale: 1.0,
                hint: String::new(),
                edit: EditBox::default(),
                scroll_x: 0.0,
                pixmap: None,
                bgra: Vec::new(),
                paste_tried_utf8: false,
            },
            menus: Vec::new(),
            menu_scale,
            keymap,
            clipboard: String::new(),
            shortcut: None,
            repeat_filter: RepeatFilter::default(),
            xi2_ok,
            xtest_devices,
            watching_escape: false,
            esc_was_down: false,
            quit: false,
            max_req_bytes,
        })
    }

    fn sync_cover_entry(&self, win: xproto::Window, visible: bool, is_layer: bool) {
        let mut inner = self.cover_state.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = inner.windows.iter_mut().find(|e| e.0 == win) {
            entry.1 = visible;
        } else {
            inner.windows.push((win, visible, is_layer));
        }
    }

    fn remove_cover_entry(&self, win: xproto::Window) {
        let mut inner = self.cover_state.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.windows.retain(|e| e.0 != win);
    }

    fn is_covered(&self) -> bool {
        self.cover_state.inner.lock().unwrap_or_else(|e| e.into_inner()).covered
    }

    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// Hidden until the first show(). `clicks` false: the mouse goes through to the window below.
    pub fn layer(&mut self, clicks: bool) -> Layer {
        let win = self.conn.generate_id().unwrap_or(0);
        let gc = self.conn.generate_id().unwrap_or(0);
        let mask = if clicks {
            xproto::EventMask::EXPOSURE
                | xproto::EventMask::BUTTON_PRESS
                | xproto::EventMask::BUTTON_RELEASE
                | xproto::EventMask::POINTER_MOTION
                | xproto::EventMask::BUTTON_MOTION
        } else {
            xproto::EventMask::EXPOSURE
        };
        let _ = self.conn.create_window(
            self.depth,
            win,
            self.root,
            0,
            0,
            1,
            1,
            0,
            xproto::WindowClass::INPUT_OUTPUT,
            self.visual,
            &xproto::CreateWindowAux::new()
                .background_pixel(0)
                .border_pixel(0)
                .colormap(self.colormap)
                .override_redirect(1)
                .event_mask(mask),
        );
        let _ = self.conn.create_gc(gc, win, &xproto::CreateGCAux::new());
        // Dock type stops compositors like xfwm4 from adding rectangular drop shadows around overlays.
        let _ = self.conn.change_property32(
            xproto::PropMode::REPLACE,
            win,
            self.atoms._NET_WM_WINDOW_TYPE,
            xproto::AtomEnum::ATOM,
            &[self.atoms._NET_WM_WINDOW_TYPE_DOCK],
        );
        if !clicks {
            let _ = self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                xproto::ClipOrdering::UNSORTED,
                win,
                0,
                0,
                &[],
            );
        }
        let _ = self.conn.flush();
        self.sync_cover_entry(win, false, true);
        let id = Layer(self.layers.len());
        self.layers.push(LayerData {
            win,
            gc,
            clicks,
            let_through: !clicks,
            visible: false,
            x: 0,
            y: 0,
            w: 1,
            h: 1,
            bgra: Vec::new(),
            last_input_box: None,
            has_bounding_shape: false,
        });
        id
    }

    /// Shows the picture (premultiplied RGBA) with its top left corner at x,y. `changed` (x, y, w, h): only this part differs
    /// from the last picture of this layer; None: everything.
    pub fn show(&mut self, l: Layer, x: i32, y: i32, picture: &Pixmap, changed: Option<(u32, u32, u32, u32)>) {
        let Some(layer) = self.layers.get_mut(l.0) else { return };
        let w = picture.width();
        let h = picture.height();
        if w == 0 || h == 0 {
            self.hide(l);
            return;
        }
        let resized = w != layer.w || h != layer.h;
        let moved = x != layer.x || y != layer.y;
        let newly_shown = !layer.visible;
        let win = layer.win;
        let gc = layer.gc;

        if moved || resized {
            layer.x = x;
            layer.y = y;
            layer.w = w;
            layer.h = h;
            let _ = self.conn.configure_window(
                win,
                &xproto::ConfigureWindowAux::new().x(x).y(y).width(w).height(h),
            );
        }

        let rect = if newly_shown || resized {
            (0, 0, w, h)
        } else {
            clip_rect(changed.unwrap_or((0, 0, w, h)), w, h)
        };

        let rgba = picture.data();
        if resized || layer.bgra.len() != (w as usize) * (h as usize) * 4 {
            layer.bgra.resize((w as usize) * (h as usize) * 4, 0);
        }
        if rect.2 > 0 && rect.3 > 0 {
            rgba_rect_to_bgra_into(rgba, w, h, rect, &mut layer.bgra);
        }

        // Update input shape for clickable layers.
        if layer.clicks && !layer.let_through {
            let bbox = opaque_bbox(rgba, w, h);
            if bbox != layer.last_input_box || newly_shown {
                layer.last_input_box = bbox;
                apply_input_box(&self.conn, win, bbox);
            }
        }

        // Without a compositor, clip the window to painted pixels so transparent areas do not turn black.
        if !self.has_compositor {
            let rects = painted_rects(rgba, w, h);
            let xrects: Vec<xproto::Rectangle> = rects
                .into_iter()
                .map(|(rx, ry, rw, rh)| xproto::Rectangle { x: rx, y: ry, width: rw, height: rh })
                .collect();
            let _ = self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::BOUNDING,
                xproto::ClipOrdering::YX_BANDED,
                win,
                0,
                0,
                &xrects,
            );
            layer.has_bounding_shape = true;
        } else if layer.has_bounding_shape {
            let _ = self.conn.shape_mask(shape::SO::SET, shape::SK::BOUNDING, win, 0, 0, x11rb::NONE);
            layer.has_bounding_shape = false;
        }

        if newly_shown {
            layer.visible = true;
        }
        let covered = self.cover_state.inner.lock().unwrap_or_else(|e| e.into_inner()).covered;
        if newly_shown && !covered {
            let _ = self.conn.map_window(win);
            let _ = self.conn.configure_window(
                win,
                &xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE),
            );
        }
        if !covered && rect.2 > 0 && rect.3 > 0 {
            put_bgra_rect(&self.conn, win, gc, self.depth, &layer.bgra, w, rect, self.max_req_bytes);
        }
        let _ = self.conn.flush();
        if newly_shown {
            self.sync_cover_entry(win, true, true);
        }
    }

    /// Moves it without painting.
    pub fn place(&mut self, l: Layer, x: i32, y: i32) {
        let Some(layer) = self.layers.get_mut(l.0) else { return };
        if layer.x == x && layer.y == y {
            return;
        }
        layer.x = x;
        layer.y = y;
        let _ = self.conn.configure_window(layer.win, &xproto::ConfigureWindowAux::new().x(x).y(y));
        let _ = self.conn.flush();
    }

    /// Above all other layers.
    pub fn raise(&mut self, l: Layer) {
        if let Some(layer) = self.layers.get(l.0) {
            let _ = self.conn.configure_window(layer.win, &xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE));
            let _ = self.conn.flush();
        }
    }

    pub fn hide(&mut self, l: Layer) {
        let Some(layer) = self.layers.get_mut(l.0) else { return };
        if !layer.visible {
            return;
        }
        layer.visible = false;
        let win = layer.win;
        let _ = self.conn.unmap_window(win);
        let _ = self.conn.flush();
        self.sync_cover_entry(win, false, true);
    }

    /// Lets the mouse through a layer that takes clicks, or not any more.
    pub fn let_through(&mut self, l: Layer, on: bool) {
        let Some(layer) = self.layers.get_mut(l.0) else { return };
        if !layer.clicks || layer.let_through == on {
            return;
        }
        layer.let_through = on;
        if on {
            let _ = self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                xproto::ClipOrdering::UNSORTED,
                layer.win,
                0,
                0,
                &[],
            );
        } else {
            apply_input_box(&self.conn, layer.win, layer.last_input_box);
        }
        let _ = self.conn.flush();
    }

    /// The box to type in, empty, with the keyboard in it: a dark rounded box, white text of 18 points, `hint` in grey while it
    /// is empty, right to left when the text is Arabic; copy, paste, select all and moving the cursor work as everywhere.
    pub fn open_bar(&mut self, x: i32, y: i32, w: u32, h: u32, scale: f64, hint: &str) {
        let w = w.max(60);
        let h = h.max(24);
        if !self.bar.open {
            self.bar.prev_focus = self.active_window().filter(|&id| id != self.bar.win && id != self.root);
        }
        self.bar.open = true;
        self.bar.had_focus = false;
        self.bar.x = x;
        self.bar.y = y;
        self.bar.w = w;
        self.bar.h = h;
        self.bar.scale = if scale > 0.0 { scale } else { 1.0 };
        self.bar.hint = hint.to_string();
        self.bar.edit = EditBox::default();
        self.bar.scroll_x = 0.0;

        // WM_NORMAL_HINTS: USPosition|PPosition|PMinSize|PMaxSize so WM places it exactly where asked.
        let mut hints = [0u32; 18];
        hints[0] = (1 << 0) | (1 << 2) | (1 << 4) | (1 << 5);
        hints[1] = x as u32;
        hints[2] = y as u32;
        hints[5] = w;
        hints[6] = h;
        hints[7] = w;
        hints[8] = h;
        let _ = self.conn.change_property32(
            xproto::PropMode::REPLACE,
            self.bar.win,
            xproto::AtomEnum::WM_NORMAL_HINTS,
            xproto::AtomEnum::WM_SIZE_HINTS,
            &hints,
        );
        let _ = self.conn.configure_window(
            self.bar.win,
            &xproto::ConfigureWindowAux::new().x(x).y(y).width(w).height(h),
        );

        // the window manager forgets this each time the window goes
        let _ = self.conn.change_property32(
            xproto::PropMode::REPLACE,
            self.bar.win,
            self.atoms._NET_WM_STATE,
            xproto::AtomEnum::ATOM,
            &[
                self.atoms._NET_WM_STATE_ABOVE,
                self.atoms._NET_WM_STATE_SKIP_TASKBAR,
                self.atoms._NET_WM_STATE_SKIP_PAGER,
                self.atoms._NET_WM_STATE_STICKY,
            ],
        );
        let covered = self.is_covered();
        self.sync_cover_entry(self.bar.win, true, false);
        if !covered {
            let _ = self.conn.map_window(self.bar.win);
            let _ = self.conn.configure_window(
                self.bar.win,
                &xproto::ConfigureWindowAux::new().x(x).y(y).stack_mode(xproto::StackMode::ABOVE),
            );
            send_root_msg(
                &self.conn,
                self.root,
                self.bar.win,
                self.atoms._NET_WM_STATE,
                [1, self.atoms._NET_WM_STATE_ABOVE, 0, 2, 0],
            );
            // Source 2 ("pager") so WMs do not block activation as focus stealing.
            send_root_msg(&self.conn, self.root, self.bar.win, self.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
        }
        self.redraw_bar();
        let _ = self.conn.flush();
    }

    /// Gives the keyboard back to the window that had it.
    pub fn close_bar(&mut self) {
        self.close_bar_inner(true);
    }

    fn close_bar_inner(&mut self, restore_focus: bool) {
        if !self.bar.open {
            return;
        }
        self.bar.open = false;
        self.bar.had_focus = false;
        let _ = self.conn.unmap_window(self.bar.win);
        self.sync_cover_entry(self.bar.win, false, false);
        let prev = self.bar.prev_focus.take();
        if restore_focus
            && let Some(prev) = prev
        {
            send_root_msg(&self.conn, self.root, prev, self.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
        }
        let _ = self.conn.flush();
    }

    /// Ends with Event::Menu, or with nothing when the user clicks elsewhere.
    pub fn open_menu(&mut self, items: &[MenuItem], x: i32, y: i32) {
        self.close_menus();
        if items.is_empty() {
            return;
        }
        let mon = self.monitor_at(x, y);
        let Some(panel) = self.create_menu_panel(items, x, y, mon, None) else { return };
        let win = panel.win;
        self.menus.push(panel);
        let _ = self.conn.grab_pointer(
            true,
            win,
            xproto::EventMask::BUTTON_PRESS | xproto::EventMask::BUTTON_RELEASE | xproto::EventMask::POINTER_MOTION,
            xproto::GrabMode::ASYNC,
            xproto::GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        );
        let _ = self.conn.flush();
    }

    /// The icon next to the clock, where the system has such a place; a click on it opens this menu.
    pub fn tray(&mut self, _icon: &Pixmap, _tip: &str, _items: &[MenuItem]) {}

    /// "ctrl+alt+space". The error says that another program has it.
    pub fn shortcut(&mut self, keys: &str) -> Result<(), String> {
        if is_wayland_session() {
            let tx = self.cover_state.wake_tx.try_clone().map_err(|e| e.to_string())?;
            let given = crate::os::shortcut(keys, move || _ = (&tx).write(&[3, 4])); // down and up
            return given.then_some(()).ok_or_else(|| "Set a shortcut for \"vesper listen\" in the keyboard settings.".into());
        }
        let (mods, keysym) = parse_shortcut(keys)?;
        let keycode = self
            .keymap
            .find_keycode(keysym)
            .ok_or_else(|| format!("key {keys} is not in the current keyboard layout"))?;

        self.ungrab_shortcut();
        let numlock = self.keymap.numlock_mask;
        let combos = lock_combos(mods, numlock);
        let mut grabbed = Vec::new();
        for &m in &combos {
            let res = self
                .conn
                .grab_key(
                    false,
                    self.root,
                    xproto::ModMask::from(m),
                    keycode,
                    xproto::GrabMode::ASYNC,
                    xproto::GrabMode::ASYNC,
                )
                .and_then(|c| Ok(c.check()));
            match res {
                Ok(Ok(())) => grabbed.push(m),
                _ => {
                    for gm in grabbed {
                        let _ = self.conn.ungrab_key(keycode, self.root, xproto::ModMask::from(gm));
                    }
                    let _ = self.conn.flush();
                    return Err(format!("Another program already uses {keys}"));
                }
            }
        }
        let _ = self.conn.flush();
        self.shortcut = Some(GrabbedShortcut { keys: keys.to_string(), keycode, mods, numlock });
        self.repeat_filter.reset();
        Ok(())
    }

    pub fn watch_escape(&mut self, on: bool) {
        if self.watching_escape == on {
            return;
        }
        self.watching_escape = on;
        self.esc_was_down = false;
        if self.xi2_ok {
            let mask = |m: xinput::XIEventMask| vec![if on { m } else { xinput::XIEventMask::from(0u32) }];
            // changes of the devices may only be watched for all of them together, else the server refuses everything
            let _ = self.conn.xinput_xi_select_events(
                self.root,
                &[
                    xinput::EventMask { deviceid: xinput::Device::ALL.into(), mask: mask(xinput::XIEventMask::HIERARCHY) },
                    xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: mask(xinput::XIEventMask::RAW_KEY_PRESS) },
                ],
            );
            let _ = self.conn.flush();
        }
    }

    /// Whether screen recordings and shared screens show Vesper's layers. Its own screenshots never do.
    pub fn in_recordings(&mut self, _on: bool) {}

    pub fn quit(&mut self) {
        self.quit = true;
    }

    fn ungrab_shortcut(&mut self) {
        if let Some(sc) = self.shortcut.take() {
            for m in lock_combos(sc.mods, sc.numlock) {
                let _ = self.conn.ungrab_key(sc.keycode, self.root, xproto::ModMask::from(m));
            }
            let _ = self.conn.flush();
        }
    }

    fn active_window(&self) -> Option<xproto::Window> {
        if let Ok(Ok(reply)) = self
            .conn
            .get_property(false, self.root, self.atoms._NET_ACTIVE_WINDOW, xproto::AtomEnum::WINDOW, 0, 1)
            .map(|c| c.reply())
            && let Some(mut vals) = reply.value32()
            && let Some(w) = vals.next()
            && w != 0
        {
            return Some(w);
        }
        self.conn
            .get_input_focus()
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.focus)
            .filter(|&w| w > 1)
    }

    fn monitor_at(&self, x: i32, y: i32) -> (i32, i32, i32, i32) {
        if let Ok(Ok(reply)) = self.conn.randr_get_monitors(self.root, true).map(|c| c.reply()) {
            for m in &reply.monitors {
                let (mx, my, mw, mh) = (m.x as i32, m.y as i32, m.width as i32, m.height as i32);
                if x >= mx && x < mx + mw && y >= my && y < my + mh {
                    return (mx, my, mw, mh);
                }
            }
            if let Some(m) = reply.monitors.first() {
                return (m.x as i32, m.y as i32, m.width as i32, m.height as i32);
            }
        }
        let s = &self.conn.setup().roots[0];
        (0, 0, s.width_in_pixels as i32, s.height_in_pixels as i32)
    }

    fn redraw_bar(&mut self) {
        let w = self.bar.w;
        let h = self.bar.h;
        let scale = self.bar.scale as f32;
        let mut pix = match self.bar.pixmap.take() {
            Some(mut p) if p.width() == w && p.height() == h => {
                p.fill(Color::TRANSPARENT);
                p
            }
            _ => match Pixmap::new(w, h) {
                Some(p) => p,
                None => return,
            },
        };

        let radius = (24.0 * scale).min((h as f32) * 0.5);
        fill_rounded_rect(&mut pix, 0.0, 0.0, w as f32, h as f32, radius, [28, 24, 44, 240]);
        stroke_rounded_rect(&mut pix, 0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0, radius, [255, 255, 255, 45], 1.0);

        let pad_x = 18.0 * scale;
        let font_pt = 18.0f32;
        let text_h = font_pt * 1.25 * scale;
        let text_y = ((h as f32) - text_h).max(0.0) * 0.5;
        let avail_w = (w as f32 - pad_x * 2.0).max(1.0);
        let clip_w = (avail_w.ceil() as u32).max(1);
        let mut text_pix = Pixmap::new(clip_w, h);

        if self.bar.edit.text.is_empty() {
            let hint = &self.bar.hint;
            let rtl = crate::instant::is_arabic(hint);
            let hint_w = measure_line(hint, font_pt, scale);
            let hx = if rtl { (avail_w - hint_w).max(0.0) } else { 0.0 };
            if let Some(tp) = &mut text_pix {
                crate::paint::line(tp, hint, hx, text_y, font_pt, [160, 160, 178, 255], scale);
            }
            let cx = if rtl { w as f32 - pad_x - 1.0 } else { pad_x };
            fill_rect(&mut pix, cx, text_y, (2.0 * scale).max(1.0), text_h, [255, 255, 255, 230]);
        } else {
            let text = &self.bar.edit.text;
            let rtl = crate::instant::is_arabic(text);
            let total_w = measure_line(text, font_pt, scale);
            let cursor_prefix_w = measure_line(&text[..self.bar.edit.cursor], font_pt, scale);

            let (local_tx, caret_x) = if rtl {
                let tx = (avail_w - total_w).min(avail_w);
                let cx = (w as f32 - pad_x - cursor_prefix_w).clamp(pad_x, w as f32 - pad_x);
                (tx, cx)
            } else {
                if cursor_prefix_w - self.bar.scroll_x > avail_w {
                    self.bar.scroll_x = cursor_prefix_w - avail_w;
                } else if cursor_prefix_w < self.bar.scroll_x {
                    self.bar.scroll_x = cursor_prefix_w;
                }
                if total_w <= avail_w {
                    self.bar.scroll_x = 0.0;
                }
                let tx = -self.bar.scroll_x;
                let cx = (pad_x + tx + cursor_prefix_w).clamp(pad_x, w as f32 - pad_x);
                (tx, cx)
            };

            if let Some(tp) = &mut text_pix {
                if let Some((a, b)) = self.bar.edit.selection() {
                    let wa = measure_line(&text[..a], font_pt, scale);
                    let wb = measure_line(&text[..b], font_pt, scale);
                    let (sx0, sx1) = if rtl {
                        ((avail_w - wb).max(0.0), (avail_w - wa).min(avail_w))
                    } else {
                        ((local_tx + wa).max(0.0), (local_tx + wb).min(avail_w))
                    };
                    if sx1 > sx0 {
                        fill_rect(tp, sx0, text_y, sx1 - sx0, text_h, [115, 92, 210, 170]);
                    }
                }
                crate::paint::line(tp, text, local_tx, text_y, font_pt, [255, 255, 255, 255], scale);
            }
            fill_rect(&mut pix, caret_x, text_y, (2.0 * scale).max(1.0), text_h, [255, 255, 255, 240]);
        }

        if let Some(tp) = &text_pix {
            pix.draw_pixmap(pad_x.round() as i32, 0, tp.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }

        if !self.has_compositor {
            let rects = painted_rects(pix.data(), w, h);
            let xrects: Vec<xproto::Rectangle> = rects
                .into_iter()
                .map(|(rx, ry, rw, rh)| xproto::Rectangle { x: rx, y: ry, width: rw, height: rh })
                .collect();
            let _ = self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::BOUNDING,
                xproto::ClipOrdering::YX_BANDED,
                self.bar.win,
                0,
                0,
                &xrects,
            );
        }

        self.bar.bgra.resize((w as usize) * (h as usize) * 4, 0);
        rgba_rect_to_bgra_into(pix.data(), w, h, (0, 0, w, h), &mut self.bar.bgra);
        if self.bar.open && !self.is_covered() {
            put_bgra_rect(
                &self.conn,
                self.bar.win,
                self.bar.gc,
                self.depth,
                &self.bar.bgra,
                w,
                (0, 0, w, h),
                self.max_req_bytes,
            );
            let _ = self.conn.flush();
        }
        self.bar.pixmap = Some(pix);
    }

    fn create_menu_panel(
        &mut self,
        items: &[MenuItem],
        x: i32,
        y: i32,
        mon: (i32, i32, i32, i32),
        parent_rect: Option<(i32, i32, u32, u32)>,
    ) -> Option<MenuPanel> {
        let scale = self.menu_scale as f32;
        let pad_y = 6.0 * scale;
        let left_pad = 26.0 * scale;
        let right_pad = 24.0 * scale;
        let row_h = 28.0 * scale;
        let sep_h = 9.0 * scale;
        let font_pt = 13.5f32;

        let mut max_w = 140.0 * scale;
        let mut cur_y = pad_y;
        let mut row_ys = Vec::with_capacity(items.len());
        for item in items {
            if is_separator(item) {
                row_ys.push((cur_y, cur_y + sep_h));
                cur_y += sep_h;
            } else {
                let tw = measure_line(&item.name, font_pt, scale);
                max_w = max_w.max(tw + left_pad + right_pad);
                row_ys.push((cur_y, cur_y + row_h));
                cur_y += row_h;
            }
        }
        let w = (max_w.ceil() as u32).min(mon.2.max(60) as u32);
        let h = ((cur_y + pad_y).ceil() as u32).min(mon.3.max(30) as u32);

        let (mx, my) = match parent_rect {
            Some((px, _py, pw, _ph)) => place_submenu(px, pw as i32, y, w as i32, h as i32, mon),
            None => place_menu(x, y, w as i32, h as i32, mon),
        };

        let win = self.conn.generate_id().ok()?;
        let gc = self.conn.generate_id().ok()?;
        let mask = xproto::EventMask::EXPOSURE
            | xproto::EventMask::BUTTON_PRESS
            | xproto::EventMask::BUTTON_RELEASE
            | xproto::EventMask::POINTER_MOTION;
        self.conn
            .create_window(
                self.depth,
                win,
                self.root,
                mx as i16,
                my as i16,
                w as u16,
                h as u16,
                0,
                xproto::WindowClass::INPUT_OUTPUT,
                self.visual,
                &xproto::CreateWindowAux::new()
                    .background_pixel(0)
                    .border_pixel(0)
                    .colormap(self.colormap)
                    .override_redirect(1)
                    .event_mask(mask),
            )
            .ok()?;
        self.conn.create_gc(gc, win, &xproto::CreateGCAux::new()).ok()?;
        let _ = self.conn.change_property32(
            xproto::PropMode::REPLACE,
            win,
            self.atoms._NET_WM_WINDOW_TYPE,
            xproto::AtomEnum::ATOM,
            &[self.atoms._NET_WM_WINDOW_TYPE_DOCK],
        );

        let mut panel = MenuPanel {
            win,
            gc,
            items: items.to_vec(),
            row_ys,
            x: mx,
            y: my,
            w,
            h,
            hover: None,
            bgra: vec![0; (w as usize) * (h as usize) * 4],
        };
        render_menu_panel(&mut panel, scale);
        if !self.has_compositor {
            let rects = painted_rects_from_bgra(&panel.bgra, w, h);
            let xrects: Vec<xproto::Rectangle> = rects
                .into_iter()
                .map(|(rx, ry, rw, rh)| xproto::Rectangle { x: rx, y: ry, width: rw, height: rh })
                .collect();
            let _ = self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::BOUNDING,
                xproto::ClipOrdering::YX_BANDED,
                win,
                0,
                0,
                &xrects,
            );
        }
        self.sync_cover_entry(win, true, true);
        if !self.is_covered() {
            let _ = self.conn.map_window(win);
            let _ = self.conn.configure_window(
                win,
                &xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE),
            );
            put_bgra_rect(&self.conn, win, gc, self.depth, &panel.bgra, w, (0, 0, w, h), self.max_req_bytes);
        }
        Some(panel)
    }

    fn close_menus(&mut self) {
        if self.menus.is_empty() {
            return;
        }
        let _ = self.conn.ungrab_pointer(x11rb::CURRENT_TIME);
        let panels: Vec<_> = self.menus.drain(..).collect();
        for p in panels {
            self.remove_cover_entry(p.win);
            let _ = self.conn.unmap_window(p.win);
            let _ = self.conn.free_gc(p.gc);
            let _ = self.conn.destroy_window(p.win);
        }
        let _ = self.conn.flush();
    }

    fn close_menus_from(&mut self, start_idx: usize) {
        while self.menus.len() > start_idx {
            if let Some(p) = self.menus.pop() {
                self.remove_cover_entry(p.win);
                let _ = self.conn.unmap_window(p.win);
                let _ = self.conn.free_gc(p.gc);
                let _ = self.conn.destroy_window(p.win);
            }
        }
    }

    fn handle_menu_motion(&mut self, root_x: i32, root_y: i32) {
        let hit = self.menus.iter().enumerate().rev().find(|(_, p)| {
            root_x >= p.x && root_x < p.x + p.w as i32 && root_y >= p.y && root_y < p.y + p.h as i32
        });
        let Some((panel_idx, _)) = hit else {
            return;
        };
        let local_y = (root_y - self.menus[panel_idx].y) as f32;
        let new_hover = self.menus[panel_idx]
            .row_ys
            .iter()
            .enumerate()
            .find(|&(i, &(y0, y1))| local_y >= y0 && local_y < y1 && !is_separator(&self.menus[panel_idx].items[i]))
            .map(|(i, _)| i);

        if self.menus[panel_idx].hover == new_hover {
            return;
        }
        self.menus[panel_idx].hover = new_hover;
        let scale = self.menu_scale as f32;
        render_menu_panel(&mut self.menus[panel_idx], scale);
        let p = &self.menus[panel_idx];
        put_bgra_rect(&self.conn, p.win, p.gc, self.depth, &p.bgra, p.w, (0, 0, p.w, p.h), self.max_req_bytes);

        self.close_menus_from(panel_idx + 1);
        if let Some(row) = new_hover {
            let sub_items = self.menus[panel_idx].items[row].inside.clone();
            if !sub_items.is_empty() {
                let pr = (
                    self.menus[panel_idx].x,
                    self.menus[panel_idx].y,
                    self.menus[panel_idx].w,
                    self.menus[panel_idx].h,
                );
                let sub_y = pr.1 + self.menus[panel_idx].row_ys[row].0 as i32;
                let mon = self.monitor_at(pr.0, pr.1);
                if let Some(sub) = self.create_menu_panel(&sub_items, pr.0 + pr.2 as i32, sub_y, mon, Some(pr)) {
                    self.menus.push(sub);
                }
            }
        }
        let _ = self.conn.flush();
    }

    fn handle_menu_click(&mut self, root_x: i32, root_y: i32) -> Option<Event> {
        let hit = self.menus.iter().enumerate().rev().find(|(_, p)| {
            root_x >= p.x && root_x < p.x + p.w as i32 && root_y >= p.y && root_y < p.y + p.h as i32
        });
        let Some((panel_idx, _)) = hit else {
            self.close_menus();
            return None;
        };
        let local_y = (root_y - self.menus[panel_idx].y) as f32;
        let row = self.menus[panel_idx]
            .row_ys
            .iter()
            .enumerate()
            .find(|&(i, &(y0, y1))| local_y >= y0 && local_y < y1 && !is_separator(&self.menus[panel_idx].items[i]))
            .map(|(i, _)| i);
        let Some(row) = row else { return None };
        let item = self.menus[panel_idx].items[row].clone();
        if !item.inside.is_empty() {
            self.handle_menu_motion(root_x, root_y);
            return None;
        }
        self.close_menus();
        Some(Event::Menu(item.id))
    }

    fn handle_bar_key(&mut self, ev: &xproto::KeyPressEvent) -> Option<Event> {
        let state = u16::from(ev.state);
        let ctrl = (state & u16::from(xproto::KeyButMask::CONTROL)) != 0;
        let shift = (state & u16::from(xproto::KeyButMask::SHIFT)) != 0;
        let alt = (state & u16::from(xproto::KeyButMask::MOD1)) != 0;
        let row = self.keymap.row(ev.detail);
        let ks = lookup_keysym(row, state, self.keymap.altgr_mask);
        // Base keysym for Ctrl shortcuts regardless of non-Latin group.
        let base_ks = row.first().copied().unwrap_or(ks);

        if ks == XK_ESCAPE {
            self.close_bar_inner(true);
            return Some(Event::BarClosed);
        }
        if ks == XK_RETURN || ks == XK_KP_ENTER {
            return Some(Event::Enter(self.bar.edit.text.clone()));
        }

        let mut text_changed = false;
        let mut visual_changed = false;

        if ctrl && !alt {
            match base_ks {
                0x0061 | 0x0041 => {
                    self.bar.edit.select_all();
                    visual_changed = true;
                }
                0x0063 | 0x0043 => {
                    if let Some(sel) = self.bar.edit.copy() {
                        self.clipboard = sel;
                        let _ = self.conn.set_selection_owner(self.bar.win, self.atoms.CLIPBOARD, ev.time);
                        let _ = self.conn.flush();
                    }
                }
                0x0078 | 0x0058 => {
                    if let Some(sel) = self.bar.edit.cut() {
                        self.clipboard = sel;
                        let _ = self.conn.set_selection_owner(self.bar.win, self.atoms.CLIPBOARD, ev.time);
                        let _ = self.conn.flush();
                        text_changed = true;
                    }
                }
                0x0076 | 0x0056 => {
                    let owner = self
                        .conn
                        .get_selection_owner(self.atoms.CLIPBOARD)
                        .ok()
                        .and_then(|c| c.reply().ok())
                        .map(|r| r.owner);
                    if owner == Some(self.bar.win) {
                        let clip = self.clipboard.clone();
                        if self.bar.edit.insert(&clip) {
                            text_changed = true;
                        }
                    } else {
                        self.bar.paste_tried_utf8 = true;
                        let _ = self.conn.convert_selection(
                            self.bar.win,
                            self.atoms.CLIPBOARD,
                            self.atoms.UTF8_STRING,
                            self.atoms.VESPER_CLIP,
                            ev.time,
                        );
                        let _ = self.conn.flush();
                    }
                }
                _ => match ks {
                    XK_LEFT => {
                        self.bar.edit.move_left(shift, true);
                        visual_changed = true;
                    }
                    XK_RIGHT => {
                        self.bar.edit.move_right(shift, true);
                        visual_changed = true;
                    }
                    XK_HOME => {
                        self.bar.edit.home(shift);
                        visual_changed = true;
                    }
                    XK_END => {
                        self.bar.edit.end(shift);
                        visual_changed = true;
                    }
                    XK_BACKSPACE => text_changed = self.bar.edit.backspace(true),
                    XK_DELETE => text_changed = self.bar.edit.delete(true),
                    _ => {}
                },
            }
        } else if !alt {
            match ks {
                XK_LEFT => {
                    self.bar.edit.move_left(shift, false);
                    visual_changed = true;
                }
                XK_RIGHT => {
                    self.bar.edit.move_right(shift, false);
                    visual_changed = true;
                }
                XK_HOME => {
                    self.bar.edit.home(shift);
                    visual_changed = true;
                }
                XK_END => {
                    self.bar.edit.end(shift);
                    visual_changed = true;
                }
                XK_BACKSPACE => text_changed = self.bar.edit.backspace(false),
                XK_DELETE => text_changed = self.bar.edit.delete(false),
                _ => {
                    if let Some(ch) = keysym_to_char(ks)
                        && !ch.is_control()
                    {
                        let mut buf = [0u8; 4];
                        text_changed = self.bar.edit.insert(ch.encode_utf8(&mut buf));
                    }
                }
            }
        }

        if text_changed || visual_changed {
            self.redraw_bar();
        }
        if text_changed {
            Some(Event::Typing(self.bar.edit.text.clone()))
        } else {
            None
        }
    }

    fn handle_selection_request(&self, req: &xproto::SelectionRequestEvent) {
        let mut prop = if req.property == 0 { req.target } else { req.property };
        if req.selection == self.atoms.CLIPBOARD {
            if req.target == self.atoms.TARGETS {
                let targets = [
                    self.atoms.TARGETS,
                    self.atoms.UTF8_STRING,
                    self.atoms.TEXT,
                    u32::from(xproto::AtomEnum::STRING),
                ];
                let _ = self.conn.change_property32(
                    xproto::PropMode::REPLACE,
                    req.requestor,
                    prop,
                    xproto::AtomEnum::ATOM,
                    &targets,
                );
            } else if req.target == self.atoms.UTF8_STRING
                || req.target == self.atoms.TEXT
                || req.target == u32::from(xproto::AtomEnum::STRING)
            {
                let _ = self.conn.change_property8(
                    xproto::PropMode::REPLACE,
                    req.requestor,
                    prop,
                    req.target,
                    self.clipboard.as_bytes(),
                );
            } else {
                prop = 0;
            }
        } else {
            prop = 0;
        }
        let notify = xproto::SelectionNotifyEvent {
            response_type: xproto::SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: req.time,
            requestor: req.requestor,
            selection: req.selection,
            target: req.target,
            property: prop,
        };
        let _ = self.conn.send_event(false, req.requestor, xproto::EventMask::NO_EVENT, notify);
        let _ = self.conn.flush();
    }

    fn handle_selection_notify(&mut self, ev: &xproto::SelectionNotifyEvent) -> Option<Event> {
        if ev.requestor != self.bar.win || !self.bar.open {
            return None;
        }
        if ev.property == 0 {
            if self.bar.paste_tried_utf8 {
                self.bar.paste_tried_utf8 = false;
                let _ = self.conn.convert_selection(
                    self.bar.win,
                    self.atoms.CLIPBOARD,
                    xproto::AtomEnum::STRING.into(),
                    self.atoms.VESPER_CLIP,
                    ev.time,
                );
                let _ = self.conn.flush();
            }
            return None;
        }
        let reply = self
            .conn
            .get_property(true, self.bar.win, ev.property, xproto::AtomEnum::ANY, 0, 16384)
            .ok()
            .and_then(|c| c.reply().ok())?;
        let text = if reply.type_ == u32::from(xproto::AtomEnum::STRING) {
            reply.value.iter().map(|&b| b as char).collect::<String>()
        } else {
            String::from_utf8_lossy(&reply.value).into_owned()
        };
        if self.bar.edit.insert(&text) {
            self.redraw_bar();
            return Some(Event::Typing(self.bar.edit.text.clone()));
        }
        None
    }

    fn handle_expose(&mut self, win: xproto::Window, x: u16, y: u16, w: u16, h: u16) {
        if self.is_covered() {
            return;
        }
        if win == self.bar.win && self.bar.open {
            let rect = clip_rect((x as u32, y as u32, w as u32, h as u32), self.bar.w, self.bar.h);
            if rect.2 > 0 && rect.3 > 0 {
                put_bgra_rect(
                    &self.conn,
                    self.bar.win,
                    self.bar.gc,
                    self.depth,
                    &self.bar.bgra,
                    self.bar.w,
                    rect,
                    self.max_req_bytes,
                );
                let _ = self.conn.flush();
            }
            return;
        }
        if let Some(p) = self.menus.iter().find(|p| p.win == win) {
            let rect = clip_rect((x as u32, y as u32, w as u32, h as u32), p.w, p.h);
            if rect.2 > 0 && rect.3 > 0 {
                put_bgra_rect(&self.conn, p.win, p.gc, self.depth, &p.bgra, p.w, rect, self.max_req_bytes);
                let _ = self.conn.flush();
            }
            return;
        }
        if let Some(layer) = self.layers.iter().find(|l| l.win == win && l.visible) {
            let rect = clip_rect((x as u32, y as u32, w as u32, h as u32), layer.w, layer.h);
            if rect.2 > 0 && rect.3 > 0 && !layer.bgra.is_empty() {
                put_bgra_rect(
                    &self.conn,
                    layer.win,
                    layer.gc,
                    self.depth,
                    &layer.bgra,
                    layer.w,
                    rect,
                    self.max_req_bytes,
                );
                let _ = self.conn.flush();
            }
        }
    }

    fn poll_escape_keymap(&mut self) -> bool {
        if !self.watching_escape || self.xi2_ok {
            return false;
        }
        let Ok(Ok(reply)) = self.conn.query_keymap().map(|c| c.reply()) else {
            return false;
        };
        let down = self.keymap.esc_keycodes.iter().any(|&kc| {
            let byte = (kc / 8) as usize;
            let bit = kc % 8;
            reply.keys.get(byte).is_some_and(|&v| (v & (1 << bit)) != 0)
        });
        let fired = down && !self.esc_was_down && !own_escape_recent();
        self.esc_was_down = down;
        fired
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        self.close_menus();
        self.ungrab_shortcut();
        self.watch_escape(false);
        let _ = self.conn.free_gc(self.bar.gc);
        let _ = self.conn.destroy_window(self.bar.win);
        for l in &self.layers {
            let _ = self.conn.free_gc(l.gc);
            let _ = self.conn.destroy_window(l.win);
        }
        if self.owns_colormap {
            let _ = self.conn.free_colormap(self.colormap);
        }
        let _ = self.conn.flush();
    }
}

/// Runs until quit(). `make` is called once when everything is ready. A second copy of Vesper only wakes the first one
/// (Event::Called; with `listen` = started as "vesper listen": Event::Shortcut down and up) and returns at once.
pub fn run(listen: bool, make: impl FnOnce(&mut Windows) -> Box<dyn App>) -> Result<(), String> {
    let _ = START_TIME.get_or_init(Instant::now);
    let Some((listener, _sock_guard)) = bind_instance_socket(listen)? else {
        return Ok(());
    };

    let (conn, screen_num) = RustConnection::connect(None).map_err(|e| format!("X11 connection failed: {e}"))?;
    let conn = Arc::new(conn);

    let (wake_rx, wake_tx) = UnixStream::pair().map_err(|e| format!("waker pipe failed: {e}"))?;
    wake_rx.set_nonblocking(true).map_err(|e| format!("waker nonblocking: {e}"))?;
    wake_tx.set_nonblocking(true).map_err(|e| format!("waker nonblocking: {e}"))?;
    let wake_tx_cover = wake_tx.try_clone().map_err(|e| format!("waker clone: {e}"))?;

    let waker = Waker { inner: Arc::new(WakerInner { pending: AtomicBool::new(false), tx: wake_tx }) };

    let mut wins = Windows::new(Arc::clone(&conn), screen_num, wake_tx_cover, waker)?;
    {
        let mut guard = COVER.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(Arc::clone(&wins.cover_state));
    }

    let result = run_loop(&mut wins, &listener, &wake_rx, make);

    {
        let mut guard = COVER.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
    result
}

fn run_loop(
    wins: &mut Windows,
    listener: &UnixListener,
    wake_rx: &UnixStream,
    make: impl FnOnce(&mut Windows) -> Box<dyn App>,
) -> Result<(), String> {
    let mut app = make(wins);
    let mut animating = app.frame(Instant::now(), wins);
    let mut next_frame = Instant::now() + Duration::from_millis(16);
    let mut next_esc_poll = Instant::now() + Duration::from_millis(50);
    let mut x_queue: VecDeque<XEvent> = VecDeque::new();
    let mut app_events: VecDeque<Event> = VecDeque::new();

    while !wins.quit {
        // Drain all buffered X events without blocking.
        while let Some(ev) = wins.conn.poll_for_event().map_err(|e| format!("X11 event: {e}"))? {
            x_queue.push_back(ev);
        }

        // Convert X events into app events (with lookahead for auto-repeat filtering).
        while let Some(ev) = x_queue.pop_front() {
            let now = Instant::now();
            if let Some(released) = wins.repeat_filter.flush_if_ready(now) {
                app_events.push_back(released);
            }
            process_x_event(wins, ev, &mut x_queue, &mut app_events, now);
        }
        if let Some(released) = wins.repeat_filter.flush_if_ready(Instant::now()) {
            app_events.push_back(released);
        }

        // Deliver queued app events; call frame() after each event.
        let mut had_events = false;
        while let Some(ev) = app_events.pop_front() {
            had_events = true;
            app.event(ev, wins);
            if wins.quit {
                break;
            }
            let t = Instant::now();
            animating = app.frame(t, wins);
            next_frame = t + Duration::from_millis(16);
            if wins.quit {
                break;
            }
        }
        if wins.quit {
            break;
        }

        // Animation frame tick (16 ms).
        let now = Instant::now();
        if animating && !had_events && now >= next_frame {
            animating = app.frame(now, wins);
            next_frame = Instant::now() + Duration::from_millis(16);
            if wins.quit {
                break;
            }
        }

        // Fallback Escape polling only when XI2 is unavailable.
        if wins.watching_escape && !wins.xi2_ok && now >= next_esc_poll {
            if wins.poll_escape_keymap() {
                app_events.push_back(Event::Escape);
            }
            next_esc_poll = Instant::now() + Duration::from_millis(50);
            if !app_events.is_empty() {
                continue;
            }
        }

        // Re-check if X events were buffered during any X request made in app.event()/frame().
        if let Some(ev) = wins.conn.poll_for_event().map_err(|e| format!("X11 event: {e}"))? {
            x_queue.push_back(ev);
            continue;
        }

        // Compute poll timeout: None (sleep indefinitely) when idle.
        let mut deadline: Option<Instant> = None;
        if animating {
            deadline = Some(next_frame);
        }
        if let Some(d) = wins.repeat_filter.next_deadline() {
            deadline = Some(deadline.map_or(d, |cur| cur.min(d)));
        }
        if wins.watching_escape && !wins.xi2_ok {
            deadline = Some(deadline.map_or(next_esc_poll, |cur| cur.min(next_esc_poll)));
        }
        let timeout_ts = deadline.map(|d| {
            let dur = d.saturating_duration_since(Instant::now());
            Timespec::try_from(dur).unwrap_or_default()
        });

        let mut fds = [
            PollFd::new(wins.conn.stream(), PollFlags::IN),
            PollFd::new(listener, PollFlags::IN),
            PollFd::new(wake_rx, PollFlags::IN),
        ];
        match poll(&mut fds, timeout_ts.as_ref()) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(format!("poll failed: {e}")),
        }

        // Handle second-instance Unix socket messages.
        if fds[1].revents().contains(PollFlags::IN) {
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                        let mut buf = [0u8; 32];
                        if let Ok(n) = stream.read(&mut buf) {
                            let cmd = std::str::from_utf8(&buf[..n]).unwrap_or("").trim();
                            if cmd == "listen" {
                                let t = Instant::now();
                                app_events.push_back(Event::Shortcut { down: true, at: t });
                                app_events.push_back(Event::Shortcut { down: false, at: t });
                            } else if !cmd.is_empty() {
                                app_events.push_back(Event::Called);
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
        }

        // Handle Waker / internal cover wakeup.
        if fds[2].revents().contains(PollFlags::IN) {
            let mut user_wake = false;
            let mut buf = [0u8; 64];
            loop {
                match (&*wake_rx).read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        for b in &buf[..n] {
                            match b {
                                1 => user_wake = true,
                                3 | 4 => app_events.push_back(Event::Shortcut { down: *b == 3, at: Instant::now() }),
                                _ => {} // 2: events that another thread has read
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
            if user_wake {
                wins.waker.inner.pending.store(false, Ordering::Release);
                app_events.push_back(Event::Woken);
            }
        }
    }
    Ok(())
}

fn process_x_event(
    wins: &mut Windows,
    ev: XEvent,
    x_queue: &mut VecDeque<XEvent>,
    out: &mut VecDeque<Event>,
    now: Instant,
) {
    match ev {
        XEvent::KeyPress(e) => {
            if e.event == wins.bar.win && wins.bar.open {
                if let Some(ae) = wins.handle_bar_key(&e) {
                    out.push_back(ae);
                }
            } else if is_shortcut_event(wins, e.event, e.detail, u16::from(e.state))
                && let Some(ae) = wins.repeat_filter.on_press(e.detail, e.time, now)
            {
                out.push_back(ae);
            }
        }
        XEvent::KeyRelease(e) => {
            // Accept release of the grabbed shortcut key even if a modifier was let go first.
            if wins.shortcut.as_ref().is_some_and(|sc| e.event == wins.root && e.detail == sc.keycode)
                && wins.repeat_filter.down
            {
                // Detectable X11 auto-repeat: KeyRelease immediately followed by KeyPress with identical timestamp.
                if let Some(XEvent::KeyPress(next)) = x_queue.front()
                    && next.detail == e.detail
                    && next.time == e.time
                {
                    x_queue.pop_front();
                    return;
                }
                wins.repeat_filter.on_release(e.detail, e.time, now);
            }
        }
        XEvent::ButtonPress(e) => {
            if !wins.menus.is_empty() {
                if let Some(ae) = wins.handle_menu_click(e.root_x as i32, e.root_y as i32) {
                    out.push_back(ae);
                }
                return;
            }
            if let Some(idx) = wins.layers.iter().position(|l| l.win == e.event) {
                let what = match e.detail {
                    1 => Some(Mouse::Down),
                    3 => Some(Mouse::RightDown),
                    _ => None,
                };
                if let Some(what) = what {
                    out.push_back(Event::Mouse {
                        layer: Layer(idx),
                        what,
                        x: e.root_x as f64,
                        y: e.root_y as f64,
                    });
                }
            }
        }
        XEvent::ButtonRelease(e) => {
            if !wins.menus.is_empty() {
                return;
            }
            if e.detail == 1
                && let Some(idx) = wins.layers.iter().position(|l| l.win == e.event)
            {
                out.push_back(Event::Mouse {
                    layer: Layer(idx),
                    what: Mouse::Up,
                    x: e.root_x as f64,
                    y: e.root_y as f64,
                });
            }
        }
        XEvent::MotionNotify(e) => {
            if !wins.menus.is_empty() {
                wins.handle_menu_motion(e.root_x as i32, e.root_y as i32);
                return;
            }
            if let Some(idx) = wins.layers.iter().position(|l| l.win == e.event) {
                out.push_back(Event::Mouse {
                    layer: Layer(idx),
                    what: Mouse::Moved,
                    x: e.root_x as f64,
                    y: e.root_y as f64,
                });
            }
        }
        XEvent::MapNotify(e) => {
            if e.window == wins.bar.win && wins.bar.open && !wins.bar.had_focus {
                send_root_msg(&wins.conn, wins.root, wins.bar.win, wins.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
                let _ = wins.conn.set_input_focus(xproto::InputFocus::POINTER_ROOT, wins.bar.win, x11rb::CURRENT_TIME);
                let _ = wins.conn.flush();
            }
        }
        XEvent::FocusIn(e) => {
            if e.event == wins.bar.win
                && wins.bar.open
                && (e.mode == xproto::NotifyMode::NORMAL || e.mode == xproto::NotifyMode::UNGRAB)
            {
                wins.bar.had_focus = true;
            }
        }
        XEvent::FocusOut(e) => {
            if e.event == wins.bar.win
                && wins.bar.open
                && wins.bar.had_focus
                && e.mode == xproto::NotifyMode::NORMAL
                && e.detail != xproto::NotifyDetail::INFERIOR
                && e.detail != xproto::NotifyDetail::POINTER
            {
                wins.close_bar_inner(false);
                out.push_back(Event::BarClosed);
            }
        }
        XEvent::ClientMessage(e) => {
            if e.window == wins.bar.win && e.type_ == wins.atoms.WM_PROTOCOLS && e.data.as_data32()[0] == wins.atoms.WM_DELETE_WINDOW {
                wins.close_bar_inner(true);
                out.push_back(Event::BarClosed);
            }
        }
        XEvent::Expose(e) => {
            wins.handle_expose(e.window, e.x, e.y, e.width, e.height);
        }
        XEvent::SelectionRequest(e) => {
            wins.handle_selection_request(&e);
        }
        XEvent::SelectionNotify(e) => {
            if let Some(ae) = wins.handle_selection_notify(&e) {
                out.push_back(ae);
            }
        }
        XEvent::RandrScreenChangeNotify(_) | XEvent::RandrNotify(_) => {
            out.push_back(Event::Displays);
        }
        XEvent::XfixesSelectionNotify(e) => {
            if e.selection == wins.atoms._NET_WM_CM_S0 {
                wins.has_compositor = e.owner != x11rb::NONE;
            }
        }
        XEvent::MappingNotify(_) => {
            wins.keymap = Keymap::fetch(&wins.conn);
            if let Some(keys) = wins.shortcut.as_ref().map(|s| s.keys.clone()) {
                let _ = wins.shortcut(&keys);
            }
        }
        XEvent::XinputHierarchy(_) => {
            wins.xtest_devices = query_xtest_devices(&wins.conn);
        }
        XEvent::XinputRawKeyPress(e) => {
            if !wins.watching_escape {
                return;
            }
            if e.flags.contains(xinput::KeyEventFlags::KEY_REPEAT) {
                return;
            }
            if !wins.keymap.esc_keycodes.contains(&(e.detail as u8)) {
                return;
            }
            let ignore_xtest = {
                #[cfg(test)]
                {
                    TEST_IGNORE_XTEST.load(Ordering::Relaxed)
                }
                #[cfg(not(test))]
                {
                    true
                }
            };
            if ignore_xtest && (wins.xtest_devices.contains(&e.sourceid) || wins.xtest_devices.contains(&e.deviceid)) {
                return;
            }
            if own_escape_recent() {
                return;
            }
            out.push_back(Event::Escape);
        }
        _ => {}
    }
}

fn is_shortcut_event(wins: &Windows, win: xproto::Window, detail: u8, state: u16) -> bool {
    let Some(sc) = &wins.shortcut else { return false };
    if win != wins.root || detail != sc.keycode {
        return false;
    }
    let clean = state & !(u16::from(xproto::ModMask::LOCK) | sc.numlock) & 0xff;
    clean == sc.mods
}

fn init_xinput2(conn: &RustConnection) -> (bool, Vec<u16>) {
    let ok = conn
        .xinput_xi_query_version(2, 2) // with 2.0 no keys are reported while an app holds the keyboard
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| r.major_version >= 2);
    if !ok {
        return (false, Vec::new());
    }
    (true, query_xtest_devices(conn))
}

fn query_xtest_devices(conn: &RustConnection) -> Vec<u16> {
    let Ok(Ok(reply)) = conn.xinput_xi_query_device(xinput::Device::ALL).map(|c| c.reply()) else {
        return Vec::new();
    };
    reply
        .infos
        .into_iter()
        .filter(|d| {
            let name = String::from_utf8_lossy(&d.name);
            name.to_ascii_lowercase().contains("xtest")
        })
        .map(|d| d.deviceid)
        .collect()
}

fn detect_xft_scale(conn: &RustConnection, root: xproto::Window, atom: xproto::Atom) -> f64 {
    let Ok(Ok(reply)) = conn.get_property(false, root, atom, xproto::AtomEnum::STRING, 0, 16384).map(|c| c.reply()) else {
        return 1.0;
    };
    let text = String::from_utf8_lossy(&reply.value);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Xft.dpi:")
            && let Ok(dpi) = rest.trim().parse::<f64>()
            && dpi >= 48.0
            && dpi <= 480.0
        {
            return (dpi / 96.0).max(1.0);
        }
    }
    1.0
}

fn send_root_msg(conn: &RustConnection, root: xproto::Window, win: xproto::Window, atom: xproto::Atom, data: [u32; 5]) {
    let ev = xproto::ClientMessageEvent::new(32, win, atom, data);
    let _ = conn.send_event(
        false,
        root,
        xproto::EventMask::SUBSTRUCTURE_REDIRECT | xproto::EventMask::SUBSTRUCTURE_NOTIFY,
        ev,
    );
}

fn apply_input_box(conn: &RustConnection, win: xproto::Window, bbox: Option<(i16, i16, u16, u16)>) {
    match bbox {
        Some((x, y, width, height)) => {
            let rects = [xproto::Rectangle { x, y, width, height }];
            let _ = conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, xproto::ClipOrdering::UNSORTED, win, 0, 0, &rects);
        }
        None => {
            let _ = conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, xproto::ClipOrdering::UNSORTED, win, 0, 0, &[]);
        }
    }
}

fn put_bgra_rect(
    conn: &RustConnection,
    win: xproto::Window,
    gc: xproto::Gcontext,
    depth: u8,
    bgra: &[u8],
    img_w: u32,
    rect: (u32, u32, u32, u32),
    max_req_bytes: usize,
) {
    let max_payload = max_req_bytes.saturating_sub(64).max(4096);
    let chunks = split_image_chunks(rect, max_payload);
    let mut scratch = Vec::new();
    for (cx, cy, cw, ch) in chunks {
        if cw == 0 || ch == 0 {
            continue;
        }
        let data: &[u8] = if cx == 0 && cw == img_w {
            let start = (cy as usize) * (img_w as usize) * 4;
            let end = start + (ch as usize) * (img_w as usize) * 4;
            match bgra.get(start..end) {
                Some(s) => s,
                None => continue,
            }
        } else {
            scratch.clear();
            scratch.reserve((cw as usize) * (ch as usize) * 4);
            for row in cy..cy + ch {
                let start = ((row as usize) * (img_w as usize) + (cx as usize)) * 4;
                let end = start + (cw as usize) * 4;
                if let Some(slice) = bgra.get(start..end) {
                    scratch.extend_from_slice(slice);
                }
            }
            &scratch
        };
        let _ = conn.put_image(
            xproto::ImageFormat::Z_PIXMAP,
            win,
            gc,
            cw as u16,
            ch as u16,
            cx as i16,
            cy as i16,
            0,
            depth,
            data,
        );
    }
}

fn is_separator(item: &MenuItem) -> bool {
    item.id == 0 && item.name.is_empty()
}

fn measure_line(text: &str, size: f32, scale: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let Some(mut dummy) = Pixmap::new(1, 1) else { return 0.0 };
    // Drawing outside the 1x1 pixmap clips all pixels while measuring width.
    crate::paint::line(&mut dummy, text, 4.0, 4.0, size, [0, 0, 0, 0], scale)
}

fn render_menu_panel(panel: &mut MenuPanel, scale: f32) {
    let Some(mut pix) = Pixmap::new(panel.w, panel.h) else { return };
    let r = 8.0 * scale;
    fill_rounded_rect(&mut pix, 0.0, 0.0, panel.w as f32, panel.h as f32, r, [30, 26, 46, 245]);
    stroke_rounded_rect(&mut pix, 0.5, 0.5, panel.w as f32 - 1.0, panel.h as f32 - 1.0, r, [255, 255, 255, 45], 1.0);

    let font_pt = 13.5f32;
    let left_pad = 26.0 * scale;
    for (i, item) in panel.items.iter().enumerate() {
        let (y0, y1) = panel.row_ys[i];
        if is_separator(item) {
            let my = (y0 + y1) * 0.5;
            fill_rect(&mut pix, 10.0 * scale, my, (panel.w as f32 - 20.0 * scale).max(0.0), 1.0, [255, 255, 255, 45]);
            continue;
        }
        if panel.hover == Some(i) {
            fill_rounded_rect(
                &mut pix,
                4.0 * scale,
                y0 + 1.0,
                (panel.w as f32 - 8.0 * scale).max(0.0),
                (y1 - y0 - 2.0).max(0.0),
                5.0 * scale,
                [139, 111, 232, 210],
            );
        }
        if item.ticked {
            draw_tick(&mut pix, 9.0 * scale, (y0 + y1) * 0.5, scale);
        }
        let ty = y0 + ((y1 - y0) - font_pt * 1.25 * scale).max(0.0) * 0.5;
        crate::paint::line(&mut pix, &item.name, left_pad, ty, font_pt, [255, 255, 255, 255], scale);
        if !item.inside.is_empty() {
            draw_submenu_arrow(&mut pix, panel.w as f32 - 14.0 * scale, (y0 + y1) * 0.5, scale);
        }
    }

    rgba_rect_to_bgra_into(pix.data(), panel.w, panel.h, (0, 0, panel.w, panel.h), &mut panel.bgra);
}

fn color_rgba(c: [u8; 4]) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

fn fill_rect(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, rgba: [u8; 4]) {
    let Some(r) = SkRect::from_xywh(x, y, w, h) else { return };
    let mut paint = Paint::default();
    paint.set_color(color_rgba(rgba));
    pix.fill_rect(r, &paint, Transform::identity(), None);
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = r * 0.5522848;
    let (x2, y2) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x2 - r, y);
    pb.cubic_to(x2 - r + k, y, x2, y + r - k, x2, y + r);
    pb.line_to(x2, y2 - r);
    pb.cubic_to(x2, y2 - r + k, x2 - r + k, y2, x2 - r, y2);
    pb.line_to(x + r, y2);
    pb.cubic_to(x + r - k, y2, x, y2 - r + k, x, y2 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn fill_rounded_rect(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, rgba: [u8; 4]) {
    let Some(path) = rounded_rect_path(x, y, w, h, radius) else { return };
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(color_rgba(rgba));
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
}

fn stroke_rounded_rect(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, rgba: [u8; 4], width: f32) {
    let Some(path) = rounded_rect_path(x, y, w, h, radius) else { return };
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(color_rgba(rgba));
    let stroke = Stroke { width, ..Stroke::default() };
    pix.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

fn draw_tick(pix: &mut Pixmap, x: f32, mid_y: f32, scale: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(x, mid_y);
    pb.line_to(x + 3.5 * scale, mid_y + 3.5 * scale);
    pb.line_to(x + 10.0 * scale, mid_y - 4.0 * scale);
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(Color::WHITE);
    let stroke = Stroke { width: 1.8 * scale, ..Stroke::default() };
    pix.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

fn draw_submenu_arrow(pix: &mut Pixmap, x: f32, mid_y: f32, scale: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(x, mid_y - 4.0 * scale);
    pb.line_to(x + 5.0 * scale, mid_y);
    pb.line_to(x, mid_y + 4.0 * scale);
    pb.close();
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(Color::from_rgba8(210, 210, 225, 255));
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
}

// ============================================================================
// Pure functions (tested without a desktop)
// ============================================================================

const XK_BACKSPACE: u32 = 0xff08;
const XK_TAB: u32 = 0xff09;
const XK_RETURN: u32 = 0xff0d;
const XK_ESCAPE: u32 = 0xff1b;
const XK_HOME: u32 = 0xff50;
const XK_LEFT: u32 = 0xff51;
const XK_UP: u32 = 0xff52;
const XK_RIGHT: u32 = 0xff53;
const XK_DOWN: u32 = 0xff54;
const XK_PAGE_UP: u32 = 0xff55;
const XK_PAGE_DOWN: u32 = 0xff56;
const XK_END: u32 = 0xff57;
const XK_MODE_SWITCH: u32 = 0xff7e;
const XK_NUM_LOCK: u32 = 0xff7f;
const XK_KP_SPACE: u32 = 0xff80;
const XK_KP_ENTER: u32 = 0xff8d;
const XK_DELETE: u32 = 0xffff;
const XK_ISO_LEVEL3_SHIFT: u32 = 0xfe03;

fn lock_combos(mods: u16, numlock: u16) -> Vec<u16> {
    let lock = u16::from(xproto::ModMask::LOCK);
    let mut out = vec![mods, mods | lock];
    if numlock != 0 {
        for m in [mods | numlock, mods | lock | numlock] {
            if !out.contains(&m) {
                out.push(m);
            }
        }
    }
    out
}

/// Parses "ctrl+alt+space" into (X11 ModMask bits, X11 keysym).
fn parse_shortcut(keys: &str) -> Result<(u16, u32), String> {
    let mut s = keys.trim().to_ascii_lowercase();
    if s.ends_with("++") {
        s.pop();
        s.push('=');
    }
    let parts: Vec<String> = s
        .split('+')
        .map(|p| p.replace([' ', '_'], "").replace("arrow", ""))
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(format!("unknown shortcut: {keys}"));
    }
    let mut mods: u16 = 0;
    for part in &parts[..parts.len() - 1] {
        match part.as_str() {
            "ctrl" | "control" | "cmd" | "command" => mods |= u16::from(xproto::ModMask::CONTROL),
            "shift" => mods |= u16::from(xproto::ModMask::SHIFT),
            "alt" | "option" | "opt" => mods |= u16::from(xproto::ModMask::M1),
            "super" | "win" | "meta" => mods |= u16::from(xproto::ModMask::M4),
            _ => return Err(format!("unknown modifier: {part}")),
        }
    }
    let key = parts.last().unwrap().as_str();
    let keysym = match key {
        "space" => 0x0020,
        "return" | "enter" => XK_RETURN,
        "tab" => XK_TAB,
        "esc" | "escape" => XK_ESCAPE,
        "backspace" | "delete" => XK_BACKSPACE,
        "del" | "forwarddelete" => XK_DELETE,
        "left" => XK_LEFT,
        "up" => XK_UP,
        "right" => XK_RIGHT,
        "down" => XK_DOWN,
        "home" => XK_HOME,
        "end" => XK_END,
        "pageup" => XK_PAGE_UP,
        "pagedown" => XK_PAGE_DOWN,
        "," | "comma" => 0x002c,
        "." | "period" => 0x002e,
        "/" | "slash" => 0x002f,
        "=" | "equal" | "equals" | "plus" => 0x003d,
        "-" | "minus" => 0x002d,
        "[" => 0x005b,
        "]" => 0x005d,
        ";" => 0x003b,
        "'" => 0x0027,
        "\\" => 0x005c,
        "`" => 0x0060,
        "f1" => 0xffbe,
        "f2" => 0xffbf,
        "f3" => 0xffc0,
        "f4" => 0xffc1,
        "f5" => 0xffc2,
        "f6" => 0xffc3,
        "f7" => 0xffc4,
        "f8" => 0xffc5,
        "f9" => 0xffc6,
        "f10" => 0xffc7,
        "f11" => 0xffc8,
        "f12" => 0xffc9,
        _ if key.len() == 1 => {
            let b = key.as_bytes()[0];
            if b.is_ascii_lowercase() || b.is_ascii_digit() {
                b as u32
            } else {
                return Err(format!("unknown key: {key}"));
            }
        }
        _ => return Err(format!("unknown key: {key}")),
    };
    Ok((mods, keysym))
}

/// Clips a dirty rectangle to (0..w, 0..h).
fn clip_rect(rect: (u32, u32, u32, u32), img_w: u32, img_h: u32) -> (u32, u32, u32, u32) {
    let x = rect.0.min(img_w);
    let y = rect.1.min(img_h);
    let w = rect.2.min(img_w - x);
    let h = rect.3.min(img_h - y);
    (x, y, w, h)
}

/// Converts premultiplied RGBA to premultiplied BGRA only inside `rect` (clamped to image bounds).
fn rgba_rect_to_bgra_into(rgba: &[u8], img_w: u32, img_h: u32, rect: (u32, u32, u32, u32), bgra: &mut [u8]) {
    let (rx, ry, rw, rh) = clip_rect(rect, img_w, img_h);
    if rw == 0 || rh == 0 {
        return;
    }
    let stride = (img_w as usize) * 4;
    for row in ry..ry + rh {
        let base = (row as usize) * stride + (rx as usize) * 4;
        let len = (rw as usize) * 4;
        let (Some(src), Some(dst)) = (rgba.get(base..base + len), bgra.get_mut(base..base + len)) else {
            continue;
        };
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
    }
}

/// Splits a rectangle so each chunk's 32-bit pixel payload fits within `max_payload` bytes.
fn split_image_chunks(rect: (u32, u32, u32, u32), max_payload: usize) -> Vec<(u32, u32, u32, u32)> {
    let (rx, ry, rw, rh) = rect;
    if rw == 0 || rh == 0 {
        return Vec::new();
    }
    let max_pixels = (max_payload / 4).max(1);
    let mut out = Vec::new();
    if (rw as usize) <= max_pixels {
        let rows_per_chunk = (max_pixels / (rw as usize)).max(1) as u32;
        let mut y = ry;
        while y < ry + rh {
            let h = rows_per_chunk.min(ry + rh - y);
            out.push((rx, y, rw, h));
            y += h;
        }
    } else {
        let cols_per_chunk = max_pixels as u32;
        for y in ry..ry + rh {
            let mut x = rx;
            while x < rx + rw {
                let w = cols_per_chunk.min(rx + rw - x);
                out.push((x, y, w, 1));
                x += w;
            }
        }
    }
    out
}

/// Bounding box of all pixels with alpha > 0.
fn opaque_bbox(rgba: &[u8], w: u32, h: u32) -> Option<(i16, i16, u16, u16)> {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    let mut any = false;
    for y in 0..h {
        let row_start = (y as usize) * (w as usize) * 4;
        let Some(row) = rgba.get(row_start..row_start + (w as usize) * 4) else { break };
        for (x, px) in row.chunks_exact(4).enumerate() {
            if px[3] > 0 {
                let x = x as u32;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                any = true;
            }
        }
    }
    any.then(|| (min_x as i16, min_y as i16, (max_x - min_x + 1) as u16, (max_y - min_y + 1) as u16))
}

/// Run-length encoded bounding-shape rectangles of pixels with alpha > 0, merged vertically.
fn painted_rects(pixels: &[u8], w: u32, h: u32) -> Vec<(i16, i16, u16, u16)> {
    let mut rects: Vec<(i16, i16, u16, u16)> = Vec::new();
    let mut prev_row_indices: Vec<(u16, u16, usize)> = Vec::new(); // (x, width, rect_idx)
    let mut cur_row_indices: Vec<(u16, u16, usize)> = Vec::new();

    for y in 0..h {
        cur_row_indices.clear();
        let row_start = (y as usize) * (w as usize) * 4;
        let Some(row) = pixels.get(row_start..row_start + (w as usize) * 4) else { break };
        let mut x = 0u32;
        while x < w {
            while x < w && row[(x as usize) * 4 + 3] == 0 {
                x += 1;
            }
            if x >= w {
                break;
            }
            let start = x;
            while x < w && row[(x as usize) * 4 + 3] > 0 {
                x += 1;
            }
            let sx = start as u16;
            let sw = (x - start) as u16;
            if let Some(&(_, _, idx)) = prev_row_indices.iter().find(|&&(px, pw, _)| px == sx && pw == sw) {
                rects[idx].3 = rects[idx].3.saturating_add(1);
                cur_row_indices.push((sx, sw, idx));
            } else {
                let idx = rects.len();
                rects.push((sx as i16, y as i16, sw, 1));
                cur_row_indices.push((sx, sw, idx));
            }
        }
        std::mem::swap(&mut prev_row_indices, &mut cur_row_indices);
    }
    rects
}

fn painted_rects_from_bgra(bgra: &[u8], w: u32, h: u32) -> Vec<(i16, i16, u16, u16)> {
    // Alpha is byte 3 in both RGBA and BGRA.
    painted_rects(bgra, w, h)
}

/// Places a menu so it fits completely inside `mon` = (mx, my, mw, mh).
fn place_menu(x: i32, y: i32, w: i32, h: i32, mon: (i32, i32, i32, i32)) -> (i32, i32) {
    let (mx, my, mw, mh) = mon;
    let px = if x + w <= mx + mw { x } else { (mx + mw - w).max(mx) }.max(mx);
    let py = if y + h <= my + mh { y } else { (my + mh - h).max(my) }.max(my);
    (px, py)
}

/// Places a submenu to the right of its parent, flipping left if it would overflow.
fn place_submenu(parent_x: i32, parent_w: i32, y: i32, w: i32, h: i32, mon: (i32, i32, i32, i32)) -> (i32, i32) {
    let (mx, my, mw, mh) = mon;
    let right_x = parent_x + parent_w - 4;
    let px = if right_x + w <= mx + mw {
        right_x
    } else {
        (parent_x - w + 4).max(mx)
    };
    let py = y.min(my + mh - h).max(my);
    (px, py)
}

/// Filters X11 auto-repeat KeyRelease+KeyPress pairs that share the same timestamp.
#[derive(Default)]
struct RepeatFilter {
    down: bool,
    pending_release: Option<(u8, u32, Instant)>,
}

impl RepeatFilter {
    const RELEASE_HOLD: Duration = Duration::from_millis(2);

    fn reset(&mut self) {
        self.down = false;
        self.pending_release = None;
    }

    fn on_press(&mut self, keycode: u8, time: u32, now: Instant) -> Option<Event> {
        if let Some((rkc, rt, _)) = self.pending_release {
            if rkc == keycode && rt == time {
                // Auto-repeat pair split across socket reads: cancel both.
                self.pending_release = None;
                return None;
            }
            self.pending_release = None;
            self.down = false;
        }
        if self.down {
            return None;
        }
        self.down = true;
        Some(Event::Shortcut { down: true, at: now })
    }

    fn on_release(&mut self, keycode: u8, time: u32, now: Instant) {
        if self.down {
            self.pending_release = Some((keycode, time, now));
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.pending_release.map(|(_, _, at)| at + Self::RELEASE_HOLD)
    }

    fn flush_if_ready(&mut self, now: Instant) -> Option<Event> {
        let (_, _, at) = self.pending_release?;
        if now.saturating_duration_since(at) >= Self::RELEASE_HOLD {
            self.pending_release = None;
            if self.down {
                self.down = false;
                return Some(Event::Shortcut { down: false, at });
            }
        }
        None
    }
}

/// Single-line text editor state for the type bar.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct EditBox {
    text: String,
    cursor: usize,
    anchor: usize,
}

impl EditBox {
    fn selection(&self) -> Option<(usize, usize)> {
        if self.cursor == self.anchor {
            None
        } else {
            Some((self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
        }
    }

    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else { return false };
        self.text.replace_range(a..b, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn insert(&mut self, s: &str) -> bool {
        let clean: String = s.chars().filter(|&c| c != '\r' && c != '\n').collect();
        let removed = self.delete_selection();
        if clean.is_empty() {
            return removed;
        }
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
        self.anchor = self.cursor;
        true
    }

    fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    fn copy(&self) -> Option<String> {
        let (a, b) = self.selection()?;
        Some(self.text[a..b].to_string())
    }

    fn cut(&mut self) -> Option<String> {
        let s = self.copy()?;
        self.delete_selection();
        Some(s)
    }

    fn move_left(&mut self, shift: bool, ctrl: bool) {
        if !shift
            && let Some((a, _)) = self.selection()
        {
            self.cursor = a;
            self.anchor = a;
            return;
        }
        self.cursor = if ctrl {
            prev_word_boundary(&self.text, self.cursor)
        } else {
            prev_char_boundary(&self.text, self.cursor)
        };
        if !shift {
            self.anchor = self.cursor;
        }
    }

    fn move_right(&mut self, shift: bool, ctrl: bool) {
        if !shift
            && let Some((_, b)) = self.selection()
        {
            self.cursor = b;
            self.anchor = b;
            return;
        }
        self.cursor = if ctrl {
            next_word_boundary(&self.text, self.cursor)
        } else {
            next_char_boundary(&self.text, self.cursor)
        };
        if !shift {
            self.anchor = self.cursor;
        }
    }

    fn home(&mut self, shift: bool) {
        self.cursor = 0;
        if !shift {
            self.anchor = 0;
        }
    }

    fn end(&mut self, shift: bool) {
        self.cursor = self.text.len();
        if !shift {
            self.anchor = self.cursor;
        }
    }

    fn backspace(&mut self, ctrl: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let target = if ctrl {
            prev_word_boundary(&self.text, self.cursor)
        } else {
            prev_char_boundary(&self.text, self.cursor)
        };
        self.text.replace_range(target..self.cursor, "");
        self.cursor = target;
        self.anchor = target;
        true
    }

    fn delete(&mut self, ctrl: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.text.len() {
            return false;
        }
        let target = if ctrl {
            next_word_boundary(&self.text, self.cursor)
        } else {
            next_char_boundary(&self.text, self.cursor)
        };
        self.text.replace_range(self.cursor..target, "");
        self.anchor = self.cursor;
        true
    }
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    s[..idx].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    s[idx..].chars().next().map_or(s.len(), |c| idx + c.len_utf8())
}

fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let mut iter = s[..idx].char_indices().rev().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if c.is_whitespace() {
            iter.next();
        } else {
            break;
        }
    }
    let mut pos = iter.peek().map_or(0, |&(i, c)| i + c.len_utf8());
    for (i, c) in iter {
        if c.is_whitespace() {
            break;
        }
        pos = i;
    }
    pos
}

fn next_word_boundary(s: &str, idx: usize) -> usize {
    let mut iter = s[idx..].char_indices().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if !c.is_whitespace() {
            iter.next();
        } else {
            break;
        }
    }
    while let Some(&(_, c)) = iter.peek() {
        if c.is_whitespace() {
            iter.next();
        } else {
            break;
        }
    }
    iter.peek().map_or(s.len(), |&(i, _)| idx + i)
}

/// Resolves an X11 keysym from a GetKeyboardMapping row using Shift, Caps Lock, AltGr, and XKB group (bits 13..14).
fn lookup_keysym(row: &[u32], state: u16, altgr_mask: u16) -> u32 {
    let trimmed_len = row.iter().rposition(|&k| k != 0).map_or(0, |i| i + 1);
    let row = &row[..trimmed_len];
    if row.is_empty() {
        return 0;
    }
    let group = ((state >> 13) & 0x3) as usize;
    let shift = (state & 0x0001) != 0;
    let caps = (state & 0x0002) != 0;
    let altgr = altgr_mask != 0 && (state & altgr_mask) != 0;

    let base = if altgr {
        let g_alt = group * 2 + 4;
        if row.get(g_alt).copied().unwrap_or(0) != 0 || row.get(g_alt + 1).copied().unwrap_or(0) != 0 {
            g_alt
        } else if group == 0 && (row.get(2).copied().unwrap_or(0) != 0 || row.get(3).copied().unwrap_or(0) != 0) {
            2
        } else {
            0
        }
    } else {
        let g = group * 2;
        if row.get(g).copied().unwrap_or(0) != 0 || row.get(g + 1).copied().unwrap_or(0) != 0 {
            g
        } else {
            0
        }
    };

    let k0 = row.get(base).copied().unwrap_or(0);
    let raw_k1 = row.get(base + 1).copied().unwrap_or(0);
    let k1 = if raw_k1 != 0 { raw_k1 } else { keysym_upper(k0) };
    let is_alpha_pair = keysym_upper(k0) != k0 || keysym_lower(k1) != k1;

    match (shift, caps) {
        (false, false) => k0,
        (true, false) => k1,
        (false, true) => {
            if is_alpha_pair {
                if raw_k1 != 0 { raw_k1 } else { keysym_upper(k0) }
            } else {
                k0
            }
        }
        (true, true) => {
            if is_alpha_pair {
                k0
            } else {
                k1
            }
        }
    }
}

fn keysym_upper(ks: u32) -> u32 {
    match ks {
        0x0061..=0x007a | 0x00e0..=0x00f6 | 0x00f8..=0x00fe => ks - 0x20,
        0x06c0..=0x06df => ks + 0x20,
        0x07e1..=0x07f9 if ks != 0x07f3 => ks - 0x20,
        _ => ks,
    }
}

fn keysym_lower(ks: u32) -> u32 {
    match ks {
        0x0041..=0x005a | 0x00c0..=0x00d6 | 0x00d8..=0x00de => ks + 0x20,
        0x06e0..=0x06ff => ks - 0x20,
        0x07c1..=0x07d9 if ks != 0x07d3 => ks + 0x20,
        _ => ks,
    }
}

/// Converts an X11 keysym to a printable Unicode character.
fn keysym_to_char(ks: u32) -> Option<char> {
    match ks {
        // Latin-1
        0x0020..=0x007e | 0x00a0..=0x00ff => char::from_u32(ks),
        // Direct Unicode keysyms (0x0100_0000 + codepoint)
        0x0100_0100..=0x0110_ffff => char::from_u32(ks - 0x0100_0000),
        // Euro sign
        0x20ac => Some('€'),
        // Keypad
        XK_KP_SPACE => Some(' '),
        0xffaa => Some('*'),
        0xffab => Some('+'),
        0xffac => Some(','),
        0xffad => Some('-'),
        0xffae => Some('.'),
        0xffaf => Some('/'),
        0xffb0..=0xffb9 => char::from_u32('0' as u32 + (ks - 0xffb0)),
        0xffbd => Some('='),
        // Arabic (ISO 8859-6 keysyms: 0x05ac..=0x05f2 -> U+060C..=U+0652)
        0x05ac | 0x05bb | 0x05bf | 0x05c1..=0x05da | 0x05e0..=0x05f2 => char::from_u32(ks + 0x0060),
        // Cyrillic (KOI8-R order in X11 keysymdef.h)
        0x06a1 => Some('ђ'),
        0x06a2 => Some('ѓ'),
        0x06a3 => Some('ё'),
        0x06a4 => Some('є'),
        0x06a5 => Some('ѕ'),
        0x06a6 => Some('і'),
        0x06a7 => Some('ї'),
        0x06a8 => Some('ј'),
        0x06a9 => Some('љ'),
        0x06aa => Some('њ'),
        0x06ab => Some('ћ'),
        0x06ac => Some('ќ'),
        0x06ae => Some('ў'),
        0x06af => Some('џ'),
        0x06b0 => Some('№'),
        0x06b1 => Some('Ђ'),
        0x06b2 => Some('Ѓ'),
        0x06b3 => Some('Ё'),
        0x06b4 => Some('Є'),
        0x06b5 => Some('Ѕ'),
        0x06b6 => Some('І'),
        0x06b7 => Some('Ї'),
        0x06b8 => Some('Ј'),
        0x06b9 => Some('Љ'),
        0x06ba => Some('Њ'),
        0x06bb => Some('Ћ'),
        0x06bc => Some('Ќ'),
        0x06be => Some('Ў'),
        0x06bf => Some('Џ'),
        0x06c0..=0x06df => {
            const LOWER: [char; 32] = [
                'ю', 'а', 'б', 'ц', 'д', 'е', 'ф', 'г', 'х', 'и', 'й', 'к', 'л', 'м', 'н', 'о',
                'п', 'я', 'р', 'с', 'т', 'у', 'ж', 'в', 'ь', 'ы', 'з', 'ш', 'э', 'щ', 'ч', 'ъ',
            ];
            Some(LOWER[(ks - 0x06c0) as usize])
        }
        0x06e0..=0x06ff => {
            const UPPER: [char; 32] = [
                'Ю', 'А', 'Б', 'Ц', 'Д', 'Е', 'Ф', 'Г', 'Х', 'И', 'Й', 'К', 'Л', 'М', 'Н', 'О',
                'П', 'Я', 'Р', 'С', 'Т', 'У', 'Ж', 'В', 'Ь', 'Ы', 'З', 'Ш', 'Э', 'Щ', 'Ч', 'Ъ',
            ];
            Some(UPPER[(ks - 0x06e0) as usize])
        }
        // Greek
        0x07c1..=0x07d9 => {
            const UPPER: [char; 25] = [
                'Α', 'Β', 'Γ', 'Δ', 'Ε', 'Ζ', 'Η', 'Θ', 'Ι', 'Κ', 'Λ', 'Μ', 'Ν', 'Ξ', 'Ο', 'Π',
                'Ρ', 'Σ', '\0', 'Τ', 'Υ', 'Φ', 'Χ', 'Ψ', 'Ω',
            ];
            let c = UPPER[(ks - 0x07c1) as usize];
            (c != '\0').then_some(c)
        }
        0x07e1..=0x07f9 => {
            const LOWER: [char; 25] = [
                'α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π',
                'ρ', 'σ', 'ς', 'τ', 'υ', 'φ', 'χ', 'ψ', 'ω',
            ];
            Some(LOWER[(ks - 0x07e1) as usize])
        }
        // Hebrew
        0x0ce0..=0x0cfa => char::from_u32(0x05d0 + (ks - 0x0ce0)),
        // Common Latin-2/3/9 keysyms
        0x01a1 => Some('Ą'),
        0x01a3 => Some('Ł'),
        0x01a5 => Some('Ľ'),
        0x01a6 => Some('Ś'),
        0x01a9 => Some('Š'),
        0x01aa => Some('Ş'),
        0x01ab => Some('Ť'),
        0x01ac => Some('Ź'),
        0x01ae => Some('Ž'),
        0x01af => Some('Ż'),
        0x01b1 => Some('ą'),
        0x01b3 => Some('ł'),
        0x01b5 => Some('ľ'),
        0x01b6 => Some('ś'),
        0x01b9 => Some('š'),
        0x01ba => Some('ş'),
        0x01bb => Some('ť'),
        0x01bc => Some('ź'),
        0x01be => Some('ž'),
        0x01bf => Some('ż'),
        0x01c6 => Some('Ć'),
        0x01c8 => Some('Č'),
        0x01ca => Some('Ę'),
        0x01cc => Some('Ě'),
        0x01cf => Some('Ď'),
        0x01d1 => Some('Ń'),
        0x01d2 => Some('Ň'),
        0x01d8 => Some('Ř'),
        0x01d9 => Some('Ů'),
        0x01e6 => Some('ć'),
        0x01e8 => Some('č'),
        0x01ea => Some('ę'),
        0x01ec => Some('ě'),
        0x01ef => Some('ď'),
        0x01f1 => Some('ń'),
        0x01f2 => Some('ň'),
        0x01f8 => Some('ř'),
        0x01f9 => Some('ů'),
        0x02a9 => Some('İ'),
        0x02ab => Some('Ğ'),
        0x02b9 => Some('ı'),
        0x02bb => Some('ğ'),
        0x13bc => Some('Œ'),
        0x13bd => Some('œ'),
        0x13be => Some('Ÿ'),
        // Typographic punctuation
        0x0aa9 => Some('—'),
        0x0aaa => Some('–'),
        0x0ad0 => Some('‘'),
        0x0ad1 => Some('’'),
        0x0ad2 => Some('“'),
        0x0ad3 => Some('”'),
        _ => None,
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod desktop;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_shortcuts() {
        let ctrl = u16::from(xproto::ModMask::CONTROL);
        let alt = u16::from(xproto::ModMask::M1);
        let shift = u16::from(xproto::ModMask::SHIFT);
        let sup = u16::from(xproto::ModMask::M4);

        assert_eq!(parse_shortcut("ctrl+alt+space"), Ok((ctrl | alt, 0x0020)));
        assert_eq!(parse_shortcut("Ctrl + Shift + Space"), Ok((ctrl | shift, 0x0020)));
        assert_eq!(parse_shortcut("cmd+shift+n"), Ok((ctrl | shift, b'n' as u32)));
        assert_eq!(parse_shortcut("opt+left arrow"), Ok((alt, XK_LEFT)));
        assert_eq!(parse_shortcut("super+page_down"), Ok((sup, XK_PAGE_DOWN)));
        assert_eq!(parse_shortcut("ctrl++"), Ok((ctrl, 0x003d)));
        assert_eq!(parse_shortcut("f12"), Ok((0, 0xffc9)));
        assert!(parse_shortcut("").is_err());
        assert!(parse_shortcut("ctrl+bogus").is_err());
        assert!(parse_shortcut("hyper+a").is_err());

        let lock = u16::from(xproto::ModMask::LOCK);
        let num = u16::from(xproto::ModMask::M2);
        assert_eq!(lock_combos(ctrl, num), vec![ctrl, ctrl | lock, ctrl | num, ctrl | lock | num]);
    }

    #[test]
    fn rgba_to_bgra_partial_and_clipping() {
        // 4x3 image filled with distinct RGBA pixels
        let mut rgba = vec![0u8; 4 * 3 * 4];
        for i in 0..12 {
            rgba[i * 4] = (i as u8) + 10; // R
            rgba[i * 4 + 1] = (i as u8) + 20; // G
            rgba[i * 4 + 2] = (i as u8) + 30; // B
            rgba[i * 4 + 3] = 255; // A
        }
        let mut bgra = vec![0xeeu8; 4 * 3 * 4];
        // Convert only sub-rect (1, 1, 2, 2)
        rgba_rect_to_bgra_into(&rgba, 4, 3, (1, 1, 2, 2), &mut bgra);
        // Pixel (0, 0) untouched
        assert_eq!(&bgra[0..4], &[0xee, 0xee, 0xee, 0xee]);
        // Pixel (1, 1) = index 5: RGBA(15, 25, 35, 255) -> BGRA(35, 25, 15, 255)
        assert_eq!(&bgra[5 * 4..6 * 4], &[35, 25, 15, 255]);
        // Pixel (2, 2) = index 10: RGBA(20, 30, 40, 255) -> BGRA(40, 30, 20, 255)
        assert_eq!(&bgra[10 * 4..11 * 4], &[40, 30, 20, 255]);
        // Pixel (3, 1) = index 7 untouched
        assert_eq!(&bgra[7 * 4..8 * 4], &[0xee, 0xee, 0xee, 0xee]);

        // Clipping out-of-bounds rect
        assert_eq!(clip_rect((3, 2, 10, 10), 4, 3), (3, 2, 1, 1));
        assert_eq!(clip_rect((10, 10, 5, 5), 4, 3), (4, 3, 0, 0));
    }

    #[test]
    fn split_chunks_respects_max_payload() {
        // 10x10 rect = 400 bytes; max_payload = 120 bytes (30 pixels = 3 rows of 10)
        let chunks = split_image_chunks((5, 2, 10, 10), 120);
        assert_eq!(chunks, vec![(5, 2, 10, 3), (5, 5, 10, 3), (5, 8, 10, 3), (5, 11, 10, 1)]);
        // Very narrow max_payload splits a single row horizontally
        let narrow = split_image_chunks((0, 0, 10, 2), 16); // 4 pixels per chunk
        assert_eq!(narrow, vec![(0, 0, 4, 1), (4, 0, 4, 1), (8, 0, 2, 1), (0, 1, 4, 1), (4, 1, 4, 1), (8, 1, 2, 1)]);
    }

    #[test]
    fn opaque_bbox_and_painted_rects_shape() {
        let mut rgba = vec![0u8; 6 * 5 * 4];
        assert_eq!(opaque_bbox(&rgba, 6, 5), None);
        assert!(painted_rects(&rgba, 6, 5).is_empty());

        // Paint a 2x2 block at (2, 1)..(4, 3) and a single pixel at (5, 4)
        for &(x, y) in &[(2, 1), (3, 1), (2, 2), (3, 2), (5, 4)] {
            rgba[(y * 6 + x) * 4 + 3] = 200;
        }
        assert_eq!(opaque_bbox(&rgba, 6, 5), Some((2, 1, 4, 4)));
        // The two rows (2..4) merge into one 2x2 rect; (5,4) is 1x1
        assert_eq!(painted_rects(&rgba, 6, 5), vec![(2, 1, 2, 2), (5, 4, 1, 1)]);
    }

    #[test]
    fn menu_placement_stays_on_monitor() {
        let mon = (100, 50, 800, 600);
        assert_eq!(place_menu(200, 100, 160, 120, mon), (200, 100));
        // Overflows right and bottom -> clamped inside
        assert_eq!(place_menu(850, 600, 160, 120, mon), (740, 530));
        // Left of monitor -> clamped to monitor origin
        assert_eq!(place_menu(50, 20, 160, 120, mon), (100, 50));
        // Submenu flips left when parent is near right edge
        assert_eq!(place_submenu(740, 160, 100, 150, 80, mon), (594, 100));
    }

    #[test]
    fn repeat_filter_drops_same_timestamp_pairs() {
        let t0 = Instant::now();
        let mut rf = RepeatFilter::default();
        assert!(matches!(rf.on_press(65, 1000, t0), Some(Event::Shortcut { down: true, .. })));
        // Auto-repeat pair with same X11 timestamp 1200
        rf.on_release(65, 1200, t0 + Duration::from_millis(200));
        assert!(rf.on_press(65, 1200, t0 + Duration::from_millis(200)).is_none());
        // Real release at 1500
        let t_rel = t0 + Duration::from_millis(500);
        rf.on_release(65, 1500, t_rel);
        assert!(rf.flush_if_ready(t_rel + Duration::from_millis(1)).is_none());
        assert!(matches!(
            rf.flush_if_ready(t_rel + Duration::from_millis(3)),
            Some(Event::Shortcut { down: false, .. })
        ));
    }

    #[test]
    fn edit_box_operations() {
        let mut ed = EditBox::default();
        assert!(ed.insert("hello world"));
        assert_eq!(ed.text, "hello world");
        assert_eq!(ed.cursor, 11);

        // Ctrl+Backspace removes "world"
        assert!(ed.backspace(true));
        assert_eq!(ed.text, "hello ");

        assert!(ed.insert("مرحبا"));
        assert_eq!(ed.text, "hello مرحبا");
        assert!(ed.backspace(false));
        assert_eq!(ed.text, "hello مرحب");

        // Home, Shift+Right x5 -> selects "hello", Cut -> pastes back
        ed.home(false);
        for _ in 0..5 {
            ed.move_right(true, false);
        }
        assert_eq!(ed.copy().as_deref(), Some("hello"));
        assert_eq!(ed.cut().as_deref(), Some("hello"));
        assert_eq!(ed.text, " مرحب");
        ed.end(false);
        assert!(ed.insert("!\n")); // newline stripped
        assert_eq!(ed.text, " مرحب!");

        // Select all + collapse right/left + Ctrl+Delete + Delete
        ed.select_all();
        ed.move_left(false, false);
        assert_eq!(ed.cursor, 0);
        assert_eq!(ed.selection(), None);
        ed.move_right(false, true); // skips leading space to end of " مرحب!"? Let's verify exact word step
        assert_eq!(ed.cursor, 1);
        assert!(ed.delete(true));
        assert_eq!(ed.text, " ");
        ed.select_all();
        assert!(ed.delete(false));
        assert_eq!(ed.text, "");
    }

    #[test]
    fn keysym_lookup_and_char_conversion() {
        // Group 0: 'a'/'A', Group 1 (Arabic): 'ش'/'ِ', AltGr (cols 4,5): 'æ'/'Æ'
        let row = [b'a' as u32, b'A' as u32, 0x05d4, 0x05f0, 0x00e6, 0x00c6];
        let altgr = 0x0080u16; // Mod5

        assert_eq!(keysym_to_char(lookup_keysym(&row, 0, altgr)), Some('a'));
        assert_eq!(keysym_to_char(lookup_keysym(&row, 0x0001, altgr)), Some('A')); // Shift
        assert_eq!(keysym_to_char(lookup_keysym(&row, 0x0002, altgr)), Some('A')); // Caps Lock
        assert_eq!(keysym_to_char(lookup_keysym(&row, 0x0003, altgr)), Some('a')); // Shift + Caps Lock
        assert_eq!(keysym_to_char(lookup_keysym(&row, altgr, altgr)), Some('æ')); // AltGr
        assert_eq!(keysym_to_char(lookup_keysym(&row, altgr | 0x0001, altgr)), Some('Æ')); // AltGr + Shift
        // Group 1 (state bit 13 = 1 << 13 = 0x2000) -> Arabic 'ش' (0x05d4 + 0x60 = U+0634)
        assert_eq!(keysym_to_char(lookup_keysym(&row, 1 << 13, altgr)), Some('ش'));

        // Cyrillic Caps Lock
        let cyr_row = [0x06c1, 0x06e1];
        assert_eq!(keysym_to_char(lookup_keysym(&cyr_row, 0x0002, altgr)), Some('А'));
        assert_eq!(keysym_to_char(lookup_keysym(&cyr_row, 0x0003, altgr)), Some('а'));

        // Digit row: Caps Lock must NOT shift '1' to '!'
        let digit_row = [b'1' as u32, b'!' as u32];
        assert_eq!(keysym_to_char(lookup_keysym(&digit_row, 0x0002, altgr)), Some('1'));
        assert_eq!(keysym_to_char(lookup_keysym(&digit_row, 0x0003, altgr)), Some('!'));

        // Direct Unicode, Euro, Cyrillic, Greek, Keypad
        assert_eq!(keysym_to_char(0x0100_0000 + '🙂' as u32), Some('🙂'));
        assert_eq!(keysym_to_char(0x20ac), Some('€'));
        assert_eq!(keysym_to_char(0x06c1), Some('а'));
        assert_eq!(keysym_to_char(0x07e1), Some('α'));
        assert_eq!(keysym_to_char(0xffb7), Some('7'));
    }
}
