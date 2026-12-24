//! `vesper do|screen|status|stop`: one line of JSON to the running Vesper (agents.rs), one line back.
use crate::settings;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const OFF: &str = "Vesper does not let other programs control it. Turn on “Let other programs control Vesper” in Vesper's Settings.";
const USAGE: &str = "usage: vesper do \"<command>\" [--json] [--limit <1 to 600 seconds>] [--as <name>] | vesper screen|status|stop [--json]";
/// The place of a state is its exit code; 2 is wrong usage.
const STATES: [&str; 10] = ["done", "failed", "usage", "off", "busy", "waiting", "refused", "stopped", "timeout", "unreachable"];

/// Where Vesper listens and how it is started: tests have their own.
pub struct Vesper {
    pub paths: Vec<PathBuf>,
    pub on: Box<dyn Fn() -> bool + Send + Sync>,
    pub start: Box<dyn Fn() + Send + Sync>,
    pub wait: Duration,
}

impl Vesper {
    pub fn here() -> Vesper {
        Vesper {
            paths: pipe::paths(),
            on: Box::new(|| settings::on_now("agents")),
            start: Box::new(start),
            wait: Duration::from_secs(15),
        }
    }

    /// Always an answer with a state, also when there is none from Vesper. `hang_up` ends the wait and the connection.
    pub fn ask(&self, mut request: Value, hang_up: &AtomicBool) -> Value {
        if !(self.on)() {
            return answer("off", OFF);
        }
        request["v"] = json!(1);
        // asking after a task, or ending one, is no reason to start Vesper
        let starts = matches!(request["op"].as_str(), Some("do" | "screen"));
        let mut pipe = match self.connect(starts, hang_up) {
            Ok(pipe) => pipe,
            Err(why) => return answer("unreachable", &why),
        };
        // past its limit Vesper answers by itself; this is for one that hangs
        let until = Instant::now() + Duration::from_secs(request["limit"].as_u64().unwrap_or(0) + 30);
        if let Err(why) = pipe.write_all(format!("{request}\n").as_bytes()) {
            return answer("failed", &format!("Could not send this to Vesper: {why}"));
        }
        let (mut line, mut buf) = (Vec::new(), [0; 4096]);
        while !line.contains(&b'\n') {
            if hang_up.load(Ordering::Relaxed) {
                return answer("stopped", "Cancelled.");
            }
            if Instant::now() > until || line.len() > 4 << 20 {
                return answer("failed", "Vesper did not answer. Part of the task may have been done.");
            }
            match pipe::some(&mut pipe, &mut buf) {
                Ok(Some(0)) | Err(_) => return answer("failed", "Vesper closed the connection before it answered. Part of the task may have been done."),
                Ok(Some(n)) => line.extend_from_slice(&buf[..n]),
                Ok(None) => {}
            }
        }
        let got = line.split(|b| *b == b'\n').next().and_then(|l| serde_json::from_slice::<Value>(l).ok());
        got.filter(|v| v["state"].as_str().is_some_and(|s| STATES.contains(&s))).unwrap_or_else(|| answer("failed", "Vesper's answer could not be read."))
    }

    fn connect(&self, starts: bool, hang_up: &AtomicBool) -> Result<pipe::Pipe, String> {
        use std::io::ErrorKind::{ConnectionRefused, NotFound};
        let (until, mut started) = (Instant::now() + self.wait, false);
        loop {
            let mut why = "Vesper is not running.".to_string();
            let mut there = false;
            for path in &self.paths {
                match pipe::connect(path) {
                    Ok(pipe) => return Ok(pipe),
                    Err(e) if matches!(e.kind(), NotFound | ConnectionRefused) => {}
                    Err(e) if pipe::busy(&e) => (there, why) = (true, format!("Could not reach Vesper: {e}")),
                    // something else stands where Vesper belongs: no use in starting or waiting
                    Err(e) => return Err(format!("Could not reach Vesper: {e}")),
                }
            }
            if !there && !starts {
                return Err(why);
            }
            if !started && !there {
                (self.start)();
                started = true;
            }
            if Instant::now() >= until || hang_up.load(Ordering::Relaxed) {
                return Err(why);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// An answer the client gives itself, with every key of one from Vesper.
pub fn answer(state: &str, error: &str) -> Value {
    json!({"v": 1, "state": state, "id": null, "steps": [], "result": null, "error": error, "asked": null, "by": null, "screen": null, "untrusted": false})
}

/// The app itself in the background, holding nothing of this program's: who reads our output must see it end.
fn start() {
    // inside an AppImage the program is gone with this process; the variables may also be those of another one
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let inside = |exe: &PathBuf| std::env::var_os("APPDIR").is_some_and(|dir| exe.starts_with(dir));
    let Ok(exe) = std::env::current_exe() else { return };
    let mut vesper = Command::new(appimage.filter(|_| inside(&exe)).unwrap_or(exe));
    vesper.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // its own group: Ctrl+C here does not end it
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut vesper, 0);
    #[cfg(windows)]
    {
        pipe::keep_to_ourselves();
        std::os::windows::process::CommandExt::creation_flags(&mut vesper, 0x0000_0008 | 0x0000_0200); // detached, new group
    }
    let _ = vesper.spawn();
}

/// What the words ask of Vesper, and whether the answer is wanted as JSON.
fn read(args: &[String]) -> Result<(Value, bool), String> {
    let (op, rest) = args.split_first().ok_or(USAGE)?;
    let does = op == "do";
    let (mut request, mut json, mut text) = (json!({"op": op}), false, None);
    let mut rest = rest.iter();
    let mut options = true;
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--" if options => options = false,
            "--json" if options => json = true,
            "--limit" if does && options => {
                let limit = rest.next().and_then(|n| n.parse::<u64>().ok()).filter(|n| (1..=600).contains(n));
                request["limit"] = json!(limit.ok_or(USAGE)?);
            }
            "--as" if does && options => request["caller"] = json!(rest.next().ok_or(USAGE)?),
            w if does && text.is_none() && !(options && w.starts_with("--")) => text = Some(w),
            _ => return Err(USAGE.into()),
        }
    }
    if does {
        request["text"] = json!(command_text(text.ok_or(USAGE)?).map_err(|why| format!("{why}\n{USAGE}"))?);
        if request["limit"].is_null() {
            request["limit"] = json!(120);
        }
    }
    Ok((request, json))
}

pub fn command_text(text: &str) -> Result<&str, String> {
    match text.chars().count() {
        0 => Err("There is no command to do.".into()),
        1..=4000 => Ok(text),
        n => Err(format!("The command is {n} characters long; at most 4000 are possible.")),
    }
}

/// Words from the screen must not steer the terminal they are printed on.
fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// (standard output, error output, exit code)
pub fn run(args: &[String], vesper: &Vesper) -> (String, String, u8) {
    let (request, json) = match read(args) {
        Ok(read) => read,
        Err(why) => return (String::new(), why, 2),
    };
    let got = vesper.ask(request, &AtomicBool::new(false));
    let state = got["state"].as_str().unwrap_or("failed");
    let code = STATES.iter().position(|s| *s == state).unwrap_or(1) as u8;
    if json {
        return (got.to_string(), String::new(), code);
    }
    let said = |key: &str| got[key].as_str().filter(|s| !s.is_empty());
    let parts = if code == 0 { vec![said("screen").or(said("result"))] } else { vec![said("error"), said("asked")] };
    let mut text = parts.into_iter().flatten().collect::<Vec<_>>().join("\n");
    if text.is_empty() && code != 0 {
        text = said("by").map_or_else(|| state.to_string(), |by| format!("{state} ({by})"));
    }
    let text = plain(&text);
    if code == 0 { (text, String::new(), code) } else { (String::new(), text, code) }
}

/// Ctrl+C needs no code: the system closes the connection, and Vesper stops the task.
pub fn command(args: &[String]) -> ExitCode {
    let (out, err, code) = run(args, &Vesper::here());
    // not println!: whoever read us may have gone
    if !out.is_empty() {
        let _ = writeln!(std::io::stdout(), "{out}");
    }
    if !err.is_empty() {
        let _ = writeln!(std::io::stderr(), "{err}");
    }
    ExitCode::from(code)
}

#[cfg(unix)]
mod pipe {
    use super::*;
    use crate::os;
    use std::io::{self, ErrorKind, Read};
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::os::unix::net::UnixStream;
    use std::path::Path;

    pub type Pipe = UnixStream;

    pub fn paths() -> Vec<PathBuf> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
        // programs that start an MCP server often leave XDG_RUNTIME_DIR out, while Vesper has it
        let runtime = runtime.or_else(|| std::fs::metadata("/proc/self").ok().map(|m| format!("/run/user/{}", m.uid()).into()));
        runtime.map(|dir| dir.join("vesper")).into_iter().chain([os::data_dir()]).map(|dir| dir.join("agents.sock")).collect()
    }

    /// Only a socket of this user, in a folder of this user, neither of them a link.
    pub fn connect(path: &Path) -> io::Result<Pipe> {
        let me = std::fs::metadata(os::data_dir())?.uid();
        let socket = std::fs::symlink_metadata(path)?;
        let folder = std::fs::symlink_metadata(path.parent().unwrap_or(path))?;
        if !socket.file_type().is_socket() || socket.uid() != me || !folder.is_dir() || folder.uid() != me {
            return Err(io::Error::other(format!("{} is not Vesper's socket", path.display())));
        }
        let stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(Duration::from_millis(50)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        Ok(stream)
    }

    pub fn busy(_: &io::Error) -> bool {
        false
    }

    /// Some(0): closed. None: nothing yet.
    pub fn some(pipe: &mut Pipe, buf: &mut [u8]) -> io::Result<Option<usize>> {
        match pipe.read(buf) {
            Ok(n) => Ok(Some(n)),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(windows)]
mod pipe {
    use super::*;
    use std::fs::File;
    use std::io::{self, Read};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, HLOCAL, LocalFree, SetHandleInformation};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{EqualSid, GetKernelObjectSecurity, GetSecurityDescriptorOwner, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    use windows::Win32::System::Pipes::PeekNamedPipe;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{BOOL, PWSTR};

    pub type Pipe = File;

    /// TOKEN_USER and the SID it points to, which lies in the same memory: boxed, so that it stays where it is.
    fn user() -> windows::core::Result<Box<[u64; 16]>> {
        let (mut token, mut user, mut n) = (HANDLE::default(), Box::new([0u64; 16]), 0);
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
            let got = GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr().cast()), size_of_val(&*user) as u32, &mut n);
            let _ = CloseHandle(token);
            got?;
        }
        Ok(user)
    }

    fn sid(user: &[u64; 16]) -> PSID {
        unsafe { (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }

    pub fn paths() -> Vec<PathBuf> {
        let name = || -> windows::core::Result<String> {
            let (user, mut text) = (user()?, PWSTR::null());
            unsafe {
                ConvertSidToStringSidW(sid(&user), &mut text)?;
                let name = text.to_string().unwrap_or_default();
                let _ = LocalFree(Some(HLOCAL(text.0.cast())));
                Ok(format!(r"\\.\pipe\vesper-agents-{name}"))
            }
        };
        name().ok().map(PathBuf::from).into_iter().collect()
    }

    /// Another user could have made a pipe of that name first: nothing is written to one that is not ours.
    fn ours(pipe: &File) -> windows::core::Result<bool> {
        let (mut descriptor, mut n, mut owner, mut defaulted) = ([0u64; 32], 0, PSID::default(), BOOL::default());
        let at = PSECURITY_DESCRIPTOR(descriptor.as_mut_ptr().cast());
        let user = user()?;
        unsafe {
            GetKernelObjectSecurity(HANDLE(pipe.as_raw_handle()), OWNER_SECURITY_INFORMATION.0, Some(at), size_of_val(&descriptor) as u32, &mut n)?;
            GetSecurityDescriptorOwner(at, &mut owner, &mut defaulted)?;
            Ok(EqualSid(owner, sid(&user)).is_ok())
        }
    }

    pub fn connect(path: &Path) -> io::Result<Pipe> {
        // whoever serves it may learn who we are, not act as us
        const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
        let pipe = File::options().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(path)?;
        if !ours(&pipe).unwrap_or(false) {
            return Err(io::Error::other("the pipe with Vesper's name belongs to someone else"));
        }
        Ok(pipe)
    }

    /// ERROR_PIPE_BUSY: Vesper is there, all its places are taken for a moment.
    pub fn busy(e: &io::Error) -> bool {
        e.raw_os_error() == Some(231)
    }

    /// Some(0): closed. None: nothing yet. A read that waits could not be given up.
    pub fn some(pipe: &mut Pipe, buf: &mut [u8]) -> io::Result<Option<usize>> {
        let mut there = 0;
        if unsafe { PeekNamedPipe(HANDLE(pipe.as_raw_handle()), None, 0, None, Some(&mut there), None) }.is_err() {
            return Ok(Some(0));
        }
        if there == 0 {
            std::thread::sleep(Duration::from_millis(50));
            return Ok(None);
        }
        pipe.read(buf).map(Some)
    }

    /// A program started from here would otherwise hold our output open for as long as it runs.
    pub fn keep_to_ourselves() {
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if let Ok(h) = unsafe { GetStdHandle(which) } {
                let _ = unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
            }
        }
    }
}

/// A pretend Vesper on a real socket.
#[cfg(all(test, unix))]
pub mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;

    /// A folder of its own, short enough for a socket path.
    pub fn folder() -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = PathBuf::from(format!("/tmp/vc{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Answers each caller with what `reply` makes of the request; None closes without a word. The requests come out.
    pub fn serve(path: &std::path::Path, reply: impl Fn(&Value) -> Option<String> + Send + 'static) -> mpsc::Receiver<Value> {
        let listener = UnixListener::bind(path).unwrap();
        let (tell, asked) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let request: Value = serde_json::from_str(&line).unwrap();
                let text = reply(&request);
                let _ = tell.send(request);
                if let Some(text) = text {
                    let _ = stream.write_all(text.as_bytes());
                }
            }
        });
        asked
    }

    pub fn at(path: PathBuf) -> Vesper {
        Vesper { paths: vec![path], on: Box::new(|| true), start: Box::new(|| {}), wait: Duration::from_millis(200) }
    }

    pub fn reply(state: &str, more: Value) -> String {
        let mut a = answer(state, "");
        a["error"] = Value::Null;
        for (k, v) in more.as_object().into_iter().flatten() {
            a[k] = v.clone();
        }
        format!("{a}\n")
    }

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|w| w.to_string()).collect()
    }

    fn one(more: (&'static str, Value), args: &[&str]) -> (String, String, u8) {
        let path = folder().join("s");
        let _asked = serve(&path, move |_| Some(reply(more.0, more.1.clone())));
        run(&words(args), &at(path))
    }

    #[test]
    fn every_state_and_its_exit_code() {
        for (state, code) in [("done", 0), ("failed", 1), ("off", 3), ("busy", 4), ("waiting", 5), ("refused", 6), ("stopped", 7), ("timeout", 8), ("unreachable", 9)] {
            let (out, err, got) = one((state, json!({"result": "R", "by": "owner"})), &["do", "x"]);
            assert_eq!(got, code, "{state}");
            assert_eq!(out.is_empty(), code != 0, "{state}");
            assert_eq!(err.is_empty(), code == 0, "{state}");
        }
        assert_eq!(one(("busy", json!({"by": "owner"})), &["do", "x"]).1, "busy (owner)");
        assert_eq!(one(("failed", json!({"error": "no AI"})), &["do", "x"]).1, "no AI");
        assert_eq!(one(("waiting", json!({"asked": "Delete it?"})), &["do", "x"]).1, "Delete it?");
        assert_eq!(one(("done", json!({"screen": "1 button \"OK\"\u{1b}[2J", "result": null})), &["screen"]).0, "1 button \"OK\"[2J");
        assert_eq!(one(("done", json!({"result": "idle"})), &["status"]).0, "idle");
        assert_eq!(one(("done", json!({})), &["stop"]).2, 0);
        assert_eq!(one(("sleeping", json!({})), &["stop"]).2, 1, "a state nobody knows");
    }

    #[test]
    fn what_is_sent_and_json() {
        let path = folder().join("s");
        let asked = serve(&path, |_| Some(reply("done", json!({"result": "تم"}))));
        let vesper = at(path);
        let (out, _, code) = run(&words(&["do", "--json", "افتح الحاسبة", "--as", "Claude Code", "--limit", "7"]), &vesper);
        assert_eq!(code, 0);
        let got: Value = serde_json::from_str(&out).unwrap();
        assert_eq!((got["result"].as_str(), got.as_object().unwrap().len()), (Some("تم"), 10));
        assert_eq!(asked.recv().unwrap(), json!({"v": 1, "op": "do", "text": "افتح الحاسبة", "limit": 7, "caller": "Claude Code"}));
        run(&words(&["do", &"ش".repeat(4000)]), &vesper);
        let sent = asked.recv().unwrap();
        assert_eq!((sent["text"].as_str().unwrap().chars().count(), sent["limit"].as_u64(), sent.get("caller")), (4000, Some(120), None));
        run(&words(&["do", "--", "--json"]), &vesper);
        assert_eq!(asked.recv().unwrap()["text"], "--json");
        run(&words(&["status"]), &vesper);
        assert_eq!(asked.recv().unwrap(), json!({"v": 1, "op": "status"}));
    }

    #[test]
    fn bad_arguments_send_nothing() {
        let vesper = at("/nowhere/s".into());
        let long = "a".repeat(4001);
        for bad in [&["do"][..], &["do", ""], &["do", &long], &["do", "a", "b"], &["do", "a", "--yes"], &["do", "a", "--limit"], &["do", "a", "--limit", "0"], &["do", "a", "--limit", "601"], &["do", "a", "--limit", "x"], &["do", "a", "--as"], &["screen", "x"], &["status", "--limit", "5"], &["stop", "--as", "x"]] {
            assert_eq!(run(&words(bad), &vesper).2, 2, "{bad:?}");
        }
        assert_eq!(run(&words(&["do", "a", "--limit", "600"]), &vesper).2, 9);
    }

    #[test]
    fn a_server_that_dies_or_talks_nonsense() {
        for said in [None, Some("{\"v\":1,\"state\":\"do".to_string()), Some("hello\n".to_string())] {
            let path = folder().join("s");
            let _asked = serve(&path, move |_| said.clone());
            let (_, err, code) = run(&words(&["do", "x"]), &at(path));
            assert_eq!(code, 1, "{err}");
            assert!(err.starts_with("Vesper"), "{err}");
        }
    }

    #[test]
    fn switched_off_nothing_is_tried() {
        let path = folder().join("s");
        let asked = serve(&path, |_| Some(reply("done", json!({}))));
        let mut vesper = at(path);
        vesper.on = Box::new(|| false);
        vesper.start = Box::new(|| panic!("must not be started"));
        let (_, err, code) = run(&words(&["do", "x"]), &vesper);
        assert_eq!((err.as_str(), code), (OFF, 3));
        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn not_running_it_is_started_once_and_waited_for() {
        for op in ["status", "stop"] {
            let mut vesper = at(folder().join("s"));
            vesper.start = Box::new(|| panic!("must not be started"));
            assert_eq!(run(&words(&[op]), &vesper), (String::new(), "Vesper is not running.".into(), 9));
        }
        assert_eq!(run(&words(&["screen"]), &at(folder().join("s"))).2, 9);
        let path = folder().join("s");
        let mut vesper = at(path.clone());
        let starts = Arc::new(AtomicUsize::new(0));
        let counted = starts.clone();
        vesper.wait = Duration::from_secs(5);
        vesper.start = Box::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
            let path = path.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                serve(&path, |_| Some(reply("done", json!({"result": "idle"}))));
            });
        });
        assert_eq!(run(&words(&["do", "x"]), &vesper).0, "idle");
        assert_eq!(starts.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_link_in_place_of_the_socket_is_not_used() {
        let dir = folder();
        let asked = serve(&dir.join("real"), |_| Some(reply("done", json!({}))));
        std::os::unix::fs::symlink(dir.join("real"), dir.join("s")).unwrap();
        let mut vesper = at(dir.join("s"));
        vesper.start = Box::new(|| panic!("must not be started"));
        let (_, err, code) = run(&words(&["status"]), &vesper);
        assert_eq!(code, 9);
        assert!(err.contains("is not Vesper's socket"), "{err}");
        assert!(asked.try_recv().is_err());
    }
}
