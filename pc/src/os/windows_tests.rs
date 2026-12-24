//! On a real desktop only (GitHub's windows-latest and windows-11-arm). They share one mouse and one front window:
//! cargo test -- --ignored --test-threads=1 --nocapture
use super::*;

fn app(name: &str) -> App {
    apps().into_iter().find(|a| a.name.eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("no app {name}"))
}

fn open(name: &str) {
    start().unwrap();
    println!("{:?}", open_app(&app(name)));
    assert!(wait(8000, || front().app.contains(name) || front().window.contains(name)), "{name} is not in front: {:?}", front());
    sleep(Duration::from_millis(1000));
}

/// Closes the window in front and waits until it is gone: the next test must not find it.
fn close() {
    let h = foreground();
    press("alt+f4").unwrap();
    wait(3000, || !app_windows().contains(&h));
}

fn read() -> Screen {
    let t = Instant::now();
    let mut screen = read_screen();
    // an app that has just started may answer too late the first time
    while screen.elements.is_empty() && t.elapsed() < Duration::from_secs(12) {
        println!("nothing after {:?}: {}", t.elapsed(), screen.text);
        screen = read_screen();
    }
    println!("read_screen: {} elements in {:?}\n{}", screen.elements.len(), t.elapsed(), screen.text);
    screen
}

fn element(screen: &Screen, role: &str, label: &str) -> Element {
    screen.elements.iter().find(|e| e.role == role && e.label.starts_with(label)).unwrap_or_else(|| panic!("no {role} {label}")).clone()
}

/// The answer and how long it took. If it is not the one that is wanted: the windows that could hold a menu, and what is in them.
fn menu_is(wanted: bool, when: &str) {
    let t = Instant::now();
    let told = menu_open();
    println!("menu_open {when}: {told:?} in {:?}", t.elapsed());
    if told == Some(wanted) {
        return;
    }
    let (h, apps) = (foreground(), app_windows());
    for w in top_windows() {
        let owner = unsafe { GetAncestor(hwnd(w), GA_ROOTOWNER) }.0 as isize;
        println!("window {w}{}: {:?} {:?}, process {}, owner {owner}, app window {}, {:?}", if w == h { " in front" } else { "" }, class_of(w), title_of(w), pid_of(w), apps.contains(&w), outer_rect(w));
        if w == h || owner == h || pid_of(w) == pid_of(h) {
            let lines = ask(Duration::from_millis(3000), move |uia| {
                let mut lines = vec![];
                if let Some(top) = tree(uia, w) {
                    kinds(&top, 1, &mut lines);
                }
                lines
            });
            println!("{}", lines.map_or("  no answer".into(), |l| l.join("\n")));
        }
    }
    panic!("menu_open {when}: {told:?}");
}
fn kinds(n: &Node, depth: usize, lines: &mut Vec<String>) {
    lines.push(format!("{}{} {:?}{}", "  ".repeat(depth), n.kind, n.name.chars().take(40).collect::<String>(), if n.offscreen { " offscreen" } else { "" }));
    for c in &n.children {
        kinds(c, depth + 1, lines);
    }
}

#[test]
#[ignore]
fn a_window_that_hangs_has_not_said_that_it_has_no_tabs_or_menus() {
    open("Notepad");
    let t = Instant::now();
    assert!(wait(5000, || tabs_in(foreground()).is_some()), "this one answers"); // a fresh Notepad may not yet
    println!("tabs in {:?}", t.elapsed());
    let (made, window) = mpsc::channel();
    std::thread::spawn(move || {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW};
        let w = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), windows::core::w!("hangs"), WS_OVERLAPPEDWINDOW, 0, 0, 200, 200, None, None, None, None) };
        made.send(w.unwrap().0 as isize).unwrap();
        sleep(Duration::from_secs(10)); // it takes no messages
    });
    let window = window.recv().unwrap();
    assert!(tabs_in(window).is_none());
    assert_eq!(menu_in(window), Some(true), "nothing tells, so it counts as an open menu and Vesper asks");
    close();
}

/// Another window takes the front back at once: then the app is not "opened", and the letters after it go nowhere.
#[test]
#[ignore]
fn an_app_that_loses_the_front_is_not_called_open() {
    open("Notepad");
    let writer = foreground();
    open("Calculator");
    let calculator = foreground();
    assert_ne!(writer, calculator);
    let thief = std::thread::spawn(move || {
        wait(5000, || foreground() == writer);
        sleep(Duration::from_millis(50));
        to_front(calculator)
    });
    let said = open_app(&app("Notepad"));
    assert!(thief.join().unwrap() && foreground() == calculator, "{:?}", front());
    assert_eq!(said, Err("Notepad did not come to the front".into()));
    close();
    assert!(to_front(writer));
    close();
}

/// Looks for up to 2 s: when menu_open and when a menu window of the classic kind came. None: menu_open never said so.
fn menu_comes(when: &str) -> Option<Duration> {
    let (t, mut told, mut popup) = (Instant::now(), None, None);
    while told.is_none() && t.elapsed() < Duration::from_secs(2) {
        popup = popup.or_else(|| top_windows().iter().any(|w| class_of(*w) == "#32768").then(|| t.elapsed()));
        told = (menu_open() == Some(true)).then(|| t.elapsed());
        sleep(Duration::from_millis(5));
    }
    println!("menu_open {when}: yes after {told:?}, menu window after {popup:?}");
    told
}

/// A click on the words or the picture in an item of an open menu chooses the item. Only the new Notepad has such parts.
#[test]
#[ignore]
fn the_text_in_a_menu_item_is_the_item() {
    open("Notepad");
    let before = windows().unwrap();
    assert!(before.contains(&front().id));
    press("alt+f").unwrap();
    assert!(wait(3000, || menu_open() == Some(true)));
    let screen = read();
    let item = screen.elements.iter().find(|e| e.role == "MenuItem" && e.label.to_lowercase().starts_with("save as")).expect("no Save as").clone();
    let (x, y) = item.area.mid();
    println!("at its middle: {:?}", target(Spot::At(x, y)).role);
    assert_eq!(target(Spot::At(x, y)).role, "MenuItem");
    let own = item.handle.clone();
    let parts = ask(Duration::from_secs(3), move |uia| {
        let own = own;
        let all = all_of(own.element.as_ref()?, TreeScope_Descendants, &unsafe { uia.CreateTrueCondition() }.ok()?);
        Some(all.into_iter().map(|e| Handle { element: Some(e), window: own.window }).collect::<Vec<_>>())
    });
    for handle in parts.flatten().unwrap() {
        let role = target(Spot::On(&Element { handle, ..item.clone() })).role;
        println!("a part of it: {role}");
        assert_eq!(role, "MenuItem");
    }
    press("esc").unwrap();
    press("esc").unwrap();
    close();
}

#[test]
#[ignore]
fn an_open_menu_is_seen_every_time() {
    open("Notepad");
    press("ctrl+a").unwrap();
    press("delete").unwrap();
    type_text("some text").unwrap();
    let screen = read();
    let part = |found: &dyn Fn(&Element) -> bool| screen.elements.iter().find(|e| found(e)).expect("not in Notepad").clone();
    let (file, text) = (part(&|e| e.label.starts_with("File") && (e.role == "MenuItem" || e.role == "Button")), part(&|e| e.role == "TextArea"));
    // as in the test of the whole Notepad: menus that were only looked into
    println!("{:?}", menu("Edit > Select all", Menu::Find));
    menu_is(false, "at the start");
    let (mut slowest, mut opened) = (Duration::ZERO, 0);
    for n in 1..=10 {
        for way in ["click", "alt+f", "shift+f10"] {
            match way {
                "click" => println!("{:?}", click(&file)),
                key => press(key).map(|_| ()).unwrap(),
            }
            match menu_comes(&format!("{n}, after {way}")) {
                Some(after) => (slowest, opened) = (slowest.max(after), opened + 1),
                // the click or the key may have opened none
                None if read().text.contains(if way == "shift+f10" { "Undo" } else { "Save" }) => menu_is(true, "with the menu on the screen"),
                None => println!("{n}: {way} has opened no menu"),
            }
            // the classic one stays in its menu bar after the first
            press("esc").unwrap();
            sleep(Duration::from_millis(100));
            press("esc").unwrap();
            wait(1500, || menu_open() == Some(false));
            menu_is(false, &format!("{n}, closed after {way}"));
            println!("{:?}", click(&text));
        }
    }
    println!("{opened} of 30 menus came, the slowest after {slowest:?}");
    assert!(opened >= 25);
    // as long as run.rs waits for one
    assert!(slowest < Duration::from_millis(500));
    press("ctrl+a").unwrap();
    press("delete").unwrap();
    close();
}

#[test]
#[ignore]
fn apps_open_over_the_panels_of_windows() {
    start().unwrap();
    const WIN: u16 = 0x5B;
    for (panel, held, key) in [("start menu", &[][..], WIN), ("start menu", &[], WIN), ("quick settings", &[WIN], 0x41), ("notifications", &[WIN], 0x4E), ("all windows", &[WIN], 0x09)] {
        let before = foreground();
        chord(held, key);
        let came = wait(4000, || foreground() != before && foreground() != 0);
        sleep(Duration::from_millis(1000)); // it slides in
        println!("{panel}: {came}, {:?} in front", class_of(foreground()));
        assert!(came || panel != "start menu");
        println!("{:?}", open_app(&app("Notepad")));
        // it stays there, too
        for _ in 0..2 {
            assert_eq!(front().app, "Notepad", "{panel}");
            sleep(Duration::from_millis(700));
        }
    }
    // Windows 10 has no win+n and types an n: it would ask whether to save that
    press("ctrl+a").unwrap();
    press("delete").unwrap();
    close();
}

#[test]
#[ignore]
fn notepad_types_tiles_scrolls_and_is_photographed() {
    open("Notepad");
    press("ctrl+a").unwrap();
    press("delete").unwrap();
    let text = "Vesper äß مرحبا 😀";
    type_text(&format!("{text}\nsecond line")).unwrap();
    sleep(Duration::from_millis(500));
    let screen = read();
    let field = screen.elements.iter().find(|e| e.role == "TextArea").expect("no text field");
    assert!(field.label.contains(text) && field.label.contains("second line"), "{}", field.label);
    press("ctrl+a").unwrap();
    assert!(selected_text().contains(text), "{}", selected_text());

    // what is greyed out is decided when the menu is about to be shown
    press("ctrl+c").unwrap();
    for item in ["Edit > Paste", "Edit > Delete"] {
        println!("{:?}", menu(item, Menu::Find).unwrap());
    }

    // a button clicked by its label: the File menu of the new Notepad, or of the classic one
    menu_is(false, "before the File menu");
    let file = screen.elements.iter().find(|e| e.label.starts_with("File") && (e.role == "MenuItem" || e.role == "Button"));
    println!("{:?}", click(file.expect("no File")));
    sleep(Duration::from_millis(500));
    assert!(read().text.contains("Save"), "the File menu did not open");
    menu_is(true, "in the File menu");
    press("esc").unwrap();

    for how in ["left", "right"] {
        println!("{:?}", window(how));
        let (now, work) = (front().area, display().work);
        let x = if how == "left" { work.x } else { work.x + work.w / 2.0 };
        assert!((now.x - x).abs() < 30.0 && (now.w - work.w / 2.0).abs() < 30.0, "{how}: {now:?} in {work:?}");
    }

    press("ctrl+a").unwrap();
    type_text(&"line\n".repeat(80)).unwrap();
    scroll(false).unwrap();
    scroll(true).unwrap();
    let picture = screenshot(&display()).expect("no screenshot");
    assert!(picture.len() > 1000 && picture.starts_with(&[0xFF, 0xD8]));
    press("ctrl+a").unwrap();
    press("delete").unwrap();
    close();
}

#[test]
#[ignore]
fn notepad_gets_every_letter() {
    open("Notepad");
    for n in 0..12 {
        // what is selected has to be replaced, so the keys must arrive before the letters
        let text = format!("{n} Vesper äß مرحبا 😀 the end\nand a second line of {n}");
        press("ctrl+a").unwrap();
        type_text(&text).unwrap();
        press("ctrl+a").unwrap();
        let mut got = String::new();
        wait(3000, || {
            got = selected_text().replace("\r\n", "\n").replace(['\r', '\u{b}'], "\n");
            got.trim_end() == text
        });
        assert_eq!(got.trim_end(), text);
    }
    // what a shortcut opens gets the letters, also when it starts with what is selected
    press("ctrl+f").unwrap();
    type_text("Vesper").unwrap();
    sleep(Duration::from_millis(700));
    assert!(read().elements.iter().any(|e| e.role == "TextField" && e.label.ends_with("Vesper")));
    // and when it closes the text gets the keys and the letters again
    press("esc").unwrap();
    press("ctrl+a").unwrap();
    let kept = selected_text();
    assert!(kept.starts_with("11 Vesper") && kept.trim_end().ends_with("and a second line of 11"), "{kept}");
    press("ctrl+home").unwrap();
    press("ctrl+f").unwrap();
    type_text("second").unwrap();
    press("return").unwrap();
    press("esc").unwrap();
    type_text("third").unwrap();
    press("ctrl+a").unwrap();
    let kept = selected_text();
    assert!(kept.starts_with("11 Vesper") && kept.trim_end().ends_with("and a third line of 11"), "{kept}");
    press("ctrl+g").unwrap();
    type_text("1").unwrap();
    press("return").unwrap();
    type_text("Line ").unwrap();
    press("ctrl+a").unwrap();
    let kept = selected_text();
    assert!(kept.starts_with("Line 11 Vesper") && kept.trim_end().ends_with("and a third line of 11"), "{kept}");
    press("delete").unwrap();
    press("ctrl+n").unwrap();
    type_text("on a new page").unwrap();
    press("ctrl+a").unwrap();
    assert_eq!(selected_text().trim_end(), "on a new page");
    press("delete").unwrap();
    close();
}

#[test]
#[ignore]
fn calculator_is_pressed_by_its_buttons() {
    open("Calculator");
    let mut screen = read();
    // the calculator of Windows 11, and the old one of the server edition
    let mut old = false;
    // its content comes some time after its window
    wait(8000, || {
        old = screen.text.contains("Button \"7\"");
        let ready = old || screen.text.contains("Button \"Seven\"");
        if !ready {
            screen = read();
        }
        ready
    });
    for label in if old { ["7", "Add", "5", "Equals"] } else { ["Seven", "Plus", "Five", "Equals"] } {
        println!("{:?}", click(&element(&screen, "Button", label)).unwrap());
    }
    sleep(Duration::from_millis(500));
    assert!(read().text.contains(if old { "StaticText \"12\"" } else { "Display is 12" }));
    close();
}

#[test]
#[ignore]
fn the_system_answers() {
    start().unwrap();
    assert!(!displays().is_empty() && display().scale >= 1.0);
    assert!(apps().len() > 10);
    println!("open: {:?}\nfront: {:?}\nfocus: {:?}\nbattery: {:?}", open_apps(), front(), focus(), battery());
    println!("mute: {:?}, brightness: {:?}", press("unmute"), press("brightnessup"));
    assert!(allowed().is_ok() && data_dir().is_dir());
    start_at_login(true).unwrap();
    start_at_login(false).unwrap();
    start_at_login(false).unwrap();
}

#[test]
#[ignore]
fn the_settings_tell_their_page() {
    start().unwrap();
    let page = |name: &str| {
        assert!(shell_open(format!("ms-settings:{name}")));
        // also while it is still starting, a key of an agent asks there
        let mut seen = vec![];
        wait(8000, || {
            let front = front();
            if class_of(front.id as isize) == FRAME || front.app == "Settings" {
                let what = format!("{} {}", front.app, front.program);
                if !seen.contains(&what) {
                    println!("in front: {what}");
                    seen.push(what);
                }
                let m = crate::guard::Meets { front: front.clone(), ..Default::default() };
                assert!(crate::guard::asks(&crate::action::Action::new("key", "tab"), "press tab", &m).is_some(), "{front:?}");
            }
            front.app == "Settings" && front.program.to_lowercase().ends_with("systemsettings.exe")
        });
        assert!(front().program.to_lowercase().ends_with("systemsettings.exe"), "{:?}", front());
        sleep(Duration::from_millis(3000));
        let t = Instant::now();
        let front = front_page();
        println!("{name}: {front:?} in {:?}", t.elapsed());
        assert_eq!(front.app, "Settings");
        front
    };
    let guarded = |f: &Front| crate::risk::guards_privacy(&f.app, &f.window);
    for name in ["privacy-microphone", "signinoptions", "recovery", "privacy"] {
        assert!(guarded(&page(name)), "{name}");
    }
    let display = page("display");
    assert!(!guarded(&display), "{display:?}");
    close();
}

/// The old Control Panel and its small windows.
#[test]
#[ignore]
fn the_old_settings_are_known() {
    start().unwrap();
    for (what, asks) in [
        ("control /name Microsoft.UserAccounts", true),
        ("control /name Microsoft.CredentialManager", true),
        ("control", true),
        ("netplwiz", true),
        ("UserAccountControlSettings", true),
        ("SystemPropertiesRemote", true),
        ("rundll32 shell32.dll,Control_RunDLL inetcpl.cpl", true),
        ("explorer C:\\Windows", false),
    ] {
        let before = foreground();
        let (program, rest) = what.split_once(' ').unwrap_or((what, ""));
        std::process::Command::new(program).raw_arg(rest).spawn().unwrap();
        assert!(wait(8000, || ![before, 0].contains(&foreground()) && !front().window.is_empty()), "{what}");
        sleep(Duration::from_millis(1500));
        let t = Instant::now();
        let page = front_page();
        println!("{what}: {page:?} in {:?}", t.elapsed());
        close();
        wait(3000, || foreground() != page.id as isize);
        assert_eq!(crate::risk::guards_privacy(&page.app, &page.window), asks, "{what}: {page:?}");
    }
}

/// By its program, as its window is called "Windows-Sicherheit" in German.
#[test]
#[ignore]
fn windows_security_is_known_in_every_language() {
    start().unwrap();
    assert!(shell_open("windowsdefender:".into()));
    wait(15000, || program(foreground()).1 == "sechealthui");
    let (front, exe) = (front(), program(foreground()).1);
    println!("{front:?}, program {exe}, class {}", class_of(foreground()));
    assert_eq!(app_name(&exe, None), "Windows Security");
    assert_eq!(crate::risk::plain_name("Windows-Sicherheit".into(), &[&app_name(&exe, None)]), "Windows Security");
    assert!(crate::risk::guards_privacy(&front.app, &front.window));
    close();
    wait(5000, || foreground() != front.id as isize); // the next test waits for the start menu, not for this to close
}

#[test]
#[ignore]
fn the_run_box_is_known_without_its_title() {
    start().unwrap();
    if front().app == "Search" {
        press("esc").unwrap(); // a new Windows 11 starts with it open, and then takes no win+r
        wait(3000, || front().app != "Search");
    }
    press("win+r").unwrap();
    assert!(wait(8000, || run_box(foreground())), "{:?}, class {}", front(), class_of(foreground()));
    let front = front();
    println!("{front:?}");
    press("esc").unwrap();
    assert_eq!((front.app.as_str(), front.window.as_str()), ("File Explorer", "Run"));
    assert!(crate::risk::is_risky_place(&front));
    assert!(wait(3000, || !run_box(foreground())));
}
