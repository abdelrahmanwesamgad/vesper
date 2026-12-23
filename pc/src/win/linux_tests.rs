//! Desktop integration tests for Xvfb with xfwm4 (run with `cargo test -- --ignored --test-threads=1`).
use super::*;
use std::sync::{Arc, Mutex};
use x11rb::protocol::xtest::ConnectionExt as _;

static DESKTOP_LOCK: Mutex<()> = Mutex::new(());

fn solid_pixmap(w: u32, h: u32, r: u8, g: u8, b: u8, a: u8) -> Pixmap {
    let mut pix = Pixmap::new(w, h).unwrap();
    pix.fill(Color::from_rgba8(r, g, b, a));
    pix
}

fn find_keycode(conn: &RustConnection, keysym: u32) -> u8 {
    Keymap::fetch(conn).find_keycode(keysym).expect("keysym in keymap")
}

fn sample_root_pixel(conn: &RustConnection, root: xproto::Window, x: i16, y: i16) -> [u8; 3] {
    let reply = conn
        .get_image(xproto::ImageFormat::Z_PIXMAP, root, x, y, 1, 1, !0)
        .unwrap()
        .reply()
        .unwrap();
    // Z_PIXMAP 24/32-bit is BGRX little-endian.
    [reply.data[2], reply.data[1], reply.data[0]]
}

#[test]
#[ignore]
fn layer_visible_and_covered() {
    let _guard = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let result = Arc::new(Mutex::new((false, false, false)));
    let res2 = Arc::clone(&result);

    struct TestApp {
        layer: Layer,
        started: bool,
        res: Arc<Mutex<(bool, bool, bool)>>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            if matches!(e, Event::Woken) {
                w.quit();
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if !self.started {
                self.started = true;
                let pix = solid_pixmap(80, 80, 0, 220, 40, 255);
                w.show(self.layer, 120, 120, &pix, None);
                let _ = w.conn.sync();
                let waker = w.waker();
                let res = Arc::clone(&self.res);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(80));
                    let (conn, screen_num) = RustConnection::connect(None).unwrap();
                    let root = conn.setup().roots[screen_num].root;
                    let before = sample_root_pixel(&conn, root, 150, 150);
                    let saw_green = before[1] > 180 && before[0] < 60;

                    cover(true);
                    std::thread::sleep(Duration::from_millis(80));
                    let hidden = sample_root_pixel(&conn, root, 150, 150);
                    let gone = hidden[1] < 150 || hidden != before;

                    cover(false);
                    std::thread::sleep(Duration::from_millis(80));
                    let back = sample_root_pixel(&conn, root, 150, 150);
                    let restored = back[1] > 180 && back[0] < 60;

                    *res.lock().unwrap() = (saw_green, gone, restored);
                    waker.wake();
                });
            }
            false
        }
    }

    run(false, move |w| {
        let layer = w.layer(false);
        Box::new(TestApp { layer, started: false, res: res2 })
    })
    .unwrap();

    let (saw_green, gone, restored) = *result.lock().unwrap();
    assert!(saw_green, "layer pixel was not visible on screen");
    assert!(gone, "layer was still visible after cover(true)");
    assert!(restored, "layer did not return after cover(false)");
}

#[test]
#[ignore]
fn click_through_layer() {
    let _guard = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let below_clicked = Arc::new(AtomicBool::new(false));
    let below_clicked2 = Arc::clone(&below_clicked);

    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = std::sync::mpsc::channel();

    // Create a normal window below the click-through layer on a helper connection.
    let target_thread = std::thread::spawn(move || {
        let (conn, screen_num) = RustConnection::connect(None).unwrap();
        let screen = &conn.setup().roots[screen_num];
        let win = conn.generate_id().unwrap();
        conn.create_window(
            screen.root_depth,
            win,
            screen.root,
            200,
            200,
            120,
            120,
            0,
            xproto::WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &xproto::CreateWindowAux::new()
                .background_pixel(screen.white_pixel)
                .override_redirect(1)
                .event_mask(xproto::EventMask::BUTTON_PRESS),
        )
        .unwrap();
        conn.map_window(win).unwrap();
        conn.sync().unwrap();
        let _ = ready_tx.send(());

        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if stop_rx.try_recv().is_ok() {
                break;
            }
            if let Ok(Some(XEvent::ButtonPress(e))) = conn.poll_for_event()
                && e.event == win
            {
                below_clicked2.store(true, Ordering::SeqCst);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = conn.destroy_window(win);
        let _ = conn.flush();
    });
    ready_rx.recv().unwrap();

    struct TestApp {
        layer: Layer,
        started: bool,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            if matches!(e, Event::Woken) {
                w.quit();
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if !self.started {
                self.started = true;
                let pix = solid_pixmap(120, 120, 200, 40, 40, 180);
                w.show(self.layer, 200, 200, &pix, None);
                let _ = w.conn.sync();
                let waker = w.waker();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(80));
                    let (conn, screen_num) = RustConnection::connect(None).unwrap();
                    let root = conn.setup().roots[screen_num].root;
                    let _ = conn.xtest_fake_input(xproto::MOTION_NOTIFY_EVENT, 0, 0, root, 260, 260, 0);
                    let _ = conn.xtest_fake_input(xproto::BUTTON_PRESS_EVENT, 1, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::BUTTON_RELEASE_EVENT, 1, 0, root, 0, 0, 0);
                    let _ = conn.sync();
                    std::thread::sleep(Duration::from_millis(100));
                    waker.wake();
                });
            }
            false
        }
    }

    run(false, |w| {
        let layer = w.layer(false);
        Box::new(TestApp { layer, started: false })
    })
    .unwrap();

    let _ = stop_tx.send(());
    let _ = target_thread.join();
    assert!(below_clicked.load(Ordering::SeqCst), "click did not pass through layer");
}

#[test]
#[ignore]
fn clickable_layer_mouse_events() {
    let _guard = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let got = Arc::new(Mutex::new(Vec::<Mouse>::new()));
    let got2 = Arc::clone(&got);

    struct TestApp {
        layer: Layer,
        started: bool,
        got: Arc<Mutex<Vec<Mouse>>>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Mouse { layer, what, .. } if layer == self.layer => {
                    self.got.lock().unwrap().push(what);
                }
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if !self.started {
                self.started = true;
                let pix = solid_pixmap(100, 100, 120, 90, 230, 255);
                w.show(self.layer, 250, 250, &pix, None);
                let _ = w.conn.sync();
                let waker = w.waker();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(80));
                    let (conn, screen_num) = RustConnection::connect(None).unwrap();
                    let root = conn.setup().roots[screen_num].root;
                    let _ = conn.xtest_fake_input(xproto::MOTION_NOTIFY_EVENT, 0, 0, root, 300, 300, 0);
                    let _ = conn.xtest_fake_input(xproto::BUTTON_PRESS_EVENT, 1, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::MOTION_NOTIFY_EVENT, 0, 0, root, 310, 300, 0);
                    let _ = conn.xtest_fake_input(xproto::BUTTON_RELEASE_EVENT, 1, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::BUTTON_PRESS_EVENT, 3, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::BUTTON_RELEASE_EVENT, 3, 0, root, 0, 0, 0);
                    let _ = conn.sync();
                    std::thread::sleep(Duration::from_millis(100));
                    waker.wake();
                });
            }
            false
        }
    }

    run(false, move |w| {
        let layer = w.layer(true);
        Box::new(TestApp { layer, started: false, got: got2 })
    })
    .unwrap();

    let events = got.lock().unwrap();
    assert!(events.contains(&Mouse::Down), "missing Mouse::Down: {events:?}");
    assert!(events.contains(&Mouse::Up), "missing Mouse::Up: {events:?}");
    assert!(events.contains(&Mouse::RightDown), "missing Mouse::RightDown: {events:?}");
}

#[test]
#[ignore]
fn bar_typing_and_enter() {
    let _guard = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let typed = Arc::new(Mutex::new(Vec::<String>::new()));
    let entered = Arc::new(Mutex::new(None::<String>));
    let typed2 = Arc::clone(&typed);
    let entered2 = Arc::clone(&entered);

    struct TestApp {
        started: bool,
        typed: Arc<Mutex<Vec<String>>>,
        entered: Arc<Mutex<Option<String>>>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Typing(s) => self.typed.lock().unwrap().push(s),
                Event::Enter(s) => {
                    *self.entered.lock().unwrap() = Some(s);
                    w.close_bar();
                    w.quit();
                }
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if !self.started {
                self.started = true;
                w.open_bar(200, 200, 460, 48, 1.0, "Control computer");
                let waker = w.waker();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(250));
                    let (conn, screen_num) = RustConnection::connect(None).unwrap();
                    let root = conn.setup().roots[screen_num].root;
                    for ks in [b'h' as u32, b'i' as u32, XK_RETURN] {
                        let kc = find_keycode(&conn, ks);
                        let _ = conn.xtest_fake_input(xproto::KEY_PRESS_EVENT, kc, 0, root, 0, 0, 0);
                        let _ = conn.xtest_fake_input(xproto::KEY_RELEASE_EVENT, kc, 0, root, 0, 0, 0);
                        let _ = conn.sync();
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    std::thread::sleep(Duration::from_millis(200));
                    waker.wake();
                });
            }
            false
        }
    }

    run(false, move |_| Box::new(TestApp { started: false, typed: typed2, entered: entered2 })).unwrap();
    assert_eq!(entered.lock().unwrap().as_deref(), Some("hi"));
    assert_eq!(typed.lock().unwrap().last().map(String::as_str), Some("hi"));
}

#[test]
#[ignore]
fn shortcut_down_and_up() {
    let _guard = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let states = Arc::new(Mutex::new(Vec::<bool>::new()));
    let states2 = Arc::clone(&states);

    struct TestApp {
        started: bool,
        states: Arc<Mutex<Vec<bool>>>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Shortcut { down, .. } => {
                    let mut st = self.states.lock().unwrap();
                    st.push(down);
                    if !down {
                        w.quit();
                    }
                }
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if !self.started {
                self.started = true;
                let waker = w.waker();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(120));
                    let (conn, screen_num) = RustConnection::connect(None).unwrap();
                    let root = conn.setup().roots[screen_num].root;
                    let ctrl = find_keycode(&conn, 0xffe3); // Control_L
                    let alt = find_keycode(&conn, 0xffe9); // Alt_L
                    let space = find_keycode(&conn, 0x0020);
                    let _ = conn.xtest_fake_input(xproto::KEY_PRESS_EVENT, ctrl, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::KEY_PRESS_EVENT, alt, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::KEY_PRESS_EVENT, space, 0, root, 0, 0, 0);
                    let _ = conn.sync();
                    std::thread::sleep(Duration::from_millis(60));
                    let _ = conn.xtest_fake_input(xproto::KEY_RELEASE_EVENT, space, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::KEY_RELEASE_EVENT, alt, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::KEY_RELEASE_EVENT, ctrl, 0, root, 0, 0, 0);
                    let _ = conn.sync();
                    std::thread::sleep(Duration::from_millis(200));
                    waker.wake();
                });
            }
            false
        }
    }

    run(false, move |w| {
        w.shortcut("ctrl+alt+space").unwrap();
        Box::new(TestApp { started: false, states: states2 })
    })
    .unwrap();

    assert_eq!(*states.lock().unwrap(), vec![true, false]);
}

#[test]
#[ignore]
fn escape_watched() {
    let _guard = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saw_when_filtered = Arc::new(AtomicBool::new(false));
    let saw_esc = Arc::new(AtomicBool::new(false));
    let saw_filtered2 = Arc::clone(&saw_when_filtered);
    let saw_esc2 = Arc::clone(&saw_esc);

    struct TestApp {
        started: bool,
        saw_filtered: Arc<AtomicBool>,
        saw_esc: Arc<AtomicBool>,
    }
    impl App for TestApp {
        fn event(&mut self, e: Event, w: &mut Windows) {
            match e {
                Event::Escape => {
                    if TEST_IGNORE_XTEST.load(Ordering::Relaxed) {
                        self.saw_filtered.store(true, Ordering::SeqCst);
                    } else {
                        self.saw_esc.store(true, Ordering::SeqCst);
                        w.quit();
                    }
                }
                Event::Woken => w.quit(),
                _ => {}
            }
        }
        fn frame(&mut self, _now: Instant, w: &mut Windows) -> bool {
            if !self.started {
                self.started = true;
                let waker = w.waker();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(100));
                    let (conn, screen_num) = RustConnection::connect(None).unwrap();
                    let root = conn.setup().roots[screen_num].root;
                    let esc = find_keycode(&conn, XK_ESCAPE);

                    // 1. With XTest filtering enabled, XTest Esc must be ignored.
                    TEST_IGNORE_XTEST.store(true, Ordering::Relaxed);
                    let _ = conn.xtest_fake_input(xproto::KEY_PRESS_EVENT, esc, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::KEY_RELEASE_EVENT, esc, 0, root, 0, 0, 0);
                    let _ = conn.sync();
                    std::thread::sleep(Duration::from_millis(120));

                    // 2. Stand in for a physical keyboard in headless Xvfb: Esc must be seen.
                    TEST_IGNORE_XTEST.store(false, Ordering::Relaxed);
                    let _ = conn.xtest_fake_input(xproto::KEY_PRESS_EVENT, esc, 0, root, 0, 0, 0);
                    let _ = conn.xtest_fake_input(xproto::KEY_RELEASE_EVENT, esc, 0, root, 0, 0, 0);
                    let _ = conn.sync();
                    std::thread::sleep(Duration::from_millis(150));
                    TEST_IGNORE_XTEST.store(true, Ordering::Relaxed);
                    waker.wake();
                });
            }
            false
        }
    }

    run(false, move |w| {
        w.watch_escape(true);
        Box::new(TestApp { started: false, saw_filtered: saw_filtered2, saw_esc: saw_esc2 })
    })
    .unwrap();

    TEST_IGNORE_XTEST.store(true, Ordering::Relaxed);
    assert!(!saw_when_filtered.load(Ordering::SeqCst), "XTest Esc should have been ignored");
    assert!(saw_esc.load(Ordering::SeqCst), "Esc was not seen");
}
