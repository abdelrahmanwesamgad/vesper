//! Windows 10 (1809 and later) and 11. UI Automation runs on a thread of its own, so a hung app never holds Vesper.
#![allow(non_upper_case_globals)] // the names in the crate
use super::*;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, mpsc};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w};

/// Every input event made here carries this in dwExtraInfo, so that watching for Esc can skip our own.
pub const MARK: usize = 0x5653_5052;
const NO_ACCESS: &str = "I can't click or type: this window runs as administrator, Vesper cannot click or type in it.";
const INTERRUPTED: &str = "typing was interrupted, only the start of the text is there";

/// An element of the screen. COM objects of the multithreaded apartment may be used from any of its threads.
#[derive(Clone, Debug, Default)]
pub struct Handle {
    element: Option<IUIAutomationElement>,
    window: isize,
}
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

// ---------------------------------------------------------------- the UI Automation thread

type Job = Box<dyn FnOnce(&IUIAutomation) + Send>;
static WORKER: Mutex<(u64, Option<mpsc::Sender<Job>>)> = Mutex::new((0, None));

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn automation() -> windows::core::Result<IUIAutomation> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        let two: IUIAutomation2 = uia.cast()?;
        two.SetConnectionTimeout(300)?;
        two.SetTransactionTimeout(700)?;
        Ok(uia)
    }
}

fn worker() -> (u64, mpsc::Sender<Job>) {
    let mut w = locked(&WORKER);
    if let Some(to) = &w.1 {
        return (w.0, to.clone());
    }
    let (to, jobs) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        if let Ok(uia) = automation() {
            for job in jobs {
                job(&uia);
            }
        }
    });
    w.0 += 1;
    w.1 = Some(to.clone());
    (w.0, to)
}

/// Runs `job` on the UI Automation thread. None when it hangs; the next call then gets a fresh thread.
fn ask<T: Send + 'static>(limit: Duration, job: impl FnOnce(&IUIAutomation) -> T + Send + 'static) -> Option<T> {
    let (number, to) = worker();
    let (began, beginning) = mpsc::channel();
    let (done, result) = mpsc::channel();
    let _ = to.send(Box::new(move |uia| {
        // a caller who gave up must not get its click later
        if began.send(()).is_ok() {
            let _ = done.send(job(uia));
        }
    }));
    let answer = beginning.recv_timeout(Duration::from_secs(2)).ok().and_then(|()| result.recv_timeout(limit).ok());
    if answer.is_none() {
        let mut w = locked(&WORKER);
        if w.0 == number {
            w.1 = None;
        }
    }
    answer
}

/// The shell wants a single-threaded apartment, so it gets a short-lived thread.
fn shell<T: Send + 'static>(limit: Duration, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let _ = done.send(job());
        if ready {
            unsafe { CoUninitialize() };
        }
    });
    result.recv_timeout(limit).ok()
}

fn wait(ms: u64, mut until: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if until() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        sleep(Duration::from_millis(30));
    }
}

// ---------------------------------------------------------------- windows, processes, displays

fn hwnd(id: isize) -> HWND {
    HWND(id as *mut c_void)
}
fn foreground() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}
fn wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}
/// The kind of window that Store apps and the panels of Windows itself draw in.
const CORE: &str = "Windows.UI.Core.CoreWindow";
/// The frame around an app from the store.
const FRAME: &str = "ApplicationFrameWindow";

fn class_of(h: isize) -> String {
    let mut b = [0u16; 256];
    unsafe { GetClassNameW(hwnd(h), &mut b) };
    wide(&b)
}
/// Reads the caption the system keeps; a hung program is not asked.
fn title_of(h: isize) -> String {
    let mut b = [0u16; 512];
    unsafe { GetWindowTextW(hwnd(h), &mut b) };
    one_line(&wide(&b))
}
fn pid_of(h: isize) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    pid
}
fn rect(r: RECT) -> Rect {
    Rect::new(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64)
}
fn outer_rect(h: isize) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd(h), &mut r) }.ok().map(|()| r)
}
/// What is seen of a window: without the invisible border of Windows 10 and 11.
fn frame_rect(h: isize) -> Option<RECT> {
    let mut r = RECT::default();
    let seen = unsafe { DwmGetWindowAttribute(hwnd(h), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
    if seen.is_ok() { Some(r) } else { outer_rect(h) }
}
fn cloaked(h: isize) -> bool {
    let mut c = 0u32;
    let r = unsafe { DwmGetWindowAttribute(hwnd(h), DWMWA_CLOAKED, (&raw mut c).cast(), 4) };
    r.is_ok() && c != 0
}

unsafe extern "system" fn collect_window(h: HWND, list: LPARAM) -> BOOL {
    unsafe { (*(list.0 as *mut Vec<isize>)).push(h.0 as isize) };
    true.into()
}
fn top_windows() -> Vec<isize> {
    let mut list: Vec<isize> = vec![];
    let _ = unsafe { EnumWindows(Some(collect_window), LPARAM(&raw mut list as isize)) };
    list.retain(|&h| unsafe { IsWindowVisible(hwnd(h)) }.as_bool() && !cloaked(h));
    list
}
/// Every window, also those that are not seen, to know a new one later.
pub fn windows() -> Option<Vec<u64>> {
    let mut list: Vec<isize> = vec![];
    unsafe { EnumWindows(Some(collect_window), LPARAM(&raw mut list as isize)) }.ok()?;
    Some(list.into_iter().map(|h| h as u64).collect())
}
fn child_windows(of: isize) -> Vec<isize> {
    let mut list: Vec<isize> = vec![];
    let _ = unsafe { EnumChildWindows(Some(hwnd(of)), Some(collect_window), LPARAM(&raw mut list as isize)) };
    list
}
/// Windows of the Task-switcher kind: with a title, not a tool window, not the desktop.
fn app_windows() -> Vec<isize> {
    let mut list = top_windows();
    list.retain(|&h| {
        let ex = unsafe { GetWindowLongW(hwnd(h), GWL_EXSTYLE) } as u32;
        ex & WS_EX_TOOLWINDOW.0 == 0 && !title_of(h).is_empty() && !matches!(class_of(h).as_str(), "Progman" | "Shell_TrayWnd")
    });
    list
}

fn exe_path(pid: u32) -> String {
    let Ok(p) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { return String::new() };
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n) };
    let _ = unsafe { CloseHandle(p) };
    if ok.is_ok() { wide(&b) } else { String::new() }
}
/// "C:\…\Notepad.EXE" → "notepad"
fn stem(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or("").to_lowercase();
    file.strip_suffix(".exe").unwrap_or(&file).to_string()
}
/// The FileDescription the program carries, "Google Chrome".
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut p, mut n) = (std::ptr::null_mut::<c_void>(), 0u32);
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\VarFileInfo\\Translation"), &mut p, &mut n).as_bool() || n < 4 {
            return None;
        }
        let (language, page) = (*p.cast::<u16>(), *p.cast::<u16>().add(1));
        let key = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"));
        if !VerQueryValueW(data.as_ptr().cast(), &key, &mut p, &mut n).as_bool() || n == 0 {
            return None;
        }
        let text = wide(std::slice::from_raw_parts(p.cast::<u16>(), n as usize)).trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}
/// The name people use for a program, where its own description is not it.
fn app_name(exe: &str, description: Option<String>) -> String {
    let known = match exe {
        "explorer" => "File Explorer",
        "windowsterminal" => "Windows Terminal",
        "cmd" => "Command Prompt",
        "powershell" => "Windows PowerShell",
        "pwsh" => "PowerShell",
        "systemsettings" => "Settings",
        "sechealthui" => "Windows Security", // its window has a name in every language
        "searchhost" | "searchapp" => "Search",
        "startmenuexperiencehost" => "Start",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    match description {
        Some(d) if !d.to_lowercase().ends_with(".exe") => d,
        _ => {
            let mut c = exe.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}
/// Where the program of a window is, and whether it is a Store app: they sit in a frame that another program owns.
fn program_path(h: isize) -> (String, bool) {
    let framed = class_of(h) == FRAME;
    let core = if framed { child_windows(h).into_iter().find(|&c| class_of(c) == CORE) } else { None };
    (exe_path(pid_of(core.unwrap_or(h))), framed)
}
/// (name for people, program name) of the program a window belongs to.
fn program(h: isize) -> (String, String) {
    static NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let (path, framed) = program_path(h);
    let exe = stem(&path);
    if framed && !title_of(h).is_empty() {
        return (title_of(h), exe);
    }
    let name = locked(&NAMES).get_or_insert_default().entry(path.clone()).or_insert_with(|| app_name(&exe, description(&path))).clone();
    (name, exe)
}

fn monitor_display(m: HMONITOR) -> Display {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut x, mut y) = (96, 96);
    unsafe {
        let _ = GetMonitorInfoW(m, &mut i);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    Display { area: rect(i.rcMonitor), work: rect(i.rcWork), scale: x.max(96) as f64 / 96.0 }
}
fn display_of(h: isize) -> Display {
    monitor_display(unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTOPRIMARY) })
}
unsafe extern "system" fn collect_monitor(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    unsafe { (*(list.0 as *mut Vec<Display>)).push(monitor_display(m)) };
    true.into()
}

/// Once at the start: scaling awareness, connections. The error is shown to the user.
pub fn start() -> Result<(), String> {
    // fails when the manifest has set it already, which is just as good
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    ask(Duration::from_secs(5), |_| ()).ok_or_else(|| "Windows does not let Vesper read the screen (UI Automation did not start).".into())
}

fn elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.is_err() {
        return true; // no right to look: it is higher than we are
    }
    let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
    let r = unsafe { GetTokenInformation(token, TokenElevation, Some((&raw mut e).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut n) };
    let _ = unsafe { CloseHandle(token) };
    r.is_err() || e.TokenIsElevated != 0
}

/// false when clicks and keys cannot reach other apps; the text says what the user must allow, and where.
pub fn allowed() -> Result<(), String> {
    let h = foreground();
    if h == 0 || elevated(unsafe { GetCurrentProcess() }) {
        return Ok(());
    }
    let higher = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid_of(h)) } {
        Ok(p) => {
            let higher = elevated(p);
            let _ = unsafe { CloseHandle(p) };
            higher
        }
        Err(_) => true,
    };
    if higher { Err(NO_ACCESS.into()) } else { Ok(()) }
}

pub fn displays() -> Vec<Display> {
    let mut list: Vec<Display> = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&raw mut list as isize)) };
    list
}
/// The one with the front window.
pub fn display() -> Display {
    display_of(foreground())
}
/// The box behind Windows+R, whatever it is called in the language of Windows: 12298 is the field for the command.
fn run_box(h: isize) -> bool {
    class_of(h) == "#32770" && unsafe { GetDlgItem(Some(hwnd(h)), 12298) }.is_ok()
}
pub fn front() -> Front {
    front_of(foreground())
}
fn front_of(h: isize) -> Front {
    if h == 0 {
        return Front::default();
    }
    let (name, exe) = program(h);
    let app = crate::risk::plain_name(name, &[&app_name(&exe, None)]);
    let window = if exe == "explorer" && run_box(h) { "Run".into() } else { title_of(h) };
    // the class of every dialog of Windows, those for files and printing too
    Front { app, window, id: h as u64, area: frame_rect(h).map(rect).unwrap_or_default(), program: program_path(h).0, dialog: class_of(h) == "#32770" }
}

/// The same, and which page of the settings is open: their window is called "Settings" on every one, so the window becomes
/// "Privacy & security > Camera". It stays empty if the page cannot be read, and Vesper asks. Takes about 0.1 s there.
pub fn front_page() -> Front {
    let mut front = front();
    let h = front.id as isize;
    if h == 0 {
        return front;
    }
    // the old Control Panel is a folder of the File Explorer, its small windows belong to rundll32, and the one that turns the
    // questions of Windows off to dllhost
    let exe = program(h).1;
    let old = match exe.as_str() {
        "rundll32" => true,
        "dllhost" => class_of(h) == "NativeHWNDHost",
        "explorer" => in_control_panel(h),
        _ => false,
    };
    if old {
        front.app = "Control Panel".into();
    }
    if exe != "systemsettings" {
        return front;
    }
    let names = ask(Duration::from_millis(1000), move |uia| {
        let class = VARIANT::from("Microsoft.UI.Xaml.Controls.BreadcrumbBarItem");
        let condition = unsafe { uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &class) }.ok()?;
        let root = unsafe { uia.ElementFromHandle(hwnd(h)) }.ok()?;
        let path: Vec<String> = all_of(&root, TreeScope_Descendants, &condition).iter().filter_map(|e| unsafe { e.CurrentName() }.ok()).map(|n| n.display().to_string()).collect();
        if !path.is_empty() {
            return Some(path);
        }
        let is = |property, value: &str| unsafe { uia.CreatePropertyCondition(property, &VARIANT::from(value)) }.ok();
        let either = |a: &IUIAutomationCondition, b: &IUIAutomationCondition| unsafe { uia.CreateOrCondition(a, b) }.ok();
        let texts = either(&is(UIA_ClassNamePropertyId, "TextBlock")?, &is(UIA_ClassNamePropertyId, "LandmarkTarget")?)?;
        let parts = either(&texts, &is(UIA_AutomationIdPropertyId, "PagesListView")?)?;
        older_page(all_of(&root, TreeScope_Descendants, &parts).iter().map(|e| {
            let text = |s: windows::core::Result<windows::core::BSTR>| s.map(|s| s.display().to_string()).unwrap_or_default();
            unsafe { (text(e.CurrentClassName()), text(e.CurrentAutomationId()), text(e.CurrentName())) }
        }))
    });
    front.window = names.flatten().unwrap_or_default().join(" > ");
    front
}

/// The address bar there says "Address: Control Panel\User Accounts", all of it in the language of Windows.
fn in_control_panel(h: isize) -> bool {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let name = NAME.get_or_init(|| {
        let mut b = [0u16; 256];
        let read = unsafe { SHLoadIndirectString(w!("@shell32.dll,-4161"), &mut b, None) };
        let name = wide(&b).trim().to_string();
        if read.is_ok() && !name.is_empty() { name } else { "Control Panel".into() }
    });
    child_windows(h).into_iter().any(|c| class_of(c) == "ToolbarWindow32" && title_of(c).contains(name.as_str()))
}

/// The settings of Windows 10 have no path. There "Privacy" stands in front of the list of its pages, and the page's own title
/// is the first text after the landmark that follows the list. (class, id, name) in the order of the window.
fn older_page(mut parts: impl Iterator<Item = (String, String, String)>) -> Option<Vec<String>> {
    let title = |(class, id, name): &(String, String, String)| class == "TextBlock" && id.is_empty() && !name.trim().is_empty();
    let area = parts.by_ref().take_while(|p| p.1 != "PagesListView").filter(title).last()?.2;
    parts.by_ref().find(|p| p.0 == "LandmarkTarget" && p.1.is_empty())?;
    Some(vec![area, parts.find(title)?.2])
}

// ---------------------------------------------------------------- reading the screen

/// One control as UI Automation described it.
#[derive(Default)]
struct Node {
    kind: i32,
    name: String,
    hint: String,
    value: String,
    password: bool,
    offscreen: bool,
    /// its value can be changed, or it is a document that takes text
    editable: bool,
    multiline: bool,
    area: Rect,
    handle: Handle,
    children: Vec<Node>,
}

/// The line breaks of Unicode become spaces: a label must not pass for a line of the prompt.
fn one_line(s: &str) -> String {
    s.replace("\r\n", " ").replace(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'], " ")
}

/// The role words of the Mac app; the rules and the tests know them.
fn role_word(kind: i32, editable: bool, multiline: bool) -> Option<&'static str> {
    Some(match UIA_CONTROLTYPE_ID(kind) {
        UIA_ButtonControlTypeId | UIA_HeaderItemControlTypeId => "Button",
        UIA_SplitButtonControlTypeId => "MenuButton",
        UIA_CheckBoxControlTypeId => "CheckBox",
        UIA_RadioButtonControlTypeId | UIA_TabItemControlTypeId => "RadioButton",
        UIA_ComboBoxControlTypeId if editable => "ComboBox",
        UIA_ComboBoxControlTypeId => "PopUpButton",
        UIA_EditControlTypeId if multiline => "TextArea",
        UIA_EditControlTypeId => "TextField",
        UIA_DocumentControlTypeId if editable => "TextArea",
        UIA_HyperlinkControlTypeId => "Link",
        UIA_ImageControlTypeId => "Image",
        UIA_MenuItemControlTypeId => "MenuItem",
        UIA_TextControlTypeId => "StaticText",
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId | UIA_TreeItemControlTypeId => "Cell",
        UIA_SliderControlTypeId => "Slider",
        _ => return None,
    })
}

/// Name, description and value joined as on the Mac, on one line, at most 100 characters.
fn label(role: &str, name: &str, hint: &str, value: &str, password: bool) -> String {
    let holds = matches!(role, "TextField" | "TextArea" | "ComboBox" | "PopUpButton" | "Slider" | "Cell");
    let mut parts: Vec<&str> = vec![];
    for part in [name, hint, if holds && !password { value } else { "" }] {
        if !part.is_empty() && !parts.contains(&part) {
            parts.push(part);
        }
    }
    if password {
        parts.push("password field");
    }
    one_line(&parts.join(" | ")).chars().take(100).collect()
}

struct Listing {
    window: Rect,
    visited: usize,
    visible: Vec<(String, Element)>,
    hidden: Vec<(String, Element)>,
}

fn list(node: Node, depth: usize, parent: &str, l: &mut Listing) {
    l.visited += 1;
    if depth > 30 || l.visited > 6000 || l.visible.len() >= 400 {
        return;
    }
    let mut inside = parent.to_string();
    if let Some(role) = role_word(node.kind, node.editable, node.multiline) {
        let label = label(role, &node.name, &node.hint, &node.value, node.password);
        // the text inside a link or button repeats its label
        if (!label.is_empty() || role.starts_with("Text")) && !(role == "StaticText" && parent.contains(&label)) {
            let (a, w) = (node.area, l.window);
            let seen = !node.offscreen && a.w >= 2.0 && a.h >= 2.0 && a.x < w.x + w.w && a.x + a.w > w.x && a.y < w.y + w.h && a.y + a.h > w.y;
            let item = (format!("{role} \"{label}\""), Element { label: label.clone(), role: role.into(), area: a, handle: node.handle });
            if seen { l.visible.push(item) } else { l.hidden.push(item) }
        }
        if role != "Cell" {
            inside = label;
        }
    }
    for child in node.children {
        list(child, depth + 1, &inside, l);
    }
}

/// The text the model reads: what is visible first, then things further down the page, up to 180 lines.
fn screen_of(app: &str, window: Rect, roots: Vec<Node>, on: &Display) -> Screen {
    let mut l = Listing { window, visited: 0, visible: vec![], hidden: vec![] };
    for root in roots {
        list(root, 0, "", &mut l);
    }
    let shown = l.visible.len();
    l.hidden.truncate(180usize.saturating_sub(shown));
    let mut screen = Screen { text: format!("front app: {app}\n"), elements: vec![] };
    let lines: Vec<String> = l
        .visible
        .into_iter()
        .chain(l.hidden)
        .enumerate()
        .map(|(i, (line, e))| {
            let (x, y) = e.area.mid();
            let at = if i < shown {
                format!("({},{})", ((x - on.area.x) / on.scale).round(), ((y - on.area.y) / on.scale).round())
            } else {
                "(not visible, scroll to it)".into()
            };
            screen.elements.push(e);
            format!("{i} {line} {at}")
        })
        .collect();
    screen.text += &lines.join("\n");
    screen
}

const PROPERTIES: [UIA_PROPERTY_ID; 11] = [
    UIA_ControlTypePropertyId,
    UIA_NamePropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_HelpTextPropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_AriaPropertiesPropertyId,
];

fn request(uia: &IUIAutomation, scope: TreeScope) -> windows::core::Result<IUIAutomationCacheRequest> {
    unsafe {
        let r = uia.CreateCacheRequest()?;
        for p in PROPERTIES {
            r.AddProperty(p)?;
        }
        r.SetTreeScope(scope)?;
        Ok(r)
    }
}

fn text_property(e: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> String {
    unsafe { e.GetCachedPropertyValue(id) }.map(|v| v.to_string()).unwrap_or_default()
}
fn yes_property(e: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> bool {
    unsafe { e.GetCachedPropertyValue(id) }.ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
}

/// A node from what is cached, without its children.
fn node(e: &IUIAutomationElement, window: isize) -> Node {
    let kind = unsafe { e.CachedControlType() }.map(|k| k.0).unwrap_or(0);
    let area = unsafe { e.CachedBoundingRectangle() }.map(rect).unwrap_or_default();
    let password = unsafe { e.CachedIsPassword() }.is_ok_and(|b| b.as_bool());
    let has_value = yes_property(e, UIA_IsValuePatternAvailablePropertyId);
    let writable = has_value && !yes_property(e, UIA_ValueIsReadOnlyPropertyId);
    let document = kind == UIA_DocumentControlTypeId.0;
    // a box as high as three lines takes several
    let multiline = kind == UIA_EditControlTypeId.0
        && (text_property(e, UIA_AriaPropertiesPropertyId).contains("multiline=true") || area.h >= 48.0 * display_of(window).scale);
    Node {
        kind,
        name: unsafe { e.CachedName() }.map(|s| s.display().to_string()).unwrap_or_default(),
        hint: text_property(e, UIA_HelpTextPropertyId),
        // the value of a password field is never taken
        value: if password || !has_value { String::new() } else { text_property(e, UIA_ValueValuePropertyId) },
        password,
        offscreen: yes_property(e, UIA_IsOffscreenPropertyId),
        editable: writable || (document && !has_value && yes_property(e, UIA_IsKeyboardFocusablePropertyId)),
        multiline,
        area,
        handle: Handle { element: Some(e.clone()), window },
        children: vec![],
    }
}

fn cached_children(e: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
    // an error means there are none
    let Ok(all) = (unsafe { e.GetCachedChildren() }) else { return vec![] };
    let n = unsafe { all.Length() }.unwrap_or(0);
    (0..n).filter_map(|i| unsafe { all.GetElement(i) }.ok()).collect()
}

fn whole(e: &IUIAutomationElement, window: isize, depth: usize, visited: &mut usize) -> Node {
    let mut n = node(e, window);
    *visited += 1;
    if depth < 30 && *visited < 6000 {
        n.children = cached_children(e).iter().map(|c| whole(c, window, depth + 1, visited)).collect();
    }
    n
}

/// Level by level, for windows too large or slow for one call: what is near the top is read first.
fn walk(uia: &IUIAutomation, root: &IUIAutomationElement, window: isize) -> Option<Node> {
    let end = Instant::now() + Duration::from_millis(300);
    let request = request(uia, TreeScope(TreeScope_Element.0 | TreeScope_Children.0)).ok()?;
    let mut nodes: Vec<Node> = vec![];
    let mut children: Vec<Vec<usize>> = vec![];
    let mut queue = VecDeque::from([(root.clone(), usize::MAX, 0)]);
    let mut wanted = 0;
    while let Some((e, parent, depth)) = queue.pop_front() {
        if Instant::now() > end || wanted >= 400 || nodes.len() >= 6000 {
            break;
        }
        let Ok(built) = (unsafe { e.BuildUpdatedCache(&request) }) else { continue };
        let n = node(&built, window);
        if let Some(p) = children.get_mut(parent) {
            p.push(nodes.len());
        }
        wanted += role_word(n.kind, n.editable, n.multiline).is_some() as usize;
        if depth < 30 && (!n.offscreen || depth == 0) {
            queue.extend(cached_children(&built).into_iter().map(|c| (c, nodes.len(), depth + 1)));
        }
        nodes.push(n);
        children.push(vec![]);
    }
    // children come after their parents, so building from the end finds them complete
    for i in (1..nodes.len()).rev() {
        let mine: Vec<Node> = children[i].iter().map(|&c| std::mem::take(&mut nodes[c])).collect();
        nodes[i].children = mine;
    }
    let mine: Vec<Node> = children.first()?.iter().map(|&c| std::mem::take(&mut nodes[c])).collect();
    let mut top = nodes.into_iter().next()?;
    top.children = mine;
    Some(top)
}

fn tree(uia: &IUIAutomation, window: isize) -> Option<Node> {
    let root = unsafe { uia.ElementFromHandle(hwnd(window)) }.ok()?;
    let two = uia.cast::<IUIAutomation2>().ok();
    let limit = |ms| {
        if let Some(two) = &two {
            let _ = unsafe { two.SetTransactionTimeout(ms) };
        }
    };
    limit(300);
    let all = request(uia, TreeScope_Subtree).and_then(|r| unsafe { root.BuildUpdatedCache(&r) });
    limit(700);
    match all {
        Ok(all) => Some(whole(&all, window, 0, &mut 0)),
        Err(_) => walk(uia, &root, window),
    }
}

fn empty_document(n: &Node) -> bool {
    (n.kind == UIA_DocumentControlTypeId.0 && n.children.is_empty()) || n.children.iter().any(empty_document)
}
fn browser_class(class: &str) -> bool {
    class.starts_with("Chrome_WidgetWin") || class == "MozillaWindowClass"
}
/// Open menus and lists are windows of their own.
fn popups(of: isize) -> Vec<isize> {
    let pid = pid_of(of);
    top_windows()
        .into_iter()
        .filter(|&h| h != of && pid_of(h) == pid && popup_class(h))
        .collect()
}
fn popup_class(h: isize) -> bool {
    matches!(class_of(h).as_str(), "#32768" | "Xaml_WindowedPopupClass" | "Chrome_WidgetWin_2")
}

/// Under 0.3 s for an ordinary window; what is not read by then is left out.
pub fn read_screen() -> Screen {
    let h = foreground();
    if h == 0 {
        return Screen { text: "no app in front".into(), elements: vec![] };
    }
    let app = program(h).0;
    let slow = Screen { text: format!("front app: {app}\n"), elements: vec![] };
    let area = frame_rect(h).map(rect).unwrap_or_default();
    ask(Duration::from_millis(1800), move |uia| {
        let mut top = tree(uia, h);
        // browsers build the page only after somebody has asked for it
        if browser_class(&class_of(h)) {
            for ms in [100, 200, 400] {
                if !top.as_ref().is_some_and(empty_document) {
                    break;
                }
                sleep(Duration::from_millis(ms));
                top = tree(uia, h);
            }
        }
        let mut window = area;
        let mut roots: Vec<Node> = vec![];
        for p in popups(h) {
            if let (Some(r), Some(n)) = (frame_rect(p).map(rect), tree(uia, p)) {
                // a menu may hang out of its window
                let (x, y) = (window.x.min(r.x), window.y.min(r.y));
                window = Rect::new(x, y, (window.x + window.w).max(r.x + r.w) - x, (window.y + window.h).max(r.y + r.h) - y);
                roots.push(n);
            }
        }
        roots.extend(top);
        screen_of(&app, window, roots, &display_of(h))
    })
    .unwrap_or(slow)
}

fn pattern<T: Interface>(e: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    unsafe { e.GetCurrentPatternAs(id) }.ok()
}

/// The focus, and whether it is a field of one line only.
fn focus_now() -> (Focus, bool) {
    let h = foreground();
    let terminal = h != 0 && matches!(program(h).1.as_str(), "windowsterminal" | "cmd" | "powershell" | "pwsh" | "conhost" | "mintty");
    ask(Duration::from_millis(600), move |uia| {
        let request = request(uia, TreeScope_Element).ok()?;
        let e = unsafe { uia.GetFocusedElement().and_then(|e| e.BuildUpdatedCache(&request)) }.ok()?;
        let n = node(&e, h);
        let mut role = role_word(n.kind, n.editable, n.multiline).unwrap_or(if n.kind == UIA_DocumentControlTypeId.0 { "Document" } else { "" });
        if terminal {
            role = "TextArea";
        }
        let writing = matches!(role, "TextField" | "TextArea" | "ComboBox");
        let label = one_line(format!("{} {}", n.name, n.hint).trim());
        Some((Focus { role: role.into(), label, writing, secret: n.password }, role == "TextField" && !n.password || role == "ComboBox"))
    })
    .flatten()
    .unwrap_or_default()
}
pub fn focus() -> Focus {
    focus_now().0
}

fn secrets(exe: &str, app: &str) -> bool {
    let all = format!("{exe}\n{app}").to_lowercase().replace([' ', '-', '_', '.'], "");
    ["1password", "bitwarden", "keepass", "lastpass", "dashlane", "protonpass", "enpass", "nordpass", "roboform"].iter().any(|n| all.contains(n))
}
/// The front app keeps passwords (a password manager): its words are not given to the speech recogniser.
pub fn secrets_in_front() -> bool {
    let h = foreground();
    if h == 0 {
        return false;
    }
    let (app, exe) = program(h);
    secrets(&exe, &app)
}

fn range_text(range: &IUIAutomationTextRange, most: i32) -> String {
    // U+FFFC stands for a picture or a control
    unsafe { range.GetText(most) }.map(|s| s.display().to_string().replace('\u{FFFC}', " ")).unwrap_or_default()
}

pub fn selected_text() -> String {
    selection().unwrap_or_default()
}
/// Nothing lies between its ends.
fn is_caret(r: &IUIAutomationTextRange) -> bool {
    unsafe { r.CompareEndpoints(TextPatternRangeEndpoint_Start, r, TextPatternRangeEndpoint_End) }.is_ok_and(|n| n == 0)
}
/// What is selected where the keyboard is; None if that cannot be told.
pub fn selection() -> Option<String> {
    if secrets_in_front() {
        return None;
    }
    ask(Duration::from_secs(1), |uia| {
        let e = unsafe { uia.GetFocusedElement() }.ok()?;
        if unsafe { e.CurrentIsPassword() }.map_or(true, |b| b.as_bool()) {
            return None;
        }
        let text: IUIAutomationTextPattern = pattern(&e, UIA_TextPatternId)?;
        let ranges = unsafe { text.GetSelection() }.ok()?;
        let n = unsafe { ranges.Length() }.ok()?;
        let parts: Vec<IUIAutomationTextRange> = (0..n).filter_map(|i| unsafe { ranges.GetElement(i) }.ok()).collect();
        let words: String = parts.iter().map(|r| range_text(r, 100_000)).collect();
        // a selection of pictures has no words, and is one
        (!words.is_empty() || parts.iter().all(is_caret)).then_some(words)
    })
    .flatten()
}

fn of_kind(uia: &IUIAutomation, kind: UIA_CONTROLTYPE_ID) -> Option<IUIAutomationCondition> {
    unsafe { uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0)) }.ok()
}
/// The first document of a window: the web page of a browser, the text of an editor or viewer.
fn document(uia: &IUIAutomation, window: isize) -> Option<IUIAutomationElement> {
    let condition = of_kind(uia, UIA_DocumentControlTypeId)?;
    unsafe { uia.ElementFromHandle(hwnd(window)).and_then(|r| r.FindFirst(TreeScope_Descendants, &condition)) }.ok()
}
fn all_of(e: &IUIAutomationElement, scope: TreeScope, condition: &IUIAutomationCondition) -> Vec<IUIAutomationElement> {
    told_all(e, scope, condition).unwrap_or_default()
}
/// None: no answer.
fn told_all(e: &IUIAutomationElement, scope: TreeScope, condition: &IUIAutomationCondition) -> Option<Vec<IUIAutomationElement>> {
    let all = unsafe { e.FindAll(scope, condition) }.ok()?;
    let n = unsafe { all.Length() }.ok()?;
    (0..n).map(|i| unsafe { all.GetElement(i) }.ok()).collect()
}
/// Of a program that hangs Windows itself tells the window, without any parts.
fn answers(window: isize) -> bool {
    unsafe { SendMessageTimeoutW(hwnd(window), WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) }.0 != 0
}

fn long_texts(n: &Node, found: &mut Vec<String>) {
    let text = match UIA_CONTROLTYPE_ID(n.kind) {
        UIA_TextControlTypeId => &n.name,
        UIA_EditControlTypeId | UIA_DocumentControlTypeId => &n.value,
        _ => "",
    };
    // shorter ones are names of controls
    if text.chars().count() > 40 {
        found.push(text.to_string());
    }
    for c in &n.children {
        long_texts(c, found);
    }
}

/// The text of the whole web page or document in front, also what is scrolled away. None if there is none. Up to 2 s.
pub fn page_text() -> Option<String> {
    let h = foreground();
    if h == 0 || secrets_in_front() {
        return None;
    }
    ask(Duration::from_secs(2), move |uia| {
        let two = uia.cast::<IUIAutomation2>().ok();
        if let Some(two) = &two {
            let _ = unsafe { two.SetTransactionTimeout(1700) };
        }
        let whole = document(uia, h).and_then(|d| {
            let text: IUIAutomationTextPattern = pattern(&d, UIA_TextPatternId)?;
            let all = range_text(&unsafe { text.DocumentRange() }.ok()?, 2_000_000);
            // a short text in an editor may be one field among many
            (!all.trim().is_empty() && (browser_class(&class_of(h)) || all.chars().count() > 200)).then_some(all)
        });
        if let Some(two) = &two {
            let _ = unsafe { two.SetTransactionTimeout(700) };
        }
        whole.or_else(|| {
            let mut found = vec![];
            long_texts(&tree(uia, h)?, &mut found);
            (!found.is_empty()).then(|| found.join("\n"))
        })
    })
    .flatten()
}

/// None: links cannot be searched here. Some(vec): every link of the web page in front.
pub fn links() -> Option<Vec<Element>> {
    let h = foreground();
    if h == 0 || !browser_class(&class_of(h)) {
        return None;
    }
    ask(Duration::from_millis(1500), move |uia| {
        let page = document(uia, h)?;
        let condition = of_kind(uia, UIA_HyperlinkControlTypeId)?;
        let request = request(uia, TreeScope_Element).ok()?;
        let all = unsafe { page.FindAllBuildCache(TreeScope_Descendants, &condition, &request) }.ok()?;
        let n = unsafe { all.Length() }.ok()?.min(3000);
        let links = (0..n).filter_map(|i| unsafe { all.GetElement(i) }.ok()).map(|e| {
            let n = node(&e, h);
            Element { label: label("Link", &n.name, &n.hint, "", false), role: "Link".into(), area: n.area, handle: n.handle }
        });
        Some(links.filter(|e| !e.label.is_empty()).collect())
    })
    .flatten()
}

/// Only Linux needs to know.
pub fn chromium_in_front() -> bool {
    false
}

/// The address of the web page in front and whether it has finished loading, if the browser tells.
pub fn web_page() -> Option<(String, Option<bool>)> {
    let h = foreground();
    if h == 0 || !browser_class(&class_of(h)) {
        return None;
    }
    ask(Duration::from_millis(500), move |uia| {
        let value: IUIAutomationValuePattern = pattern(&document(uia, h)?, UIA_ValuePatternId)?;
        // UI Automation does not say whether a page is still loading
        Some((unsafe { value.CurrentValue() }.ok()?.display().to_string(), None))
    })
    .flatten()
}

/// Name and description of an element, as it says them now.
fn full_label(e: &IUIAutomationElement) -> String {
    let name = unsafe { e.CurrentName() }.map(|s| s.display().to_string()).unwrap_or_default();
    let hint = unsafe { e.CurrentHelpText() }.map(|s| s.display().to_string()).unwrap_or_default();
    label("", &name, &hint, "", false)
}
/// The label of a control plus, for a text or icon inside a button, of that button: it says what a click does.
fn meaning(uia: &IUIAutomation, e: &IUIAutomationElement) -> String {
    let mut all = full_label(e);
    let Ok(walker) = (unsafe { uia.ControlViewWalker() }) else { return all };
    let mut up = e.clone();
    for level in 0..6 {
        let kind = unsafe { up.CurrentControlType() }.unwrap_or_default();
        let presses = [UIA_ButtonControlTypeId, UIA_HyperlinkControlTypeId, UIA_MenuItemControlTypeId, UIA_SplitButtonControlTypeId];
        if level > 0 && presses.contains(&kind) {
            let outer = full_label(&up);
            if !all.contains(&outer) {
                all = format!("{all} | {outer}");
            }
            break;
        }
        let Ok(parent) = (unsafe { walker.GetParentElement(&up) }) else { break };
        up = parent;
    }
    all.trim().to_string()
}
fn words_at(uia: &IUIAutomation, x: i32, y: i32) -> String {
    match unsafe { uia.ElementFromPoint(POINT { x, y }) } {
        Ok(e) if unsafe { e.CurrentProcessId() }.is_ok_and(|p| p as u32 != std::process::id()) => meaning(uia, &e),
        _ => String::new(),
    }
}
/// The words on what is at this place, "" if unknown.
pub fn label_at(x: f64, y: f64) -> String {
    ask(Duration::from_millis(600), move |uia| words_at(uia, x as i32, y as i32)).unwrap_or_default()
}

/// The window that a click at this place reaches; a menu counts as the window it belongs to. None: nothing tells.
pub fn under(x: f64, y: f64) -> Option<Front> {
    let (at, me, own) = (POINT { x: x as i32, y: y as i32 }, std::process::id(), foreground());
    let mut h = unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) }.0 as isize;
    if h != 0 && pid_of(h) == me {
        // the avatar lets clicks through; the list has the top one first
        h = top_windows().into_iter().find(|&w| pid_of(w) != me && outer_rect(w).map(rect).is_some_and(|r| r.contains(x, y))).unwrap_or(0);
    }
    (h != 0).then(|| front_of(if popups(own).contains(&h) { own } else { h }))
}

/// What a step in a browser lands on: from the control up to its window.
pub fn target(of: Spot) -> Target {
    let h = foreground();
    let (element, at) = match of {
        Spot::On(e) => (Some(e.handle.clone()), None),
        Spot::At(x, y) => (None, Some(POINT { x: x as i32, y: y as i32 })),
        Spot::Keyboard => (None, None),
    };
    ask(Duration::from_millis(900), move |uia| {
        let element = element; // the whole of it: only Handle may change threads, not what is inside
        let mut e = match (element, at) {
            (Some(e), _) => e.element.clone()?,
            (None, Some(at)) => unsafe { uia.ElementFromPoint(at) }.ok()?,
            (None, None) => unsafe { uia.GetFocusedElement() }.ok()?,
        };
        let walker = unsafe { uia.ControlViewWalker() }.ok()?;
        let value = |e: &IUIAutomationElement| {
            let value = pattern::<IUIAutomationValuePattern>(e, UIA_ValuePatternId).and_then(|v| unsafe { v.CurrentValue() }.ok());
            value.map(|v| v.display().to_string()).unwrap_or_default()
        };
        let kind = unsafe { e.CurrentControlType() }.ok()?;
        // a whole page can be a document that takes text: only a field counts as one here
        let role = role_word(kind.0, false, false).unwrap_or("").to_owned();
        let search = kind == UIA_EditControlTypeId && unsafe { e.CurrentAriaRole() }.is_ok_and(|r| r.display().to_string() == "searchbox");
        let mut to = Target { role, search, ..Default::default() };
        // the middle of a link can be a button of its own
        let mut pressed = kind == UIA_HyperlinkControlTypeId
            && [UIA_ButtonControlTypeId, UIA_SplitButtonControlTypeId, UIA_CheckBoxControlTypeId].into_iter().any(|kind| of_kind(uia, kind).and_then(|k| told_all(&e, TreeScope_Descendants, &k)).is_none_or(|all| !all.is_empty()));
        let mut pages = vec![];
        for _ in 0..200 {
            if unsafe { e.CurrentNativeWindowHandle() }.is_ok_and(|w| w.0 as isize == h) {
                (to.part, to.frames) = part_of_pages(&pages);
                return Some(to);
            }
            let kind = unsafe { e.CurrentControlType() }.ok()?;
            if kind == UIA_MenuItemControlTypeId {
                to.role = "MenuItem".into(); // the text or the picture in it is the item
            }
            if kind == UIA_DocumentControlTypeId {
                pages.push(value(&e));
            } else if kind == UIA_HyperlinkControlTypeId && !pressed && pages.is_empty() {
                to.link = Some(value(&e));
                pressed = true;
            } else if [UIA_ButtonControlTypeId, UIA_SplitButtonControlTypeId, UIA_MenuItemControlTypeId, UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind) {
                pressed = true;
            }
            e = unsafe { walker.GetParentElement(&e) }.ok()?;
        }
        None
    })
    .flatten()
    .unwrap_or_default()
}
/// The very field that has the keyboard, to be compared later. None: nothing tells.
pub type Holder = Handle;
pub fn holder() -> Option<Holder> {
    let window = foreground();
    ask(Duration::from_millis(600), move |uia| Some(Handle { element: Some(unsafe { uia.GetFocusedElement() }.ok()?), window })).flatten()
}
/// Whether the keyboard is in this field. None: nothing tells.
pub fn holds(h: &Holder) -> Option<bool> {
    let before = h.clone();
    let same = ask(Duration::from_millis(600), move |uia| {
        let before = before; // as in target()
        let now = unsafe { uia.GetFocusedElement() }.ok()?;
        unsafe { uia.CompareElements(before.element.as_ref()?, &now) }.ok().map(|same| same.as_bool())
    });
    same.flatten()
}
/// Its text and what is selected in it. None: nothing tells, or it is very long.
pub fn writing() -> Option<Written> {
    if secrets_in_front() {
        return None;
    }
    ask(Duration::from_secs(1), |uia| {
        const MOST: i32 = 100_000;
        let e = unsafe { uia.GetFocusedElement() }.ok()?;
        if unsafe { e.CurrentIsPassword() }.map_or(true, |b| b.as_bool()) {
            return None;
        }
        let text: IUIAutomationTextPattern = pattern(&e, UIA_TextPatternId)?;
        let ranges = unsafe { text.GetSelection() }.ok()?;
        if unsafe { ranges.Length() }.ok()? != 1 {
            return None;
        }
        let selected = unsafe { ranges.GetElement(0) }.ok()?;
        let (before, after) = unsafe { (text.DocumentRange().ok()?, text.DocumentRange().ok()?) };
        unsafe { before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &selected, TextPatternRangeEndpoint_Start) }.ok()?;
        unsafe { after.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &selected, TextPatternRangeEndpoint_End) }.ok()?;
        let read = |r: &IUIAutomationTextRange| {
            let s = unsafe { r.GetText(MOST) }.ok()?.display().to_string();
            (s.encode_utf16().count() < MOST as usize).then_some(s)
        };
        let words = read(&selected)?;
        if words.is_empty() && !is_caret(&selected) {
            return None;
        }
        Some(Written::new(&read(&before)?, &words, &read(&after)?))
    })
    .flatten()
}
pub type Tab = Handle;
/// None: too many parts to tell, or the app does not answer.
pub fn tabs() -> Option<Tabs> {
    tabs_in(foreground())
}
fn tabs_in(window: isize) -> Option<Tabs> {
    if !answers(window) {
        return None;
    }
    ask(Duration::from_millis(900), move |uia| {
        let every = unsafe { uia.CreateTrueCondition() }.ok()?;
        let mut todo = vec![unsafe { uia.ElementFromHandle(hwnd(window)) }.ok()?];
        let (mut found, mut shown, mut seen) = (Tabs::default(), vec![], 0);
        while let Some(e) = todo.pop() {
            for part in told_all(&e, TreeScope_Children, &every)? {
                seen += 1;
                if seen > 600 {
                    return None;
                }
                let kind = unsafe { part.CurrentControlType() }.ok()?;
                if kind == UIA_TabItemControlTypeId {
                    let selected = pattern::<IUIAutomationSelectionItemPattern>(&part, UIA_SelectionItemPatternId);
                    if selected.is_some_and(|p| unsafe { p.CurrentIsSelected() }.is_ok_and(|b| b.as_bool())) {
                        shown.push(found.all.len());
                    }
                    found.all.push(Handle { element: Some(part), window });
                } else if kind != UIA_DocumentControlTypeId {
                    todo.push(part);
                }
            }
        }
        found.front = shown.first().copied().filter(|_| shown.len() == 1);
        Some(found)
    })
    .flatten()
}
pub fn among(tab: &Tab, all: &[Tab]) -> Option<bool> {
    let (tab, all) = (tab.clone(), all.to_vec());
    ask(Duration::from_millis(600), move |uia| {
        let (tab, all) = (tab, all); // as in target()
        for other in &all {
            if unsafe { uia.CompareElements(tab.element.as_ref()?, other.element.as_ref()?) }.ok()?.as_bool() {
                return Some(true);
            }
        }
        Some(false)
    })
    .flatten()
}

/// The whole text of the field that has the keyboard, never of one for a password.
pub fn field() -> Option<String> {
    ask(Duration::from_millis(600), |uia| {
        let e = unsafe { uia.GetFocusedElement() }.ok()?;
        if unsafe { e.CurrentIsPassword() }.map_or(true, |b| b.as_bool()) {
            return None;
        }
        let value: IUIAutomationValuePattern = pattern(&e, UIA_ValuePatternId)?;
        unsafe { value.CurrentValue() }.ok().map(|v| v.display().to_string())
    })
    .flatten()
}

/// A number that is another one after every change of the clipboard. None: nothing tells.
pub fn copies() -> Option<u64> {
    let n = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (n != 0).then_some(n as u64)
}

// ---------------------------------------------------------------- hands

fn send(events: &[INPUT]) -> bool {
    events.is_empty() || unsafe { SendInput(events, size_of::<INPUT>() as i32) } as usize == events.len()
}
fn keyboard(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MARK };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}
/// Arrows, Home, End, Page keys, Insert, Delete, the Windows keys and the right Ctrl and Alt.
fn extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B..=0x5D | 0x6F | 0xA3 | 0xA5)
}
fn key(vk: u16, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    keyboard(vk, unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16, flags)
}
/// All events in one call, so nobody's typing gets between them.
fn chord(modifiers: &[u16], vk: u16) -> bool {
    let mut v: Vec<INPUT> = modifiers.iter().map(|&m| key(m, false)).collect();
    v.extend([key(vk, false), key(vk, true)]);
    v.extend(modifiers.iter().rev().map(|&m| key(m, true)));
    send(&v)
}
fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    let mi = MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: MARK };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}
/// The user may still hold the shortcut: our "a" would become Ctrl+A.
fn let_go() {
    // Shift, Ctrl, Alt, left and right, and the Windows keys
    let held: Vec<u16> = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C].into_iter().filter(|&k| unsafe { GetAsyncKeyState(k as i32) } < 0).collect();
    if held.iter().any(|&k| matches!(k, 0xA4 | 0xA5 | 0x5B | 0x5C)) {
        // Alt or Win let go alone would open a menu; a key that means nothing in between prevents it
        send(&[key(0xE8, false), key(0xE8, true)]);
    }
    send(&held.iter().map(|&k| key(k, true)).collect::<Vec<_>>());
}

/// A pixel as the 0…65535 of the whole desktop, rounded up so that it lands on that pixel.
fn absolute(p: i32, from: i32, size: i32) -> i32 {
    let size = size.max(1) as i64;
    (((p - from) as i64 * 65536 + size - 1) / size) as i32
}
fn move_to(x: i32, y: i32) -> INPUT {
    let m = |i| unsafe { GetSystemMetrics(i) };
    let (dx, dy) = (absolute(x, m(SM_XVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN)), absolute(y, m(SM_YVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN)));
    mouse(dx, dy, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)
}
fn mouse_click(x: i32, y: i32) -> bool {
    let_go();
    [move_to(x, y), mouse(0, 0, 0, MOUSEEVENTF_LEFTDOWN), mouse(0, 0, 0, MOUSEEVENTF_LEFTUP)].into_iter().all(|e| {
        let ok = send(&[e]);
        sleep(Duration::from_millis(8));
        ok
    })
}

fn timed_out(e: &windows::core::Error) -> bool {
    e.code().0 as u32 == UIA_E_TIMEOUT
}
fn gone(e: &windows::core::Error) -> bool {
    e.code().0 as u32 == UIA_E_ELEMENTNOTAVAILABLE
}

/// Does what the control offers without the mouse. None: it offers nothing, or refused.
fn activate(e: &IUIAutomationElement) -> Option<windows::core::Result<()>> {
    let done = if let Some(p) = pattern::<IUIAutomationInvokePattern>(e, UIA_InvokePatternId) {
        unsafe { p.Invoke() }
    } else if let Some(p) = pattern::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId) {
        unsafe { p.Toggle() }
    } else if let Some(p) = pattern::<IUIAutomationSelectionItemPattern>(e, UIA_SelectionItemPatternId) {
        unsafe { p.Select() }
    } else {
        let p = pattern::<IUIAutomationExpandCollapsePattern>(e, UIA_ExpandCollapsePatternId)?;
        unsafe { p.Expand() }
    };
    match done {
        Err(x) if !timed_out(&x) && !gone(&x) => None,
        done => Some(done),
    }
}

/// Through accessibility if the control offers that, else a real click in its middle. Scrolls it into view first.
pub fn click(e: &Element) -> Result<String, String> {
    allowed()?;
    let (handle, name, role) = (e.handle.clone(), e.label.clone(), e.role.clone());
    let failed = format!("could not click {name}");
    let explorer = handle.window != 0 && program(handle.window).1 == "explorer";
    let answer = ask(Duration::from_secs(3), move |uia| {
        let handle = handle; // the whole of it: only Handle may change threads, not what is inside
        let failed = format!("could not click {name}");
        let Some(el) = handle.element.clone() else { return Err(failed) };
        if let Some(p) = pattern::<IUIAutomationScrollItemPattern>(&el, UIA_ScrollItemPatternId) {
            let _ = unsafe { p.ScrollIntoView() };
        }
        // a file is selected, not opened; the next key renames, moves or deletes what is selected
        if explorer && role == "Cell" && let Some(p) = pattern::<IUIAutomationSelectionItemPattern>(&el, UIA_SelectionItemPatternId) {
            let ok = foreground() == handle.window && unsafe { p.Select() }.is_ok() && unsafe { el.SetFocus() }.is_ok();
            let ok = ok && wait(600, || unsafe { p.CurrentIsSelected() }.is_ok_and(|b| b.as_bool()));
            return if ok { Ok(format!("selected {name}")) } else { Err(format!("could not select {name}")) };
        }
        match activate(&el) {
            // a button that opens a dialog may answer only when it closes: probably done, never click twice
            Some(Err(x)) if gone(&x) => return Err(failed),
            Some(_) => return Ok(format!("clicked {name}")),
            None => {}
        }
        let Ok(r) = (unsafe { el.CurrentBoundingRectangle() }) else { return Err(failed) };
        if r.right - r.left < 2 || r.bottom - r.top < 2 || unsafe { el.CurrentIsOffscreen() }.is_ok_and(|b| b.as_bool()) {
            return Err(failed);
        }
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let top = words_at(uia, x, y);
        if role == "Link" && (top.is_empty() || !(name.contains(&top) || top.contains(&name))) {
            return Err(failed); // scrolled away
        }
        if crate::risk::is_risky(&top) && !crate::risk::is_risky(&name) {
            // not what was agreed
            return Err(format!("“{}” covers {name}", top.chars().take(60).collect::<String>()));
        }
        if mouse_click(x, y) { Ok(format!("clicked {name}")) } else { Err(failed) }
    })
    .unwrap_or(Err(failed));
    sleep(Duration::from_millis(60));
    answer
}

pub fn click_at(x: f64, y: f64) -> Result<String, String> {
    allowed()?;
    if !displays().iter().any(|d| d.area.contains(x, y)) {
        return Err(format!("{x},{y} is on no screen"));
    }
    let ok = mouse_click(x as i32, y as i32);
    sleep(Duration::from_millis(60));
    let on = display();
    let at = format!("{},{}", ((x - on.area.x) / on.scale).round(), ((y - on.area.y) / on.scale).round());
    if ok { Ok(format!("clicked at {at}")) } else { Err(format!("could not click at {at}")) }
}

/// One kind of line break, and no control characters: they act like keys (Return, Delete) in some apps.
fn plain_text(s: &str) -> String {
    s.replace("\r\n", "\n")
        .replace(['\r', '\u{2028}', '\u{2029}', '\u{85}', '\u{b}', '\u{c}'], "\n")
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

/// The events for one character. A line break is shift+enter, which does not send in chats.
fn strokes(c: char, out: &mut Vec<INPUT>) {
    match c {
        '\n' => out.extend([key(0x10, false), key(0x0D, false), key(0x0D, true), key(0x10, true)]),
        '\t' => out.extend([key(0x09, false), key(0x09, true)]),
        _ => {
            for &unit in c.encode_utf16(&mut [0; 2]).iter() {
                out.extend([keyboard(0, unit, KEYEVENTF_UNICODE), keyboard(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
            }
        }
    }
}

/// The text field of the new Notepad. It mixes up letters that wait in its queue, as keys and as messages: it gets the text as a whole.
const NOTEPAD_FIELD: &str = "RichEditD2DPT";
/// Its menu, its search box and its questions. The keyboard gets there, and back to the text, some time after the keys.
const NOTEPAD_REST: &str = "InputSiteWindowClass";
/// When esc or return was pressed there: the box may be closing.
static CLOSING: Mutex<Option<Instant>> = Mutex::new(None);

/// The window that gets the keys.
fn focus_window() -> isize {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetGUIThreadInfo(0, &mut g) };
    g.hwndFocus.0 as isize
}

/// Waits until the app has taken all keys sent before from its queue: messages overtake them. An app answers only between two
/// keys. (To share its input state, AttachThreadInput, would let go of ctrl in the middle of a shortcut.)
fn keys_taken(h: isize) {
    for _ in 0..8 {
        if unsafe { SendMessageTimeoutW(hwnd(h), WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) }.0 == 0 {
            return; // it hangs
        }
        sleep(Duration::from_millis(1));
    }
}

fn in_notepads_rest() -> bool {
    class_of(foreground()) == "Notepad" && class_of(focus_window()) == NOTEPAD_REST
}

/// Waits until the keyboard is where the key or click before has sent it in the new Notepad, for a box that opens at most so long.
fn notepad_settles(limit: u64) {
    let closing = locked(&CLOSING).take();
    while closing.is_some_and(|at| at.elapsed() < Duration::from_millis(400)) && in_notepads_rest() {
        sleep(Duration::from_millis(10));
    }
    let class = || {
        let name = |uia: &IUIAutomation| unsafe { uia.GetFocusedElement().and_then(|e| e.CurrentClassName()) }.map(|s| s.display().to_string());
        ask(Duration::from_millis(600), name).and_then(Result::ok).unwrap_or_default()
    };
    let start = Instant::now();
    wait(limit, || {
        !in_notepads_rest()
            || match class().as_str() {
                // first the text still has the keyboard, then the bubble around the box: letters are lost in it
                NOTEPAD_FIELD | "Microsoft.UI.Xaml.Controls.TeachingTip" => false,
                // of some boxes Windows names only an empty frame, also when they are open
                "" | "Microsoft.UI.Content.DesktopChildSiteBridge" => start.elapsed() > Duration::from_millis(500),
                _ => true,
            }
    });
}

/// Puts text where the cursor of a text field is, as one step for undo. When this returns it is there.
fn put_into(h: isize, text: &str) -> bool {
    const EM_REPLACESEL: u32 = 0xC2;
    let text = HSTRING::from(text.replace('\n', "\r"));
    unsafe { SendMessageTimeoutW(hwnd(h), EM_REPLACESEL, WPARAM(1), LPARAM(text.as_ptr() as isize), SMTO_ABORTIFHUNG, 2000, None) }.0 != 0
}

/// How many letters `type_text` should get at a time: between two pieces Vesper can be stopped.
pub fn piece() -> usize {
    16
}

/// Any Unicode text into what has the keyboard; line breaks are Return only in a field with several lines.
pub fn type_text(text: &str) -> Result<String, String> {
    allowed()?;
    // no field has the keyboard while an app opens a window, like the one of ctrl+s; in some windows none ever has
    static WITHOUT: Mutex<isize> = Mutex::new(0);
    let known = *locked(&WITHOUT);
    if (known == 0 || known != foreground()) && !wait(2000, || focus_window() != 0) {
        *locked(&WITHOUT) = foreground();
    }
    // a key pressed just before may still move the keyboard to another field: ctrl+f, ctrl+n
    let field = focus_window();
    if class_of(field) == NOTEPAD_FIELD {
        keys_taken(field);
    }
    notepad_settles(3000);
    let (mut focus, mut one) = focus_now();
    // it has only moved now
    if focus_window() != field {
        notepad_settles(3000);
        (focus, one) = focus_now();
    }
    // the box for a name takes a moment to open; without one, letters select files and Return opens them
    if front().app == "File Explorer" && !focus.writing {
        wait(1500, || {
            (focus, one) = focus_now();
            focus.writing
        });
        if !focus.writing {
            return Err("File Explorer has no text field open".into());
        }
        sleep(Duration::from_millis(60));
    }
    if focus.secret {
        return Err("that is a password field: type it yourself".into());
    }
    let mut plain = plain_text(text);
    if one {
        plain = plain.replace('\n', " ");
    }
    let start = foreground();
    reaches(|| start as u64)?;
    let_go();
    let done = || Ok(format!("typed {}", text.chars().take(60).collect::<String>()));
    let field = focus_window();
    if class_of(field) == NOTEPAD_FIELD {
        return if foreground() == start && put_into(field, &plain) { done() } else { Err(INTERRUPTED.into()) };
    }
    for some in plain.chars().collect::<Vec<_>>().chunks(8) {
        let mut events = vec![];
        for &c in some {
            strokes(c, &mut events);
        }
        // another app took the keyboard
        if foreground() != start || !send(&events) {
            return Err(INTERRUPTED.into());
        }
        sleep(Duration::from_millis(8));
    }
    sleep(Duration::from_millis(40));
    done()
}

/// Modifiers and key code of "ctrl+shift+t". None: not a key.
fn parse_key(combo: &str) -> Option<(Vec<u16>, u16)> {
    use crate::risk;
    let (key, held) = risk::parse_key(combo)?;
    let code = match key {
        "return" => 0x0D,
        "tab" => 0x09,
        "space" => 0x20,
        "delete" | "backspace" => 0x08,
        "del" => 0x2E,
        "esc" => 0x1B,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "home" => 0x24,
        "end" => 0x23,
        "insert" => 0x2D,
        "=" => 0xBB,
        "-" => 0xBD,
        "," => 0xBC,
        "." => 0xBE,
        "/" => 0xBF,
        ";" => 0xBA,
        "`" => 0xC0,
        "[" => 0xDB,
        "\\" => 0xDC,
        "]" => 0xDD,
        "'" => 0xDE,
        // by code, so that shortcuts also work under an Arabic layout
        k if k.len() == 1 => k.as_bytes()[0].to_ascii_uppercase() as u16,
        k => 0x6F + k.strip_prefix('f')?.parse::<u16>().ok()?,
    };
    let modifiers = [(risk::CTRL, 0x11), (risk::SHIFT, 0x10), (risk::ALT, 0x12), (risk::SUPER, 0x5B)];
    Some((modifiers.iter().filter(|m| held & m.0 != 0).map(|m| m.1).collect(), code))
}

/// The keyboard layout that is on in this window.
fn layout_of(window: isize) -> HKL {
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(HWND(window as _), None)) }
}
/// Where the sign that this key has on an English keyboard is in another layout.
fn sign_key(vk: u16, layout: HKL) -> Option<(Vec<u16>, u16)> {
    const SIGNS: [(u16, u8); 11] =
        [(0xBA, b';'), (0xBB, b'='), (0xBC, b','), (0xBD, b'-'), (0xBE, b'.'), (0xBF, b'/'), (0xC0, b'`'), (0xDB, b'['), (0xDC, b'\\'), (0xDD, b']'), (0xDE, b'\'')];
    let sign = SIGNS.iter().find(|s| s.0 == vk)?.1;
    let found = unsafe { VkKeyScanExW(sign as u16, layout) };
    let held = [(1, 0x10), (2, 0x11), (4, 0x12)].into_iter().filter(|m| found >> 8 & m.0 != 0).map(|m| m.1).collect();
    (found != -1).then_some((held, found as u16 & 0xFF))
}

fn letters(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect()
}
fn media_key(word: &str) -> Option<u16> {
    Some(match word {
        "volumedown" => 0xAE,
        "volumeup" => 0xAF,
        "nexttrack" => 0xB0,
        "previoustrack" => 0xB1,
        "playpause" => 0xB3,
        _ => return None,
    })
}

/// Not the mute key: that one toggles, so "mute" on a muted computer would turn the sound on.
fn set_muted(on: bool) -> bool {
    ask(Duration::from_secs(2), move |_| -> windows::core::Result<()> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let volume: IAudioEndpointVolume = all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            volume.SetMute(on, std::ptr::null())
        }
    })
    .is_some_and(|r| r.is_ok())
}

/// Outside monitors over their cable (DDC/CI).
fn monitor_brightness(step: i32) -> bool {
    let m = unsafe { MonitorFromWindow(hwnd(foreground()), MONITOR_DEFAULTTOPRIMARY) };
    let mut n = 0;
    if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n) }.is_err() || n == 0 {
        return false;
    }
    let mut all = vec![PHYSICAL_MONITOR::default(); n as usize];
    if unsafe { GetPhysicalMonitorsFromHMONITOR(m, &mut all) }.is_err() {
        return false;
    }
    let mut done = false;
    for p in &all {
        let one = p.hPhysicalMonitor;
        let (mut low, mut now, mut high) = (0, 0, 0);
        if unsafe { GetMonitorBrightness(one, &mut low, &mut now, &mut high) } != 0 {
            let new = (now as i32 + (high as i32 - low as i32) * step / 100).clamp(low as i32, high as i32);
            done |= unsafe { SetMonitorBrightness(one, new as u32) } != 0;
        }
        let _ = unsafe { DestroyPhysicalMonitor(one) };
    }
    done
}

/// Built-in screens answer only to WMI; PowerShell is the short way to it.
fn panel_brightness(step: i32) -> bool {
    let script = format!(
        "$ErrorActionPreference='Stop';$now=@(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness)[0].CurrentBrightness;\
         $m=@(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods)[0];\
         Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{Timeout=1;Brightness=[byte][Math]::Max(0,[Math]::Min(100,$now+({step})))}}"
    );
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let run = std::process::Command::new(format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = run else { return false };
    let mut status = None;
    wait(5000, || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    if status.is_none() {
        let _ = child.kill();
    }
    status.is_some_and(|s| s.success())
}

/// false only when the browser's own button says there is no page that way.
fn can_turn(window: isize, name: &'static str) -> bool {
    ask(Duration::from_millis(500), move |uia| {
        let named = unsafe { uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(name)) }.ok()?;
        let both = unsafe { uia.CreateAndCondition(&named, &of_kind(uia, UIA_ButtonControlTypeId)?) }.ok()?;
        let button = unsafe { uia.ElementFromHandle(hwnd(window)).and_then(|r| r.FindFirst(TreeScope_Descendants, &both)) }.ok()?;
        unsafe { button.CurrentIsEnabled() }.ok().map(|b| b.as_bool())
    })
    .flatten()
    .unwrap_or(true)
}

/// "ctrl+shift+t", "return", "volumeup", "mute": the names in the rules. Unknown ones are an error that names them.
pub fn press(keys: &str) -> Result<String, String> {
    let pressed = || Ok(format!("pressed {keys}"));
    let word = letters(keys);
    if word == "mute" || word == "unmute" {
        return if set_muted(word == "mute") { pressed() } else { Err("this computer has no sound output to mute".into()) };
    }
    if word == "brightnessup" || word == "brightnessdown" {
        let step = if word == "brightnessup" { 6 } else { -6 };
        return if monitor_brightness(step) || panel_brightness(step) { pressed() } else { Err("this screen does not allow it".into()) };
    }
    if let Some(vk) = media_key(&word) {
        let ok = chord(&[], vk);
        sleep(Duration::from_millis(50));
        return if ok { pressed() } else { Err(format!("could not press {keys}")) };
    }
    let Some((modifiers, vk)) = parse_key(keys) else {
        return if keys.chars().count() == 1 {
            type_text(keys).map(|_| format!("typed {keys}")) // * ( ? ...
        } else {
            Err(format!("unknown key {keys}"))
        };
    };
    if modifiers == [0x5B] && vk == b'L' as u16 {
        return if unsafe { LockWorkStation() }.is_ok() { pressed() } else { Err(format!("could not press {keys}")) };
    }
    if vk == 0x2E && modifiers.contains(&0x11) && modifiers.contains(&0x12) {
        return Err("only you can press ctrl+alt+delete".into());
    }
    allowed()?;
    // a letter into a password field is typing
    if modifiers.iter().all(|&m| m == 0x10) && (matches!(vk, 0x30..=0x5A) || vk >= 0xBA) && focus().secret {
        return Err("that is a password field: type it yourself".into());
    }
    let h = foreground();
    if modifiers == [0x12] && matches!(vk, 0x25 | 0x27) && browser_class(&class_of(h)) && !can_turn(h, if vk == 0x25 { "Back" } else { "Forward" }) {
        return Err(format!("there is no page to go {} to", if vk == 0x25 { "back" } else { "forward" }));
    }
    notepad_settles(1000);
    if matches!(vk, 0x0D | 0x1B) && in_notepads_rest() {
        *locked(&CLOSING) = Some(Instant::now());
    }
    reaches(|| foreground() as u64)?;
    // ctrl+f, g and h open a box in the new Notepad, the first time after 0.2 s: until then letters would go into the text
    let opens = modifiers == [0x11] && matches!(vk, 0x46..=0x48) && class_of(focus_window()) == NOTEPAD_FIELD;
    // "/" alone starts a search in many pages: the key of an English keyboard would be "#" on a German one
    let (modifiers, vk) = Some(h).filter(|_| modifiers.is_empty()).and_then(|h| sign_key(vk, layout_of(h))).unwrap_or((modifiers, vk));
    let_go();
    let ok = chord(&modifiers, vk);
    sleep(Duration::from_millis(60));
    if opens {
        wait(1000, in_notepads_rest);
    }
    if ok { pressed() } else { Err(format!("could not press {keys}")) }
}

/// One screenful of the front window.
pub fn scroll(down: bool) -> Result<String, String> {
    allowed()?;
    // the wheel goes to whatever is under the pointer, so aim at the front window
    let (x, y) = frame_rect(foreground()).map(|r| rect(r).mid()).unwrap_or_else(pointer);
    let_go();
    let mut ok = send(&[move_to(x as i32, y as i32)]);
    for _ in 0..6 {
        sleep(Duration::from_millis(8));
        ok &= send(&[mouse(0, 0, if down { -120 } else { 120 }, MOUSEEVENTF_WHEEL)]);
    }
    let way = if down { "down" } else { "up" };
    if ok { Ok(format!("scrolled {way}")) } else { Err("could not scroll".into()) }
}

// ---------------------------------------------------------------- apps and places

fn taken(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0.cast_const().cast())) };
    s
}

fn installed() -> windows::core::Result<Vec<App>> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = vec![];
        loop {
            let mut one = [None];
            if items.Next(&mut one, None).is_err() {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let (Ok(name), Ok(id)) = (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) else { continue };
            out.push(App { name: one_line(&taken(name)), id: taken(id) });
        }
        Ok(out)
    }
}
/// Once per name, without links to web pages and uninstallers that sit in the start menu.
fn tidy(mut apps: Vec<App>) -> Vec<App> {
    apps.retain(|a| {
        let (name, id) = (a.name.to_lowercase(), a.id.to_lowercase());
        !name.is_empty() && !name.starts_with("uninstall") && !id.starts_with("http") && ![".txt", ".htm", ".html", ".url", ".chm", ".pdf"].iter().any(|e| id.ends_with(e))
    });
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by_key(|a| a.name.to_lowercase());
    apps
}
/// Every app a person could start, once per name. Kept in memory after the first call.
pub fn apps() -> Vec<App> {
    static APPS: Mutex<Vec<App>> = Mutex::new(vec![]);
    let mut kept = locked(&APPS);
    if kept.is_empty() {
        *kept = tidy(shell(Duration::from_secs(10), || installed().unwrap_or_default()).unwrap_or_default());
    }
    kept.clone()
}
/// What stands for the program of an installed app: the id that Windows gives it.
pub fn opens_program(app: &App) -> String {
    app.id.clone()
}
/// Names of the apps that have a window open.
pub fn open_apps() -> Vec<String> {
    let mut names: Vec<String> = app_windows().into_iter().map(|h| program(h).0).collect();
    names.sort();
    names.dedup();
    names
}

/// The id a window carries for the start menu, "" for most desktop programs.
fn window_app_id(h: isize) -> String {
    const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
    let value = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd(h)).and_then(|s| s.GetValue(&APP_ID)) };
    value.map(|v| v.to_string()).unwrap_or_default()
}
/// Whether a window (program name for people and for the system, title, app id) belongs to this app.
fn belongs(app: &App, name: &str, exe: &str, title: &str, id: &str) -> bool {
    let (want, title) = (app.name.to_lowercase(), title.to_lowercase());
    (!id.is_empty() && id.eq_ignore_ascii_case(&app.id))
        || name.to_lowercase() == want
        || (app.id.to_lowercase().ends_with(".exe") && stem(&app.id) == exe)
        || title == want
        || title.ends_with(&format!(" - {want}"))
}
fn is_of(app: &App, h: isize) -> bool {
    let (name, exe) = program(h);
    belongs(app, &name, &exe, &title_of(h), &window_app_id(h))
}

/// The start menu, the quick settings, the view of all windows and the like let nothing else come to the front while they are open.
pub fn leave_panel() {
    let front = || class_of(foreground());
    let settled = || wait(500, || !["", "ForegroundStaging"].contains(&front().as_str())); // between two windows
    settled();
    let open = || [CORE, "ControlCenterWindow", "XamlExplorerHostIslandWindow", "MultitaskingViewFrame"].contains(&front().as_str());
    // a click elsewhere closes them too, a moment later: Esc would then reach the window behind
    if open() && !wait(250, || !open()) {
        let_go(); // with Ctrl or Alt still held, Esc means something else
        // one that is still sliding in does not hear it
        for _ in 0..3 {
            chord(&[], 0x1B);
            if wait(1000, || !open()) {
                break;
            }
        }
    }
    settled(); // else the window behind comes only after what is opened now
}

fn to_front(h: isize) -> bool {
    leave_panel();
    if unsafe { IsIconic(hwnd(h)) }.as_bool() {
        let _ = unsafe { ShowWindowAsync(hwnd(h), SW_RESTORE) };
    }
    // Windows lets only the program with the last input take the front: an empty mouse event counts
    send(&[mouse(0, 0, 0, MOUSE_EVENT_FLAGS(0))]);
    let _ = unsafe { SetForegroundWindow(hwnd(h)) };
    if wait(200, || foreground() == h) {
        return true;
    }
    ask(Duration::from_millis(500), move |uia| {
        let _ = unsafe { uia.ElementFromHandle(hwnd(h)).and_then(|e| e.SetFocus()) };
    });
    let _ = unsafe { SetForegroundWindow(hwnd(h)) };
    wait(200, || foreground() == h)
}

/// An app id, a folder, a file or an address. Never text of the AI with parameters.
fn shell_open(what: String) -> bool {
    leave_panel();
    send(&[mouse(0, 0, 0, MOUSE_EVENT_FLAGS(0))]); // so that what opens may come to the front
    // a call that does not return is Windows asking the user something: it was started
    shell(Duration::from_secs(5), move || unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) }.0 as isize > 32).unwrap_or(true)
}

/// Brings its window to the front, or starts it. Returns when it has the keyboard, after 11 s at the latest.
pub fn open_app(app: &App) -> Result<String, String> {
    let opened = format!("opened {}", app.name);
    let missed = format!("{} did not come to the front", app.name);
    let wanted = app.clone();
    let told = shell(Duration::from_secs(2), move || {
        let all = app_windows();
        (all.iter().copied().find(|&h| is_of(&wanted, h)), all)
    });
    // one that is just closing still comes to the front, and one that has come can lose it again
    let stays = |h: isize| !wait(150, || foreground() != h);
    if let Some(h) = told.as_ref().and_then(|t| t.0) {
        if to_front(h) && stays(h) {
            return Ok(opened);
        }
        if app_windows().contains(&h) {
            return Err(missed);
        }
    }
    let before = told.map(|t| t.1);
    if !shell_open(format!("shell:AppsFolder\\{}", app.id)) {
        return Err(format!("no app named {}", app.name));
    }
    let wanted = app.clone();
    let there = shell(Duration::from_secs(8), move || {
        let (start, mut came) = (Instant::now(), 0);
        wait(7500, || {
            let h = foreground();
            // a window that was not there before is the new app, whatever it calls itself
            let new = h != 0 && before.as_ref().is_some_and(|b| !b.contains(&h)) && start.elapsed() > Duration::from_secs(1) && app_windows().contains(&h);
            // one that Windows still hides loses the front again
            if h != 0 && !cloaked(h) && (new || is_of(&wanted, h)) {
                came = h;
                return true;
            }
            if let Some(w) = app_windows().into_iter().find(|w| before.as_ref().is_none_or(|b| !b.contains(w)) && is_of(&wanted, *w)) {
                to_front(w);
            }
            false
        });
        came
    });
    let Some(h) = there.filter(|h| *h != 0) else { return Err(missed) };
    // an app from the store gets its content later than its frame
    wait(3000, || class_of(h) != FRAME || child_windows(h).iter().any(|&c| class_of(c) == CORE));
    if stays(h) { Ok(opened) } else { Err(missed) }
}

/// Only http and https, with nothing in it that could end the address early on a command line.
fn web_address(url: &str) -> Option<String> {
    let low = url.to_ascii_lowercase();
    let rest = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://"))?;
    if rest.is_empty() || rest.starts_with('/') || url.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(url.replace(' ', "%20").replace('"', "%22"))
}
/// Only http and https.
pub fn open_url(url: &str) -> Result<String, String> {
    let address = web_address(url).ok_or("bad url")?;
    if shell_open(address) { Ok(format!("opened {url}")) } else { Err(format!("could not open {url}")) }
}

/// The program of the browser that opens links.
pub fn browser_for_links() -> Option<String> {
    let mut path = [0u16; 1024];
    let mut n = path.len() as u32;
    let found = unsafe { AssocQueryStringW(ASSOCF(ASSOCF_IS_PROTOCOL.0 | ASSOCF_NOTRUNCATE.0), ASSOCSTR_EXECUTABLE, w!("https"), w!("open"), Some(PWSTR(path.as_mut_ptr())), &mut n) };
    let end = path.iter().position(|c| *c == 0)?;
    (found.is_ok() && end > 0).then(|| String::from_utf16_lossy(&path[..end]))
}
/// In this browser and no other.
pub fn open_url_in(program: &str, url: &str) -> Result<String, String> {
    let address = web_address(url).ok_or("bad url")?;
    leave_panel();
    send(&[mouse(0, 0, 0, MOUSE_EVENT_FLAGS(0))]); // as in shell_open
    std::process::Command::new(program).arg(address).spawn().map(|_| format!("opened {url}")).map_err(|_| format!("could not open {url}"))
}
/// A menu is open, also one that has not taken the keyboard. Yes if the app does not tell.
pub fn menu_open() -> Option<bool> {
    // the menus of Windows itself, also when only their bar has the keys
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let told = unsafe { GetGUIThreadInfo(0, &mut g) };
    if told.is_ok() && [GUI_INMENUMODE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE].into_iter().any(|mode| g.flags.contains(mode)) {
        return Some(true);
    }
    menu_in(foreground())
}
fn menu_in(h: isize) -> Option<bool> {
    if !answers(h) {
        return Some(true);
    }
    // every other kind draws them in a window of its own, whose owner is the app's or the front one, or inside the front window.
    // The frame of a Store app belongs to another program than what is in it.
    let mut pids = vec![pid_of(h)];
    pids.extend(child_windows(h).into_iter().filter(|&c| class_of(c) == CORE).map(pid_of));
    let apps = app_windows();
    let small = top_windows().into_iter().filter(|&w| {
        let owned = unsafe { GetAncestor(hwnd(w), GA_ROOTOWNER) }.0 as isize == h;
        w != h && (owned || (pids.contains(&pid_of(w)) && (popup_class(w) || !apps.contains(&w))))
    });
    let windows: Vec<(isize, bool)> = small.map(|w| (w, true)).chain([(h, false)]).collect();
    let found = ask(Duration::from_millis(900), move |uia| {
        let end = Instant::now() + Duration::from_millis(600);
        let request = request(uia, TreeScope(TreeScope_Element.0 | TreeScope_Children.0)).ok()?;
        unsafe { request.AddProperty(UIA_ExpandCollapseExpandCollapseStatePropertyId) }.ok()?;
        let mut read = true;
        for (w, small) in windows {
            match shows_menu(uia, &request, w, small, end) {
                Some(true) => return Some(true),
                Some(false) => {}
                // one that has just closed is no menu any more
                None => read &= small && !unsafe { IsWindowVisible(hwnd(w)) }.as_bool(),
            }
        }
        read.then_some(false)
    });
    Some(found.flatten().unwrap_or(true))
}
/// Whether there is an open menu in this window, `small` for one beside the front window. None: not all of it could be read.
/// Pages and lists are left out: a page has menus of its own, and both can be endless.
fn shows_menu(uia: &IUIAutomation, request: &IUIAutomationCacheRequest, window: isize, small: bool, end: Instant) -> Option<bool> {
    let kind = |e: &IUIAutomationElement| unsafe { e.CachedControlType() }.map(|k| k.0).unwrap_or(0);
    let is_open = |e: &IUIAutomationElement, parent: i32| {
        let state = unsafe { e.GetCachedPropertyValue(UIA_ExpandCollapseExpandCollapseStatePropertyId) }.ok().and_then(|v| i32::try_from(&v).ok());
        of_open_menu(kind(e), parent, small, state == Some(ExpandCollapseState_Expanded.0))
    };
    let root = unsafe { uia.ElementFromHandle(hwnd(window)) }.ok()?;
    let root = unsafe { root.BuildUpdatedCache(request) }.ok()?;
    if is_open(&root, 0) {
        return Some(true);
    }
    let mut queue = VecDeque::from([root]);
    let mut read = true;
    while let Some(e) = queue.pop_front() {
        for child in cached_children(&e) {
            if !small && yes_property(&child, UIA_IsOffscreenPropertyId) {
                continue;
            }
            if is_open(&child, kind(&e)) {
                return Some(true);
            }
            if !matches!(
                UIA_CONTROLTYPE_ID(kind(&child)),
                UIA_DocumentControlTypeId | UIA_ListControlTypeId | UIA_TreeControlTypeId | UIA_DataGridControlTypeId | UIA_TableControlTypeId | UIA_TextControlTypeId | UIA_EditControlTypeId | UIA_ImageControlTypeId | UIA_ButtonControlTypeId | UIA_ScrollBarControlTypeId
            ) {
                if Instant::now() > end {
                    return None;
                }
                match unsafe { child.BuildUpdatedCache(request) } {
                    Ok(built) => queue.push_back(built),
                    Err(_) => read = false,
                }
            }
        }
    }
    read.then_some(false)
}
/// Whether a control, by its kind and that of what it is in, belongs to an open menu. The entries of a menu bar always show.
fn of_open_menu(kind: i32, parent: i32, small: bool, expanded: bool) -> bool {
    match UIA_CONTROLTYPE_ID(kind) {
        UIA_MenuControlTypeId => true,
        UIA_MenuItemControlTypeId => expanded || parent == UIA_MenuItemControlTypeId.0 || (small && parent != UIA_MenuBarControlTypeId.0),
        _ => false,
    }
}

#[derive(Debug, PartialEq)]
enum Place {
    Folder(&'static str),
    Settings(&'static str),
}
/// "my downloads folder" or "display settings" as something to open.
fn place(text: &str) -> Option<Place> {
    let mut name = text.trim().to_lowercase();
    for start in ["my ", "the "] {
        if let Some(rest) = name.strip_prefix(start) {
            name = rest.into();
        }
    }
    if let Some(page) = name.strip_suffix(" settings") {
        let find = |p: &str| {
            Some(match p {
                "wi-fi" | "wifi" => "network-wifi",
                "bluetooth" => "bluetooth",
                "network" => "network-status",
                "display" => "display",
                "sound" => "sound",
                "battery" => "batterysaver",
                "keyboard" => "typing",
                "trackpad" | "touchpad" => "devices-touchpad",
                "appearance" => "colors",
                "wallpaper" => "personalization-background",
                "dock" | "taskbar" | "desktop & dock" => "taskbar",
                "notification" => "notifications",
                "general" => "about",
                "focus" => "quiethours",
                "accessibility" => "easeofaccess-display",
                "privacy" => "privacy",
                "storage" => "storagesense",
                "software update" => "windowsupdate",
                _ => return None,
            })
        };
        return find(page).or_else(|| find(page.strip_suffix('s').unwrap_or(page))).map(Place::Settings);
    }
    let name = name.strip_suffix(" folder").unwrap_or(&name);
    ["Downloads", "Documents", "Desktop", "Home"].into_iter().find(|f| f.eq_ignore_ascii_case(name)).map(Place::Folder)
}

fn known_folder(id: windows::core::GUID) -> Option<PathBuf> {
    let p = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) }.ok()?;
    let s = taken(p);
    (!s.is_empty()).then(|| s.into())
}

/// "Downloads", "Documents", "Desktop", "Home", "Applications", or a settings page such as "Wi-Fi settings".
/// None: no such place.
pub fn open_place(name: &str) -> Option<Result<String, String>> {
    let (address, app) = match place(name)? {
        Place::Settings(page) => (format!("ms-settings:{page}"), "Settings"),
        Place::Folder(folder) => {
            let id = match folder {
                "Downloads" => FOLDERID_Downloads,
                "Documents" => FOLDERID_Documents,
                "Desktop" => FOLDERID_Desktop,
                _ => FOLDERID_Profile,
            };
            (known_folder(id)?.to_string_lossy().into_owned(), "File Explorer")
        }
    };
    let before = front();
    if !shell_open(address) {
        return Some(Err(if app == "Settings" { format!("{name} did not come to the front") } else { "the folder did not open".into() }));
    }
    // already there: the title changes, or it was that page
    wait(if before.app == app { 1000 } else { 4000 }, || {
        let now = front();
        now.app == app && (before.app != app || now.window != before.window)
    });
    sleep(Duration::from_millis(150));
    Some(if front().app == app { Ok(format!("opened {name}")) } else { Err(format!("{name} did not come to the front")) })
}

// ---------------------------------------------------------------- the window in front

/// Where a window goes, inside the work area of its screen. None: no such change.
fn tile(how: &str, now: Rect, area: Rect, scale: f64) -> Option<Rect> {
    let (w, h) = (area.w, area.h);
    let scaled = |by: f64| {
        let (nw, nh) = (w.min((now.w * by).max(300.0 * scale)), h.min((now.h * by).max(200.0 * scale)));
        let (mx, my) = now.mid();
        Rect::new((mx - nw / 2.0).max(area.x).min(area.x + w - nw), (my - nh / 2.0).max(area.y).min(area.y + h - nh), nw, nh)
    };
    let (mx, my) = area.mid();
    Some(match how {
        "left" => Rect::new(area.x, area.y, w / 2.0, h),
        "right" => Rect::new(mx, area.y, w / 2.0, h),
        "top" => Rect::new(area.x, area.y, w, h / 2.0),
        "bottom" => Rect::new(area.x, my, w, h / 2.0),
        "maximize" => area,
        "center" => Rect::new(mx - now.w / 2.0, my - now.h / 2.0, now.w, now.h),
        "bigger" => scaled(1.3),
        "smaller" => scaled(1.0 / 1.3),
        _ => return None,
    })
}

fn style(h: isize) -> u32 {
    unsafe { GetWindowLongW(hwnd(h), GWL_STYLE) as u32 }
}
fn full_screen(h: isize) -> bool {
    let (Some(r), a) = (outer_rect(h).map(rect), display_of(h).area) else { return false };
    style(h) & WS_CAPTION.0 != WS_CAPTION.0 && r.x <= a.x && r.y <= a.y && r.x + r.w >= a.x + a.w && r.y + r.h >= a.y + a.h
}
/// F11, only where it means full screen: Word uses it for something else.
fn turn_full_screen(h: isize, on: bool) -> bool {
    if full_screen(h) == on {
        return true;
    }
    let exe = program(h).1;
    if !(browser_class(&class_of(h)) || exe == "explorer" || exe == "windowsterminal") {
        return false;
    }
    let_go();
    chord(&[], 0x7A) && wait(2000, || full_screen(h) == on)
}
/// `seen` is what the user should see; the invisible border is added around it.
fn put(h: isize, seen: Rect) -> bool {
    let (Some(outer), Some(frame)) = (outer_rect(h), frame_rect(h)) else { return false };
    let (left, top) = (frame.left - outer.left, frame.top - outer.top);
    let (right, bottom) = (outer.right - frame.right, outer.bottom - frame.bottom);
    let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS; // async: a hung program cannot block us
    if style(h) & WS_THICKFRAME.0 == 0 {
        flags |= SWP_NOSIZE;
    }
    let (x, y) = (seen.x.round() as i32 - left, seen.y.round() as i32 - top);
    let (w, height) = (seen.w.round() as i32 + left + right, seen.h.round() as i32 + top + bottom);
    unsafe { SetWindowPos(hwnd(h), None, x, y, w, height, flags) }.is_ok()
}

/// left, right, top, bottom, maximize, center, bigger, smaller, fullscreen, exit fullscreen, minimize.
pub fn window(how: &str) -> Result<String, String> {
    let kind = how.trim().to_lowercase();
    let h = foreground();
    if h == 0 || matches!(class_of(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return Err("no window in front".into());
    }
    allowed()?;
    let zoomed = || unsafe { IsZoomed(hwnd(h)) }.as_bool();
    let show = |command| {
        let _ = unsafe { ShowWindowAsync(hwnd(h), command) };
    };
    let stayed = || "the window stayed full screen".to_string();
    match kind.as_str() {
        "fullscreen" => return if turn_full_screen(h, true) { Ok("window is full screen".into()) } else { Err("this window cannot be full screen".into()) },
        "exit fullscreen" => return if turn_full_screen(h, false) { Ok("window is no longer full screen".into()) } else { Err(stayed()) },
        "minimize" => {
            if full_screen(h) && !turn_full_screen(h, false) {
                return Err(stayed());
            }
            show(SW_MINIMIZE);
            let done = wait(1500, || unsafe { IsIconic(hwnd(h)) }.as_bool());
            return if done { Ok("window minimized".into()) } else { Err("this window cannot be minimized".into()) };
        }
        _ => {}
    }
    if tile(&kind, Rect::default(), Rect::default(), 1.0).is_none() {
        return Err(format!("unknown window change {how}"));
    }
    if full_screen(h) && !turn_full_screen(h, false) {
        return Err(stayed());
    }
    if kind == "maximize" && style(h) & WS_MAXIMIZEBOX.0 != 0 {
        show(SW_MAXIMIZE);
        if wait(1000, zoomed) {
            return Ok("window: maximize".into());
        }
    }
    if zoomed() {
        show(SW_RESTORE);
        wait(1000, || !zoomed());
    }
    let cannot = || "this window cannot be moved".to_string();
    let now = frame_rect(h).map(rect).ok_or_else(cannot)?;
    let on = display_of(h);
    let mut goal = tile(&kind, now, on.work, on.scale).ok_or_else(cannot)?;
    let close = 30.0 * on.scale;
    let there = |r: Rect, goal: Rect| (r.x - goal.x).abs() < close && (r.y - goal.y).abs() < close;
    let sized = |r: Rect, goal: Rect| (r.w - goal.w).abs() < close && (r.h - goal.h).abs() < close;
    let got = |goal: Rect| {
        let mut r = now;
        wait(300, || {
            r = frame_rect(h).map(rect).unwrap_or(r);
            there(r, goal) && sized(r, goal)
        });
        r
    };
    // twice: a size that did not fit at the old place fits at the new one, and another scale resizes the window
    if !put(h, goal) {
        return Err(cannot());
    }
    sleep(Duration::from_millis(30));
    put(h, goal);
    let mut r = got(goal);
    let area = on.work;
    if r.x + r.w > area.x + area.w + 5.0 || r.y + r.h > area.y + area.h + 5.0 {
        // wider than asked for: keep all of it on the screen
        goal.x = r.x.min(area.x + area.w - r.w).max(area.x);
        goal.y = r.y.min(area.y + area.h - r.h).max(area.y);
        put(h, Rect::new(goal.x, goal.y, r.w, r.h));
        sleep(Duration::from_millis(60));
        r = frame_rect(h).map(rect).unwrap_or(r);
    }
    // some apps have a smallest size, so the place counts
    if !there(r, goal) {
        return Err("the window did not move there".into());
    }
    Ok(format!("window: {kind}{}", if sized(r, goal) { "" } else { ", but the app does not allow that size" }))
}

// ---------------------------------------------------------------- menus

/// "&File" → "File", "Save\tCtrl+S" → "Save"
fn menu_title(raw: &str) -> String {
    let name = raw.split('\t').next().unwrap_or("");
    one_line(&name.replace("&&", "\u{0}").replace('&', "").replace('\u{0}', "&")).trim().to_string()
}
/// The old menu bars of Windows itself: read and chosen without opening them.
fn classic_menu(window: isize, bar: HMENU, names: &[String], how: Menu) -> Result<String, String> {
    let title = |m: HMENU, i: i32| {
        let mut b = [0u16; 256];
        unsafe { GetMenuStringW(m, i as u32, Some(&mut b), MF_BYPOSITION) };
        menu_title(&wide(&b))
    };
    let count = |m: HMENU| unsafe { GetMenuItemCount(Some(m)) }.max(0);
    // many apps grey their items out, or fill a menu, only when it is about to be shown
    let shown = |message: u32, m: HMENU, place: i32| {
        unsafe { SendMessageTimeoutW(hwnd(window), message, WPARAM(m.0 as usize), LPARAM(place as isize), SMTO_ABORTIFHUNG, 500, None) };
    };
    shown(WM_INITMENU, bar, 0);
    let (mut level, mut chosen, mut way): (HMENU, Option<(HMENU, i32)>, MenuPath) = (bar, None, MenuPath::new(how));
    for name in names {
        let titles: Vec<String> = (0..count(level)).map(|i| title(level, i)).collect();
        let i = way.take(name, &titles)?;
        chosen = Some((level, i as i32));
        level = unsafe { GetSubMenu(level, i as i32) };
        if !level.is_invalid() {
            shown(WM_INITMENUPOPUP, level, i as i32);
        }
    }
    let path = way.shown();
    let Some((menu, i)) = chosen else { return Err(format!("could not choose {path}")) };
    if !level.is_invalid() {
        return Err(way.is_menu(&(0..count(level)).map(|i| title(level, i)).collect::<Vec<_>>()));
    }
    if unsafe { GetMenuState(menu, i as u32, MF_BYPOSITION) } & (MF_GRAYED.0 | MF_DISABLED.0) != 0 {
        return Err(format!("“{path}” is greyed out now"));
    }
    if let Some(done) = how.ends(&path, &names.join(" > ")) {
        return done;
    }
    let id = unsafe { GetMenuItemID(menu, i) };
    if id == 0 || id == u32::MAX || unsafe { PostMessageW(Some(hwnd(window)), WM_COMMAND, WPARAM(id as usize), LPARAM(0)) }.is_err() {
        return Err(format!("could not choose {path}"));
    }
    sleep(Duration::from_millis(120));
    Ok(format!("chose {path}"))
}

fn current_name(e: &IUIAutomationElement) -> String {
    menu_title(&unsafe { e.CurrentName() }.map(|s| s.display().to_string()).unwrap_or_default())
}
/// The items that a menu item shows once it is open.
fn opened_items(uia: &IUIAutomation, window: isize, item: &IUIAutomationElement, items: &IUIAutomationCondition) -> Vec<IUIAutomationElement> {
    let mut found = vec![];
    wait(400, || {
        found = all_of(item, TreeScope_Descendants, items);
        if found.is_empty() && let Some(menus) = of_kind(uia, UIA_MenuControlTypeId) {
            for w in popups(window).into_iter().chain([window]) {
                let Ok(root) = (unsafe { uia.ElementFromHandle(hwnd(w)) }) else { continue };
                // a popup may itself be the menu
                for m in all_of(&root, TreeScope_Subtree, &menus) {
                    found.extend(all_of(&m, TreeScope_Children, items));
                }
                if !found.is_empty() {
                    break;
                }
            }
        }
        !found.is_empty()
    });
    found
}
/// Menu bars drawn by the app: each level has to be opened to be read.
fn drawn_menu(uia: &IUIAutomation, window: isize, names: &[String], how: Menu, opened: &mut Vec<IUIAutomationExpandCollapsePattern>) -> Result<String, String> {
    let none = || "this app has no menu bar".to_string();
    let root = unsafe { uia.ElementFromHandle(hwnd(window)) }.map_err(|_| none())?;
    let (bars, items) = (of_kind(uia, UIA_MenuBarControlTypeId).ok_or_else(none)?, of_kind(uia, UIA_MenuItemControlTypeId).ok_or_else(none)?);
    // the title bar has a menu bar of its own with the window menu
    let mut level: Vec<IUIAutomationElement> = all_of(&root, TreeScope_Descendants, &bars)
        .iter()
        .filter(|b| !current_name(b).starts_with("System"))
        .flat_map(|b| all_of(b, TreeScope_Children, &items))
        .collect();
    if level.is_empty() {
        return Err(none());
    }
    let mut way = MenuPath::new(how);
    for (n, name) in names.iter().enumerate() {
        let titles: Vec<String> = level.iter().map(current_name).collect();
        let item = level[way.take(name, &titles)?].clone();
        let path = way.shown();
        if !unsafe { item.CurrentIsEnabled() }.is_ok_and(|b| b.as_bool()) {
            return Err(format!("“{path}” is greyed out now"));
        }
        let submenu = pattern::<IUIAutomationExpandCollapsePattern>(&item, UIA_ExpandCollapsePatternId)
            .filter(|p| unsafe { p.CurrentExpandCollapseState() }.is_ok_and(|s| s != ExpandCollapseState_LeafNode));
        if n + 1 < names.len() {
            match &submenu {
                Some(p) => {
                    let _ = unsafe { p.Expand() };
                    opened.push(p.clone());
                }
                // it may be a command
                None if how != Menu::Choose => return Err(format!("“{path}” is no menu that can be looked into")),
                None => {
                    activate(&item);
                }
            }
            level = opened_items(uia, window, &item, &items);
            continue;
        }
        if let Some(p) = submenu {
            let _ = unsafe { p.Expand() };
            opened.push(p);
            return Err(way.is_menu(&opened_items(uia, window, &item, &items).iter().map(current_name).collect::<Vec<_>>()));
        }
        if let Some(done) = how.ends(&path, &names.join(" > ")) {
            return done;
        }
        return match activate(&item) {
            Some(Ok(())) => Ok(format!("chose {path}")),
            Some(Err(x)) if timed_out(&x) => {
                Err(format!("chose {path}, but the app has not answered yet: it may have opened a dialog, look at SCREEN before going on"))
            }
            _ => Err(format!("could not choose {path}")),
        };
    }
    Err(none())
}

/// "Format > Font…": an item of the menu bar of the front app. The error lists the names that exist.
pub fn menu(path: &str, how: Menu) -> Result<String, String> {
    let names: Vec<String> = path.split('>').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
    let h = foreground();
    if h == 0 {
        return Err("this app has no menu bar".into());
    }
    if names.len() < 2 {
        return Err("menu needs a path like “Format > Font”".into());
    }
    allowed()?;
    let bar = unsafe { GetMenu(hwnd(h)) };
    if !bar.is_invalid() && unsafe { GetMenuItemCount(Some(bar)) } > 0 {
        return classic_menu(h, bar, &names, how);
    }
    ask(Duration::from_secs(4), move |uia| {
        let mut opened = vec![];
        let done = drawn_menu(uia, h, &names, how, &mut opened);
        if done.is_err() || how == Menu::Find {
            for p in opened.iter().rev() {
                let _ = unsafe { p.Collapse() };
            }
        }
        sleep(Duration::from_millis(120));
        done
    })
    .unwrap_or_else(|| Err("the app has not answered yet: look at SCREEN before going on".into()))
}

// ---------------------------------------------------------------- the rest

fn grab(area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height, // top down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let pixels = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|bitmap| {
            let old = SelectObject(memory, bitmap.into());
            SetStretchBltMode(memory, HALFTONE);
            let _ = SetBrushOrgEx(memory, 0, 0, None);
            let ok = StretchBlt(memory, 0, 0, width, height, Some(screen), area.x as i32, area.y as i32, area.w as i32, area.h as i32, SRCCOPY).as_bool();
            let copy = (ok && !bits.is_null()).then(|| std::slice::from_raw_parts(bits.cast::<u8>(), width as usize * height as usize * 4).to_vec());
            SelectObject(memory, old);
            let _ = DeleteObject(bitmap.into());
            copy
        });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        pixels
    }
}

/// JPEG of one display without Vesper's own windows, scaled so that one pixel is one point.
pub fn screenshot(of: &Display) -> Option<Vec<u8>> {
    // never a picture while a password is being typed
    if of.scale <= 0.0 || focus().secret {
        return None;
    }
    let (w, h) = ((of.area.w / of.scale).round() as i32, (of.area.h / of.scale).round() as i32);
    if !(1..=u16::MAX as i32).contains(&w) || !(1..=u16::MAX as i32).contains(&h) {
        return None;
    }
    crate::win::cover(true);
    let pixels = grab(of.area, w, h);
    crate::win::cover(false);
    let pixels = pixels?;
    let mut jpeg = vec![];
    jpeg_encoder::Encoder::new(&mut jpeg, 70).encode(&pixels, w as u16, h as u16, jpeg_encoder::ColorType::Bgra).ok()?;
    Some(jpeg)
}

fn battery_words(percent: u8, flag: u8, line: u8) -> String {
    // 128: there is no battery, 255: unknown
    if flag & 128 != 0 || percent > 100 {
        return String::new();
    }
    let state = if flag & 8 != 0 { "charging" } else if line == 1 { "plugged in" } else { "not plugged in" };
    format!(", battery {percent}%, {state}")
}
/// ", battery 80 %, charging" or "".
pub fn battery() -> String {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return String::new();
    }
    battery_words(s.BatteryLifePercent, s.BatteryFlag, s.ACLineStatus)
}

/// The system asks for a password or a permission: Vesper keeps its hands still.
pub fn system_prompt_open() -> bool {
    // the permission prompt and the lock screen are on a desktop of their own, which we may not open
    match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) } {
        Ok(desktop) => {
            let _ = unsafe { CloseDesktop(desktop) };
        }
        Err(_) => return true,
    }
    top_windows().into_iter().any(|h| {
        class_of(h) == "Credential Dialog Xaml Host" || matches!(stem(&exe_path(pid_of(h))).as_str(), "consent" | "credentialuibroker" | "logonui" | "smartscreen")
    })
}

pub fn pointer() -> (f64, f64) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x as f64, p.y as f64)
}

/// A program with windows starts without a terminal: for the commands take the one it was called from.
pub fn terminal() {
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// Starts with the computer, or not.
pub fn start_at_login(on: bool) -> Result<(), String> {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let result = if on {
        let exe = std::env::current_exe().map_err(|e| format!("could not find Vesper itself: {e}"))?;
        let command: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, w!("Vesper"), REG_SZ.0, Some(command.as_ptr().cast()), (command.len() * 2) as u32) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, w!("Vesper")) }
    };
    if result == ERROR_SUCCESS || (!on && result == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(format!("Windows did not save the start at sign-in (error {})", result.0))
    }
}

/// The language the computer speaks, "de-DE" or "de_DE.UTF-8".
pub fn language() -> String {
    use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName, MAX_LOCALE_NAME};
    let mut name = [0u16; MAX_LOCALE_NAME as usize];
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, Some(&mut name), 0) };
    String::from_utf16_lossy(&name[..(n.max(1) - 1) as usize])
}

/// Where settings, the speech model and the log are kept; made if missing, readable only by the user.
pub fn data_dir() -> PathBuf {
    // the folder in AppData is readable by its user only
    let base = known_folder(FOLDERID_LocalAppData).or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("Vesper");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_of_the_older_settings() {
        let page = |parts: &[(&str, &str, &str)]| older_page(parts.iter().map(|p| (p.0.into(), p.1.into(), p.2.into()))).map(|p| p.join(" > "));
        let head = [("TextBlock", "SettingsLabel", "Settings"), ("TextBlock", "", "Home"), ("LandmarkTarget", "SettingsSearchBox", ""), ("TextBlock", "", "System"),
            ("ListView", "PagesListView", ""), ("TextBlock", "", "Permissions"), ("TextBlock", "Text", "Display")];
        let body = [("LandmarkTarget", "", ""), ("TextBlock", "PageErrorText", "Some are hidden"), ("TextBlock", "", "Display"), ("TextBlock", "", "Night light")];
        assert_eq!(page(&[&head[..], &body].concat()).as_deref(), Some("System > Display"));
        assert_eq!((page(&head), page(&body)), (None, None), "half of it is no page: Vesper asks");
    }
    #[test]
    fn signs_on_another_keyboard() {
        let on = |id, vk| sign_key(vk, unsafe { LoadKeyboardLayoutW(id, KLF_NOTELLSHELL) }.unwrap());
        assert_eq!((on(w!("00000409"), 0xBF), on(w!("00000407"), 0xBF)), (Some((vec![], 0xBF)), Some((vec![0x10], b'7' as u16))));
        assert_eq!((on(w!("0000040C"), 0xBE), on(w!("00000407"), 0x41)), (Some((vec![0x10], 0xBE)), None)); // French: shift and ";"
    }

    #[test]
    fn keys() {
        assert_eq!(parse_key("cmd+n"), Some((vec![0x11], 0x4E)));
        assert_eq!(parse_key("ctrl+shift+t"), Some((vec![0x11, 0x10], 0x54)));
        assert_eq!(parse_key("cmd++"), parse_key("ctrl+="));
        assert_eq!(parse_key("Page Down"), Some((vec![], 0x22)));
        assert_eq!(parse_key("left arrow"), Some((vec![], 0x25)));
        assert_eq!(parse_key("forward_delete"), Some((vec![], 0x2E)));
        assert_eq!(parse_key("delete"), Some((vec![], 0x08)));
        assert_eq!((parse_key("f1"), parse_key("f12"), parse_key("f")), (Some((vec![], 0x70)), Some((vec![], 0x7B)), Some((vec![], 0x46))));
        for no in ["", "+", "*", "hyper+a", "f13", "banana", "é"] {
            assert_eq!(parse_key(no), None, "{no}");
        }
        assert_eq!((media_key(&letters("Volume Up")), media_key(&letters("play_pause")), media_key("mute")), (Some(0xAF), Some(0xB3), None));
        assert!(extended(0x25) && !extended(0x41));
        assert_eq!((absolute(0, 0, 1920), absolute(1919, 0, 1920), absolute(-1920, -1920, 3840)), (0, 65502, 0));
    }

    #[test]
    fn places() {
        let area = Rect::new(0.0, 0.0, 1440.0, 860.0);
        let now = Rect::new(100.0, 100.0, 800.0, 600.0);
        assert_eq!(tile("left", now, area, 1.0), Some(Rect::new(0.0, 0.0, 720.0, 860.0)));
        assert_eq!(tile("right", now, area, 1.0), Some(Rect::new(720.0, 0.0, 720.0, 860.0)));
        assert_eq!(tile("bottom", now, area, 1.0), Some(Rect::new(0.0, 430.0, 1440.0, 430.0)));
        assert_eq!(tile("maximize", now, area, 1.0), Some(area));
        assert_eq!(tile("center", now, area, 1.0), Some(Rect::new(320.0, 130.0, 800.0, 600.0)));
        let big = tile("bigger", Rect::new(0.0, 0.0, 1400.0, 800.0), area, 1.0).unwrap();
        assert_eq!(big, area);
        let small = tile("smaller", Rect::new(0.0, 0.0, 310.0, 210.0), area, 1.0).unwrap();
        assert_eq!((small.w, small.h), (300.0, 200.0));
        assert_eq!(tile("sideways", now, area, 1.0), None);
        assert_eq!(place("my Downloads folder"), Some(Place::Folder("Downloads")));
        assert_eq!(place("Wi-Fi settings"), Some(Place::Settings("network-wifi")));
        assert_eq!(place("Displays settings"), Some(Place::Settings("display")));
        assert_eq!(place("the sound settings"), Some(Place::Settings("sound")));
        assert_eq!((place("applications"), place("settings"), place("moon settings")), (None, None, None));
        assert_eq!(web_address("HTTPS://example.com/a b\"c"), Some("HTTPS://example.com/a%20b%22c".into()));
        for bad in ["file:///c:/x.exe", "C:\\x.exe", "ms-settings:display", "https://", "http:///x", "https://a\n"] {
            assert_eq!(web_address(bad), None, "{bad}");
        }
    }

    fn control(kind: UIA_CONTROLTYPE_ID, name: &str, x: f64, children: Vec<Node>) -> Node {
        Node { kind: kind.0, name: name.into(), area: Rect::new(x, 10.0, 20.0, 20.0), children, ..Default::default() }
    }

    #[test]
    fn screen_lines() {
        let inner = control(UIA_TextControlTypeId, "Save", 110.0, vec![]);
        let password = Node { password: true, value: "hunter2".into(), ..control(UIA_EditControlTypeId, "Key", 150.0, vec![]) };
        let row = control(UIA_ListItemControlTypeId, "a.txt", 190.0, vec![control(UIA_TextControlTypeId, "a.txt", 190.0, vec![])]);
        let far = control(UIA_HyperlinkControlTypeId, "Far", 5000.0, vec![]);
        let nameless = control(UIA_ButtonControlTypeId, "", 110.0, vec![]);
        let button = control(UIA_ButtonControlTypeId, "Save", 110.0, vec![inner]);
        let top = control(UIA_PaneControlTypeId, "pane", 100.0, vec![far, button, password, row, nameless]);
        let on = Display { area: Rect::new(100.0, 0.0, 800.0, 600.0), work: Rect::default(), scale: 2.0 };
        let s = screen_of("Notepad", on.area, vec![top], &on);
        assert_eq!(
            s.text,
            "front app: Notepad\n0 Button \"Save\" (10,10)\n1 TextField \"Key | password field\" (30,10)\n2 Cell \"a.txt\" (50,10)\n\
             3 StaticText \"a.txt\" (50,10)\n4 Link \"Far\" (not visible, scroll to it)"
        );
        assert_eq!((s.elements.len(), s.elements[4].label.as_str()), (5, "Far"));
    }

    #[test]
    fn parts_of_an_open_menu() {
        let (bar, menu, item, group) = (UIA_MenuBarControlTypeId.0, UIA_MenuControlTypeId.0, UIA_MenuItemControlTypeId.0, UIA_GroupControlTypeId.0);
        for small in [true, false] {
            // the entries of a bar, one of them open, a menu, and a menu in a menu
            assert!(!of_open_menu(bar, 0, small, false) && !of_open_menu(item, bar, small, false) && !of_open_menu(group, item, small, true));
            assert!(of_open_menu(item, bar, small, true) && of_open_menu(menu, group, small, false) && of_open_menu(item, item, small, false));
        }
        // items without a menu around them: in a window of their own they are one
        assert!(of_open_menu(item, group, true, false) && !of_open_menu(item, group, false, false));
    }

    #[test]
    fn words() {
        assert_eq!(role_word(UIA_ComboBoxControlTypeId.0, false, false), Some("PopUpButton"));
        assert_eq!(role_word(UIA_DocumentControlTypeId.0, false, true), None);
        assert_eq!(role_word(UIA_DocumentControlTypeId.0, true, false), Some("TextArea"));
        assert_eq!(role_word(UIA_PaneControlTypeId.0, true, true), None);
        assert_eq!(label("Link", "Titan", "Titan", "https://x", false), "Titan");
        assert_eq!(label("TextField", "Name", "", "a\r\nb", false), "Name | a b");
        assert_eq!(label("Button", &"x".repeat(200), "", "", false).len(), 100);
        assert_eq!(plain_text("a\r\nb\u{2028}c\u{8}\td"), "a\nb\nc\td");
        assert_eq!((menu_title("&Save\tCtrl+S"), menu_title("Tom && Jerry")), ("Save".into(), "Tom & Jerry".into()));
        let titles: Vec<String> = ["Font…", "Find", "Find Next"].map(String::from).to_vec();
        assert_eq!((best_menu("font", &titles), best_menu("find", &titles), best_menu("fi", &titles)), (Some(0), Some(1), None));
        assert!(secrets("keepassxc", "") && secrets("protonpass", "") && secrets("x", "Proton Pass") && !secrets("notepad", "Notepad"));
        assert_eq!(app_name("explorer", Some("Windows Explorer".into())), "File Explorer");
        assert_eq!((app_name("chrome", Some("Google Chrome".into())), app_name("notepad", None)), ("Google Chrome".into(), "Notepad".into()));
        let app = App { name: "Notepad".into(), id: "{1AC14E77}\\notepad.exe".into() };
        assert!(belongs(&app, "Editor", "notepad", "", "") && belongs(&app, "", "", "Untitled - Notepad", "") && !belongs(&app, "Word", "winword", "Notepad notes", ""));
        assert_eq!(battery_words(80, 8, 1), ", battery 80%, charging");
        assert_eq!((battery_words(50, 0, 0), battery_words(255, 128, 1)), (", battery 50%, not plugged in".into(), String::new()));
        let apps = [("Paint", "p"), ("paint", "q"), ("Uninstall X", "u"), ("Help", "http://x")].map(|(n, i)| App { name: n.into(), id: i.into() });
        assert_eq!(tidy(apps.to_vec()).len(), 1);
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod desktop;
