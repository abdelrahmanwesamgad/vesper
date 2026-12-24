//! Tests on a real desktop, for Xvfb with xfwm4, mousepad (GTK3) and gnome-calculator (GTK4) on ubuntu-24.04:
//! xvfb-run -s "-screen 0 1280x800x24" dbus-run-session -- sh -c 'xfwm4 & sleep 2; cargo test desktop:: -- --ignored --test-threads=1'
use super::*;

/// Accessibility must be on before the apps start, so every test begins here.
fn open(name: &str) {
    start().unwrap();
    let app = apps().into_iter().find(|a| a.name.eq_ignore_ascii_case(name));
    let opened = open_app(&app.unwrap_or_else(|| panic!("{name} is not installed")));
    assert!(opened.is_ok() && front().app.eq_ignore_ascii_case(name), "{opened:?}, open: {:?}, in front: {:?}", open_apps(), front());
    let began = Instant::now();
    assert!(wait_until(10_000, || !read_screen().elements.is_empty()), "nothing can be read in {:?}", front());
    println!("{name} can be read {:?} after its window came", began.elapsed());
    wait_until(3000, || focus().writing);
    println!("the keyboard is in {:?} after {:?}", focus(), began.elapsed());
}

fn read() -> Screen {
    let started = Instant::now();
    let screen = read_screen();
    println!("read_screen: {:?}, {} elements\n{}", started.elapsed(), screen.elements.len(), screen.text);
    screen
}

fn button(label: &str) -> Element {
    let found = read().elements.into_iter().find(|e| e.role == "Button" && e.label.split(" | ").any(|p| p == label));
    found.unwrap_or_else(|| panic!("no button {label}"))
}

fn typed() -> String {
    press("ctrl+a").unwrap();
    sleep(ms(300));
    selected_text()
}

#[test]
#[ignore]
fn types_and_reads_back() {
    open("Mousepad");
    press("ctrl+a").unwrap();
    for text in ["Hello, مرحبا, 你好 🙂", "Aa1 !?\nsecond line, long enough to go through EditableText: ÄÖÜ مرحبا 🙂"] {
        type_text(text).unwrap();
        sleep(ms(500));
        assert_eq!(typed(), text);
    }
}

/// Shortcuts and letters while a keyboard with another alphabet is on, alone or as the second of two.
#[test]
#[ignore]
fn types_with_an_arabic_keyboard() {
    let layout = |names: &str| assert!(run("setxkbmap", &[names, "-option", "grp:menu_toggle"]));
    open("Mousepad");
    let x = x().unwrap();
    for names in ["ara", "us,ara"] {
        layout(names);
        sleep(ms(300));
        if names == "us,ara" {
            const MENU: u8 = 135;
            key_event(x, MENU, true).and(key_event(x, MENU, false)).unwrap();
            let second = || x.conn.query_pointer(x.root).unwrap().reply().unwrap().mask.bits() & 0x6000 != 0;
            assert!(wait_until(1000, second), "the second layout is not on");
        }
        for text in ["Vesper 12?", "مرحبا v"] {
            press("ctrl+a").unwrap();
            type_text(text).unwrap();
            sleep(ms(500));
            assert_eq!(typed(), text, "with {names}");
        }
    }
    layout("us");
}

/// As `vesper do` works: the app is not running, no other window is open, the text comes in pieces as soon as it can.
#[test]
#[ignore]
fn types_at_once_in_a_new_window() {
    start().unwrap();
    let x = x().unwrap();
    let app = apps().into_iter().find(|a| a.name.eq_ignore_ascii_case("Mousepad")).unwrap();
    let mut wrong = vec![];
    // newer ones ask after a crash whether to restore the text; older ones do not know this setting
    let _ = Command::new("gsettings").args(["set", "org.xfce.mousepad.preferences.file", "session-restore", "never"]).status();
    for round in 0..4 {
        for app in ["mousepad", "gnome-calculator"] {
            let _ = Command::new("pkill").args(["-f", app]).status();
        }
        assert!(wait_until(5000, || clients(x).is_empty() && active_id(x) == 0), "{:?}", open_apps());
        let began = Instant::now();
        let state = |what: &str| {
            let at = x.conn.get_input_focus().unwrap().reply().unwrap().focus;
            println!("{round} {:?} {what}: active {:x}, X focus {at:x}, {:?}", began.elapsed(), active_id(x), focus());
        };
        open_app(&app).unwrap();
        state("open");
        wait_until(4000, || focus().writing);
        state("writing");
        let mut seen = String::new();
        let mut look = |what: &str| {
            let now = read_screen().elements.into_iter().find(|e| e.role == "TextArea").map(|e| e.label).unwrap_or_default();
            if now != seen {
                println!("{round} {:?} {what}: the window has {now:?}", began.elapsed());
                seen = now;
            }
        };
        for piece in ["Hello from Vespe", "r, مرحبا 🙂"] {
            type_text(piece).unwrap();
            look("typed");
        }
        for _ in 0..20 {
            sleep(ms(50));
            look("later");
        }
        let text = typed();
        if text != "Hello from Vesper, مرحبا 🙂" {
            wrong.push(text);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
#[ignore]
fn clicks_a_button_in_gtk3() {
    open("Mousepad");
    println!("{:?}", menu("Search > Find and Replace", Menu::Choose));
    sleep(ms(800));
    let dialog = front().id;
    click(&button("Close")).unwrap();
    sleep(ms(800));
    assert_ne!(front().id, dialog);
}

#[test]
#[ignore]
fn sees_an_open_menu() {
    open("Mousepad");
    assert_eq!(menu_open(), Some(false));
    for keys in ["alt+f", "shift+f10"].repeat(5) {
        press(keys).unwrap();
        let t = std::time::Instant::now();
        assert!(wait_until(3000, || menu_open() == Some(true)), "an open menu is not seen");
        println!("the menu of {keys} is seen after {:?}", t.elapsed());
        assert!(t.elapsed() < ms(500), "as long as run.rs waits for one");
        press("esc").unwrap();
        assert!(wait_until(3000, || menu_open() == Some(false)), "the menu is closed");
        press("esc").unwrap();
    }
}

#[test]
#[ignore]
fn an_app_that_hangs_has_not_said_that_it_has_no_tabs() {
    open("Mousepad");
    let window = ask(2000, async |conn| Some(front_top(conn).await?.node)).unwrap();
    let tabs = || ask(2000, async |conn| tabs_in(conn, window.clone()).await);
    assert!(tabs().is_some(), "this one answers");
    let pid = active(x().unwrap()).unwrap().pid.to_string();
    assert!(run("kill", &["-STOP", &pid]));
    let told = tabs().map(|t| t.all.len());
    assert!(run("kill", &["-CONT", &pid]));
    assert_eq!(told, None);
}

/// Ubuntu 22.04, whose Calculator is still made with GTK 3.
fn old_ubuntu() -> bool {
    std::fs::read_to_string("/etc/os-release").is_ok_and(|s| s.contains("VERSION_ID=\"22.04\""))
}

/// What Wayland has instead of the windows of X11. These apps show the same of themselves on both.
#[test]
#[ignore]
fn an_app_tells_of_its_open_menu() {
    let told = || ask(2000, async |conn| menu_shown(conn, &front_top(conn).await?).await);
    open("Calculator");
    press("esc").unwrap();
    assert!(wait_until(3000, || told().is_none()), "Calculator, no menu: nothing may say so, {:?}", told());
    press("f10").unwrap();
    assert!(wait_until(3000, || told() == Some(true)) || old_ubuntu(), "Calculator, its menu: {:?}", told()); // the one made with GTK 3 does not tell
    press("esc").unwrap();
    assert!(wait_until(3000, || told().is_none()), "Calculator, closed again: {:?}", told());
    open("Mousepad");
    assert_eq!(told(), None);
    press("alt+f").unwrap();
    assert!(wait_until(3000, || told() == Some(true)), "GTK 3: {:?}", told());
    press("esc").unwrap();
    press("esc").unwrap();
    // the menu of the text field
    press("shift+f10").unwrap();
    assert!(wait_until(3000, || told() == Some(true)), "GTK 3, the menu of its text field: {:?}", told());
    press("esc").unwrap();
}

/// A click on what lies in an item of an open menu chooses the item. GTK 4 gives neither the items nor their parts a name.
#[test]
#[ignore]
fn the_parts_of_a_menu_item_are_the_item() {
    open("Calculator");
    if old_ubuntu() {
        return println!("GTK 3 has no parts in its items");
    }
    let screen = read();
    let any = &screen.elements[0];
    press("esc").unwrap();
    press("f10").unwrap();
    let shown = wait_until(3000, || menu_open() == Some(true));
    let parts = ask(3000, async |conn| {
        let app = proxy::<AccessibleProxy>(conn, &front_top(conn).await?.node).await?.parent().await.ok()?;
        let (mut parts, mut level) = (vec![], vec![(app, false)]);
        while let Some((node, inside)) = level.pop() {
            let role = info(conn, &node).await.role;
            if inside {
                parts.push((role, node.clone()));
            }
            let item = inside || matches!(role, Some(Role::MenuItem | Role::RadioMenuItem));
            level.extend(told_children(conn, &node, false).await?.into_iter().map(|n| (n, item)));
        }
        Some(parts)
    });
    let told: Vec<_> = parts.unwrap_or_default().into_iter().map(|(own, node)| (own, target(Spot::On(&Element { handle: Handle { node, ..any.handle.clone() }, ..any.clone() })).role)).collect();
    press("esc").unwrap(); // an open menu takes the keyboard from the next test
    println!("{told:?}");
    assert!(shown && told.iter().any(|(own, _)| *own == Some(Role::Panel)), "no part of an item is seen");
    assert!(told.iter().all(|(_, role)| role == "MenuItem"));
}

/// With everything minimised no window is in front: an app opens from there too, and the list of windows still counts.
#[test]
#[ignore]
fn an_app_opens_when_nothing_is_in_front() {
    open("Mousepad");
    while active_id(x().unwrap()) != 0 {
        window("minimize").unwrap();
        sleep(ms(300));
    }
    assert!(windows().is_some_and(|all| !all.is_empty()), "{:?}", windows());
    open("Calculator");
    let before = windows().unwrap();
    assert!(before.contains(&front().id));
    window("minimize").unwrap();
    assert!(wait_until(2000, || active_id(x().unwrap()) == 0), "{:?}", front());
    open("Mousepad"); // back from the taskbar
}

/// Another window takes the front back at once: then the app is not "opened", and the letters after it go nowhere.
#[test]
#[ignore]
fn an_app_that_loses_the_front_is_not_called_open() {
    open("Mousepad");
    let writer = front().id;
    open("Calculator");
    let calculator = front().id as u32;
    let thief = std::thread::spawn(move || {
        wait_until(5000, || front().id == writer);
        sleep(ms(50));
        root_message(x().unwrap(), calculator, x().unwrap().atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]).unwrap();
    });
    let said = open_app(&apps().into_iter().find(|a| a.name == "Mousepad").unwrap());
    thief.join().unwrap();
    assert!(wait_until(2000, || front().id == u64::from(calculator)), "{:?}", front());
    assert_eq!(said, Err("Mousepad did not come to the front".into()));
}

/// Sixth review, 3: a new window is not among those from before.
#[test]
#[ignore]
fn a_new_window_has_an_id_of_its_own() {
    open("Mousepad");
    let first = front().id;
    let before = windows().unwrap_or_default();
    assert!(before.contains(&first), "{first}: {before:?}");
    press("ctrl+shift+n").unwrap();
    assert!(wait_until(5000, || front().id != first && front().app == "Mousepad"), "{:?}", front());
    assert!(!before.contains(&front().id), "{:?}", front());
    press("ctrl+shift+w").unwrap();
    assert!(wait_until(3000, || front().id == first), "{:?}", front());
}

#[test]
#[ignore]
fn clicks_a_button_in_gtk4() {
    open("Calculator");
    press("esc").unwrap();
    let seven = button("7");
    click(&seven).unwrap();
    sleep(ms(500));
    assert!(read().elements.iter().any(|e| e.role.starts_with("Text") && e.label.contains('7')));
    // and with the real mouse, which proves the coordinates
    press("esc").unwrap();
    let (x, y) = seven.area.mid();
    assert!(label_at(x, y).contains('7'), "at {x},{y}: {}", label_at(x, y));
    click_at(x, y).unwrap();
    sleep(ms(500));
    assert!(read().elements.iter().any(|e| e.role.starts_with("Text") && e.label.contains('7')));
}

#[test]
#[ignore]
fn tiles_left_and_right() {
    open("Mousepad");
    let work = display().work;
    for (how, left) in [("left", work.x), ("right", work.x + work.w / 2.0)] {
        println!("{:?}", window(how));
        sleep(ms(500));
        let area = front().area;
        assert!((area.x - left).abs() < 30.0 && (area.y - work.y).abs() < 30.0, "{how}: {area:?} in {work:?}");
        assert!((area.w - work.w / 2.0).abs() < 30.0 && (area.h - work.h).abs() < 30.0, "{how}: {area:?} in {work:?}");
    }
}

#[test]
#[ignore]
fn scrolls_and_takes_a_screenshot() {
    open("Mousepad");
    press("ctrl+a").unwrap();
    type_text(&(1..80).map(|n| format!("line {n}\n")).collect::<String>()).unwrap();
    sleep(ms(500));
    press("ctrl+home").unwrap();
    sleep(ms(500));
    let display = display();
    let shot = |name: &str| {
        let picture = screenshot(&display).unwrap();
        if let Some(dir) = std::env::var_os("VESPER_PICTURES") {
            std::fs::write(Path::new(&dir).join(name), &picture).unwrap();
        }
        picture
    };
    let before = shot("scroll-before.jpg");
    assert!(before.len() > 1000 && before.starts_with(&[0xff, 0xd8]));
    read();
    println!("{:?} at {:?} in {:?}", scroll(true), pointer(), front());
    sleep(ms(800));
    assert!(shot("scroll-after.jpg") != before, "nothing moved");
}

/// GNOME 42 (Ubuntu 22.04) does not say which page is open, so there every page asks.
#[test]
#[ignore]
fn the_settings_tell_their_page() {
    start().unwrap();
    let open = || crate::risk::guards_privacy(&front().app, ""); // "Settings", or "Gnome-control-center" on another desktop
    let guarded = |name: &str| {
        let mut settings = std::process::Command::new("gnome-control-center").arg(name).env("XDG_CURRENT_DESKTOP", "GNOME").spawn().unwrap();
        assert!(wait_until(15_000, open), "{name}: {:?}", front());
        wait_until(4000, || !front_page().window.is_empty());
        let began = Instant::now();
        let page = front_page();
        println!("{name}: {page:?} in {:?}", began.elapsed());
        settings.kill().unwrap();
        settings.wait().unwrap();
        assert!(wait_until(5000, || !open()));
        (crate::risk::guards_privacy(&page.app, &page.window), page.window)
    };
    for name in ["system", "privacy", "online-accounts"] {
        assert!(guarded(name).0, "{name}");
    }
    let (asks, page) = guarded("display");
    assert!(page.is_empty() || !asks, "{page}");
}

/// The settings of other desktops, in the language of the desktop. For KDE's this needs systemsettings, plasma-desktop, kscreen and
/// plasma-pa, and the settings of the others: too much for every run.
#[test]
#[ignore]
fn the_settings_of_other_desktops_tell_their_page() {
    start().unwrap();
    let all = [
        ("systemsettings", "kcm_users", true),
        ("systemsettings", "kcm_kscreen", false),
        ("systemsettings", "kcm_pulseaudio", false),
        ("systemsettings", "kcm_keyboard", false),
        ("cinnamon-settings", "", true),
        ("cinnamon-settings", "privacy", true),
        ("cinnamon-settings", "display", false),
        ("cinnamon-settings", "sound", false),
        ("xfce4-session-settings", "", true),
        ("xfce4-display-settings", "", false),
        ("budgie-control-center", "user-accounts", true),
        ("mate-about-me", "", true),
        ("mate-user-admin", "", true),
        ("mate-session-properties", "", true),
        ("mate-screensaver-preferences", "", true),
        ("mate-default-applications-properties", "", true),
        ("mate-display-properties", "", false),
        ("lxqt-admin-user", "", true),
        ("lxqt-config-session", "", true),
        ("lxqt-config-file-associations", "", true),
        ("lxqt-config-monitor", "", false),
    ];
    for (program, name, asks) in all {
        if !in_path(program) {
            println!("skipped, not installed: {program} {name}");
            continue;
        }
        let mut settings = std::process::Command::new(program).args(name.split_whitespace()).spawn().unwrap();
        assert!(wait_until(15_000, || !front().window.is_empty()), "{program} {name}");
        sleep(ms(1500)); // the title comes after the window
        let began = Instant::now();
        let page = front_page();
        println!("{program} {name}: {page:?} in {:?}", began.elapsed());
        settings.kill().unwrap();
        settings.wait().unwrap();
        assert!(wait_until(5000, || front().window.is_empty()), "{:?}", front());
        assert_eq!(crate::risk::guards_privacy(&page.app, &page.window), asks, "{page:?}");
    }
}

/// Chrome hides its pages from accessibility unless it is started for it: once as an app, once with a link.
#[test]
#[ignore]
fn chrome_shows_its_pages() {
    if !in_path("google-chrome") {
        println!("skipped, not installed: google-chrome");
        return;
    }
    start().unwrap();
    let close = || {
        let _ = std::process::Command::new("pkill").args(["-f", "/chrome/chrome"]).status();
        assert!(wait_until(10_000, || !front().app.contains("Chrome")), "{:?}", front());
    };
    std::fs::create_dir_all(config().join("google-chrome")).unwrap();
    std::fs::write(config().join("google-chrome/First Run"), "").unwrap(); // else its terms come first
    let chrome = apps().into_iter().find(|a| a.name == "Google Chrome").expect("not among the apps");
    println!("{:?}", open_app(&chrome));
    // not of a window that another test has left there
    assert!(wait_until(20_000, || front().app.contains("Chrome") && !read_screen().elements.is_empty()), "nothing can be read in {:?}", front());
    println!("as an app: {} elements in {:?}", read_screen().elements.len(), front());
    close();

    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for mut c in server.incoming().flatten() {
            let _ = c.read(&mut [0; 4096]);
            let page = "<title>Bats</title><a href='/more'>All about bats</a>";
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        }
    });
    std::fs::write(config().join("mimeapps.list"), "[Default Applications]\nx-scheme-handler/https=google-chrome.desktop\n").unwrap();
    open_url(&url).unwrap();
    let there = wait_until(20_000, || read_screen().elements.iter().any(|e| e.label.contains("All about bats")));
    let page = web_page();
    println!("with a link: {page:?}, {} elements in {:?}", read_screen().elements.len(), front());
    assert!(there, "the link of the page cannot be read");
    close();
    assert_eq!(page.map(|p| p.0), Some(url));
}

/// The same Chrome, but not started by Vesper: it shows nothing, and Vesper knows why. On Wayland once more as an older app.
#[test]
#[ignore]
fn knows_an_app_that_hides_itself() {
    if !in_path("google-chrome") {
        println!("skipped, not installed: google-chrome");
        return;
    }
    let _ = start(); // on Wayland it may answer with a notice
    let kinds = if wayland() { &["wayland", "x11"][..] } else { &["x11"] };
    for kind in kinds {
        assert!(!chromium_in_front(), "before it is open: {:?}", front());
        let home = format!("--user-data-dir={}", std::env::temp_dir().join(format!("hidden-{kind}")).display());
        let line = [&home, &format!("--ozone-platform={kind}"), "--no-first-run", "--no-default-browser-check", "about:blank"].map(str::to_owned);
        let mut chrome = std::process::Command::new("google-chrome").args(line).stderr(std::process::Stdio::null()).spawn().unwrap();
        let known = wait_until(20_000, chromium_in_front);
        println!("{kind}: known {known}, {} elements in {:?}", read_screen().elements.len(), front());
        let hidden = read_screen().elements.is_empty();
        let _ = std::process::Command::new("pkill").args(["-f", "--", &home]).status();
        let _ = chrome.wait();
        assert!(known && hidden, "{kind}: known {known}, hidden {hidden}");
        assert!(wait_until(10_000, || !chromium_in_front()), "after it was closed: {:?}", front());
    }
}
