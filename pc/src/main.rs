//! Vesper for Windows and Linux: talk to your computer and watch it work.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")] // no black window beside the avatar
mod action;
mod agents;
mod ai;
mod canvas;
mod client;
mod ear;
mod guard;
mod hearing;
mod instant;
mod mcp;
mod os;
mod paint;
mod risk;
mod rules;
mod run;
mod settings;
mod texts;
mod ui;
mod update;
mod win;

use std::process::ExitCode;
#[cfg(feature = "trial")]
use std::sync::Mutex;

/// For the tests. Commands without any window: lines on the terminal, the drawing only in memory.
#[cfg(feature = "trial")]
struct Terminal {
    yes: bool,
    canvas: Mutex<canvas::Canvas>,
}

#[cfg(feature = "trial")]
impl Terminal {
    fn new(yes: bool) -> Terminal {
        let d = os::display();
        Terminal { yes, canvas: Mutex::new(canvas::Canvas::new((d.area.w / d.scale, d.area.h / d.scale), paint::text_width)) }
    }
}

#[cfg(feature = "trial")]
impl run::Stage for Terminal {
    fn status(&self, what: &str) {
        println!("{what}");
    }
    fn confirm(&self, what: &str) -> bool {
        println!("needs your OK: {what}{}", if self.yes { " (yes)" } else { " (refused in terminal mode)" });
        self.yes
    }
    fn point(&self, _x: f64, _y: f64, _click: bool) {}
    fn canvas(&self, f: &mut dyn FnMut(&mut canvas::Canvas)) {
        f(&mut self.canvas.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn drafting(&self) -> bool {
        false
    }
}

/// In a Wayland session only a part of it works: that is said, but no reason to stop.
#[cfg(feature = "trial")]
fn start() -> Result<(), String> {
    if let Err(why) = os::start() {
        os::allowed()?;
        eprintln!("{why}");
    }
    os::allowed()
}

/// Ok and Err are printed alike; they differ in the exit code.
fn command(args: &[String]) -> Result<String, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["version"] => Ok(format!("vesper {}", env!("CARGO_PKG_VERSION"))),
        #[cfg(feature = "trial")]
        ["screen"] => {
            start()?;
            Ok(os::read_screen().text)
        }
        // whether an agent's keys would reach an open menu
        #[cfg(feature = "trial")]
        ["menu"] => {
            start()?;
            Ok(format!("menu open: {}", os::menu_open().map_or("nothing tells".into(), |open| open.to_string())))
        }
        // the screen as the AI gets it
        #[cfg(feature = "trial")]
        ["picture", file] => {
            start()?;
            let picture = os::screenshot(&os::display()).ok_or("there is no picture of this screen")?;
            std::fs::write(file, picture).map(|_| String::new()).map_err(|e| e.to_string())
        }
        #[cfg(feature = "trial")]
        ["step", ref all @ ..] if !all.is_empty() => {
            let read = |json: &&str| serde_json::from_str(json).ok().and_then(|v| action::Action::from_json(&v));
            let actions = all.iter().map(read).collect::<Option<Vec<_>>>().ok_or("not an action: {\"kind\":\"key\",\"text\":\"ctrl+n\"}")?;
            start()?;
            let done: Result<Vec<_>, _> = actions.iter().map(|a| run::step(a, &Terminal::new(false))).collect();
            done.map(|notes| notes.join("\n"))
        }
        #[cfg(feature = "trial")]
        ["do", said] | ["do", said, "--yes"] | ["do", "--yes", said] if said != "--yes" => {
            start()?;
            let stage = Terminal::new(words.contains(&"--yes"));
            let reply = run::run(said, &run::Cancel::default(), None, &stage);
            println!("{}", reply.as_ref().unwrap_or_else(|e| e));
            println!("drawn: {}", stage.canvas.lock().unwrap_or_else(|e| e.into_inner()).in_words());
            reply.map(|_| String::new()).map_err(|_| String::new())
        }
        // a recording instead of the microphone
        ["hear", file, ref rest @ ..] => {
            let hints: Vec<String> = rest.iter().filter(|a| !a.starts_with("--")).flat_map(|a| a.split(',')).map(|h| h.trim().to_string()).collect();
            ear::hear_file(file, &hints, rest.contains(&"--doze"), rest.contains(&"--real"))
        }
        _ => Err("usage: vesper [listen] | version | do \"<command>\" | screen | status | stop | mcp | hear <file.wav> [names,...] [--doze] [--real]".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // without a command: the app itself
    if args.is_empty() || args == ["listen"] {
        let code = ui::open(!args.is_empty());
        #[cfg(all(target_os = "linux", not(feature = "pretend")))]
        os::settle();
        update::start_again();
        return ExitCode::from(code as u8);
    }
    // For other programs, answered by the running Vesper. A trial build keeps its own `do` and `screen` for the tests.
    match args[0].as_str() {
        // no console: its input and output are the pipes of whoever started it
        "mcp" if args.len() == 1 => {
            mcp::command();
            return ExitCode::SUCCESS;
        }
        "mcp" => {
            #[cfg(windows)]
            os::terminal();
            eprintln!("usage: vesper mcp");
            return ExitCode::from(2);
        }
        "do" | "screen" if cfg!(feature = "trial") => {}
        "do" | "screen" | "status" | "stop" | "help" | "--help" => {
            #[cfg(windows)]
            os::terminal();
            return client::command(&args);
        }
        _ => {}
    }
    #[cfg(windows)]
    os::terminal();
    let done = command(&args);
    #[cfg(all(target_os = "linux", not(feature = "pretend")))]
    os::settle();
    let (text, code) = match done {
        Ok(text) => (text, ExitCode::SUCCESS),
        Err(text) => (text, ExitCode::FAILURE),
    };
    if !text.is_empty() {
        println!("{text}");
    }
    code
}
