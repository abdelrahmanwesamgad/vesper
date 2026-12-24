//! Other programs give Vesper tasks: one line of JSON in, one line back, over a socket or pipe of this user alone.
//! `Desk` knows the one task there is and answers; `Door` (a socket on Linux, a named pipe on Windows) brings the callers.
use crate::run::{Cancel, first, is_nothing, one_line, shown, stamp};
use serde_json::{Value, json};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};

const LONGEST: usize = 64 * 1024;
const CALLERS: usize = 8;
const SILENCE: Duration = Duration::from_secs(5);
/// How long a question to the owner stays open.
pub const PATIENCE: Duration = Duration::from_secs(600);
const MINUTE: Duration = Duration::from_secs(60);

/// What the window's thread is asked to do.
pub enum Order {
    Do { task: u64, text: String, by: String, cancel: Cancel },
    Stop(u64),
}

/// A task of an agent, also after its end.
struct Task {
    id: u64,
    by: String,
    cancel: Cancel,
    steps: Vec<String>,
    asked: Option<String>,
    refused: bool,
    late: bool,
    /// the state and the words for it
    end: Option<(&'static str, String)>,
}

#[derive(Default)]
struct Book {
    open: bool,
    /// the owner is using Vesper
    owner: bool,
    count: u64,
    /// the one that runs, else the last one
    task: Option<Task>,
    /// no tasks before this moment, and who made the pause; a program does by ending a task while a question is open
    paused: Option<(Instant, Ender)>,
    /// the owner's last No
    no: Option<Instant>,
    /// what `status` said last: only another answer gets a line in the log
    said: Value,
}

/// Who ended a task. Of two the first one here is named.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Ender {
    Owner,
    Another,
    Sender,
}

impl Book {
    fn pause(&mut self, until: Instant, by: Ender) {
        // never shorter, and the owner's own stop is never called a program's
        let same = self.paused.filter(|p| p.0 > Instant::now());
        self.paused = Some(same.map_or((until, by), |(t, who)| (t.max(until), who.min(by))));
    }
    fn refuses(&self) -> Option<Value> {
        let (until, by) = self.paused?;
        let left = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        let who = match by {
            Ender::Owner => return Some(wrong("refused", "The owner stopped agents. Try again later.")),
            Ender::Another => "another program",
            Ender::Sender => "the program that sent it",
        };
        Some(wrong("refused", &format!("This task was cancelled by {who}. Wait {} seconds.", left.as_secs_f64().ceil())))
    }
}

pub struct Desk {
    book: Mutex<Book>,
    post: Box<dyn Fn(Order) + Send + Sync>,
    look: Box<dyn Fn() -> Result<String, String> + Send + Sync>,
    log: PathBuf,
}

fn answer(state: &str) -> Value {
    json!({"v": 1, "state": state, "id": null, "steps": [], "result": null, "error": null, "asked": null, "by": null, "screen": null, "untrusted": false})
}
fn wrong(state: &str, why: &str) -> Value {
    let mut a = answer(state);
    a["error"] = json!(why);
    a
}
fn busy(by: &str) -> Value {
    let mut a = wrong("busy", &format!("Vesper is busy: {by}"));
    a["by"] = json!(by);
    a
}

impl Task {
    fn told(&self, state: &str) -> Value {
        let mut a = answer(state);
        (a["id"], a["by"], a["steps"], a["asked"]) = (json!(self.id.to_string()), json!(self.by), json!(self.steps), json!(self.asked));
        a["untrusted"] = json!(true);
        a
    }
    fn ended(&self) -> Option<Value> {
        let (state, words) = self.end.as_ref()?;
        let mut a = self.told(state);
        a[if *state == "done" { "result" } else { "error" }] = json!(words);
        Some(a)
    }
}

impl Desk {
    /// `post` hands an order to the window's thread, `look` reads the screen; neither may wait for that thread.
    pub fn new(post: impl Fn(Order) + Send + Sync + 'static, look: impl Fn() -> Result<String, String> + Send + Sync + 'static, log: PathBuf) -> Desk {
        Desk { book: Default::default(), post: Box::new(post), look: Box::new(look), log }
    }
    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn with(&self, id: u64, f: impl FnOnce(&mut Task)) {
        if let Some(t) = self.book().task.as_mut().filter(|t| t.id == id && t.end.is_none()) {
            f(t);
        }
    }

    // from the window's thread and the task's own

    pub fn owner(&self, uses: bool) {
        self.book().owner = uses;
    }
    /// The owner began something in the same moment.
    pub fn turn_away(&self, id: u64) {
        self.with(id, |t| t.end = Some(("busy", "Vesper is busy: owner".into())));
    }
    /// The owner stopped an agent's task.
    pub fn halt(&self, now: Instant) {
        self.book().pause(now + 5 * MINUTE, Ender::Owner);
    }
    /// The owner said no.
    pub fn no(&self, now: Instant) {
        self.refused(now, Ender::Owner);
    }
    fn refused(&self, now: Instant, by: Ender) {
        let mut book = self.book();
        let again = book.no.is_some_and(|t| now.saturating_duration_since(t) < 10 * MINUTE);
        book.no = Some(now);
        book.pause(now + if again { 10 } else { 1 } * MINUTE, by);
    }
    #[cfg(test)]
    pub fn paused(&self) -> bool {
        self.book().refuses().is_some()
    }
    pub fn step(&self, id: u64, what: &str) {
        let waits = what == "thinking…" || what.ends_with("trying again…") || what.starts_with("asking ");
        if !waits {
            self.with(id, |t| t.steps.push(first(&one_line(what), 300)));
        }
    }
    pub fn ask(&self, id: u64, what: &str) {
        self.with(id, |t| t.asked = Some(what.into()));
    }
    pub fn answered(&self, id: u64, yes: bool) {
        self.with(id, |t| (t.asked, t.refused) = (None, !yes));
    }
    /// The task's thread is at its end. What it was stopped for counts more than what it says.
    pub fn finish(&self, id: u64, said: Result<String, String>) {
        self.with(id, |t| {
            t.asked = None;
            t.end = Some(match said {
                _ if t.cancel.is_set() && t.late => ("timeout", "The time was up, the task was stopped.".into()),
                _ if t.cancel.is_set() => ("stopped", "The task was stopped.".into()),
                _ if t.refused => ("refused", "The owner said no, or did not answer in time.".into()),
                Ok(words) if is_nothing(&words) => ("failed", "Vesper took this for talk, not for a command.".into()),
                Ok(words) => ("done", words),
                Err(why) => ("failed", why),
            });
        });
    }

    // from the callers' threads

    fn begin(&self, text: &str, by: &str) -> Result<u64, Value> {
        let mut book = self.book();
        if !book.open {
            return Err(wrong("off", "The owner does not let other programs control Vesper."));
        }
        if let Some(a) = book.refuses() {
            return Err(a);
        }
        if let Some(t) = book.task.as_ref().filter(|t| t.end.is_none()) {
            return Err(busy(&t.by));
        }
        if book.owner {
            return Err(busy("owner"));
        }
        book.count += 1;
        let (id, cancel) = (book.count, Cancel::default());
        book.task = Some(Task { id, by: by.into(), cancel: cancel.clone(), steps: vec![], asked: None, refused: false, late: false, end: None });
        drop(book);
        (self.post)(Order::Do { task: id, text: shown(text), by: by.into(), cancel });
        Ok(id)
    }
    /// Only ever a task of an agent: the owner's are not in the book.
    fn stop(&self, id: u64, late: bool) {
        self.with(id, |t| {
            t.late |= late && !t.cancel.is_set();
            t.cancel.set();
        });
        (self.post)(Order::Stop(id));
    }
    /// A caller ends it. With a question open that is a No, else it could ask until a yes slips through; not after the owner's own stop.
    fn withdraw(&self, id: u64, caller: &str) {
        let sender = self.book().task.as_ref().filter(|t| t.id == id && t.asked.is_some() && !t.cancel.is_set()).map(|t| t.by == caller);
        if let Some(sender) = sender {
            self.refused(Instant::now(), if sender { Ender::Sender } else { Ender::Another });
        }
        self.stop(id, false);
    }
    fn status(&self) -> Value {
        let book = self.book();
        let Some(t) = &book.task else { return if book.owner { busy("owner") } else { idle(answer("done")) } };
        match &t.end {
            None => {
                let mut a = t.told("done");
                a["result"] = json!(if t.asked.is_some() { "waiting" } else { "working" });
                a
            }
            Some(_) if book.owner => busy("owner"),
            Some((_, words)) => {
                let mut a = idle(t.told("done"));
                if let Some(steps) = a["steps"].as_array_mut() {
                    steps.push(json!(words));
                }
                a
            }
        }
    }
    fn screen(&self) -> Value {
        {
            let book = self.book();
            if let Some(a) = book.refuses() {
                return a;
            }
            if let Some(t) = book.task.as_ref().filter(|t| t.end.is_none()) {
                return busy(&t.by);
            }
            if book.owner {
                return busy("owner");
            }
        }
        match (self.look)() {
            Ok(text) => {
                let mut a = answer("done");
                (a["screen"], a["untrusted"]) = (json!(text), json!(true));
                a
            }
            Err(why) => wrong("failed", &why),
        }
    }

    /// One caller from the first word to the answer. A task that waits for the owner goes on after it.
    fn serve(&self, mut caller: impl Caller) {
        let Some(line) = line(&mut caller) else { return };
        let request = match line.and_then(|l| read(&l)) {
            Ok(r) => r,
            Err(why) => {
                self.note(&name("", &caller.parent()), "?", "", "failed");
                return tell(&mut caller, &wrong("failed", &why));
            }
        };
        let by = name(&request.caller.unwrap_or_default(), &caller.parent());
        let a = if !self.book().open {
            wrong("off", "The owner does not let other programs control Vesper.")
        } else {
            match request.op.as_str() {
                "do" => return self.work(caller, &request.text, request.limit, &by),
                "screen" => self.screen(),
                "status" => self.status(),
                _ => {
                    let id = self.book().task.as_ref().filter(|t| t.end.is_none()).map(|t| t.id);
                    if let Some(id) = id {
                        self.withdraw(id, &by);
                    }
                    let mut a = answer("done");
                    (a["id"], a["result"]) = (json!(id.map(|id| id.to_string())), json!(if id.is_some() { "Stopped." } else { "No agent's task is running." }));
                    a
                }
            }
        };
        if request.op == "status" && std::mem::replace(&mut self.book().said, a.clone()) == a {
            return tell(&mut caller, &a);
        }
        self.reply(&mut caller, &a, &by, &request.op, "");
    }

    fn work(&self, mut caller: impl Caller, text: &str, limit: Duration, by: &str) {
        let id = match self.begin(text, by) {
            Ok(id) => id,
            Err(a) => return self.reply(&mut caller, &a, by, "do", text),
        };
        let mut caller = Some(caller);
        let mut until = Instant::now() + limit;
        let mut late = false;
        loop {
            let (end, asks) = match self.book().task.as_ref().filter(|t| t.id == id) {
                Some(t) => (t.ended(), t.asked.is_some().then(|| t.told("waiting"))),
                None => return, // the next one has begun
            };
            if let Some(mut a) = end {
                if a["state"] == "busy" {
                    a = busy("owner");
                }
                if let Some(c) = &mut caller {
                    self.reply(c, &a, by, "do", text);
                }
                return;
            }
            let over = Instant::now() >= until;
            if let Some(a) = asks {
                if over && let Some(mut c) = caller.take() {
                    self.reply(&mut c, &a, by, "do", text);
                }
                if caller.is_none() {
                    until = Instant::now() + limit; // for what is left after the owner's yes
                }
            } else if over && late {
                // it does not come to its end, a hung program for example; it stays the one task until it does
                if let Some(c) = &mut caller {
                    let mut a = wrong("timeout", "The time was up. The last step may still be going on.");
                    (a["id"], a["by"]) = (json!(id.to_string()), json!(by));
                    self.reply(c, &a, by, "do", text);
                }
                return;
            } else if over {
                self.stop(id, true);
                (late, until) = (true, Instant::now() + SILENCE);
            }
            match &mut caller {
                None => sleep(Duration::from_millis(100)),
                Some(c) => match c.read(&mut [0; 512]) {
                    Ok(1..) => sleep(Duration::from_millis(50)), // nothing more was asked for
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    _ => {
                        self.note(by, "do", text, "hung up");
                        return self.withdraw(id, by);
                    }
                },
            }
        }
    }

    fn reply(&self, caller: &mut impl Caller, a: &Value, by: &str, op: &str, text: &str) {
        self.note(by, op, text, a["state"].as_str().unwrap_or(""));
        tell(caller, a);
    }

    /// A line in agents.log.
    fn note(&self, by: &str, op: &str, text: &str, state: &str) {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if std::fs::metadata(&self.log).is_ok_and(|m| m.len() >= 1_000_000)
            && let Ok(old) = std::fs::read_to_string(&self.log)
        {
            let half = old.lines().skip(old.lines().count() / 2).fold(String::new(), |all, l| all + l + "\n");
            let temp = self.log.with_extension("tmp");
            let _ = crate::settings::write_private(&temp, &half).and_then(|_| std::fs::rename(&temp, &self.log));
        }
        let mut open = std::fs::OpenOptions::new();
        open.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        let about = if text.is_empty() { String::new() } else { format!(" ({} characters) {}", text.chars().count(), outline(text)) };
        let line = format!("{} {by} | {op}{about} | {state}\n", stamp());
        if let Ok(mut f) = open.open(&self.log) {
            let _ = io::Write::write_all(&mut f, line.as_bytes());
        }
    }
}

fn idle(mut a: Value) -> Value {
    a["result"] = json!("idle");
    a
}

struct Request {
    op: String,
    text: String,
    limit: Duration,
    caller: Option<String>,
}

fn read(line: &[u8]) -> Result<Request, String> {
    let v: Value = serde_json::from_slice(line).ok().filter(Value::is_object).ok_or("This is not a request: one line of JSON is needed.")?;
    if v["v"] != 1 {
        return Err("Only version 1 of these requests is known.".into());
    }
    let op = v["op"].as_str().filter(|op| ["do", "screen", "status", "stop"].contains(op)).ok_or("op must be do, screen, status or stop.")?;
    let text = v["text"].as_str().unwrap_or("");
    if op == "do" && (text.trim().is_empty() || text.chars().count() > 4000) {
        return Err("text must have 1 to 4000 characters.".into());
    }
    let limit = if v["limit"].is_null() { Some(120) } else { v["limit"].as_u64().filter(|n| (1..=600).contains(n)) };
    let limit = limit.ok_or("limit must be 1 to 600 seconds.")?;
    Ok(Request { op: op.into(), text: text.into(), limit: Duration::from_secs(limit), caller: v["caller"].as_str().map(str::to_string) })
}

/// Not to be seen, or turning the direction of the text.
pub fn unseen(c: char) -> bool {
    c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}
/// One line without the characters that cannot be seen or that turn the direction of the text: it stands in a question to the owner.
pub fn in_sight(said: &str) -> String {
    let seen: String = said.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|&c| !unseen(c)).collect();
    seen.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What it calls itself, and behind that the program that started it, which it does not choose. Nobody is called like the owner.
fn name(said: &str, parent: &str) -> String {
    let plain = |s: &str| {
        let kept: String = in_sight(s).chars().filter(|c| c.is_alphanumeric() || " .-_()".contains(*c)).collect();
        first(&in_sight(&kept), 40)
    };
    let (name, parent) = (plain(said), plain(parent));
    let name = if name.is_empty() || name.eq_ignore_ascii_case("owner") { "unnamed" } else { &name };
    format!("{name} ({})", if parent.is_empty() { "unknown program" } else { &parent })
}

/// The first three words for the log, without what may be a secret.
fn outline(text: &str) -> String {
    let words: Vec<String> = one_line(&hidden(text)).split_whitespace().take(3).map(|w| first(w, 30)).collect();
    words.join(" ")
}

/// The text for the log: without what is in quotes, and without what follows a word for typing or for a secret, in the languages of the menu.
fn hidden(text: &str) -> String {
    #[rustfmt::skip]
    const WORDS: [&str; 62] = ["type", "typing", "write", "writing", "password", "passphrase", "passcode", "code", "pin",
        "كتب", "اكتب", "أكتب", "تكتب", "اطبع", "كتابة", "مرور", "كلمة السر", "كلمه السر", "رمز", "كود", "الرقم السري",
        "schreib", "tipp", "eingeb", "passwort", "kennwort", "escrib", "teclea", "contraseña", "clave", "código", "codigo",
        "écri", "ecri", "tape", "saisi", "mot de passe", "scriv", "digita", "codice", "typ", "schrijf", "wachtwoord",
        "pisz", "hasł", "kod", "escrev", "senha", "palavra-passe", "пиш", "напиш", "печат", "введ", "введіт", "парол", "код", "пин", "пін", "yaz", "şifre", "sifre", "parola"];
    let all: Vec<char> = text.chars().collect();
    let low: Vec<char> = all.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect(); // as many as before
    let (mut out, mut i) = (String::new(), 0);
    while i < all.len() {
        // short ones only at the start of a word: "opinion" is no pin
        let begins = i == 0 || !low[i - 1].is_alphanumeric();
        let word = WORDS.iter().map(|w| w.chars().collect::<Vec<_>>()).filter(|w| (w.len() > 3 || begins) && low[i..].starts_with(w)).map(|w| w.len()).max();
        if let Some(n) = word {
            let end = (i + n..all.len()).find(|&e| !all[e].is_alphanumeric()).unwrap_or(all.len());
            out.extend(&all[i..end]);
            return if end < all.len() { out + " [hidden]" } else { out };
        }
        let close = match all[i] {
            '"' => "\"", '“' | '„' => "”“", '«' => "»", '»' => "«", '‘' | '‚' => "’‘", '`' => "`", '「' => "」",
            '\'' if begins => "'",
            _ => "",
        };
        if close.is_empty() {
            out.push(all[i]);
            i += 1;
        } else {
            out += "[hidden]";
            i = (i + 1..all.len()).find(|&e| close.contains(all[e])).map_or(all.len(), |e| e + 1);
        }
    }
    out
}

/// A program at the other end of the line.
trait Caller {
    /// Waits 0.1 s at most. Ok(0): it hung up. WouldBlock: it says nothing.
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize>;
    /// Gives up after a few seconds.
    fn write(&mut self, all: &[u8]) -> io::Result<()>;
    /// The program that started it.
    fn parent(&self) -> String;
}

/// None: it hung up or was silent for too long.
fn line(caller: &mut impl Caller) -> Option<Result<Vec<u8>, String>> {
    let (until, mut line, mut some) = (Instant::now() + SILENCE, vec![], [0; 4096]);
    while Instant::now() < until {
        match caller.read(&mut some) {
            Ok(0) => return None,
            Ok(n) => line.extend_from_slice(&some[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
            Err(_) => return None,
        }
        let end = line.iter().position(|b| *b == b'\n');
        if end.unwrap_or(line.len()) > LONGEST {
            return Some(Err("The request is too long.".into()));
        }
        if let Some(end) = end {
            line.truncate(end);
            return Some(Ok(line));
        }
    }
    None
}
fn tell(caller: &mut impl Caller, a: &Value) {
    let _ = caller.write(format!("{a}\n").as_bytes());
}

/// One of the places for callers; free again when it is dropped.
struct Seat(Arc<AtomicUsize>);
impl Seat {
    fn take(seats: &Arc<AtomicUsize>) -> Option<Seat> {
        let seat = Seat(seats.clone());
        (seats.fetch_add(1, Ordering::SeqCst) < CALLERS).then_some(seat)
    }
}
impl Drop for Seat {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Open while it exists.
pub struct Door {
    desk: Arc<Desk>,
    path: PathBuf,
    shut: Arc<AtomicBool>,
}

impl Door {
    pub fn open(desk: Arc<Desk>, path: PathBuf) -> Result<Door, String> {
        let shut = Arc::new(AtomicBool::new(false));
        let (seats, over, at) = (Arc::default(), shut.clone(), desk.clone());
        line::listen(&path, over, move |mut stream| {
            let Some(seat) = Seat::take(&seats) else {
                let _ = stream.read(&mut vec![0; LONGEST]); // what it says has to be out of the way, or the answer can get lost
                return tell(&mut stream, &busy("other programs"));
            };
            let desk = at.clone();
            let _ = std::thread::Builder::new().spawn(move || {
                let _seat = seat;
                desk.serve(stream);
            });
        })?;
        // the switch lifts a pause
        let mut book = desk.book();
        (book.open, book.paused, book.no) = (true, None, None);
        drop(book);
        Ok(Door { desk, path, shut })
    }
}
impl Drop for Door {
    fn drop(&mut self) {
        self.desk.book().open = false;
        self.shut.store(true, Ordering::SeqCst);
        line::wake(&self.path);
    }
}

pub use line::address;

#[cfg(unix)]
mod line {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};

    pub fn address() -> Result<PathBuf, String> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("vesper"));
        Ok(runtime.unwrap_or_else(crate::os::data_dir).join("agents.sock"))
    }

    fn me() -> u32 {
        unsafe extern "C" {
            safe fn geteuid() -> u32;
        }
        geteuid()
    }

    /// The user and the process at the other end.
    #[cfg(target_os = "linux")]
    fn peer(of: &UnixStream) -> Option<(u32, i32)> {
        rustix::net::sockopt::socket_peercred(of).ok().map(|c| (c.uid.as_raw(), c.pid.as_raw_nonzero().get()))
    }
    #[cfg(not(target_os = "linux"))]
    fn peer(of: &UnixStream) -> Option<(u32, i32)> {
        unsafe extern "C" {
            fn getpeereid(socket: i32, user: *mut u32, group: *mut u32) -> i32;
        }
        let (mut user, mut group) = (0, 0);
        (unsafe { getpeereid(std::os::fd::AsRawFd::as_raw_fd(of), &mut user, &mut group) } == 0).then_some((user, 0))
    }

    pub struct Stream(UnixStream, i32);

    impl Caller for Stream {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            self.0.read(to).map_err(|e| if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) { ErrorKind::WouldBlock.into() } else { e })
        }
        fn write(&mut self, all: &[u8]) -> io::Result<()> {
            self.0.write_all(all)
        }
        fn parent(&self) -> String {
            let status = std::fs::read_to_string(format!("/proc/{}/status", self.1)).unwrap_or_default();
            let parent = status.lines().find_map(|l| l.strip_prefix("PPid:")).unwrap_or("").trim();
            std::fs::read_to_string(format!("/proc/{parent}/comm")).unwrap_or_default()
        }
    }

    pub fn listen(path: &Path, shut: Arc<AtomicBool>, met: impl Fn(Stream) + Send + 'static) -> Result<(), String> {
        let said = |e: io::Error| format!("Other programs cannot reach Vesper: {}: {e}", path.display());
        let not_ours = || format!("Other programs cannot reach Vesper: something else is at {}", path.display());
        let folder = path.parent().ok_or_else(not_ours)?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(said)?;
        let about = std::fs::symlink_metadata(folder).map_err(said)?;
        if !about.is_dir() || about.uid() != me() {
            return Err(not_ours());
        }
        std::fs::set_permissions(folder, PermissionsExt::from_mode(0o700)).map_err(said)?;
        match std::fs::symlink_metadata(path) {
            // left behind by a Vesper that is gone
            Ok(old) if old.file_type().is_socket() && old.uid() == me() && UnixStream::connect(path).is_err() => std::fs::remove_file(path).map_err(said)?,
            Ok(_) => return Err(not_ours()),
            Err(_) => {}
        }
        let listener = UnixListener::bind(path).map_err(said)?;
        std::fs::set_permissions(path, PermissionsExt::from_mode(0o600)).map_err(said)?;
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if shut.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else {
                    sleep(Duration::from_millis(100)); // out of files, for example
                    continue;
                };
                let set = stream.set_read_timeout(Some(Duration::from_millis(100))).and_then(|()| stream.set_write_timeout(Some(SILENCE)));
                if let (Ok(()), Some((user, process))) = (set, peer(&stream))
                    && user == me()
                {
                    met(Stream(stream, process));
                }
            }
        });
        Ok(())
    }

    /// `listen` sees that it is over; nobody finds the way there any more.
    pub fn wake(path: &Path) {
        let _ = UnixStream::connect(path);
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(windows)]
mod line {
    use super::*;
    use windows::Win32::Foundation::{CloseHandle, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, SetNamedPipeHandleState};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{HSTRING, PWSTR};

    fn sid() -> windows::core::Result<String> {
        let (mut token, mut user, mut n, mut text) = (HANDLE::default(), [0u64; 16], 0, PWSTR::null());
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
            let got = GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr().cast()), size_of_val(&user) as u32, &mut n);
            let _ = CloseHandle(token);
            got?;
            ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
            let sid = text.to_string().unwrap_or_default();
            let _ = LocalFree(Some(HLOCAL(text.0.cast())));
            Ok(sid)
        }
    }

    pub fn address() -> Result<PathBuf, String> {
        sid().map(|s| format!(r"\\.\pipe\vesper-agents-{s}").into()).map_err(|e| format!("Other programs cannot reach Vesper: {e}"))
    }

    pub struct Stream(HANDLE);
    unsafe impl Send for Stream {} // a handle belongs to the process, not to a thread

    impl Drop for Stream {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) }; // what was written can still be read
        }
    }

    /// The next place in the pipe: for this user alone, and never from another computer.
    fn place(path: &Path, first: bool) -> windows::core::Result<Stream> {
        let sid = sid()?;
        let mut rights = PSECURITY_DESCRIPTOR::default();
        unsafe {
            // the owner is named too: with administrator rights it would be the group of all administrators
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(format!("O:{sid}D:P(A;;GA;;;{sid})")), SDDL_REVISION_1, &mut rights, None)?;
            let about = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: rights.0, bInheritHandle: false.into() };
            let how = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
            let pipe = CreateNamedPipeW(&HSTRING::from(path), how, PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 65536, 65536, 0, Some(&about));
            let failed = windows::core::Error::from_thread();
            let _ = LocalFree(Some(HLOCAL(rights.0)));
            if pipe.is_invalid() { Err(failed) } else { Ok(Stream(pipe)) }
        }
    }

    impl Caller for Stream {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            for _ in 0..10 {
                let mut n = 0;
                match unsafe { ReadFile(self.0, Some(&mut *to), Some(&mut n), None) } {
                    Ok(()) if n > 0 => return Ok(n as usize),
                    Err(e) if e.code() != ERROR_NO_DATA.to_hresult() => return Ok(0),
                    _ => sleep(Duration::from_millis(10)),
                }
            }
            Err(ErrorKind::WouldBlock.into())
        }
        fn write(&mut self, mut all: &[u8]) -> io::Result<()> {
            let until = Instant::now() + SILENCE;
            while !all.is_empty() {
                // a piece that has no room is not written at all
                let mut n = 0;
                unsafe { WriteFile(self.0, Some(&all[..all.len().min(4096)]), Some(&mut n), None) }.map_err(io::Error::other)?;
                all = &all[n as usize..];
                if n == 0 {
                    if Instant::now() >= until {
                        return Err(ErrorKind::TimedOut.into());
                    }
                    sleep(Duration::from_millis(10));
                }
            }
            Ok(())
        }
        fn parent(&self) -> String {
            let mut id = 0;
            if unsafe { GetNamedPipeClientProcessId(self.0, &mut id) }.is_err() {
                return String::new();
            }
            let mut all = vec![];
            unsafe {
                let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return String::new() };
                let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                let mut more = Process32FirstW(list, &mut one);
                while more.is_ok() {
                    let end = one.szExeFile.iter().position(|c| *c == 0).unwrap_or(one.szExeFile.len());
                    all.push((one.th32ProcessID, one.th32ParentProcessID, String::from_utf16_lossy(&one.szExeFile[..end])));
                    more = Process32NextW(list, &mut one);
                }
                let _ = CloseHandle(list);
            }
            let above = |id| all.iter().find(|p| p.0 == id).and_then(|p| all.iter().find(|q| q.0 == p.1));
            // vesper.com only hands on what a terminal gave it
            let parent = above(id).and_then(|p| if p.2.eq_ignore_ascii_case("vesper.com") { above(p.0) } else { Some(p) });
            parent.map(|p| p.2.trim_end_matches(".exe").to_string()).unwrap_or_default()
        }
    }

    pub fn listen(path: &Path, shut: Arc<AtomicBool>, met: impl Fn(Stream) + Send + 'static) -> Result<(), String> {
        // fails if a pipe with this name is there already
        let mut next = place(path, true).map_err(|e| format!("Other programs cannot reach Vesper: {e}"))?;
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            loop {
                let came = unsafe { ConnectNamedPipe(next.0, None) };
                if shut.load(Ordering::SeqCst) {
                    return;
                }
                // the new place first, so that the name is never free for another program
                let new = loop {
                    match place(&path, false) {
                        _ if shut.load(Ordering::SeqCst) => return, // `wake` may have found no free place
                        Ok(new) => break new,
                        Err(_) => sleep(Duration::from_millis(100)),
                    }
                };
                let stream = std::mem::replace(&mut next, new);
                let waits_never = unsafe { SetNamedPipeHandleState(stream.0, Some(&PIPE_NOWAIT), None, None) };
                if (came.is_ok() || came.is_err_and(|e| e.code() == ERROR_PIPE_CONNECTED.to_hresult())) && waits_never.is_ok() {
                    met(stream);
                }
            }
        });
        Ok(())
    }

    pub fn wake(path: &Path) {
        let _ = std::fs::OpenOptions::new().read(true).write(true).open(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc::{Receiver, Sender, channel};

    #[cfg(unix)]
    type Line = std::os::unix::net::UnixStream;
    #[cfg(windows)]
    type Line = std::fs::File;

    /// Everything of its own: the way in, the log, and the orders that would go to the window's thread.
    struct Office {
        desk: Arc<Desk>,
        door: Option<Door>,
        path: PathBuf,
        orders: Receiver<Order>,
        log: PathBuf,
    }
    fn place() -> (PathBuf, PathBuf) {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = format!("va{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst));
        #[cfg(unix)]
        let (dir, path) = (PathBuf::from("/tmp").join(&n), PathBuf::from("/tmp").join(&n).join("s/agents.sock"));
        #[cfg(windows)]
        let (dir, path) = (std::env::temp_dir().join(&n), PathBuf::from(format!(r"\\.\pipe\{n}")));
        std::fs::create_dir_all(&dir).unwrap();
        (path, dir.join("agents.log"))
    }
    fn office() -> Office {
        let ((path, log), (tx, orders)) = (place(), channel::<Order>());
        let tx: Mutex<Sender<Order>> = Mutex::new(tx);
        let look = || Ok("0 button \"Bold\"".to_string());
        let desk = Arc::new(Desk::new(move |o| drop(tx.lock().unwrap().send(o)), look, log.clone()));
        let door = Some(Door::open(desk.clone(), path.clone()).unwrap());
        Office { desk, door, path, orders, log }
    }
    impl Drop for Office {
        fn drop(&mut self) {
            self.door.take();
            let _ = std::fs::remove_dir_all(self.log.parent().unwrap());
        }
    }
    impl Office {
        fn call(&self, line: &[u8]) -> Line {
            #[cfg(unix)]
            let mut l = Line::connect(&self.path).unwrap();
            #[cfg(windows)]
            let mut l = loop {
                match std::fs::OpenOptions::new().read(true).write(true).open(&self.path) {
                    Ok(l) => break l,
                    Err(_) => sleep(Duration::from_millis(5)), // all places taken for a moment
                }
            };
            let _ = l.write_all(line);
            l
        }
        fn ask(&self, line: &str) -> Value {
            hear(self.call(format!("{line}\n").as_bytes()))
        }
        fn work(&self) -> (u64, String, String, Cancel) {
            match self.orders.recv_timeout(Duration::from_secs(5)).unwrap() {
                Order::Do { task, text, by, cancel } => (task, text, by, cancel),
                Order::Stop(_) => panic!("a stop"),
            }
        }
        fn stopped(&self) -> u64 {
            match self.orders.recv_timeout(Duration::from_secs(5)).unwrap() {
                Order::Stop(id) => id,
                Order::Do { .. } => panic!("a task"),
            }
        }
    }
    fn hear(mut l: Line) -> Value {
        let mut all = String::new();
        l.read_to_string(&mut all).unwrap();
        assert!(all.ends_with('\n') && all.lines().count() == 1, "{all:?}");
        let v: Value = serde_json::from_str(&all).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 10, "all keys: {v}");
        v
    }
    fn when(mut ready: impl FnMut() -> bool) {
        for _ in 0..500 {
            if ready() {
                return;
            }
            sleep(Duration::from_millis(10));
        }
        panic!("it never happened");
    }

    /// The program behind the name differs from machine to machine.
    fn is_by(by: &Value, name: &str) -> bool {
        by.as_str().is_some_and(|by| by.starts_with(&format!("{name} (")) && by.ends_with(')'))
    }

    const DO: &[u8] = b"{\"v\":1,\"op\":\"do\",\"text\":\"open notes\",\"caller\":\"Alpha\"}\n";

    #[test]
    fn a_task_from_start_to_end() {
        let o = office();
        assert_eq!(o.ask(r#"{"v":1,"op":"status"}"#)["result"], "idle");
        let l = o.call("{\"v\":1,\"op\":\"do\",\"text\":\"open\\nnotes\",\"caller\":\" Claude\\n\u{202e}Code\"}\n".as_bytes());
        let (id, text, by, _) = o.work();
        assert!(text == "open\\nnotes" && is_by(&json!(by), "Claude Code"), "{by}");
        o.desk.step(id, "thinking…");
        o.desk.step(id, "opened Notes");
        let s = o.ask(r#"{"v":1,"op":"status"}"#);
        assert_eq!((&s["result"], &s["by"], &s["steps"]), (&json!("working"), &json!(by), &json!(["opened Notes"])));
        // one at a time
        let b = hear(o.call(DO));
        assert_eq!((&b["state"], &b["by"]), (&json!("busy"), &json!(by)));
        assert_eq!(o.ask(r#"{"v":1,"op":"screen"}"#)["state"], "busy");
        o.desk.finish(id, Ok("Notes is open.".into()));
        assert_eq!(hear(l), json!({"v": 1, "state": "done", "id": id.to_string(), "steps": ["opened Notes"], "result": "Notes is open.", "error": null, "asked": null, "by": by, "screen": null, "untrusted": true}));
        let s = o.ask(r#"{"v":1,"op":"status"}"#);
        assert_eq!((&s["result"], &s["steps"]), (&json!("idle"), &json!(["opened Notes", "Notes is open."])));
        let s = o.ask(r#"{"v":1,"op":"screen"}"#);
        assert_eq!((&s["screen"], &s["untrusted"]), (&json!("0 button \"Bold\""), &json!(true)));
        // the owner's own use is nobody's business
        o.desk.owner(true);
        for op in ["do\",\"text\":\"x", "status", "screen"] {
            let a = o.ask(&format!(r#"{{"v":1,"op":"{op}"}}"#));
            assert_eq!((&a["state"], &a["by"], &a["steps"]), (&json!("busy"), &json!("owner"), &json!([])), "{op}");
        }
        assert_eq!(o.ask(r#"{"v":1,"op":"stop"}"#)["result"], "No agent's task is running.");
        assert!(o.orders.try_recv().is_err(), "nothing of the owner's is stopped");
    }

    #[test]
    fn stopped_midway_and_hung_up() {
        let o = office();
        let l = o.call(DO);
        let (id, .., cancel) = o.work();
        o.desk.step(id, "typed 5 characters");
        assert_eq!(o.ask(r#"{"v":1,"op":"stop"}"#)["state"], "done");
        assert!(o.stopped() == id && cancel.is_set());
        o.desk.finish(id, Err("Stopped.".into()));
        let a = hear(l);
        assert_eq!((&a["state"], &a["steps"]), (&json!("stopped"), &json!(["typed 5 characters"])));

        let l = o.call(DO);
        let (id, .., cancel) = o.work();
        drop(l);
        assert!(o.stopped() == id && cancel.is_set());
        assert_eq!(hear(o.call(DO))["state"], "busy", "until it has really ended");
        assert!(!o.desk.paused());
        o.desk.finish(id, Err("Stopped.".into()));
        // the owner was faster
        let l = o.call(DO);
        let (id, ..) = o.work();
        o.desk.turn_away(id);
        let a = hear(l);
        assert_eq!((&a["state"], &a["by"]), (&json!("busy"), &json!("owner")));
    }

    #[test]
    fn the_limit_and_the_question() {
        let o = office();
        let short = |text: &str| o.call(format!("{{\"v\":1,\"op\":\"do\",\"limit\":1,\"caller\":\"Alpha\",\"text\":\"{text}\"}}\n").as_bytes());
        let l = short("work");
        let (id, .., cancel) = o.work();
        assert!(o.stopped() == id && cancel.is_set());
        o.desk.finish(id, Err("Stopped.".into()));
        assert_eq!(hear(l)["state"], "timeout");

        // nobody answers: the question stays, the caller is told, and its leaving stops nothing
        for yes in [true, false] {
            let l = short("tidy up");
            let (id, .., cancel) = o.work();
            o.desk.ask(id, "click “Delete all”");
            let a = hear(l);
            assert_eq!((&a["state"], &a["asked"]), (&json!("waiting"), &json!("click “Delete all”")));
            sleep(Duration::from_millis(300));
            assert!(!cancel.is_set());
            let s = o.ask(r#"{"v":1,"op":"status"}"#);
            assert_eq!((&s["state"], &s["result"], &s["asked"]), (&json!("done"), &json!("waiting"), &json!("click “Delete all”")));
            // nothing that is said here is an answer to it
            for more in [r#"{"v":1,"op":"yes"}"#, r#"{"v":1,"op":"answer","ok":true}"#, r#"{"v":1,"op":"do","text":"yes"}"#] {
                assert_ne!(o.ask(more)["state"], "done");
            }
            assert!(o.orders.try_recv().is_err());
            o.desk.answered(id, yes);
            if yes {
                // the rest has its own time, also with nobody on the line
                assert_eq!(o.stopped(), id);
            }
            o.desk.finish(id, Err("Cancelled.".into()));
            assert_eq!(o.ask(r#"{"v":1,"op":"status"}"#)["steps"], json!([if yes { "The time was up, the task was stopped." } else { "The owner said no, or did not answer in time." }]));
        }
        let l = o.call(DO);
        let (id, ..) = o.work();
        o.desk.ask(id, "send it");
        o.desk.answered(id, false);
        o.desk.finish(id, Err("Cancelled.".into()));
        assert_eq!(hear(l)["state"], "refused");
    }

    #[test]
    fn stop_and_no_keep_the_agents_out() {
        let mut o = office();
        let refused = |o: &Office, op: &str| {
            let a = o.ask(&format!(r#"{{"v":1,"op":"{op}","text":"x"}}"#));
            a["state"] == "refused" && a["error"] == "The owner stopped agents. Try again later."
        };
        // an agent's own stop does not count
        let l = o.call(DO);
        let (id, ..) = o.work();
        o.ask(r#"{"v":1,"op":"stop"}"#);
        o.stopped();
        o.desk.finish(id, Err("Stopped.".into()));
        assert!(hear(l)["state"] == "stopped" && !o.desk.paused());
        let now = Instant::now();
        let until = |o: &Office| o.desk.book().paused.unwrap().0.saturating_duration_since(now).as_secs();
        o.desk.no(now);
        assert!(until(&o) == 60 && refused(&o, "do") && refused(&o, "screen"));
        assert_eq!(o.ask(r#"{"v":1,"op":"status"}"#)["state"], "done");
        assert!(o.orders.try_recv().is_err());
        o.desk.halt(now);
        assert_eq!(until(&o), 300);
        o.desk.no(now);
        assert_eq!(until(&o), 600, "the second No within ten minutes");
        o.desk.halt(now);
        assert_eq!(until(&o), 600, "never shorter");
        // it ends by itself
        o.desk.book().paused = Some((now, Ender::Owner));
        assert!(!o.desk.paused());
        // and with the switch
        o.desk.halt(now);
        o.door.take();
        when(|| Door::open(o.desk.clone(), o.path.clone()).map(|d| o.door = Some(d)).is_ok());
        assert!(!o.desk.paused());
        o.desk.no(now);
        assert_eq!(until(&o), 60, "and it begins anew");
    }

    #[test]
    fn hanging_up_on_a_question_is_a_no() {
        let o = office();
        let l = o.call(DO);
        let (id, .., cancel) = o.work();
        o.desk.ask(id, "click “Delete all”");
        drop(l);
        assert!(o.stopped() == id && cancel.is_set());
        when(|| o.desk.paused());
        o.desk.finish(id, Err("Stopped.".into()));

        // the same with stop, from whomever; after the owner's own stop it adds nothing
        for (owner_first, caller, who) in [(false, "Alpha", "the program that sent it"), (false, "Beta", "another program"), (true, "Alpha", "")] {
            let o = office();
            let _l = o.call(DO);
            let (id, .., cancel) = o.work();
            o.desk.ask(id, "click “Delete all”");
            if owner_first {
                cancel.set();
            }
            o.ask(&format!(r#"{{"v":1,"op":"stop","caller":"{caller}"}}"#));
            assert_eq!(o.desk.paused(), !owner_first);
            if !owner_first {
                // it is told what it did, and how long it has to wait
                let why = || o.ask(std::str::from_utf8(DO).unwrap().trim())["error"].as_str().unwrap().to_string();
                let wait: u64 = why().strip_prefix(&format!("This task was cancelled by {who}. Wait ")).unwrap().strip_suffix(" seconds.").unwrap().parse().unwrap();
                assert!((50..=60).contains(&wait), "{wait}");
                o.desk.halt(Instant::now());
                assert_eq!(why(), "The owner stopped agents. Try again later.");
                o.desk.refused(Instant::now(), Ender::Sender);
                assert_eq!(why(), "The owner stopped agents. Try again later.", "still the owner's");
            }
        }
    }

    #[test]
    fn the_same_status_is_logged_once() {
        let o = office();
        let status = || (0..3).for_each(|_| drop(o.ask(r#"{"v":1,"op":"status"}"#)));
        let lines = || std::fs::read_to_string(&o.log).unwrap().matches("| status |").count();
        status();
        assert_eq!(lines(), 1);
        let _l = o.call(DO);
        let (id, ..) = o.work();
        status();
        assert_eq!(lines(), 2);
        o.desk.step(id, "opened Notes");
        status();
        assert_eq!(lines(), 3);
        o.desk.finish(id, Ok("Done.".into()));
        status();
        assert_eq!(lines(), 4);
    }

    #[test]
    fn junk_and_silence() {
        let o = office();
        let long = format!(r#"{{"v":1,"op":"do","text":"{}"}}"#, "ش".repeat(4001));
        for bad in ["", "hello", "[1]", "\u{0}\u{1}", r#"{"op":"status"}"#, r#"{"v":2,"op":"status"}"#, r#"{"v":1,"op":"allow"}"#, r#"{"v":1}"#, r#"{"v":1,"op":"do"}"#, r#"{"v":1,"op":"do","text":" "}"#,
            r#"{"v":1,"op":"do","text":"x","limit":0}"#, r#"{"v":1,"op":"do","text":"x","limit":601}"#, r#"{"v":1,"op":"do","text":"x","limit":"9"}"#, long.as_str()] {
            let a = o.ask(bad);
            assert!(a["state"] == "failed" && a["error"].is_string(), "{bad}: {a}");
        }
        assert_eq!(hear(o.call(b"\xff\xfe{\n"))["state"], "failed");
        let a = hear(o.call(&vec![b'x'; LONGEST + 1]));
        assert_eq!((&a["state"], &a["error"]), (&json!("failed"), &json!("The request is too long.")));
        assert!(o.orders.try_recv().is_err());
        let l = o.call(format!("{}\n", long.replacen('ش', "", 1)).as_bytes());
        let (id, text, ..) = o.work();
        assert_eq!(text.chars().count(), 4000);
        o.desk.finish(id, Ok("…".into()));
        assert_eq!(hear(l)["state"], "failed");

        // eight that say nothing: the ninth is told so, and after five seconds there is room again
        let began = Instant::now();
        let silent: Vec<Line> = (0..CALLERS).map(|_| o.call(b"{\"v\"")).collect();
        sleep(Duration::from_millis(300));
        for ninth in [&b""[..], DO] {
            let a = hear(o.call(ninth));
            assert_eq!((&a["state"], &a["by"]), (&json!("busy"), &json!("other programs")));
        }
        assert!(o.orders.try_recv().is_err() && began.elapsed() < Duration::from_secs(4));
        let mut all = vec![];
        for mut l in silent {
            let _ = l.read_to_end(&mut all);
        }
        assert!(all.is_empty() && (4..8).contains(&began.elapsed().as_secs()));
        assert_eq!(o.ask(r#"{"v":1,"op":"status"}"#)["state"], "done");
    }

    #[test]
    fn off_means_nobody_is_there() {
        let mut o = office();
        let waits = o.call(b"");
        when(|| Arc::strong_count(&o.desk) > 3);
        o.door.take();
        #[cfg(unix)]
        assert!(!o.path.exists());
        #[cfg(windows)]
        when(|| std::fs::OpenOptions::new().read(true).open(&o.path).is_err_and(|e| e.kind() == ErrorKind::NotFound) || Arc::strong_count(&o.desk) > 1);
        // one that came before gets nothing either
        let mut waits = waits;
        waits.write_all(DO).unwrap();
        assert_eq!(hear(waits)["state"], "off");
        assert!(o.orders.try_recv().is_err());
        // and on again
        when(|| Door::open(o.desk.clone(), o.path.clone()).map(|d| o.door = Some(d)).is_ok());
    }

    #[test]
    fn the_command_of_the_terminal_finds_it() {
        use crate::client::Vesper;
        assert!(Vesper::here().paths.contains(&address().unwrap()));
        let o = Arc::new(Mutex::new(office()));
        let path = o.lock().unwrap().path.clone();
        let client = || Vesper { paths: vec![path.clone()], on: Box::new(|| true), start: Box::new(|| panic!("it runs already")), wait: SILENCE };
        let hang_up = Arc::new(AtomicBool::new(false));
        let worker = std::thread::spawn({
            let o = o.clone();
            move || {
                let o = o.lock().unwrap();
                let (id, text, by, _) = o.work();
                o.desk.step(id, "typed 5 characters");
                o.desk.finish(id, Ok(format!("{text}{by}").repeat(3000))); // more than a pipe holds
                let (id, ..) = o.work();
                assert_eq!(o.stopped(), id); // by hanging up
                o.desk.finish(id, Err("Stopped.".into()));
            }
        });
        let a = client().ask(json!({"op": "do", "text": "اكتب مرحبا", "caller": "Claude Code"}), &hang_up);
        assert_eq!((&a["state"], &a["steps"]), (&json!("done"), &json!(["typed 5 characters"])));
        assert!(is_by(&a["by"], "Claude Code"));
        assert_eq!(a["result"].as_str().unwrap().chars().count(), 3000 * (10 + a["by"].as_str().unwrap().chars().count()));
        assert_eq!(client().ask(json!({"op": "status"}), &hang_up)["result"], "idle");
        assert!(client().ask(json!({"op": "screen"}), &hang_up)["screen"].is_string());
        assert_eq!(client().ask(json!({"op": "do", "text": " "}), &hang_up)["state"], "failed");
        std::thread::spawn({
            let hang_up = hang_up.clone();
            move || {
                sleep(Duration::from_millis(500));
                hang_up.store(true, Ordering::SeqCst);
            }
        });
        client().ask(json!({"op": "do", "text": "wait"}), &hang_up);
        worker.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn only_a_socket_of_its_own() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let o = office();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&o.path), mode(o.path.parent().unwrap())), (0o600, 0o700));
        let open = |path: &Path| Door::open(o.desk.clone(), path.into()).map(drop);
        assert!(open(&o.path).unwrap_err().contains("something else"), "another Vesper listens there");
        assert_eq!(o.ask(r#"{"v":1,"op":"status"}"#)["state"], "done", "and still does");
        let dir = o.log.parent().unwrap();
        let other = dir.join("other");
        std::fs::write(&other, "mine").unwrap();
        for (n, to) in [(1, other.clone()), (2, dir.join("nowhere")), (3, o.path.clone())] {
            let link = dir.join(format!("{n}/agents.sock"));
            std::fs::create_dir(link.parent().unwrap()).unwrap();
            symlink(to, &link).unwrap();
            assert!(open(&link).unwrap_err().contains("something else"));
            assert!(link.is_symlink());
        }
        symlink(dir, dir.join("folder")).unwrap();
        assert!(open(&dir.join("folder/agents.sock")).is_err());
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "mine");
        // one that a crash left behind
        let left = dir.join("4/agents.sock");
        std::fs::create_dir(left.parent().unwrap()).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&left).unwrap());
        // another test that starts a program at this moment holds on to it a little longer
        when(|| open(&left).is_ok());
    }

    #[test]
    fn secrets_and_the_log() {
        for (said, kept) in [
            ("open notes and write my diary", "open notes and write [hidden]"),
            ("log in with “hunter2” now", "log in with [hidden] now"),
            ("click 'Save all' and don't stop", "click [hidden] and don't stop"),
            ("say \"never closed", "say [hidden]"),
            ("the Password: hunter2", "the Password [hidden]"),
            ("my opinion on spinning", "my opinion on spinning"),
            ("PIN 1234", "PIN [hidden]"),
            ("اكتب سري", "اكتب [hidden]"),
            ("كلمة المرور هي ١٢٣", "كلمة المرور [hidden]"),
            ("Bitte schreibe hallo", "Bitte schreibe [hidden]"),
            ("Gib das Passwort geheim ein", "Gib das Passwort [hidden]"),
            ("la contraseña es x", "la contraseña [hidden]"), ("écris bonjour", "écris [hidden]"), ("mot de passe x", "mot de passe [hidden]"),
            ("scrivi ciao", "scrivi [hidden]"), ("het wachtwoord is x", "het wachtwoord [hidden]"), ("wpisz hasło x", "wpisz [hidden]"),
            ("escreva x", "escreva [hidden]"), ("a senha é x", "a senha [hidden]"), ("Напиши привет", "Напиши [hidden]"), ("пароль х", "пароль [hidden]"),
            ("ŞİFRE 123", "ŞİFRE [hidden]"), ("код 1", "код [hidden]"), ("type", "type"),
        ] {
            assert_eq!(hidden(said), kept);
        }
        for (said, shown) in [("Owner\n", "unnamed"), ("\u{200b} ", "unnamed"), ("\u{2800}", "unnamed"), ("\u{3164}", "unnamed"), ("\u{ffa0}", "unnamed"), ("", "unnamed"), ("“Claude”\n\u{202e}Code!", "Claude Code"), ("a.b-c_d (2)", "a.b-c_d (2)"), ("own\u{200b}er", "unnamed")] {
            assert_eq!(name(said, "zsh\n"), format!("{shown} (zsh)"), "{said:?}");
        }
        assert_eq!(name(&"x".repeat(50), ""), format!("{} (unknown program)", "x".repeat(40)));
        assert_eq!((outline("open notes and write my diary"), outline("type hunter2 there"), outline(&"x".repeat(90))), ("open notes and".into(), "type [hidden]".into(), "x".repeat(30)));

        let o = office();
        std::fs::write(&o.log, "old\n".repeat(249_999) + "last\n").unwrap();
        let l = o.call(b"{\"v\":1,\"op\":\"do\",\"text\":\"type the password\\nhunter2\",\"caller\":\"Logger\"}\n");
        let (id, ..) = o.work();
        o.desk.finish(id, Ok("Typed hunter2.".into()));
        hear(l);
        let log = std::fs::read_to_string(&o.log).unwrap();
        assert!(log.contains(" Logger (") && log.ends_with(") | do (25 characters) type [hidden] | done\n") && log.contains("\nlast\n") && log.len() < 501_000, "{}", &log[log.len() - 200..]);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::MetadataExt::mode(&std::fs::metadata(&o.log).unwrap()) & 0o777, 0o600);
    }
}
