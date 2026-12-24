//! Vesper's own windows on Windows 10 (1809+) and 11: layered overlays, type bar, tray, menu, shortcut and Esc hook.
use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::{s, w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
    RECT, SIZE, WPARAM, CloseHandle,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    ClientToScreen, CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreateRectRgn, CreateSolidBrush, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX,
    DT_RIGHT, DT_RTLREADING, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    FillRect, GetDC, GetTextMetricsW, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect,
    OUT_DEFAULT_PRECIS, ReleaseDC, SelectObject, SetBkColor, SetBkMode, SetTextColor, SetWindowRgn,
    TEXTMETRICW, TRANSPARENT, AC_SRC_ALPHA, AC_SRC_OVER,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, GetKeyState, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_MOUSE,
    MOD_NOREPEAT, MOUSE_EVENT_FLAGS, MOUSEINPUT, RegisterHotKey, ReleaseCapture, SendInput,
    SetCapture, SetFocus, UnregisterHotKey, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN,
    VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_HREDRAW, CS_VREDRAW, CallNextHookEx, CreateIconIndirect, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
    EN_CHANGE, ES_AUTOHSCROLL, ES_LEFT, EVENT_SYSTEM_FOREGROUND, FindWindowExW, FindWindowW, GWL_EXSTYLE,
    GWLP_USERDATA, GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowDisplayAffinity, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HC_ACTION, HHOOK, HICON, HMENU,
    HTCLIENT, HWND_TOPMOST, HideCaret, ICONINFO, IDC_ARROW, IsIconic, IsWindow, IsWindowVisible, KBDLLHOOKSTRUCT,
    KillTimer, LoadCursorW, MA_NOACTIVATE, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_NOREMOVE, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassExW,
    RegisterWindowMessageW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
    SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW,
    SetCursor, SetForegroundWindow, SetPropW, SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, SetWindowsHookExW, ShowCaret, ShowWindow, TPM_LEFTALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_TOPALIGN, TrackPopupMenu, TranslateMessage, ULW_ALPHA,
    UPDATELAYEREDWINDOWINFO, UnhookWindowsHookEx, UpdateLayeredWindowIndirect, WA_INACTIVE,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_COMMAND,
    WM_CONTEXTMENU, WM_CTLCOLOREDIT, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND, WM_HOTKEY,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_NULL, WM_PAINT, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN,
    WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_RIGHT,
    WS_EX_RTLREADING, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_OVERLAPPED, WS_POPUP,
    WS_VISIBLE, WINDOW_EX_STYLE, WINDOW_STYLE,
};

const VESPER_MARK: usize = 0x5653_5052;
const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_CALLED: u32 = WM_APP + 2;
const WM_APP_LISTEN: u32 = WM_APP + 3;
const WM_APP_WAKE: u32 = WM_APP + 4;
const WM_APP_ESC: u32 = WM_APP + 5;
const WM_APP_BAR_LOST: u32 = WM_APP + 6;

const TIMER_HOTKEY: usize = 1;
const TIMER_RECLAIM: usize = 2;
const HOTKEY_ID: i32 = 1;
const TRAY_ID: u32 = 1;
const EDIT_SUBCLASS_ID: usize = 1;

const RECLAIM_AFTER: Duration = Duration::from_secs(10);
const FRAME_BUDGET: Duration = Duration::from_millis(16);

const HOST_CLASS: PCWSTR = w!("VesperHostWindow");
const LAYER_CLASS: PCWSTR = w!("VesperLayerWindow");
const BAR_CLASS: PCWSTR = w!("VesperBarWindow");
const INSTANCE_MUTEX: PCWSTR = w!("Local\\VesperOneInstance");

const MOD_BIT_ALT: u32 = 0x0001;
const MOD_BIT_CTRL: u32 = 0x0002;
const MOD_BIT_SHIFT: u32 = 0x0004;
const MOD_BIT_WIN: u32 = 0x0008;

const BAR_BG: COLORREF = rgb(30, 26, 44);
const BAR_FG: COLORREF = rgb(255, 255, 255);
const BAR_HINT: COLORREF = rgb(150, 150, 165);

static ESC_HOST: AtomicIsize = AtomicIsize::new(0);

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[derive(Default)]
struct UiBridge {
    events: VecDeque<Event>,
    pending_wake: Option<Arc<AtomicBool>>,
    taskbar_created: u32,
    tray_readd: bool,
    tray_menu: bool,
    hotkey_held: bool,
    hotkey_poll: bool,
    reclaim_tick: bool,
    raise_layers: bool,
    capturing_layer: Option<usize>,
    esc_watching: bool,
    bar_open: bool,
    bar_opening: bool,
    bar_suppress_change: bool,
    bar_rtl: bool,
    bar_edit: HWND,
    bar_font: HFONT,
    bar_bg_brush: HBRUSH,
    bar_hint: Vec<u16>,
    bar_hint_rtl: bool,
    // Some(true) = Esc (hide & restore previous focus), Some(false) = lost focus (hide only)
    bar_close_requested: Option<bool>,
    // when it was opened and which window was in front, until it has taken the keyboard back
    bar_new: Option<(Instant, isize)>,
}

impl UiBridge {
    fn lose_bar(&mut self) {
        if self.bar_open {
            self.bar_open = false;
            self.bar_close_requested = Some(false);
            self.push_event(Event::BarClosed);
        }
    }
    fn push_event(&mut self, e: Event) {
        if e == Event::Displays && self.events.back() == Some(&Event::Displays) {
            return;
        }
        self.events.push_back(e);
    }
}

thread_local! {
    static BRIDGE: RefCell<UiBridge> = RefCell::new(UiBridge::default());
}

struct WakerInner {
    hwnd: AtomicIsize,
    pending: Arc<AtomicBool>,
}

#[derive(Clone)]
pub struct Waker(Arc<WakerInner>);

impl Waker {
    /// Event::Woken follows soon, once for several calls.
    pub fn wake(&self) {
        if !self.0.pending.swap(true, Ordering::AcqRel) {
            let raw = self.0.hwnd.load(Ordering::Acquire);
            if raw != 0 {
                let _ = unsafe {
                    PostMessageW(Some(HWND(raw as *mut c_void)), WM_APP_WAKE, WPARAM(0), LPARAM(0))
                };
            }
        }
    }
}

struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: u32,
    h: u32,
}

impl Dib {
    unsafe fn new(w: u32, h: u32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(bmp.into());
                let _ = DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp.into());
            Some(Self { dc, bmp, old, bits: bits.cast(), w, h })
        }
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        let len = (self.w as usize) * (self.h as usize) * 4;
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct LayerState {
    clicks: bool,
    let_through: bool,
    hwnd: Option<HWND>,
    dib: Option<Dib>,
    x: i32,
    y: i32,
    visible: bool,
    pushed_once: bool,
    hidden_at: Option<Instant>,
}

pub struct Windows {
    inst: HINSTANCE,
    host: HWND,
    waker: Waker,
    can_exclude: bool,
    in_recordings: bool,
    layers: Vec<LayerState>,
    reclaim_timer_on: bool,
    hotkey: Option<(u32, u32)>,
    esc_hook: Option<HHOOK>,
    fg_hook: Option<HWINEVENTHOOK>,
    bar_hwnd: Option<HWND>,
    bar_edit: Option<HWND>,
    bar_font: Option<HFONT>,
    bar_font_scale: f64,
    bar_bg_brush: Option<HBRUSH>,
    bar_prev_hwnd: Option<HWND>,
    bar_plate: Option<Layer>,
    bar_open: bool,
    menu_open: bool,
    tray_icon: Option<HICON>,
    tray_tip: String,
    tray_items: Vec<MenuItem>,
    tray_added: bool,
    quitting: bool,
}

impl Drop for Windows {
    fn drop(&mut self) {
        self.waker.0.hwnd.store(0, Ordering::Release);
        self.watch_escape(false);
        self.remove_tray();
        unsafe {
            if let Some(hook) = self.fg_hook.take() {
                let _ = UnhookWinEvent(hook);
            }
            if self.hotkey.take().is_some() {
                let _ = UnregisterHotKey(Some(self.host), HOTKEY_ID);
                let _ = KillTimer(Some(self.host), TIMER_HOTKEY);
            }
            if self.reclaim_timer_on {
                let _ = KillTimer(Some(self.host), TIMER_RECLAIM);
                self.reclaim_timer_on = false;
            }
            if let Some(h) = self.bar_hwnd.take() {
                let _ = DestroyWindow(h);
            }
            self.bar_edit = None;
            if let Some(f) = self.bar_font.take() {
                let _ = DeleteObject(f.into());
            }
            if let Some(b) = self.bar_bg_brush.take() {
                let _ = DeleteObject(b.into());
            }
            for layer in &mut self.layers {
                layer.dib = None;
                if let Some(h) = layer.hwnd.take() {
                    let _ = DestroyWindow(h);
                }
            }
            if !self.host.is_invalid() {
                let _ = DestroyWindow(self.host);
            }
        }
        BRIDGE.with(|b| *b.borrow_mut() = UiBridge::default());
    }
}

/// Runs until quit(). `make` is called once when everything is ready. A second copy of Vesper only wakes the first one
/// (Event::Called; with `listen` = started as "vesper listen": Event::Shortcut down and up) and returns at once.
pub fn run(listen: bool, make: impl FnOnce(&mut Windows) -> Box<dyn App>) -> Result<(), String> {
    let mutex = unsafe { CreateMutexW(None, false, INSTANCE_MUTEX) }
        .map_err(|e| format!("could not create instance lock: {e}"))?;
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already {
        unsafe {
            if let Ok(existing) = FindWindowW(HOST_CLASS, None)
                && !existing.is_invalid()
            {
                let msg = if listen { WM_APP_LISTEN } else { WM_APP_CALLED };
                let _ = PostMessageW(Some(existing), msg, WPARAM(0), LPARAM(0));
            }
            let _ = CloseHandle(mutex);
        }
        return Ok(());
    }
    struct MutexGuard(HANDLE);
    impl Drop for MutexGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let _mutex_guard = MutexGuard(mutex);

    // Must be enabled before the first window so all coordinates are physical desktop pixels.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let mut w = Windows::new()?;
    let mut app = make(&mut w);
    let mut animating = app.frame(Instant::now(), &mut w);

    while !w.quitting {
        let mut got_event = false;

        if !animating && !has_queued_events() {
            // Sleep in the kernel with zero CPU while nothing is animating.
            let mut msg = MSG::default();
            let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if ret.0 <= 0 {
                break;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    w.quitting = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if w.quitting {
            break;
        }

        w.process_bridge_actions();
        while let Some(ev) = pop_event() {
            got_event = true;
            app.event(ev, &mut w);
            w.process_bridge_actions();
            if w.quitting {
                break;
            }
        }

        if w.quitting {
            break;
        }

        if got_event || animating {
            let started = Instant::now();
            animating = app.frame(started, &mut w);
            w.process_bridge_actions();
            if w.quitting {
                break;
            }
            if animating && !has_pending_work() {
                pace_frame(started);
            }
        }
    }

    Ok(())
}

impl Windows {
    fn new() -> Result<Self, String> {
        let inst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?
            .into();

        unsafe {
            register_class(inst, HOST_CLASS, host_wndproc);
            register_class(inst, LAYER_CLASS, layer_wndproc);
            register_class(inst, BAR_CLASS, bar_wndproc);
        }

        // Top-level hidden window (not HWND_MESSAGE) so it receives broadcast WM_DISPLAYCHANGE,
        // TaskbarCreated, and can be located via FindWindowW by a second instance.
        let host = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                HOST_CLASS,
                w!(""),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(inst),
                None,
            )
        }
        .map_err(|e| format!("could not create host window: {e}"))?;

        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let pending = Arc::new(AtomicBool::new(false));
        let waker = Waker(Arc::new(WakerInner {
            hwnd: AtomicIsize::new(host.0 as isize),
            pending: pending.clone(),
        }));

        BRIDGE.with(|b| {
            let mut br = b.borrow_mut();
            *br = UiBridge::default();
            br.pending_wake = Some(pending);
            br.taskbar_created = taskbar_created;
        });

        let (major, build) = windows_version();
        let can_exclude = supports_exclude_from_capture(major, build);

        let fg_hook = unsafe {
            let h = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            (!h.is_invalid()).then_some(h)
        };

        Ok(Self {
            inst,
            host,
            waker,
            can_exclude,
            in_recordings: false,
            layers: Vec::new(),
            reclaim_timer_on: false,
            hotkey: None,
            esc_hook: None,
            fg_hook,
            bar_hwnd: None,
            bar_edit: None,
            bar_font: None,
            bar_font_scale: 0.0,
            bar_bg_brush: None,
            bar_prev_hwnd: None,
            bar_plate: None,
            bar_open: false,
            menu_open: false,
            tray_icon: None,
            tray_tip: String::new(),
            tray_items: Vec::new(),
            tray_added: false,
            quitting: false,
        })
    }

    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// Hidden until the first show(). `clicks` false: the mouse goes through to the window below.
    pub fn layer(&mut self, clicks: bool) -> Layer {
        let id = self.layers.len();
        self.layers.push(LayerState {
            clicks,
            let_through: !clicks,
            hwnd: None,
            dib: None,
            x: 0,
            y: 0,
            visible: false,
            pushed_once: false,
            hidden_at: None,
        });
        Layer(id)
    }

    /// Shows the picture (premultiplied RGBA) with its top left corner at x,y. `changed` (x, y, w, h): only this part differs
    /// from the last picture of this layer; None: everything.
    pub fn show(&mut self, l: Layer, x: i32, y: i32, picture: &Pixmap, changed: Option<(u32, u32, u32, u32)>) {
        if l.0 >= self.layers.len() {
            return;
        }
        let (w, h) = (picture.width(), picture.height());
        if w == 0 || h == 0 {
            self.hide(l);
            return;
        }

        let Some(hwnd) = self.ensure_layer_hwnd(l.0) else {
            return;
        };

        let can_exclude = self.can_exclude;
        let in_rec = self.in_recordings;
        let layer = &mut self.layers[l.0];
        let same_dib = layer.dib.as_ref().is_some_and(|d| d.w == w && d.h == h);
        let full_push = !same_dib || !layer.pushed_once;

        if !same_dib {
            layer.dib = unsafe { Dib::new(w, h) };
            layer.pushed_once = false;
        }
        let Some(dib) = layer.dib.as_mut() else {
            return;
        };

        let dirty = if full_push {
            Some((0, 0, w, h))
        } else {
            clip_rect(changed, w, h)
        };

        if let Some(d) = dirty {
            rgba_to_bgra_rect(picture.data(), dib.pixels_mut(), w, d);
            let pos = POINT { x, y };
            let size = SIZE { cx: w as i32, cy: h as i32 };
            let src = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let dirty_rect = RECT {
                left: d.0 as i32,
                top: d.1 as i32,
                right: (d.0 + d.2) as i32,
                bottom: (d.1 + d.3) as i32,
            };
            let info = UPDATELAYEREDWINDOWINFO {
                cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                hdcDst: HDC::default(),
                pptDst: &pos,
                psize: &size,
                hdcSrc: dib.dc,
                pptSrc: &src,
                crKey: COLORREF(0),
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: if full_push { std::ptr::null() } else { &dirty_rect },
            };
            let _ = unsafe { UpdateLayeredWindowIndirect(hwnd, &info) };
            layer.pushed_once = true;
            layer.x = x;
            layer.y = y;
        } else if layer.x != x || layer.y != y {
            layer.x = x;
            layer.y = y;
            let _ = unsafe {
                SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)
            };
        }

        layer.hidden_at = None;
        if !layer.visible {
            unsafe {
                // NonRudeHWND is cleared when a window is hidden; always set it before showing.
                let _ = SetPropW(hwnd, w!("NonRudeHWND"), Some(HANDLE(1 as *mut c_void)));
                if can_exclude {
                    let aff = if in_rec { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
                    let _ = SetWindowDisplayAffinity(hwnd, aff);
                }
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            layer.visible = true;
        }
    }

    /// Moves it without painting.
    pub fn place(&mut self, l: Layer, x: i32, y: i32) {
        let Some(layer) = self.layers.get_mut(l.0) else {
            return;
        };
        layer.x = x;
        layer.y = y;
        if let Some(hwnd) = layer.hwnd {
            let _ = unsafe {
                SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)
            };
        }
    }

    /// Above all other layers.
    pub fn raise(&mut self, l: Layer) {
        if let Some(hwnd) = self.layers.get(l.0).filter(|l| l.visible).and_then(|l| l.hwnd) {
            let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }

    pub fn hide(&mut self, l: Layer) {
        let Some(layer) = self.layers.get_mut(l.0) else {
            return;
        };
        if let Some(hwnd) = layer.hwnd {
            unsafe {
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        BRIDGE.with(|b| {
            let mut br = b.borrow_mut();
            if br.capturing_layer == Some(l.0) {
                br.capturing_layer = None;
            }
        });
        layer.visible = false;
        if layer.dib.is_some() {
            layer.hidden_at = Some(Instant::now());
            if !self.reclaim_timer_on {
                unsafe {
                    let _ = SetTimer(
                        Some(self.host),
                        TIMER_RECLAIM,
                        RECLAIM_AFTER.as_millis() as u32,
                        None,
                    );
                }
                self.reclaim_timer_on = true;
            }
        }
    }

    /// Lets the mouse through a layer that takes clicks, or not any more.
    pub fn let_through(&mut self, l: Layer, on: bool) {
        let Some(layer) = self.layers.get_mut(l.0) else {
            return;
        };
        let through = if layer.clicks { on } else { true };
        if layer.let_through == through {
            return;
        }
        layer.let_through = through;
        if let Some(hwnd) = layer.hwnd {
            unsafe {
                let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                if through {
                    ex |= WS_EX_TRANSPARENT.0;
                } else {
                    ex &= !WS_EX_TRANSPARENT.0;
                }
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    /// The box to type in, empty, with the keyboard in it: a dark rounded box, white text of 18 points, `hint` in grey while it
    /// is empty, right to left when the text is Arabic; copy, paste, select all and moving the cursor work as everywhere.
    pub fn open_bar(&mut self, x: i32, y: i32, w: u32, h: u32, scale: f64, hint: &str) {
        let scale = if scale.is_finite() && scale > 0.25 { scale } else { 1.0 };
        let w = w.max(40) as i32;
        let h = h.max(24) as i32;

        // it presses Esc, and the watch over that key waits for this very thread
        let watched = self.esc_hook.is_some();
        self.watch_escape(false);
        crate::os::leave_panel();
        self.watch_escape(watched);
        if !self.bar_open {
            let fg = unsafe { GetForegroundWindow() };
            if !fg.is_invalid() && !is_own_window(fg) {
                self.bar_prev_hwnd = Some(fg);
            } else {
                self.bar_prev_hwnd = None;
            }
        }

        let Some((bar, edit)) = self.ensure_bar_windows() else {
            return;
        };

        self.ensure_bar_font(scale, edit);

        let pad_x = (18.0 * scale).round() as i32;
        let text_h = self.bar_text_height(edit).clamp(16, (h - 4).max(16));
        let edit_y = ((h - text_h) / 2).max(2);
        let edit_w = (w - pad_x * 2).max(16);

        let hint_u16: Vec<u16> = hint.encode_utf16().collect();
        let hint_rtl = starts_with_arabic(hint);

        BRIDGE.with(|b| {
            let mut br = b.borrow_mut();
            br.bar_suppress_change = true;
            br.bar_opening = true;
            br.bar_open = true;
            br.bar_rtl = false;
            br.bar_hint = hint_u16;
            br.bar_hint_rtl = hint_rtl;
            br.bar_close_requested = None;
        });

        let radius = (h as f64 / 2.0).min(24.0 * scale);
        let plate = match self.bar_plate {
            Some(l) => l,
            None => self.layer(false),
        };
        self.bar_plate = Some(plate);
        self.show(plate, x, y, &crate::paint::plate(w as u32, h as u32, radius as f32, [30, 26, 44]), Some((0, 0, w as u32, h as u32)));

        unsafe {
            set_edit_rtl(edit, false);
            let _ = SetWindowTextW(edit, w!(""));

            // only the straight middle of the box: the edge of a region is jagged, so the round shape is a picture behind it
            let rgn = CreateRectRgn(pad_x, 1, w - pad_x, h - 1);
            if !rgn.is_invalid() && SetWindowRgn(bar, Some(rgn), true) == 0 {
                let _ = DeleteObject(rgn.into());
            }

            let _ = SetWindowPos(
                edit,
                None,
                pad_x,
                edit_y,
                edit_w,
                text_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );

            if self.can_exclude {
                let aff = if self.in_recordings { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
                let _ = SetWindowDisplayAffinity(bar, aff);
            }

            // Empty mouse event lets SetForegroundWindow succeed when opened from voice or hotkey.
            nudge_foreground_lock();
            let _ = SetWindowPos(bar, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW);
            let _ = ShowWindow(bar, SW_SHOW);
            let _ = SetForegroundWindow(bar);
            let _ = SetFocus(Some(edit));
            let _ = InvalidateRect(Some(bar), None, true);
            let _ = InvalidateRect(Some(edit), None, true);
        }

        self.bar_open = true;
        owner_switches(); // from here on
        BRIDGE.with(|b| {
            let mut br = b.borrow_mut();
            br.bar_new = Some((Instant::now(), self.bar_prev_hwnd.map_or(0, |h| h.0 as isize)));
            br.bar_suppress_change = false;
            br.bar_opening = false;
        });
    }

    /// Gives the keyboard back to the window that had it.
    pub fn close_bar(&mut self) {
        self.hide_bar(true);
    }

    /// Ends with Event::Menu, or with nothing when the user clicks elsewhere.
    pub fn open_menu(&mut self, items: &[MenuItem], x: i32, y: i32) {
        if items.is_empty() {
            return;
        }
        let Ok(root) = (unsafe { build_menu(items) }) else {
            return;
        };
        self.menu_open = true;
        let cmd = unsafe {
            let _ = SetForegroundWindow(self.host);
            let c = TrackPopupMenu(
                root,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | TPM_TOPALIGN,
                x,
                y,
                Some(0),
                self.host,
                None,
            );
            // Required by TrackPopupMenu so a click outside properly dismisses subsequent menus.
            let _ = PostMessageW(Some(self.host), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(root);
            c.0 as u32
        };
        self.menu_open = false;
        if cmd != 0 {
            BRIDGE.with(|b| b.borrow_mut().push_event(Event::Menu(cmd)));
        }
    }

    /// The icon next to the clock, where the system has such a place; a click on it opens this menu.
    pub fn tray(&mut self, icon: &Pixmap, tip: &str, items: &[MenuItem]) {
        self.tray_tip = tip.to_owned();
        self.tray_items = items.to_vec();
        if let Some(new_icon) = unsafe { pixmap_to_icon(icon) } {
            if let Some(old) = self.tray_icon.replace(new_icon) {
                unsafe {
                    let _ = DestroyIcon(old);
                }
            }
        }
        self.apply_tray(self.tray_added);
    }

    /// "ctrl+alt+space". The error says that another program has it.
    pub fn shortcut(&mut self, keys: &str) -> Result<(), String> {
        let (mods, vk) = parse_shortcut(keys)?;
        let prev = self.hotkey.take();
        if prev.is_some() {
            unsafe {
                let _ = UnregisterHotKey(Some(self.host), HOTKEY_ID);
                let _ = KillTimer(Some(self.host), TIMER_HOTKEY);
            }
            BRIDGE.with(|b| b.borrow_mut().hotkey_held = false);
        }
        let flags = HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT;
        if unsafe { RegisterHotKey(Some(self.host), HOTKEY_ID, flags, vk) }.is_err() {
            if let Some((pm, pv)) = prev {
                if unsafe {
                    RegisterHotKey(Some(self.host), HOTKEY_ID, HOT_KEY_MODIFIERS(pm) | MOD_NOREPEAT, pv)
                }
                .is_ok()
                {
                    self.hotkey = Some((pm, pv));
                }
            }
            return Err(format!("Shortcut \"{keys}\" is already used by another program."));
        }
        self.hotkey = Some((mods, vk));
        Ok(())
    }

    pub fn watch_escape(&mut self, on: bool) {
        BRIDGE.with(|b| b.borrow_mut().esc_watching = on);
        if on {
            if self.esc_hook.is_none() {
                ESC_HOST.store(self.host.0 as isize, Ordering::Release);
                if let Ok(hook) = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(esc_hook_proc), Some(self.inst), 0)
                } {
                    self.esc_hook = Some(hook);
                }
            }
        } else {
            ESC_HOST.store(0, Ordering::Release);
            if let Some(hook) = self.esc_hook.take() {
                unsafe {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
        }
    }

    /// Whether screen recordings and shared screens show Vesper's layers. Its own screenshots never do.
    pub fn in_recordings(&mut self, on: bool) {
        self.in_recordings = on;
        if !self.can_exclude {
            return;
        }
        let aff = if on { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
        unsafe {
            for layer in &self.layers {
                if let Some(hwnd) = layer.hwnd {
                    let _ = SetWindowDisplayAffinity(hwnd, aff);
                }
            }
            if let Some(bar) = self.bar_hwnd {
                let _ = SetWindowDisplayAffinity(bar, aff);
            }
        }
    }

    pub fn quit(&mut self) {
        self.quitting = true;
        self.remove_tray();
        unsafe {
            PostQuitMessage(0);
        }
    }

    fn ensure_layer_hwnd(&mut self, idx: usize) -> Option<HWND> {
        if let Some(h) = self.layers[idx].hwnd {
            return Some(h);
        }
        let through = self.layers[idx].let_through;
        let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        if through {
            ex |= WS_EX_TRANSPARENT;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                LAYER_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(self.inst),
                None,
            )
        }
        .ok()?;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, idx as isize);
            if self.can_exclude {
                let aff = if self.in_recordings { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
                let _ = SetWindowDisplayAffinity(hwnd, aff);
            }
        }
        self.layers[idx].hwnd = Some(hwnd);
        Some(hwnd)
    }

    fn ensure_bar_windows(&mut self) -> Option<(HWND, HWND)> {
        if let (Some(b), Some(e)) = (self.bar_hwnd, self.bar_edit) {
            return Some((b, e));
        }
        let brush = unsafe { CreateSolidBrush(BAR_BG) };
        let bar = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                BAR_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                460,
                48,
                None,
                None,
                Some(self.inst),
                None,
            )
        }
        .ok()?;
        let edit_style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | ES_LEFT as u32 | ES_AUTOHSCROLL as u32);
        let edit = match unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                edit_style,
                18,
                8,
                424,
                32,
                Some(bar),
                None,
                Some(self.inst),
                None,
            )
        } {
            Ok(e) => e,
            Err(_) => {
                unsafe {
                    let _ = DestroyWindow(bar);
                    let _ = DeleteObject(brush.into());
                }
                return None;
            }
        };
        unsafe {
            let _ = SetWindowSubclass(edit, Some(edit_subclass_proc), EDIT_SUBCLASS_ID, 0);
        }
        self.bar_hwnd = Some(bar);
        self.bar_edit = Some(edit);
        self.bar_bg_brush = Some(brush);
        BRIDGE.with(|b| {
            let mut br = b.borrow_mut();
            br.bar_edit = edit;
            br.bar_bg_brush = brush;
        });
        Some((bar, edit))
    }

    fn ensure_bar_font(&mut self, scale: f64, edit: HWND) {
        if self.bar_font.is_some() && (self.bar_font_scale - scale).abs() < 0.01 {
            return;
        }
        let px = ((18.0 * scale).round() as i32).max(8);
        let font = unsafe {
            CreateFontW(
                -px,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            )
        };
        if font.is_invalid() {
            return;
        }
        unsafe {
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
        if let Some(old) = self.bar_font.replace(font) {
            unsafe {
                let _ = DeleteObject(old.into());
            }
        }
        self.bar_font_scale = scale;
        BRIDGE.with(|b| b.borrow_mut().bar_font = font);
    }

    fn bar_text_height(&self, edit: HWND) -> i32 {
        unsafe {
            let hdc = GetDC(Some(edit));
            if hdc.is_invalid() {
                return 28;
            }
            let old = self.bar_font.map(|f| SelectObject(hdc, f.into()));
            let mut tm = TEXTMETRICW::default();
            let ok = GetTextMetricsW(hdc, &mut tm).as_bool();
            if let Some(o) = old {
                let _ = SelectObject(hdc, o);
            }
            ReleaseDC(Some(edit), hdc);
            if ok { tm.tmHeight + 4 } else { 28 }
        }
    }

    fn hide_bar(&mut self, restore_focus: bool) {
        if !self.bar_open {
            return;
        }
        self.bar_open = false;
        BRIDGE.with(|b| {
            let mut br = b.borrow_mut();
            br.bar_open = false;
            br.bar_close_requested = None;
        });
        if let Some(plate) = self.bar_plate {
            self.hide(plate);
        }
        if let Some(bar) = self.bar_hwnd {
            unsafe {
                let _ = ShowWindow(bar, SW_HIDE);
            }
        }
        let prev = self.bar_prev_hwnd.take();
        if restore_focus
            && let Some(p) = prev
            && unsafe { IsWindow(Some(p)).as_bool() }
        {
            unsafe {
                if IsIconic(p).as_bool() {
                    let _ = ShowWindow(p, SW_RESTORE);
                }
                let _ = SetForegroundWindow(p);
            }
        }
    }

    fn apply_tray(&mut self, modify: bool) {
        let Some(icon) = self.tray_icon else {
            return;
        };
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.host,
            uID: TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: icon,
            ..Default::default()
        };
        for (dst, src) in nid.szTip.iter_mut().take(127).zip(self.tray_tip.encode_utf16()) {
            *dst = src;
        }
        let ok = unsafe {
            if modify {
                Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool()
                    || Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
            } else {
                Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
            }
        };
        if ok {
            self.tray_added = true;
        }
    }

    fn remove_tray(&mut self) {
        if self.tray_added {
            let nid = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.host,
                uID: TRAY_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.tray_added = false;
        }
        if let Some(icon) = self.tray_icon.take() {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }

    fn raise_all(&self) {
        if self.menu_open {
            return;
        }
        unsafe {
            // Raise click-through overlays first, then clickable layers, then bar so controls stay on top.
            for clicks in [false, true] {
                for layer in &self.layers {
                    if layer.visible && layer.clicks == clicks
                        && let Some(hwnd) = layer.hwnd
                    {
                        let _ = SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            if self.bar_open
                && let Some(bar) = self.bar_hwnd
            {
                let _ = SetWindowPos(
                    bar,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn reclaim_hidden_bitmaps(&mut self) {
        let mut any_left = false;
        for layer in &mut self.layers {
            if !layer.visible && layer.dib.is_some() {
                if layer.hidden_at.is_some_and(|t| t.elapsed() >= RECLAIM_AFTER) {
                    layer.dib = None;
                    layer.pushed_once = false;
                    layer.hidden_at = None;
                } else {
                    any_left = true;
                }
            }
        }
        if !any_left && self.reclaim_timer_on {
            unsafe {
                let _ = KillTimer(Some(self.host), TIMER_RECLAIM);
            }
            self.reclaim_timer_on = false;
        }
    }

    fn poll_hotkey_release(&mut self) {
        let Some((mods, vk)) = self.hotkey else {
            unsafe {
                let _ = KillTimer(Some(self.host), TIMER_HOTKEY);
            }
            BRIDGE.with(|b| b.borrow_mut().hotkey_held = false);
            return;
        };
        if !unsafe { is_shortcut_down(mods, vk) } {
            unsafe {
                let _ = KillTimer(Some(self.host), TIMER_HOTKEY);
            }
            BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if br.hotkey_held {
                    br.hotkey_held = false;
                    br.push_event(Event::Shortcut { down: false, at: Instant::now() });
                }
            });
        }
    }

    fn process_bridge_actions(&mut self) {
        let (readd, tray_menu, hk_poll, reclaim, raise, bar_close) = BRIDGE.with(|b| {
            let mut br = b.borrow_mut();
            let r = (
                std::mem::take(&mut br.tray_readd),
                std::mem::take(&mut br.tray_menu),
                std::mem::take(&mut br.hotkey_poll),
                std::mem::take(&mut br.reclaim_tick),
                std::mem::take(&mut br.raise_layers),
                br.bar_close_requested.take(),
            );
            r
        });

        if let Some(restore) = bar_close {
            self.hide_bar(restore);
        }
        if hk_poll {
            self.poll_hotkey_release();
        }
        if reclaim {
            self.reclaim_hidden_bitmaps();
        }
        if readd && self.tray_added {
            self.apply_tray(false);
        }
        if raise {
            self.raise_all();
        }
        if tray_menu && !self.tray_items.is_empty() {
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let items = self.tray_items.clone();
                self.open_menu(&items, pt.x, pt.y);
            }
        }
    }
}

const WM_SETFONT: u32 = 0x0030;

fn pop_event() -> Option<Event> {
    BRIDGE.with(|b| b.borrow_mut().events.pop_front())
}

fn has_queued_events() -> bool {
    BRIDGE.with(|b| !b.borrow().events.is_empty())
}

fn has_pending_work() -> bool {
    if has_queued_events() {
        return true;
    }
    let mut msg = MSG::default();
    unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE).as_bool() }
}

fn pace_frame(started: Instant) {
    let flushed = unsafe { DwmFlush().is_ok() };
    let elapsed = started.elapsed();
    if !flushed || elapsed < Duration::from_millis(14) {
        let wait = FRAME_BUDGET.saturating_sub(elapsed).as_millis() as u32;
        if wait > 0 {
            unsafe {
                let _ = MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}

unsafe fn register_class(
    inst: HINSTANCE,
    name: PCWSTR,
    proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
) {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(proc),
        hInstance: inst,
        lpszClassName: name,
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
    }
}

/// Takes Vesper's windows out of the picture while os::screenshot looks, and brings them back. Any thread may call it.
pub fn cover(hidden: bool) {
    // each window, and whether it had to disappear for that
    static COVERED: std::sync::Mutex<Vec<(isize, bool)>> = std::sync::Mutex::new(Vec::new());
    let mut covered = COVERED.lock().unwrap_or_else(|e| e.into_inner());
    let set = |h, how| {
        let _ = unsafe { SetWindowPos(h, None, 0, 0, 0, 0, how | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    };
    if !hidden {
        for (h, gone) in covered.drain(..) {
            let h = HWND(h as *mut _);
            if gone {
                set(h, SWP_SHOWWINDOW);
            } else {
                let _ = unsafe { SetWindowDisplayAffinity(h, WDA_NONE) };
            }
        }
        return;
    }
    let (major, build) = windows_version();
    for window in shown_windows() {
        let (h, mut now) = (HWND(window as *mut _), 0);
        if unsafe { GetWindowDisplayAffinity(h, &mut now) }.is_ok() && now == WDA_EXCLUDEFROMCAPTURE.0 {
            continue;
        }
        // Windows 10 refuses this for see-through windows
        let gone = !supports_exclude_from_capture(major, build) || unsafe { SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) }.is_err();
        if gone {
            // shortcut: a layer hidden by the app in this moment comes back until the next change, Windows 10 only
            set(h, SWP_HIDEWINDOW);
        }
        covered.push((window, gone));
    }
    if !covered.is_empty() {
        // the next picture of the desktop is the first one without them
        unsafe {
            let _ = DwmFlush();
            let _ = DwmFlush();
        }
    }
}

fn shown_windows() -> Vec<isize> {
    let mut found = vec![];
    for class in [LAYER_CLASS, BAR_CLASS] {
        let mut last = None;
        for _ in 0..100 {
            let Ok(h) = (unsafe { FindWindowExW(None, last, class, None) }) else { break };
            if is_own_window(h) && unsafe { IsWindowVisible(h) }.as_bool() {
                found.push(h.0 as isize);
            }
            last = Some(h);
        }
    }
    found
}

fn is_own_window(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid != 0 && pid == GetCurrentProcessId()
    }
}

/// Whether a mouse button, Alt or the Windows key is down or was pressed since the last call: that is how a person goes to
/// another window.
/// "Was pressed" is not to be relied on (a tapped Alt was never told on Windows Server), so the text field listens for the keys too.
fn owner_switches() -> bool {
    [1, 2, 4, 5, 6, VK_MENU.0, VK_LWIN.0, VK_RWIN.0].into_iter().filter(|&k| unsafe { GetAsyncKeyState(k as i32) } != 0).count() > 0
}
unsafe fn nudge_foreground_lock() {
    let inp = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: MOUSE_EVENT_FLAGS(0),
                time: 0,
                dwExtraInfo: VESPER_MARK,
            },
        },
    };
    unsafe {
        let _ = SendInput(&[inp], size_of::<INPUT>() as i32);
    }
}

unsafe fn is_shortcut_down(mods: u32, vk: u32) -> bool {
    let down = |k: i32| unsafe { (GetAsyncKeyState(k) as u16 & 0x8000) != 0 };
    if !down(vk as i32) {
        return false;
    }
    if (mods & MOD_BIT_CTRL) != 0 && !down(VK_CONTROL.0 as i32) {
        return false;
    }
    if (mods & MOD_BIT_ALT) != 0 && !down(VK_MENU.0 as i32) {
        return false;
    }
    if (mods & MOD_BIT_SHIFT) != 0 && !down(VK_SHIFT.0 as i32) {
        return false;
    }
    if (mods & MOD_BIT_WIN) != 0 && !(down(VK_LWIN.0 as i32) || down(VK_RWIN.0 as i32)) {
        return false;
    }
    true
}

unsafe fn set_edit_rtl(edit: HWND, rtl: bool) {
    unsafe {
        let mut ex = GetWindowLongPtrW(edit, GWL_EXSTYLE) as u32;
        if rtl {
            ex |= WS_EX_RTLREADING.0 | WS_EX_RIGHT.0;
        } else {
            ex &= !(WS_EX_RTLREADING.0 | WS_EX_RIGHT.0);
        }
        SetWindowLongPtrW(edit, GWL_EXSTYLE, ex as isize);
        let _ = SetWindowPos(
            edit,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = InvalidateRect(Some(edit), None, true);
    }
}

unsafe fn read_window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let got = GetWindowTextW(hwnd, &mut buf);
        if got <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..got as usize])
    }
}

unsafe fn build_menu(items: &[MenuItem]) -> windows::core::Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        for item in items {
            if item.id == 0 && item.name.is_empty() && item.inside.is_empty() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if !item.inside.is_empty() {
                if let Ok(sub) = build_menu(&item.inside) {
                    let label = HSTRING::from(escape_menu_label(&item.name));
                    let flags = MF_POPUP | MF_STRING | if item.ticked { MF_CHECKED } else { MF_UNCHECKED };
                    if AppendMenuW(menu, flags, sub.0 as usize, &label).is_err() {
                        let _ = DestroyMenu(sub);
                    }
                }
            } else {
                let label = HSTRING::from(escape_menu_label(&item.name));
                let flags = MF_STRING | if item.ticked { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(menu, flags, item.id as usize, &label);
            }
        }
        Ok(menu)
    }
}

unsafe fn pixmap_to_icon(pixmap: &Pixmap) -> Option<HICON> {
    let (w, h) = (pixmap.width(), pixmap.height());
    if w == 0 || h == 0 {
        return None;
    }
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let color_bmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(color_bmp.into());
            return None;
        }
        let dst = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize);
        rgba_premul_to_bgra_straight(pixmap.data(), dst);

        let mask_bmp = CreateBitmap(w as i32, h as i32, 1, 1, None);
        if mask_bmp.is_invalid() {
            let _ = DeleteObject(color_bmp.into());
            return None;
        }
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
        icon
    }
}

/// Reads the true Windows major and build numbers via RtlGetVersion (ignores compatibility shims).
fn windows_version() -> (u32, u32) {
    #[repr(C)]
    struct RtlOsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform_id: u32,
        csd: [u16; 128],
    }
    type RtlGetVersionFn = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;
    unsafe {
        let Ok(ntdll) = GetModuleHandleW(w!("ntdll.dll")) else {
            return (0, 0);
        };
        let Some(proc) = GetProcAddress(ntdll, s!("RtlGetVersion")) else {
            return (0, 0);
        };
        let func: RtlGetVersionFn = std::mem::transmute(proc);
        let mut info = RtlOsVersionInfoW {
            size: size_of::<RtlOsVersionInfoW>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform_id: 0,
            csd: [0; 128],
        };
        if func(&mut info) == 0 {
            (info.major, info.build)
        } else {
            (0, 0)
        }
    }
}

unsafe extern "system" fn host_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_APP_WAKE => {
            BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if let Some(p) = &br.pending_wake {
                    p.store(false, Ordering::Release);
                }
                br.push_event(Event::Woken);
            });
            LRESULT(0)
        }
        WM_APP_CALLED => {
            BRIDGE.with(|b| b.borrow_mut().push_event(Event::Called));
            LRESULT(0)
        }
        WM_APP_LISTEN => {
            let at = Instant::now();
            BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                br.push_event(Event::Shortcut { down: true, at });
                br.push_event(Event::Shortcut { down: false, at });
            });
            LRESULT(0)
        }
        WM_APP_ESC => {
            BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if br.esc_watching {
                    br.push_event(Event::Escape);
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 == HOTKEY_ID as usize => {
            let at = Instant::now();
            let started = BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if !br.hotkey_held {
                    br.hotkey_held = true;
                    br.push_event(Event::Shortcut { down: true, at });
                    true
                } else {
                    false
                }
            });
            if started {
                unsafe {
                    let _ = SetTimer(Some(hwnd), TIMER_HOTKEY, 15, None);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if wparam.0 == TIMER_HOTKEY {
                    br.hotkey_poll = true;
                } else if wparam.0 == TIMER_RECLAIM {
                    br.reclaim_tick = true;
                }
            });
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            BRIDGE.with(|b| b.borrow_mut().push_event(Event::Displays));
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            match ev {
                WM_LBUTTONUP => {
                    BRIDGE.with(|b| b.borrow_mut().push_event(Event::Called));
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    BRIDGE.with(|b| b.borrow_mut().tray_menu = true);
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => {
            let is_taskbar = BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if br.taskbar_created != 0 && msg == br.taskbar_created {
                    br.tray_readd = true;
                    true
                } else {
                    false
                }
            });
            if is_taskbar {
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn lparam_to_screen(hwnd: HWND, lparam: LPARAM) -> (f64, f64) {
    let mut pt = POINT {
        x: (lparam.0 as u16 as i16) as i32,
        y: ((lparam.0 >> 16) as u16 as i16) as i32,
    };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    (pt.x as f64, pt.y as f64)
}

unsafe extern "system" fn layer_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                if let Ok(cur) = unsafe { LoadCursorW(None, IDC_ARROW) } {
                    unsafe {
                        SetCursor(Some(cur));
                    }
                }
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DPICHANGED => {
            BRIDGE.with(|b| b.borrow_mut().push_event(Event::Displays));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let idx = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
            unsafe {
                SetCapture(hwnd);
            }
            let (x, y) = lparam_to_screen(hwnd, lparam);
            BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                br.capturing_layer = Some(idx);
                br.push_event(Event::Mouse { layer: Layer(idx), what: Mouse::Down, x, y });
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let idx = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
            let (x, y) = lparam_to_screen(hwnd, lparam);
            BRIDGE.with(|b| {
                b.borrow_mut()
                    .push_event(Event::Mouse { layer: Layer(idx), what: Mouse::Moved, x, y });
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let idx = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
            unsafe {
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
            }
            let (x, y) = lparam_to_screen(hwnd, lparam);
            BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if br.capturing_layer == Some(idx) {
                    br.capturing_layer = None;
                }
                br.push_event(Event::Mouse { layer: Layer(idx), what: Mouse::Up, x, y });
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let idx = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
            let was_capturing = BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                if br.capturing_layer == Some(idx) {
                    br.capturing_layer = None;
                    true
                } else {
                    false
                }
            });
            if was_capturing {
                let mut pt = POINT::default();
                let _ = unsafe { GetCursorPos(&mut pt) };
                BRIDGE.with(|b| {
                    b.borrow_mut().push_event(Event::Mouse {
                        layer: Layer(idx),
                        what: Mouse::Up,
                        x: pt.x as f64,
                        y: pt.y as f64,
                    });
                });
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let idx = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
            let (x, y) = lparam_to_screen(hwnd, lparam);
            BRIDGE.with(|b| {
                b.borrow_mut()
                    .push_event(Event::Mouse { layer: Layer(idx), what: Mouse::RightDown, x, y });
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn bar_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => {
            let brush = BRIDGE.with(|b| b.borrow().bar_bg_brush);
            if !brush.is_invalid() {
                let hdc = HDC(wparam.0 as *mut c_void);
                let mut rc = RECT::default();
                if unsafe { GetClientRect(hwnd, &mut rc) }.is_ok() {
                    unsafe {
                        let _ = FillRect(hdc, &rc, brush);
                    }
                    return LRESULT(1);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CTLCOLOREDIT => {
            let brush = BRIDGE.with(|b| b.borrow().bar_bg_brush);
            let hdc = HDC(wparam.0 as *mut c_void);
            unsafe {
                SetTextColor(hdc, BAR_FG);
                SetBkColor(hdc, BAR_BG);
            }
            LRESULT(brush.0 as isize)
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == EN_CHANGE {
                let (active, edit, cur_rtl) = BRIDGE.with(|b| {
                    let br = b.borrow();
                    (br.bar_open && !br.bar_suppress_change, br.bar_edit, br.bar_rtl)
                });
                if active && !edit.is_invalid() {
                    let text = unsafe { read_window_text(edit) };
                    let rtl = starts_with_arabic(&text);
                    if rtl != cur_rtl {
                        BRIDGE.with(|b| b.borrow_mut().bar_rtl = rtl);
                        unsafe { set_edit_rtl(edit, rtl) };
                    }
                    if text.is_empty() {
                        unsafe {
                            let _ = InvalidateRect(Some(edit), None, false);
                        }
                    }
                    BRIDGE.with(|b| b.borrow_mut().push_event(Event::Typing(text)));
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) as u32;
            if active == WA_INACTIVE {
                BRIDGE.with(|b| {
                    let mut br = b.borrow_mut();
                    if br.bar_open && !br.bar_opening {
                        if owner_switches() {
                            br.bar_new = None;
                        }
                        // only after this message is it told which window has come; and the loop wakes only for a posted one
                        if unsafe { PostMessageW(Some(hwnd), WM_APP_BAR_LOST, WPARAM(0), LPARAM(0)) }.is_err() {
                            br.lose_bar();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_BAR_LOST => {
            let front = unsafe { GetForegroundWindow() };
            let (open, edit, new) = BRIDGE.with(|b| {
                let mut br = b.borrow_mut();
                (br.bar_open, br.bar_edit, br.bar_new.take().filter(|(at, _)| at.elapsed() < Duration::from_secs(1)))
            });
            if !open || front == hwnd {
                return LRESULT(0);
            }
            // Windows was still closing the start menu and gave the keyboard to the window before; any other one was opened by somebody
            if new.is_some_and(|(_, before)| front.is_invalid() || before == front.0 as isize) {
                unsafe {
                    nudge_foreground_lock();
                    let _ = SetForegroundWindow(hwnd);
                    let _ = SetFocus(Some(edit));
                }
            }
            if unsafe { GetForegroundWindow() } != hwnd {
                BRIDGE.with(|b| b.borrow_mut().lose_bar());
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            BRIDGE.with(|b| b.borrow_mut().push_event(Event::Displays));
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid: usize,
    _refdata: usize,
) -> LRESULT {
    // with Alt or the Windows key he goes to another window; the bar has the keyboard, so it hears them for certain
    if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) && [VK_MENU.0, VK_LWIN.0, VK_RWIN.0].contains(&(wparam.0 as u16)) {
        BRIDGE.with(|b| b.borrow_mut().bar_new = None);
    }
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_RETURN.0 {
                let text = unsafe { read_window_text(hwnd) };
                BRIDGE.with(|b| b.borrow_mut().push_event(Event::Enter(text)));
                return LRESULT(0);
            }
            if vk == VK_ESCAPE.0 {
                BRIDGE.with(|b| {
                    let mut br = b.borrow_mut();
                    if br.bar_open {
                        br.bar_open = false;
                        br.bar_close_requested = Some(true);
                        br.push_event(Event::BarClosed);
                    }
                });
                return LRESULT(0);
            }
            // Single-line EDIT does not handle Ctrl+A by itself.
            if vk == b'A' as u16 {
                let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                let alt = unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                if ctrl && !alt {
                    unsafe {
                        SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    }
                    return LRESULT(0);
                }
            }
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_CHAR => {
            // Suppress system beep on Ctrl+A, Return and Esc.
            if matches!(wparam.0, 0x01 | 0x0D | 0x1B) {
                return LRESULT(0);
            }
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_PAINT => {
            let res = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if unsafe { GetWindowTextLengthW(hwnd) } == 0 {
                let (mut hint, rtl, font) = BRIDGE.with(|b| {
                    let br = b.borrow();
                    (br.bar_hint.clone(), br.bar_hint_rtl, br.bar_font)
                });
                if !hint.is_empty() {
                    unsafe {
                        let _ = HideCaret(Some(hwnd));
                        let hdc = GetDC(Some(hwnd));
                        if !hdc.is_invalid() {
                            let old = (!font.is_invalid()).then(|| SelectObject(hdc, font.into()));
                            SetBkMode(hdc, TRANSPARENT);
                            SetTextColor(hdc, BAR_HINT);
                            let mut rc = RECT::default();
                            if GetClientRect(hwnd, &mut rc).is_ok() {
                                let align = if rtl { DT_RIGHT | DT_RTLREADING } else { DT_LEFT };
                                let _ = DrawTextW(
                                    hdc,
                                    &mut hint,
                                    &mut rc,
                                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | align,
                                );
                            }
                            if let Some(o) = old {
                                let _ = SelectObject(hdc, o);
                            }
                            ReleaseDC(Some(hwnd), hdc);
                        }
                        let _ = ShowCaret(Some(hwnd));
                    }
                }
            }
            res
        }
        WM_NCDESTROY => {
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(edit_subclass_proc), EDIT_SUBCLASS_ID);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
        }
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn esc_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN)
        && lparam.0 != 0
    {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if kb.vkCode == VK_ESCAPE.0 as u32 && kb.dwExtraInfo != VESPER_MARK {
            let h = ESC_HOST.load(Ordering::Acquire);
            if h != 0 {
                let _ = unsafe {
                    PostMessageW(Some(HWND(h as *mut c_void)), WM_APP_ESC, WPARAM(0), LPARAM(0))
                };
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _obj: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if !hwnd.is_invalid() && !is_own_window(hwnd) {
        BRIDGE.with(|b| b.borrow_mut().raise_layers = true);
    }
}

// --- Pure helpers (tested without a desktop) ---

/// Parses a shortcut string such as `"ctrl+alt+space"` into `(MOD_* bitflags, virtual key code)`.
pub(crate) fn parse_shortcut(keys: &str) -> Result<(u32, u32), String> {
    let mut plain: String = keys
        .chars()
        .filter(|c| !matches!(c, ' ' | '_'))
        .flat_map(char::to_lowercase)
        .collect();
    plain = plain.replace("arrow", "");
    if plain.ends_with("++") {
        plain.pop();
        plain.push('=');
    }
    let mut parts: Vec<&str> = plain.split('+').collect();
    let Some(last) = parts.pop() else {
        return Err(format!("Unknown shortcut \"{keys}\"."));
    };
    let Some(vk) = key_name_to_vk(last) else {
        return Err(format!("Unknown key \"{last}\" in shortcut \"{keys}\"."));
    };
    let mut mods = 0u32;
    for m in parts {
        match m {
            "ctrl" | "control" => mods |= MOD_BIT_CTRL,
            "alt" | "option" | "opt" => mods |= MOD_BIT_ALT,
            "shift" => mods |= MOD_BIT_SHIFT,
            "win" | "super" | "meta" | "cmd" | "command" => mods |= MOD_BIT_WIN,
            _ => return Err(format!("Unknown modifier \"{m}\" in shortcut \"{keys}\".")),
        }
    }
    Ok((mods, vk))
}

fn key_name_to_vk(name: &str) -> Option<u32> {
    if name.len() == 1 {
        let b = name.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Some((b - b'a' + 0x41) as u32);
        }
        if b.is_ascii_digit() {
            return Some(b as u32);
        }
    }
    if let Some(rest) = name.strip_prefix('f')
        && let Ok(n) = rest.parse::<u32>()
        && (1..=24).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    Some(match name {
        "space" => 0x20,
        "return" | "enter" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" | "delete" => 0x08,
        "del" | "forwarddelete" => 0x2E,
        "insert" => 0x2D,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "," | "comma" => 0xBC,
        "." | "period" => 0xBE,
        "/" | "slash" => 0xBF,
        ";" => 0xBA,
        "'" => 0xDE,
        "[" => 0xDB,
        "]" => 0xDD,
        "\\" => 0xDC,
        "`" => 0xC0,
        "-" | "minus" => 0xBD,
        "=" | "equal" | "equals" | "plus" => 0xBB,
        _ => return None,
    })
}

/// Clips an optional dirty rectangle `(x, y, w, h)` to a surface of size `(surf_w, surf_h)`.
pub(crate) fn clip_rect(
    changed: Option<(u32, u32, u32, u32)>,
    surf_w: u32,
    surf_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    if surf_w == 0 || surf_h == 0 {
        return None;
    }
    match changed {
        None => Some((0, 0, surf_w, surf_h)),
        Some((cx, cy, cw, ch)) => {
            if cx >= surf_w || cy >= surf_h || cw == 0 || ch == 0 {
                return None;
            }
            let rw = cw.min(surf_w - cx);
            let rh = ch.min(surf_h - cy);
            (rw > 0 && rh > 0).then_some((cx, cy, rw, rh))
        }
    }
}

/// Converts premultiplied RGBA to premultiplied BGRA only within `rect = (rx, ry, rw, rh)`.
pub(crate) fn rgba_to_bgra_rect(
    src: &[u8],
    dst: &mut [u8],
    stride_px: u32,
    rect: (u32, u32, u32, u32),
) {
    let (rx, ry, rw, rh) = rect;
    if rw == 0 || rh == 0 || stride_px == 0 {
        return;
    }
    let row_bytes = stride_px as usize * 4;
    let x_off = rx as usize * 4;
    let span_bytes = rw as usize * 4;
    for y in ry..(ry + rh) {
        let start = y as usize * row_bytes + x_off;
        let end = start + span_bytes;
        if end > src.len() || end > dst.len() {
            break;
        }
        let srow = &src[start..end];
        let drow = &mut dst[start..end];
        for (sp, dp) in srow.chunks_exact(4).zip(drow.chunks_exact_mut(4)) {
            dp[0] = sp[2];
            dp[1] = sp[1];
            dp[2] = sp[0];
            dp[3] = sp[3];
        }
    }
}

/// Converts premultiplied RGBA to straight (un-premultiplied) BGRA for Win32 `CreateIconIndirect`.
pub(crate) fn rgba_premul_to_bgra_straight(src: &[u8], dst: &mut [u8]) {
    for (sp, dp) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let a = sp[3];
        if a == 0 {
            dp.copy_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            dp[0] = sp[2];
            dp[1] = sp[1];
            dp[2] = sp[0];
            dp[3] = 255;
        } else {
            let unpre = |c: u8| ((c as u32 * 255 + (a as u32 / 2)) / a as u32).min(255) as u8;
            dp[0] = unpre(sp[2]);
            dp[1] = unpre(sp[1]);
            dp[2] = unpre(sp[0]);
            dp[3] = a;
        }
    }
}

/// True if the first letter in `s` is in an Arabic Unicode block.
pub(crate) fn starts_with_arabic(s: &str) -> bool {
    let Some(c) = s.chars().find(|c| c.is_alphabetic()) else {
        return false;
    };
    matches!(
        c,
        '\u{0600}'..='\u{06FF}'
            | '\u{0750}'..='\u{077F}'
            | '\u{08A0}'..='\u{08FF}'
            | '\u{FB50}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
    )
}

/// `WDA_EXCLUDEFROMCAPTURE` requires Windows 10 version 2004 (build 19041) or newer.
pub(crate) fn supports_exclude_from_capture(major: u32, build: u32) -> bool {
    major > 10 || (major == 10 && build >= 19041)
}

fn escape_menu_label(name: &str) -> String {
    if name.contains('&') {
        name.replace('&', "&&")
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        assert_eq!(parse_shortcut("ctrl+alt+space").unwrap(), (MOD_BIT_CTRL | MOD_BIT_ALT, 0x20));
        assert_eq!(
            parse_shortcut("Ctrl + Shift + N").unwrap(),
            (MOD_BIT_CTRL | MOD_BIT_SHIFT, 0x4E)
        );
        assert_eq!(parse_shortcut("win+left arrow").unwrap(), (MOD_BIT_WIN, 0x25));
        assert_eq!(parse_shortcut("ctrl++").unwrap(), (MOD_BIT_CTRL, 0xBB));
        assert_eq!(parse_shortcut("alt+f11").unwrap(), (MOD_BIT_ALT, 0x7A));
        assert_eq!(parse_shortcut("page_down").unwrap(), (0, 0x22));
        assert_eq!(parse_shortcut("Return").unwrap(), (0, 0x0D));
        assert!(parse_shortcut("hyper+space").is_err());
        assert!(parse_shortcut("ctrl+banana").is_err());
        assert!(parse_shortcut("+").is_err());
        assert!(parse_shortcut("ctrl++space").is_err());
        assert!(parse_shortcut("").is_err());
    }

    #[test]
    fn clips_dirty_rects() {
        assert_eq!(clip_rect(None, 100, 50), Some((0, 0, 100, 50)));
        assert_eq!(clip_rect(None, 0, 50), None);
        assert_eq!(clip_rect(Some((10, 20, 30, 40)), 100, 100), Some((10, 20, 30, 40)));
        assert_eq!(clip_rect(Some((80, 90, 50, 50)), 100, 100), Some((80, 90, 20, 10)));
        assert_eq!(clip_rect(Some((100, 0, 10, 10)), 100, 100), None);
        assert_eq!(clip_rect(Some((10, 10, 0, 5)), 100, 100), None);
    }

    #[test]
    fn converts_only_dirty_part_rgba_to_bgra() {
        // 4x4 image, RGBA pixels all [10, 20, 30, 255]
        let mut src = vec![0u8; 4 * 4 * 4];
        for p in src.chunks_exact_mut(4) {
            p.copy_from_slice(&[10, 20, 30, 255]);
        }
        // Marker [99, 99, 99, 99] in dst so untouched pixels are obvious.
        let mut dst = vec![99u8; 4 * 4 * 4];
        rgba_to_bgra_rect(&src, &mut dst, 4, (1, 1, 2, 2));

        for y in 0..4usize {
            for x in 0..4usize {
                let i = (y * 4 + x) * 4;
                if (1..3).contains(&x) && (1..3).contains(&y) {
                    assert_eq!(&dst[i..i + 4], &[30, 20, 10, 255]);
                } else {
                    assert_eq!(&dst[i..i + 4], &[99, 99, 99, 99]);
                }
            }
        }
    }

    #[test]
    fn unpremultiplies_icon_pixels() {
        let src = [128, 64, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        let mut dst = [0u8; 12];
        rgba_premul_to_bgra_straight(&src, &mut dst);
        assert_eq!(&dst[0..4], &[0, 128, 255, 128]);
        assert_eq!(&dst[4..8], &[30, 20, 10, 255]);
        assert_eq!(&dst[8..12], &[0, 0, 0, 0]);
    }

    #[test]
    fn detects_arabic_and_build_version() {
        assert!(starts_with_arabic("مرحبا"));
        assert!(starts_with_arabic("  123 مرحبا hello"));
        assert!(starts_with_arabic("\u{200F}افتح الحاسبة"));
        assert!(!starts_with_arabic("hello مرحبا"));
        assert!(!starts_with_arabic("   123 "));
        assert!(!starts_with_arabic(""));

        assert!(!supports_exclude_from_capture(10, 17763)); // 1809
        assert!(!supports_exclude_from_capture(10, 18363)); // 1909
        assert!(supports_exclude_from_capture(10, 19041));  // 2004
        assert!(supports_exclude_from_capture(10, 26100));  // Win 11 / Server 2025
        assert!(supports_exclude_from_capture(11, 0));
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod desktop;
