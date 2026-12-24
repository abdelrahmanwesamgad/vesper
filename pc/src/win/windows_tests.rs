//! Desktop integration tests for `pc/src/win/windows.rs`.
//! Each test is `#[ignore]` and runs on a real Windows desktop (e.g. GitHub `windows-latest`)
//! sequentially with `--ignored --test-threads=1`.
use super::*;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tiny_skia::{Color, Pixmap};
use windows::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, SRCCOPY};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MapVirtualKeyW,
    MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_ESCAPE, VK_LWIN, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

fn solid_pixmap(w: u32, h: u32, r: u8, g: u8, b: u8, a: u8) -> Pixmap {
    let mut pm = Pixmap::new(w, h).expect("pixmap");
    pm.fill(Color::from_rgba8(r, g, b, a));
    pm
}

fn send_inputs(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        unsafe {
            let sent = SendInput(inputs, size_of::<INPUT>() as i32);
            assert_eq!(sent as usize, inputs.len(), "SendInput failed");
        }
    }
}

fn mouse_move_input(x: i32, y: i32) -> INPUT {
    unsafe {
        let l = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let t = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let norm = |p: i32, size: i32| ((p as i64 * 65536 + size as i64 - 1) / size as i64) as i32;
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: norm(x - l, w),
                    dy: norm(y - t, h),
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }
}

fn mouse_btn_input(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn vk_input(vk: u16, up: bool, extra: usize) -> INPUT {
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: extra,
            },
        },
    }
}

fn type_unicode(s: &str) {
    let mut v = Vec::new();
    for u in s.encode_utf16() {
        v.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: u,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
        v.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: u,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
    send_inputs(&v);
}

/// Captures a single pixel at desktop `(x, y)` via BitBlt, returning `(r, g, b)`.
unsafe fn capture_pixel(x: i32, y: i32) -> (u8, u8, u8) {
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 1,
                biHeight: -1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(Some(screen), &bmi, DIB_RGB_COLORS, &mut ptr, None, 0)
            .expect("CreateDIBSection");
        let old = SelectObject(dc, bmp.into());
        BitBlt(dc, 0, 0, 1, 1, Some(screen), x, y, SRCCOPY).expect("BitBlt");
        let px = std::slice::from_raw_parts(ptr as *const u8, 4);
        let (b, g, r) = (px[0], px[1], px[2]);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        (r, g, b)
    }
}

fn spawn_watchdog(waker: Waker, secs: u64) -> Arc<AtomicBool> {
    let done = Arc::new(AtomicBool::new(false));
    let d = done.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(secs));
        if !d.load(Ordering::SeqCst) {
            d.store(true, Ordering::SeqCst);
            waker.wake();
        }
    });
    done
}

#[test]
#[ignore]
fn layer_on_screen_and_excluded_from_capture() {
    struct TestApp {
        layer: Layer,
        step: u8,
        results: Arc<Mutex<Vec<(u8, u8, u8)>>>,
    }
    impl App for TestApp {
        fn event(&mut self, _e: Event, _w: &mut Windows) {}
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            match self.step {
                0 => {
                    let mut red = solid_pixmap(200, 200, 255, 0, 0, 255);
                    w.in_recordings(true);
                    w.show(self.layer, 40, 40, &red, None);
                    let px_shown = unsafe { capture_pixel(140, 140) };
                    self.results.lock().unwrap().push(px_shown);

                    // Partial dirty-rect update: green patch inside (50..100, 50..100)
                    for y in 50..100usize {
                        for x in 50..100usize {
                            let i = (y * 200 + x) * 4;
                            red.data_mut()[i..i + 4].copy_from_slice(&[0, 255, 0, 255]);
                        }
                    }
                    w.show(self.layer, 40, 40, &red, Some((50, 50, 50, 50)));
                    let px_green = unsafe { capture_pixel(115, 115) };
                    let px_still_red = unsafe { capture_pixel(60, 60) };
                    self.results.lock().unwrap().push(px_green);
                    self.results.lock().unwrap().push(px_still_red);

                    // Vesper's own pictures, first while recordings show it, then as usual
                    for shown in [true, false] {
                        w.in_recordings(shown);
                        let before = shown_windows();
                        cover(true);
                        let px_covered = unsafe { capture_pixel(115, 115) };
                        cover(false);
                        assert_eq!(shown_windows(), before);
                        self.results.lock().unwrap().push(px_covered);
                    }

                    // Move without painting via place() and verify the green patch shifted.
                    w.in_recordings(true);
                    w.place(self.layer, 80, 80);
                    let px_moved = unsafe { capture_pixel(155, 155) };
                    self.results.lock().unwrap().push(px_moved);
                    w.hide(self.layer);

                    self.step = 1;
                    w.quit();
                    false
                }
                _ => false,
            }
        }
    }

    let results = Arc::new(Mutex::new(Vec::new()));
    let r2 = results.clone();
    run(false, move |w| {
        let layer = w.layer(false);
        Box::new(TestApp { layer, step: 0, results: r2 })
    })
    .expect("run");

    let got = results.lock().unwrap();
    assert_eq!(got.len(), 6);
    let (r, g, b) = got[0];
    assert!(r > 240 && g < 15 && b < 15, "layer red not visible: ({r},{g},{b})");

    let (gr, gg, gb) = got[1];
    assert!(gg > 240 && gr < 15 && gb < 15, "dirty green patch not visible: ({gr},{gg},{gb})");
    let (sr, sg, sb) = got[2];
    assert!(sr > 240 && sg < 15 && sb < 15, "untouched red pixel changed: ({sr},{sg},{sb})");

    for (er, eg, eb) in [got[3], got[4]] {
        assert!(!(eg > 240 && er < 15 && eb < 15), "the layer is in Vesper's own picture: ({er},{eg},{eb})");
    }

    let (mr, mg, mb) = got[5];
    assert!(mg > 240 && mr < 15 && mb < 15, "place() did not move layer: ({mr},{mg},{mb})");
}

#[test]
#[ignore]
fn click_through_layer_reaches_window_below() {
    static UNDER_CLICKED: AtomicBool = AtomicBool::new(false);
    unsafe extern "system" fn under_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == WM_LBUTTONDOWN {
            UNDER_CLICKED.store(true, Ordering::SeqCst);
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(h, m, w, l) }
    }

    UNDER_CLICKED.store(false, Ordering::SeqCst);
    let layer_got_click = Arc::new(AtomicBool::new(false));
    let lgc = layer_got_click.clone();

    struct TestApp {
        under: HWND,
        layer_got_click: Arc<AtomicBool>,
        timed_out: Arc<AtomicBool>,
    }
    impl Drop for TestApp {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.under);
            }
        }
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            if matches!(e, Event::Mouse { .. }) {
                self.layer_got_click.store(true, Ordering::SeqCst);
            }
            if matches!(e, Event::Woken) {
                w.quit();
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if UNDER_CLICKED.load(Ordering::SeqCst) || self.timed_out.load(Ordering::SeqCst) {
                w.quit();
                return false;
            }
            true
        }
    }

    run(false, move |w| {
        let inst: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap().into() };
        let cls = w!("VesperTestUnderWindow");
        unsafe { register_class(inst, cls, under_proc) };
        let under = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                cls,
                w!(""),
                WS_POPUP | WS_VISIBLE,
                60,
                60,
                200,
                200,
                None,
                None,
                Some(inst),
                None,
            )
            .expect("under window")
        };

        let layer = w.layer(false);
        let blue = solid_pixmap(200, 200, 0, 0, 255, 255);
        w.show(layer, 60, 60, &blue, None);
        // Also verify a clickable layer toggled to let_through(true) does not block clicks.
        let toggled = w.layer(true);
        w.let_through(toggled, true);
        w.show(toggled, 60, 60, &blue, None);

        let waker = w.waker();
        let timed_out = spawn_watchdog(waker.clone(), 6);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            send_inputs(&[
                mouse_move_input(160, 160),
                mouse_btn_input(MOUSEEVENTF_LEFTDOWN),
                mouse_btn_input(MOUSEEVENTF_LEFTUP),
            ]);
            thread::sleep(Duration::from_millis(200));
            waker.wake();
        });

        Box::new(TestApp { under, layer_got_click: lgc, timed_out })
    })
    .expect("run");

    assert!(UNDER_CLICKED.load(Ordering::SeqCst), "click did not reach window below");
    assert!(!layer_got_click.load(Ordering::SeqCst), "click-through layer should not receive Mouse");
}

#[test]
#[ignore]
fn clickable_layer_receives_mouse_events_and_capture() {
    let seen = Arc::new(Mutex::new(Vec::<(Layer, Mouse, f64, f64)>::new()));
    let s2 = seen.clone();

    struct TestApp {
        seen: Arc<Mutex<Vec<(Layer, Mouse, f64, f64)>>>,
        timed_out: Arc<AtomicBool>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Mouse { layer, what, x, y } => {
                    self.seen.lock().unwrap().push((layer, what, x, y));
                    if what == Mouse::RightDown {
                        w.quit();
                    }
                }
                Event::Woken => {
                    w.quit();
                }
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if self.timed_out.load(Ordering::SeqCst) {
                w.quit();
                return false;
            }
            false
        }
    }

    let layer_id = Arc::new(Mutex::new(Layer(0)));
    let lid = layer_id.clone();
    run(false, move |w| {
        let l = w.layer(true);
        *lid.lock().unwrap() = l;
        // Opaque on left half (x 0..100), fully transparent on right half.
        let mut pm = Pixmap::new(200, 200).unwrap();
        for y in 0..200usize {
            for x in 0..100usize {
                let i = (y * 200 + x) * 4;
                pm.data_mut()[i..i + 4].copy_from_slice(&[0, 128, 255, 255]);
            }
        }
        w.show(l, 60, 60, &pm, None);

        let waker = w.waker();
        let timed_out = spawn_watchdog(waker.clone(), 6);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            // Click opaque pixel at (100, 120), drag outside layer to (320, 120), release, then right-click.
            send_inputs(&[mouse_move_input(100, 120), mouse_btn_input(MOUSEEVENTF_LEFTDOWN)]);
            thread::sleep(Duration::from_millis(40));
            send_inputs(&[mouse_move_input(320, 120)]);
            thread::sleep(Duration::from_millis(40));
            send_inputs(&[mouse_btn_input(MOUSEEVENTF_LEFTUP)]);
            thread::sleep(Duration::from_millis(40));
            send_inputs(&[
                mouse_move_input(100, 120),
                mouse_btn_input(MOUSEEVENTF_RIGHTDOWN),
                mouse_btn_input(MOUSEEVENTF_RIGHTUP),
            ]);
            thread::sleep(Duration::from_millis(200));
            waker.wake();
        });

        Box::new(TestApp { seen: s2, timed_out })
    })
    .expect("run");

    let layer_id = *layer_id.lock().unwrap();
    let evs = seen.lock().unwrap();
    let has_down = evs
        .iter()
        .any(|&(l, m, x, y)| l == layer_id && m == Mouse::Down && (x - 100.0).abs() <= 2.0 && (y - 120.0).abs() <= 2.0);
    let has_outside_move = evs
        .iter()
        .any(|&(l, m, x, _)| l == layer_id && m == Mouse::Moved && x >= 300.0);
    let has_up = evs
        .iter()
        .any(|&(l, m, x, _)| l == layer_id && m == Mouse::Up && x >= 300.0);
    let has_right = evs
        .iter()
        .any(|&(l, m, x, y)| l == layer_id && m == Mouse::RightDown && (x - 100.0).abs() <= 2.0 && (y - 120.0).abs() <= 2.0);
    assert!(has_down, "missing Mouse::Down in {evs:?}");
    assert!(has_outside_move, "missing captured outside Mouse::Moved in {evs:?}");
    assert!(has_up, "missing Mouse::Up in {evs:?}");
    assert!(has_right, "missing Mouse::RightDown in {evs:?}");
}

#[test]
#[ignore]
fn bar_takes_arabic_typing_and_enter() {
    let typed = Arc::new(Mutex::new(Vec::<String>::new()));
    let entered = Arc::new(Mutex::new(Vec::<String>::new()));
    let closed = Arc::new(AtomicBool::new(false));
    let (t2, e2, c2) = (typed.clone(), entered.clone(), closed.clone());

    struct TestApp {
        typed: Arc<Mutex<Vec<String>>>,
        entered: Arc<Mutex<Vec<String>>>,
        closed: Arc<AtomicBool>,
        timed_out: Arc<AtomicBool>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Typing(s) => self.typed.lock().unwrap().push(s),
                Event::Enter(s) => self.entered.lock().unwrap().push(s),
                Event::BarClosed => {
                    self.closed.store(true, Ordering::SeqCst);
                    w.open_bar(120, 120, 460, 48, 1.0, "Control computer");
                    w.close_bar();
                    w.quit();
                }
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if self.timed_out.load(Ordering::SeqCst) {
                w.quit();
            }
            false
        }
    }

    let sample = "مرحبا Vesper";
    run(false, move |w| {
        // the start menu is open, which holds on to the keyboard; a slow computer needs more than 2 s to open it
        let front = || unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        let (before, until) = (front(), Instant::now() + Duration::from_secs(10));
        send_inputs(&[vk_input(VK_LWIN.0, false, 0), vk_input(VK_LWIN.0, true, 0)]);
        while front() == before && Instant::now() < until {
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_secs(1));
        w.open_bar(120, 120, 460, 48, 1.0, "Control computer");
        let waker = w.waker();
        let timed_out = spawn_watchdog(waker.clone(), 8);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            type_unicode(sample);
            thread::sleep(Duration::from_millis(120));
            send_inputs(&[vk_input(VK_RETURN.0, false, 0), vk_input(VK_RETURN.0, true, 0)]);
            thread::sleep(Duration::from_millis(120));
            send_inputs(&[vk_input(VK_ESCAPE.0, false, 0), vk_input(VK_ESCAPE.0, true, 0)]);
            thread::sleep(Duration::from_millis(200));
            waker.wake();
        });
        Box::new(TestApp { typed: t2, entered: e2, closed: c2, timed_out })
    })
    .expect("run");

    assert!(
        typed.lock().unwrap().iter().any(|s| s == sample),
        "expected Typing({sample:?}), got {:?}; the bar was closed: {} (before Esc was due, if the text is cut: it lost the keyboard)",
        *typed.lock().unwrap(),
        closed.load(Ordering::SeqCst)
    );
    assert_eq!(*entered.lock().unwrap(), vec![sample.to_string()]);
    assert!(closed.load(Ordering::SeqCst), "Esc should emit BarClosed");
}

/// Windows gives the keyboard to the window before, late, and nobody asked for it: once it comes back. What the owner did stays.
#[test]
#[ignore]
fn bar_takes_the_keyboard_back_once() {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, MSG, PM_REMOVE, PeekMessageW, SetForegroundWindow};
    fn in_front() -> (isize, String) {
        let (h, mut b) = (unsafe { GetForegroundWindow() }, [0; 80]);
        let n = unsafe { GetClassNameW(h, &mut b) };
        (h.0 as isize, String::from_utf16_lossy(&b[..n.max(0) as usize]))
    }
    let began = Instant::now();
    let over = Arc::new(AtomicBool::new(false));
    let done = over.clone();
    let looks = thread::spawn(move || {
        let mut last = None;
        while !done.load(Ordering::SeqCst) {
            let now = Some(in_front());
            if now != last {
                println!("{:?} in front: {now:?}", began.elapsed());
                last = now;
            }
            thread::sleep(Duration::from_millis(1));
        }
    });
    struct TestApp(Arc<Mutex<Vec<String>>>, Arc<AtomicBool>, Arc<AtomicBool>, Instant);
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            println!("{:?} {e:?}", self.3.elapsed());
            match e {
                Event::Typing(s) => self.0.lock().unwrap().push(s),
                Event::BarClosed => self.1.store(true, Ordering::SeqCst),
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if self.2.load(Ordering::SeqCst) {
                w.quit();
            }
            false
        }
    }
    for alt in [false, true] {
        let (typed, closed) = (Arc::new(Mutex::new(vec![])), Arc::new(AtomicBool::new(false)));
        let (seen, gone, kept) = (typed.clone(), closed.clone(), Arc::new(AtomicBool::new(false)));
        let still = kept.clone();
        run(false, move |w| {
            let before = unsafe { GetForegroundWindow() }.0 as isize;
            assert!(before != 0, "nothing was in front");
            w.open_bar(120, 120, 460, 48, 1.0, "Control computer");
            let waker = w.waker();
            let timed_out = spawn_watchdog(waker.clone(), 8);
            let lost = gone.clone();
            thread::spawn(move || {
                let leave = || unsafe { SetForegroundWindow(HWND(before as *mut _)) }.as_bool();
                thread::sleep(Duration::from_millis(200));
                if alt {
                    send_inputs(&[vk_input(0x12, false, 0), vk_input(0x12, true, 0)]);
                    thread::sleep(Duration::from_millis(30)); // no hand is faster
                }
                println!("{:?} the window before to the front: {}", began.elapsed(), leave());
                thread::sleep(Duration::from_millis(200));
                still.store(!lost.load(Ordering::SeqCst), Ordering::SeqCst);
                if !alt {
                    type_unicode("back");
                    thread::sleep(Duration::from_millis(200));
                    println!("{:?} and again: {}", began.elapsed(), leave());
                    thread::sleep(Duration::from_millis(200));
                }
                waker.wake();
            });
            Box::new(TestApp(seen, gone, timed_out, began))
        })
        .expect("run");
        // quit() leaves its message to this thread, and the next round would end at once
        while unsafe { PeekMessageW(&mut MSG::default(), None, 0, 0, PM_REMOVE) }.as_bool() {}
        assert_eq!(kept.load(Ordering::SeqCst), !alt, "with Alt: {alt}");
        assert_eq!(typed.lock().unwrap().last().map(String::as_str), (!alt).then_some("back"));
        assert!(closed.load(Ordering::SeqCst), "it is taken back only once");
    }
    over.store(true, Ordering::SeqCst);
    looks.join().unwrap();
}

#[test]
#[ignore]
fn shortcut_emits_down_and_up() {
    let events = Arc::new(Mutex::new(Vec::<(bool, Instant)>::new()));
    let ev2 = events.clone();

    struct TestApp {
        events: Arc<Mutex<Vec<(bool, Instant)>>>,
        timed_out: Arc<AtomicBool>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Shortcut { down, at } => {
                    let mut v = self.events.lock().unwrap();
                    v.push((down, at));
                    if !down {
                        w.quit();
                    }
                }
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if self.timed_out.load(Ordering::SeqCst) {
                w.quit();
            }
            false
        }
    }

    run(false, move |w| {
        w.shortcut("ctrl+alt+space").expect("register ctrl+alt+space");
        let waker = w.waker();
        let timed_out = spawn_watchdog(waker.clone(), 6);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            send_inputs(&[
                vk_input(VK_CONTROL.0, false, 0),
                vk_input(VK_MENU.0, false, 0),
                vk_input(0x20, false, 0),
            ]);
            thread::sleep(Duration::from_millis(80));
            send_inputs(&[
                vk_input(0x20, true, 0),
                vk_input(VK_MENU.0, true, 0),
                vk_input(VK_CONTROL.0, true, 0),
            ]);
            thread::sleep(Duration::from_millis(250));
            waker.wake();
        });
        Box::new(TestApp { events: ev2, timed_out })
    })
    .expect("run");

    let v = events.lock().unwrap();
    assert_eq!(v.len(), 2, "expected down then up, got {v:?}");
    assert!(v[0].0, "first shortcut event must be down=true");
    assert!(!v[1].0, "second shortcut event must be down=false");
    assert!(v[1].1 >= v[0].1);
}

#[test]
#[ignore]
fn escape_seen_but_vespers_own_escape_ignored() {
    let esc_count = Arc::new(Mutex::new(0usize));
    let ec2 = esc_count.clone();

    struct TestApp {
        esc_count: Arc<Mutex<usize>>,
        timed_out: Arc<AtomicBool>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Escape => {
                    *self.esc_count.lock().unwrap() += 1;
                }
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if self.timed_out.load(Ordering::SeqCst) {
                w.quit();
            }
            false
        }
    }

    run(false, move |w| {
        w.watch_escape(true);
        let waker = w.waker();
        let timed_out = spawn_watchdog(waker.clone(), 6);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            // Vesper's own Esc (marked with VESPER_MARK): must NOT be counted.
            send_inputs(&[
                vk_input(VK_ESCAPE.0, false, VESPER_MARK),
                vk_input(VK_ESCAPE.0, true, VESPER_MARK),
            ]);
            thread::sleep(Duration::from_millis(100));
            // User's Esc (unmarked): MUST be counted.
            send_inputs(&[
                vk_input(VK_ESCAPE.0, false, 0),
                vk_input(VK_ESCAPE.0, true, 0),
            ]);
            thread::sleep(Duration::from_millis(200));
            waker.wake();
        });
        Box::new(TestApp { esc_count: ec2, timed_out })
    })
    .expect("run");

    assert_eq!(*esc_count.lock().unwrap(), 1, "only the unmarked Esc should count");
}

#[test]
#[ignore]
fn tray_icon_adds_updates_and_cleans_up() {
    struct TestApp;
    impl App for TestApp {
        fn event(&mut self, _e: Event, _w: &mut Windows) {}
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            let icon = solid_pixmap(32, 32, 120, 80, 220, 255);
            let items = vec![
                MenuItem { id: 1, name: "Listen".into(), ticked: true, inside: vec![] },
                MenuItem { id: 0, name: String::new(), ticked: false, inside: vec![] },
                MenuItem {
                    id: 0,
                    name: "More".into(),
                    ticked: false,
                    inside: vec![MenuItem { id: 2, name: "Settings".into(), ticked: false, inside: vec![] }],
                },
            ];
            w.tray(&icon, "Vesper", &items);
            w.tray(&icon, "Vesper ready", &items);
            w.quit();
            false
        }
    }
    run(false, |_| Box::new(TestApp)).expect("run");
}
