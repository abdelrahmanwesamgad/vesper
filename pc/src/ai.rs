//! The AIs that can plan: Claude Code, Codex, Antigravity, or any with an OpenAI-style web address.
use crate::action::{Action, Plan, plan_json, streamed_actions};
use crate::rules::{SCHEMA, answer_format, rules};
use crate::settings;
use base64::Engine;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Why no plan came. `last`: asking again cannot help (not installed, not signed in, limit reached).
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub why: String,
    pub last: bool,
}

/// What one command keeps between its rounds: the program or the thread that already knows the task.
#[derive(Default)]
pub struct Talk(pub Option<Box<dyn std::any::Any + Send>>);

pub trait Planner: Send + Sync {
    fn name(&self) -> &str;
    fn sees_pictures(&self) -> bool;
    /// Starts ahead what the first command needs; returns at once.
    fn warm(&self);
    /// Lets go of what warm() started.
    fn cool(&self);
    /// `act` gets each action as soon as it is written; false from it, or true from `abandoned`, ends the plan with Ok(None).
    /// `image` is a JPEG.
    fn plan(&self, prompt: &str, image: Option<&[u8]>, talk: &mut Talk, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed>;
}

const CHOICES: [(&str, &str); 4] = [("codex", "Codex (ChatGPT)"), ("claude", "Claude"), ("antigravity", "Antigravity (Gemini)"), ("web", "Another AI (Ollama, OpenRouter, …)")];

static CODEX: LazyLock<Arc<Codex>> = LazyLock::new(|| Arc::new(Codex::new(None)));
static CLAUDE: LazyLock<Arc<CommandLineAi>> = LazyLock::new(|| Arc::new(CommandLineAi::new(true, None)));
static ANTIGRAVITY: LazyLock<Arc<CommandLineAi>> = LazyLock::new(|| Arc::new(CommandLineAi::new(false, None)));
static WEB: LazyLock<Arc<WebAi>> = LazyLock::new(|| Arc::new(WebAi));

fn installed(key: &str) -> bool {
    match key {
        "codex" => find_codex().is_some(),
        "claude" => find_program("claude").is_some(),
        "antigravity" => find_program("agy").is_some(),
        _ => true,
    }
}
fn planner(key: &str) -> Arc<dyn Planner> {
    match key {
        "claude" => CLAUDE.clone(),
        "antigravity" => ANTIGRAVITY.clone(),
        "web" => WEB.clone(),
        _ => CODEX.clone(),
    }
}
/// The one the user picked, else the first one installed.
fn chosen_key() -> &'static str {
    let name = std::env::var("VESPER_AI").unwrap_or_else(|_| settings::text("ai"));
    let picked = CHOICES.iter().map(|c| c.0).find(|k| *k == name);
    picked.unwrap_or_else(|| ["codex", "claude", "antigravity"].into_iter().find(|k| installed(k)).unwrap_or("codex"))
}

/// (key in the settings, name for people, is it installed)
pub fn all() -> Vec<(&'static str, &'static str, bool)> {
    CHOICES.map(|(key, title)| (key, title, installed(key))).to_vec()
}
/// The one in the settings, else the first one installed.
pub fn chosen() -> std::sync::Arc<dyn Planner> {
    planner(chosen_key())
}
/// Another installed one, if the user allowed that; not one of `tried` (names).
pub fn stand_in(tried: &[String]) -> Option<std::sync::Arc<dyn Planner>> {
    // only if allowed: the screen then goes to another company
    if !settings::on("stand_in") || chosen_key() == "web" {
        return None;
    }
    ["claude", "codex", "antigravity"].into_iter().filter(|k| installed(k)).map(planner).find(|p| !tried.iter().any(|t| t == p.name()))
}

fn failed(why: impl Into<String>) -> Failed {
    Failed { why: why.into(), last: false }
}
fn fatal(why: impl Into<String>) -> Failed {
    Failed { why: why.into(), last: true }
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

// MARK: - programs

fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

/// Where the installers put things; a program started at login may have a short PATH.
fn usual_places() -> Vec<PathBuf> {
    let home = home();
    if cfg!(windows) {
        let var = |name: &str, or: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| home.join(or));
        let (roaming, local) = (var("APPDATA", "AppData/Roaming"), var("LOCALAPPDATA", "AppData/Local"));
        vec![
            home.join(".local/bin"),
            roaming.join("npm"),
            local.join("Programs/OpenAI/Codex/bin"),
            local.join("agy/bin"),
            local.join("Microsoft/WinGet/Links"),
            home.join(".cargo/bin"),
            home.join(".bun/bin"),
        ]
    } else {
        let mut dirs: Vec<PathBuf> = [".local/bin", ".npm-global/bin", ".bun/bin", ".cargo/bin"].iter().map(|d| home.join(d)).collect();
        dirs.extend(["/usr/local/bin", "/snap/bin"].map(PathBuf::from));
        dirs
    }
}

fn runnable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

/// A program from PATH or the usual install places.
fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).filter(|d| d.is_absolute()).chain(usual_places()).collect();
    if !cfg!(windows) {
        return dirs.iter().map(|d| d.join(name)).find(|p| runnable(p));
    }
    let exe = dirs.iter().map(|d| d.join(format!("{name}.exe"))).find(|p| p.is_file());
    exe.or_else(|| dirs.iter().filter(|d| d.join(format!("{name}.cmd")).is_file()).find_map(|d| behind_npm(d, name)))
}

/// npm's .cmd only starts cmd.exe: it cuts long arguments and lives on after a kill, so the real program is started.
fn behind_npm(dir: &Path, name: &str) -> Option<PathBuf> {
    let modules = dir.join("node_modules");
    if name == "claude" {
        return Some(modules.join("@anthropic-ai/claude-code/bin/claude.exe")).filter(|p| p.is_file());
    }
    if name != "codex" {
        return None;
    }
    let (arch, triple) = if cfg!(target_arch = "aarch64") { ("arm64", "aarch64-pc-windows-msvc") } else { ("x64", "x86_64-pc-windows-msvc") };
    ["@openai/codex/node_modules/@openai", "@openai"]
        .iter()
        .flat_map(|at| ["bin", "codex"].map(|bin| modules.join(at).join(format!("codex-win32-{arch}/vendor/{triple}/{bin}/codex.exe"))))
        .find(|p| p.is_file())
}

/// The codex program: VESPER_CODEX, then PATH, then the usual install places.
fn find_codex() -> Option<PathBuf> {
    std::env::var_os("VESPER_CODEX").map(PathBuf::from).filter(|p| runnable(p)).or_else(|| find_program("codex"))
}

/// Where the AIs run. Not /tmp/vesper on Linux: every user of the computer shares /tmp.
fn work_dir() -> PathBuf {
    let dir = if cfg!(target_os = "linux") {
        std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("vesper")).unwrap_or_else(|| crate::os::data_dir().join("work"))
    } else {
        std::env::temp_dir().join("vesper")
    };
    let _ = std::fs::create_dir_all(&dir);
    dir
}

enum Line {
    Text(Vec<u8>),
    End,
    Abandoned,
}

/// A running program that answers in lines. It is killed when nobody holds it any more.
struct LineProgram {
    child: Child,
    input: Option<Sender<Vec<u8>>>,
    lines: Receiver<Vec<u8>>,
}

impl LineProgram {
    /// `codex` keeps the whole environment and drops stderr; the others read it with stdout, it says what is wrong.
    fn start(program: &Path, args: &[String], folder: &Path, codex: bool) -> Result<LineProgram, Failed> {
        let cannot = |e: std::io::Error| failed(format!("{} did not start: {e}", program.display()));
        let (reader, writer) = std::io::pipe().map_err(cannot)?;
        let mut command = Command::new(program);
        command.args(args).current_dir(folder).stdin(Stdio::piped());
        if codex {
            command.stderr(Stdio::null());
        } else {
            command.stderr(writer.try_clone().map_err(cannot)?);
            // a Vesper started from inside Claude Code must not look like a part of it
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("CLAUDE") && key != "CLAUDE_CONFIG_DIR" {
                    command.env_remove(key);
                }
            }
        }
        command.stdout(writer);
        // an npm program needs the node that lies beside it
        let beside = program.parent().filter(|d| d.is_absolute()).map(Path::to_path_buf);
        let old = std::env::var_os("PATH").unwrap_or_default();
        if let Ok(path) = std::env::join_paths(beside.into_iter().chain([home().join(".local/bin")]).chain(std::env::split_paths(&old))) {
            command.env("PATH", path);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: else a console flashes up
        }
        let mut child = command.spawn().map_err(cannot)?;
        drop(command); // it still holds the writing end: the stream would never end
        // writing on a thread of its own: a program that does not read must not stop Esc from working
        let (input, to_write) = mpsc::channel::<Vec<u8>>();
        if let Some(mut stdin) = child.stdin.take() {
            std::thread::spawn(move || {
                for data in to_write {
                    if stdin.write_all(&data).and_then(|_| stdin.flush()).is_err() {
                        break;
                    }
                }
            });
        }
        let (found, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            loop {
                let mut line = vec![];
                if !matches!(reader.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                    break;
                }
                while matches!(line.last(), Some(b'\n' | b'\r')) {
                    line.pop();
                }
                if found.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(LineProgram { child, input: Some(input), lines })
    }
    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    /// A program that is gone shows as the end of its lines.
    fn send(&mut self, data: Vec<u8>, last: bool) {
        if let Some(input) = &self.input {
            let _ = input.send(data);
        }
        if last {
            self.input = None;
        }
    }
    fn send_line(&mut self, message: &Value) {
        let mut data = message.to_string().into_bytes();
        data.push(b'\n');
        self.send(data, false);
    }
    /// Waiting is cut in slices, so that Esc works while the model thinks.
    fn read(&self, seconds: u64, abandoned: &dyn Fn() -> bool) -> Result<Line, Failed> {
        let limit = Instant::now() + Duration::from_secs(seconds);
        loop {
            if abandoned() {
                return Ok(Line::Abandoned);
            }
            match self.lines.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => return Ok(Line::Text(line)),
                Err(RecvTimeoutError::Disconnected) => return Ok(Line::End),
                Err(RecvTimeoutError::Timeout) if Instant::now() > limit => return Err(failed("it stopped answering")),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

impl Drop for LineProgram {
    fn drop(&mut self) {
        self.input = None; // the end of input also ends what a wrapper script started
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Hands over each action of an answer while it is still being written.
#[derive(Default)]
struct Handover {
    text: String,
    given: usize,
}

impl Handover {
    /// false = the plan was abandoned.
    fn add(&mut self, more: &str, act: &mut dyn FnMut(Action) -> bool) -> bool {
        self.text += more;
        if !more.contains('}') {
            return true;
        }
        for a in streamed_actions(&self.text).into_iter().skip(self.given) {
            if !act(a) {
                return false;
            }
            self.given += 1;
        }
        true
    }
    fn finish(&self, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        let plan = plan_json(&self.text).ok_or_else(|| failed("it did not answer with a plan"))?;
        for a in plan.actions.iter().skip(self.given) {
            if !act(a.clone()) {
                return Ok(None);
            }
        }
        Ok(Some(plan))
    }
}

fn media_type(data: &[u8]) -> &'static str {
    if data.starts_with(&[0x89, 0x50]) { "image/png" } else { "image/jpeg" }
}
fn base64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}
/// The start of an error text, on one line.
fn short(s: &str) -> String {
    let breaks = ['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];
    s.chars().map(|c| if breaks.contains(&c) { ' ' } else { c }).take(160).collect()
}
fn has(text: &str, any: &[&str]) -> bool {
    any.iter().any(|w| text.contains(w))
}

// MARK: - Claude and Antigravity

#[derive(Debug, PartialEq)]
enum Event {
    Nothing,
    Words(String),
    End,
    Failed(String),
}

/// Claude Code or the Antigravity CLI, signed in by the user, with every tool taken away. One process per command; the next one is started ahead.
#[derive(Clone)]
struct CommandLineAi {
    claude: bool,
    /// tests put a fake here
    program: Option<PathBuf>,
    spare: Arc<Mutex<Option<LineProgram>>>,
    cooled: Arc<AtomicU64>,
}

impl CommandLineAi {
    fn new(claude: bool, program: Option<PathBuf>) -> CommandLineAi {
        CommandLineAi { claude, program, spare: Default::default(), cooled: Default::default() }
    }

    fn start(&self) -> Result<LineProgram, Failed> {
        let program = self.program.clone().or_else(|| find_program(if self.claude { "claude" } else { "agy" }));
        let program = program.ok_or_else(|| fatal("its command line program is not installed. See the README"))?;
        let cannot = |e: std::io::Error| failed(format!("its instructions could not be written: {e}"));
        let model = env_or("VESPER_MODEL", if self.claude { "sonnet" } else { "gemini-4-hydrogen-low" });
        let owned = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let (args, folder) = if self.claude {
            // a file: the rules are too long and have too many lines for a Windows argument
            let file = crate::os::data_dir().join("claude-rules.txt");
            let text = rules() + &answer_format();
            if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
                let temp = file.with_extension(format!("{}.tmp", std::process::id()));
                std::fs::write(&temp, text).and_then(|_| std::fs::rename(&temp, &file)).map_err(cannot)?;
            }
            let mut args = owned(&[
                "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--include-partial-messages", "--verbose", "--model", &model, "--effort", "low", "--tools", "",
                "--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands", "--no-session-persistence", "--system-prompt-file",
            ]);
            args.push(file.to_string_lossy().into_owned());
            (args, work_dir())
        } else {
            // an agent of our own without tools. The deny rules are a second lock: agy runs shell commands without asking otherwise
            let folder = work_dir().join("antigravity");
            let agents = folder.join(".agents/agents");
            let agent = format!("---\nname: vesper\ndescription: Plans steps for the PC\ntools: []\nexcludeDefaultComponents: true\n---\n{}{}", rules(), answer_format());
            std::fs::create_dir_all(&agents).and_then(|_| std::fs::write(agents.join("vesper.md"), agent)).map_err(cannot)?;
            let deny = ["command", "read_file", "write_file", "read_url", "execute_url", "mcp", "unsandboxed"].map(|t| format!("\"{t}(*)\"")).join(",");
            let locks = format!("{{\"toolPermission\":\"strict\",\"permissions\":{{\"deny\":[{deny}]}}}}");
            let nowhere = if cfg!(windows) { "NUL" } else { "/dev/null" };
            let args = owned(&[
                "-p=", "--input-format", "stream-json", "--output-format", "stream-json", "--model", &model, "--sandbox", "--agent", "vesper", "--disable-slash-commands", "--log-file",
                nowhere, "--settings", &locks,
            ]);
            (args, folder)
        };
        LineProgram::start(&program, &args, &folder, false)
    }

    /// Starts the spare, unless cool() was called since `asked`.
    fn warm_now(&self, asked: u64) {
        let mut spare = lock(&self.spare);
        if self.cooled.load(Ordering::SeqCst) == asked && !spare.as_mut().is_some_and(LineProgram::running) {
            *spare = self.start().ok(); // what is wrong is said at the next command
        }
    }
    fn warm_later(&self, asked: u64) {
        let me = self.clone();
        std::thread::spawn(move || me.warm_now(asked));
    }

    /// What a line means. Fails when a tool is started or could be: Vesper must stay the only one that acts.
    fn event(&self, m: &Value) -> Result<Event, Failed> {
        let tool = |name: &str| fatal(format!("it tried to use a tool ({name})"));
        if self.claude {
            match m["type"].as_str() {
                Some("system") if m["subtype"] == "init" => {
                    if let Some(first) = m["tools"].as_array().and_then(|t| t.first()) {
                        return Err(tool(&first.as_str().map_or_else(|| first.to_string(), str::to_string)));
                    }
                }
                Some("stream_event") => {
                    let e = &m["event"];
                    if let Some(block) = e["content_block"]["type"].as_str().filter(|b| !["text", "thinking", "redacted_thinking"].contains(b)) {
                        return Err(tool(block));
                    }
                    if let Some(more) = e["delta"]["text"].as_str() {
                        return Ok(Event::Words(more.into()));
                    }
                }
                Some("result") => {
                    return Ok(if m["is_error"] == true { Event::Failed(m["result"].as_str().unwrap_or("no reply").into()) } else { Event::End });
                }
                _ => {}
            }
            return Ok(Event::Nothing);
        }
        match m["event"].as_str() {
            // without our agent it would run with all its tools
            Some("init") if m["init"]["agent"] != "vesper" => return Err(fatal("this version of Antigravity cannot run without tools. Update it")),
            Some("step_update") => {
                let step = &m["step_update"];
                match step["step_type"].as_str() {
                    Some("agent_response") => {
                        if let Some(more) = step["text_delta"].as_str() {
                            return Ok(Event::Words(more.into()));
                        }
                    }
                    Some("user_input" | "system_message") | None => {}
                    Some(other) => return Err(tool(step["tool_name"].as_str().unwrap_or(other))),
                }
            }
            Some("result") => {
                let r = &m["result"];
                return Ok(if r["status"] == "SUCCESS" { Event::End } else { Event::Failed(r["error"].as_str().unwrap_or("no reply").into()) });
            }
            _ => {}
        }
        Ok(Event::Nothing)
    }

    fn explain(&self, text: &str) -> Failed {
        let low = text.to_lowercase();
        if has(&low, &["not logged in", "/login", "authentication", "unauthorized", "401", "sign in"]) {
            let program = if self.claude { "claude" } else { "agy" };
            return fatal(format!("it is not signed in. Run “{program}” in a terminal and sign in"));
        }
        if has(&low, &["usage limit", "hit your limit", "limit reached", "quota", "resource_exhausted"]) {
            return fatal(format!("your {} usage limit is reached", self.name()));
        }
        if text.is_empty() { failed("it stopped") } else { failed(short(text)) }
    }

    /// One question and its answer. The program goes back into the talk only after a clean end: a stopped or confused one is not used again.
    fn round(&self, mut program: LineProgram, prompt: &str, image: Option<&[u8]>, talk: &mut Talk, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        let mut content = vec![json!({"type": "text", "text": prompt})];
        if let Some(data) = image.filter(|_| self.claude) {
            content.push(json!({"type": "image", "source": {"type": "base64", "media_type": media_type(data), "data": base64(data)}}));
        }
        let mut message = json!({"message": {"role": "user", "content": content}});
        message[if self.claude { "type" } else { "event" }] = "user".into();
        program.send_line(&message);
        let (mut answer, mut noise) = (Handover::default(), String::new());
        loop {
            match program.read(30, abandoned)? {
                Line::Abandoned => return Ok(None),
                Line::End => return Err(self.explain(&noise)),
                Line::Text(line) => {
                    let Some(m) = serde_json::from_slice::<Value>(&line).ok().filter(Value::is_object) else {
                        noise += &String::from_utf8_lossy(&line);
                        noise.push('\n');
                        continue;
                    };
                    match self.event(&m)? {
                        Event::Nothing => {}
                        Event::Words(more) => {
                            if !answer.add(&more, act) {
                                return Ok(None);
                            }
                        }
                        Event::Failed(why) => return Err(self.explain(&why)),
                        Event::End => {
                            let plan = answer.finish(act)?;
                            if plan.is_some() {
                                talk.0 = Some(Box::new(program));
                            }
                            return Ok(plan);
                        }
                    }
                }
            }
        }
    }
}

impl Planner for CommandLineAi {
    fn name(&self) -> &str {
        if self.claude { "Claude" } else { "Antigravity" }
    }
    fn sees_pictures(&self) -> bool {
        self.claude // agy takes only text
    }
    fn warm(&self) {
        self.warm_later(self.cooled.load(Ordering::SeqCst));
    }
    fn cool(&self) {
        self.cooled.fetch_add(1, Ordering::SeqCst);
        *lock(&self.spare) = None;
    }

    fn plan(&self, prompt: &str, image: Option<&[u8]>, talk: &mut Talk, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        let asked = self.cooled.load(Ordering::SeqCst);
        let mine = talk.0.take().and_then(|p| p.downcast::<LineProgram>().ok()).map(|p| *p);
        let ready = mine.or_else(|| lock(&self.spare).take()).and_then(|mut p| p.running().then_some(p));
        let result = ready.map_or_else(|| self.start(), Ok).and_then(|program| self.round(program, prompt, image, talk, abandoned, act));
        self.warm_later(asked);
        result
    }
}

// MARK: - Codex

/// Settings that take every tool away from Codex: shell, files, web, plugins and the user's own MCP servers.
fn no_tools(codex: &Path, folder: &Path) -> Result<Vec<String>, Failed> {
    let ask = |args: &[&str]| -> Result<String, Failed> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let mut program = LineProgram::start(codex, &args, folder, true)?;
        program.input = None;
        let mut out = String::new();
        // no answer must not mean "nothing to switch off"
        while let Line::Text(line) = program.read(30, &|| false).map_err(|_| failed("Codex stopped answering"))? {
            out += &String::from_utf8_lossy(&line);
            out.push('\n');
        }
        Ok(out)
    };
    // Codex refuses to start on a name it does not know, so only listed ones are passed
    let features = ask(&["features", "list"])?;
    let listed: Vec<&str> = features.lines().filter_map(|l| l.split_whitespace().next()).collect();
    let servers: Value = serde_json::from_str(&ask(&["-c", "features.plugins=false", "mcp", "list", "--json"])?).unwrap_or_default();
    let mut settings = vec!["web_search=\"disabled\"".to_string(), "skills.include_instructions=false".to_string()];
    let off = [
        "shell_tool", "unified_exec", "apps", "plugins", "multi_agent", "goals", "image_generation", "browser_use", "computer_use", "code_mode_host", "tool_suggest", "sleep_tool",
        "view_image", "hooks",
    ];
    settings.extend(off.iter().filter(|f| listed.contains(f)).map(|f| format!("features.{f}=false")));
    let enabled = servers.as_array().into_iter().flatten().filter(|s| s["enabled"] == true).filter_map(|s| s["name"].as_str());
    settings.extend(enabled.map(|name| format!("mcp_servers.{name}.enabled=false")));
    Ok(settings.into_iter().flat_map(|s| ["-c".to_string(), s]).collect())
}

const NOT_SIGNED_IN: &str = "Codex is not signed in. Run “codex login” in a terminal";

fn explain_codex(error: &Value) -> Failed {
    let low = format!("{} {}", error["codexErrorInfo"], error["message"].as_str().unwrap_or("")).to_lowercase();
    if has(&low, &["usagelimit", "usage limit"]) {
        return fatal("your Codex usage limit is reached");
    }
    if has(&low, &["unauthorized", "401"]) {
        return fatal(NOT_SIGNED_IN);
    }
    failed(error["message"].as_str().unwrap_or("no reply").chars().take(160).collect::<String>())
}

/// The Codex thread of one command. Its later steps reuse it: a new thread costs about 0.6 s per step.
struct Thread {
    id: String,
    /// threads die with their server
    server: u64,
}

/// One long-lived `codex app-server`: no process start per step. JSON lines over stdio.
#[derive(Default)]
struct Server {
    program: Option<LineProgram>,
    /// counts the servers started
    number: u64,
    next_id: u64,
    /// a thread made ahead of time saves a round trip
    spare: Option<String>,
}

impl Server {
    fn running(&mut self) -> bool {
        self.program.as_mut().is_some_and(LineProgram::running)
    }
    fn stop(&mut self) {
        self.program = None;
        self.spare = None;
    }

    fn start(&mut self, program: Option<&Path>) -> Result<(), Failed> {
        if self.running() {
            return Ok(());
        }
        let codex = program.map(Path::to_path_buf).or_else(find_codex).ok_or_else(|| fatal("the Codex CLI is not installed. See the README"))?;
        let folder = work_dir();
        let mut args = vec!["app-server".to_string()];
        args.extend(no_tools(&codex, &folder)?);
        self.stop(); // threads die with the old server
        self.program = Some(LineProgram::start(&codex, &args, &folder, true)?);
        self.number += 1;
        self.request("initialize", json!({"clientInfo": {"name": "vesper", "version": "1"}}))?;
        self.send(&json!({"method": "initialized"}))?;
        let account = self.request("account/read", json!({"refreshToken": false}))?;
        if account["requiresOpenaiAuth"] == true && account["account"].is_null() {
            return Err(fatal(NOT_SIGNED_IN));
        }
        Ok(())
    }

    fn send(&mut self, message: &Value) -> Result<(), Failed> {
        self.program.as_mut().ok_or_else(|| failed("Codex stopped"))?.send_line(message);
        Ok(())
    }

    /// None = abandoned while waiting. Codex can think for seconds without sending anything, so waiting is cut in slices.
    fn read(&mut self, abandoned: &dyn Fn() -> bool, offline: Option<Instant>) -> Result<Option<Value>, Failed> {
        loop {
            let program = self.program.as_ref().ok_or_else(|| failed("Codex stopped"))?;
            let gone = || abandoned() || offline.is_some_and(|t| Instant::now() > t);
            // it normally says something within 2 s; a stuck one is started again
            let line = match program.read(10, &gone).map_err(|_| failed("Codex stopped answering"))? {
                Line::Text(line) => line,
                Line::End => return Err(failed("Codex stopped")),
                Line::Abandoned if abandoned() => return Ok(None),
                Line::Abandoned => return Err(fatal("no connection to Codex. Check the internet")),
            };
            let m: Value = serde_json::from_slice(&line).map_err(|_| failed("Codex sent something that cannot be read"))?;
            if !m.is_object() {
                continue;
            }
            // anything the server asks us to approve is refused: Vesper gives Codex no tools
            if !m["id"].is_null() && !m["method"].is_null() {
                self.send(&json!({"id": m["id"], "error": {"code": -32000, "message": "not allowed"}}))?;
                continue;
            }
            return Ok(Some(m));
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"id": id, "method": method, "params": params}))?;
        loop {
            let Some(mut m) = self.read(&|| false, None)? else { continue };
            if m["id"].as_u64() == Some(id) {
                if m["error"].is_object() {
                    return Err(failed(m["error"]["message"].as_str().unwrap_or("error")));
                }
                return Ok(m["result"].take());
            }
        }
    }

    fn new_thread(&mut self) -> Result<String, Failed> {
        let thread = self.request(
            "thread/start",
            json!({"model": env_or("VESPER_MODEL", "gpt-6.1-terra"), "ephemeral": true, "sandbox": "read-only", "approvalPolicy": "never",
                   "baseInstructions": rules(), "cwd": work_dir().to_string_lossy(), "serviceTier": env_or("VESPER_TIER", "priority")}),
        )?;
        thread["thread"]["id"].as_str().map(str::to_string).ok_or_else(|| failed("no thread"))
    }

    fn plan(&mut self, program: Option<&Path>, prompt: &str, image: Option<&[u8]>, talk: &mut Talk, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        let alive = self.running();
        let mine = talk.0.take().and_then(|t| t.downcast::<Thread>().ok()).filter(|t| alive && t.server == self.number);
        self.start(program)?;
        let thread = match mine.map(|t| t.id).or_else(|| self.spare.take()) {
            Some(id) => id,
            None => self.new_thread()?,
        };
        talk.0 = Some(Box::new(Thread { id: thread.clone(), server: self.number }));
        let mut content = vec![json!({"type": "text", "text": prompt})];
        if let Some(data) = image {
            let path = work_dir().join("screen-for-codex.jpg");
            std::fs::write(&path, data).map_err(|e| failed(format!("the picture of the screen could not be saved: {e}")))?;
            content.push(json!({"type": "localImage", "path": path.to_string_lossy()}));
        }
        let schema: Value = serde_json::from_str(SCHEMA).unwrap_or_default();
        let turn = self.request("turn/start", json!({"threadId": thread, "input": content, "effort": "low", "outputSchema": schema}))?;
        let turn = turn["turn"]["id"].as_str().unwrap_or("").to_string();
        let interrupt = |server: &mut Server| {
            let _ = server.request("turn/interrupt", json!({"threadId": thread, "turnId": turn}));
            Ok(None)
        };
        let (mut answer, mut reply) = (Handover::default(), String::new());
        let mut offline = None; // Codex retries a lost connection for minutes; the user should hear of it sooner
        loop {
            let Some(m) = self.read(abandoned, offline)?.filter(|_| !abandoned()) else { return interrupt(self) };
            let params = &m["params"];
            if params["threadId"].as_str() != Some(thread.as_str()) {
                continue;
            }
            // a stopped step of the same thread may still report
            if params["turnId"].as_str().or(params["turn"]["id"].as_str()).is_some_and(|of| of != turn) {
                continue;
            }
            let method = m["method"].as_str().unwrap_or("");
            if method == "error" && params["willRetry"] == true {
                // the answer comes again from the start and may be a different one: never mix it with steps already done
                if answer.given > 0 {
                    return Err(failed("the connection to Codex broke"));
                }
                answer.text.clear();
                offline = offline.or_else(|| Some(Instant::now() + Duration::from_secs(8)));
            }
            if method.starts_with("item/") {
                offline = None; // connected again
            }
            // no_tools should leave nothing to call; if something is called anyway, Codex is killed
            if method == "item/started"
                && let Some(kind) = params["item"]["type"].as_str()
                && !["userMessage", "reasoning", "agentMessage", "contextCompaction"].contains(&kind)
            {
                return Err(failed(format!("it tried to use a tool ({kind})")));
            }
            if method == "item/agentMessage/delta"
                && let Some(delta) = params["delta"].as_str()
                && !answer.add(delta, act)
            {
                return interrupt(self);
            }
            if method == "item/completed"
                && params["item"]["type"] == "agentMessage"
                && let Some(text) = params["item"]["text"].as_str()
            {
                reply = text.to_string();
            }
            if method == "turn/completed" {
                if reply.is_empty() {
                    return Err(explain_codex(&params["turn"]["error"]));
                }
                answer.text = reply;
                return answer.finish(act); // also what was not streamed
            }
        }
    }
}

#[derive(Clone)]
struct Codex {
    /// tests put a fake here
    program: Option<PathBuf>,
    server: Arc<Mutex<Server>>,
    cooled: Arc<AtomicU64>,
}

impl Codex {
    fn new(program: Option<PathBuf>) -> Codex {
        Codex { program, server: Default::default(), cooled: Default::default() }
    }
    /// Starts the server and a thread, unless cool() was called since `asked`.
    fn warm_now(&self, asked: u64) {
        let mut server = lock(&self.server);
        if self.cooled.load(Ordering::SeqCst) != asked {
            return;
        }
        let ready = server.start(self.program.as_deref()).and_then(|_| {
            if server.spare.is_none() {
                server.spare = Some(server.new_thread()?);
            }
            Ok(())
        });
        if ready.is_err() {
            server.stop(); // the next command starts it again and says what is wrong
        }
    }
    fn warm_later(&self, asked: u64) {
        let me = self.clone();
        std::thread::spawn(move || me.warm_now(asked));
    }
}

impl Planner for Codex {
    fn name(&self) -> &str {
        "Codex"
    }
    fn sees_pictures(&self) -> bool {
        true
    }
    fn warm(&self) {
        self.warm_later(self.cooled.load(Ordering::SeqCst));
    }
    fn cool(&self) {
        self.cooled.fetch_add(1, Ordering::SeqCst);
        lock(&self.server).stop();
    }
    fn plan(&self, prompt: &str, image: Option<&[u8]>, talk: &mut Talk, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        let asked = self.cooled.load(Ordering::SeqCst);
        let mut server = lock(&self.server);
        let result = server.plan(self.program.as_deref(), prompt, image, talk, abandoned, act);
        if result.is_err() {
            server.stop(); // a dead or confused server must not be written to again
            talk.0 = None;
        }
        drop(server);
        self.warm_later(asked);
        result
    }
}

// MARK: - a web address

const WEB_HOME: &str = "http://localhost:11434/v1";

fn web_address() -> String {
    let set = settings::text("web_address");
    env_or("VESPER_AI_URL", if set.is_empty() { WEB_HOME } else { &set }).trim_matches(['/', ' ']).to_string()
}

/// (scheme, host) of an address, read the way curl reads it; nothing when in doubt.
fn scheme_and_host(address: &str) -> Option<(String, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(|c: char| c == '\\' || c.is_whitespace() || c.is_control()) {
        return None;
    }
    let at = authority.rsplit('@').next()?;
    let host = match at.strip_prefix('[') {
        Some(v6) => v6.split_once(']')?.0,
        None => at.split(':').next()?,
    };
    Some((scheme.to_ascii_lowercase(), host))
}
fn is_local(address: &str) -> bool {
    scheme_and_host(address).is_some_and(|(_, host)| ["localhost", "127.0.0.1", "::1"].contains(&host))
}
/// A key never travels unencrypted.
fn may_carry_key(address: &str) -> bool {
    is_local(address) || scheme_and_host(address).is_some_and(|(scheme, _)| scheme == "https")
}

fn curl() -> PathBuf {
    let own = if cfg!(windows) {
        std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("System32/curl.exe"))
    } else {
        Some(PathBuf::from("/usr/bin/curl"))
    };
    own.filter(|p| p.is_file()).unwrap_or_else(|| "curl".into())
}

/// curl to run by hand, without a console window.
pub fn quiet_curl() -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(curl());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
    command.arg("-q"); // not the settings of the user
    command
}

fn explain_web(text: &str, address: &str) -> Failed {
    let low = text.to_lowercase();
    if has(&low, &["could not connect", "couldn't connect", "could not resolve", "couldn't resolve", "failed to connect"]) {
        return fatal(format!("nothing answers at {address}"));
    }
    if has(&low, &["api key", "api_key", "unauthorized", "401", "authentication"]) {
        return fatal("the key is missing or wrong. Right-click the avatar > Settings");
    }
    if text.is_empty() { failed("it sent no answer") } else { failed(short(text)) }
}

/// Any AI with an OpenAI-style address: Ollama or LM Studio on this computer, OpenRouter, Gemini, … It gets no tools; it can only write the plan.
struct WebAi;

impl WebAi {
    fn ask(prompt: &str, image: Option<&[u8]>, forced: bool, model: &str, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        WebAi::ask_at(&web_address(), &settings::text("web_key"), prompt, image, forced, model, abandoned, act)
    }

    #[allow(clippy::too_many_arguments)]
    fn ask_at(address: &str, key: &str, prompt: &str, image: Option<&[u8]>, forced: bool, model: &str, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        let mut user = json!(prompt);
        if let Some(data) = image {
            let url = format!("data:{};base64,{}", media_type(data), base64(data));
            user = json!([{"type": "text", "text": prompt}, {"type": "image_url", "image_url": {"url": url}}]);
        }
        let mut body = json!({"model": model, "stream": true, "messages": [{"role": "system", "content": rules() + &answer_format()}, {"role": "user", "content": user}]});
        if forced {
            let schema: Value = serde_json::from_str(SCHEMA).unwrap_or_default();
            body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "plan", "strict": true, "schema": schema}});
            if is_local(address) {
                body["reasoning_effort"] = "none".into(); // a small model that thinks first takes half a minute
            }
        }
        // -g: an address is never a pattern for several
        let mut args: Vec<String> = ["-sSN", "-g", "--connect-timeout", "5", "-H", "Content-Type: application/json", "--data-binary", "@-"].map(String::from).to_vec();
        if is_local(address) {
            args.extend(["--noproxy", "*"].map(String::from)); // a proxy would carry the key away unencrypted
        }
        let folder = work_dir();
        if !key.is_empty() && may_carry_key(address) {
            // every program can read the arguments of others; the name is relative because curl on Windows loses letters like é
            settings::write_private(&folder.join("web-header.txt"), &format!("Authorization: Bearer {}", key.trim())).map_err(|e| failed(format!("the key could not be handed over: {e}")))?;
            args.extend(["-H", "@web-header.txt"].map(String::from));
        }
        let url = if address.ends_with("/chat/completions") { address.to_string() } else { format!("{address}/chat/completions") };
        args.extend(["--".to_string(), url]);
        let mut program = LineProgram::start(&curl(), &args, &folder, false)?;
        program.send(body.to_string().into_bytes(), true);
        let (mut answer, mut other) = (Handover::default(), String::new());
        loop {
            // a local model may have to load first
            match program.read(90, abandoned)? {
                Line::Abandoned => return Ok(None),
                Line::End => break,
                Line::Text(line) => {
                    let text = String::from_utf8_lossy(&line);
                    if text.starts_with("data: [DONE]") {
                        break;
                    }
                    let data = text.strip_prefix("data:").and_then(|d| serde_json::from_str::<Value>(d).ok());
                    let Some(m) = data.filter(|m| m.is_object() && m.get("error").is_none()) else {
                        if !text.trim().is_empty() && !text.starts_with(':') {
                            other += &text;
                            other.push('\n');
                        }
                        continue;
                    };
                    if !answer.add(m["choices"][0]["delta"]["content"].as_str().unwrap_or(""), act) {
                        return Ok(None);
                    }
                }
            }
        }
        if answer.text.is_empty() {
            return Err(explain_web(&other, address));
        }
        answer.finish(act)
    }
}

impl Planner for WebAi {
    fn name(&self) -> &str {
        "The AI"
    }
    fn sees_pictures(&self) -> bool {
        true
    }
    fn warm(&self) {}
    fn cool(&self) {}

    fn plan(&self, prompt: &str, image: Option<&[u8]>, _talk: &mut Talk, abandoned: &dyn Fn() -> bool, act: &mut dyn FnMut(Action) -> bool) -> Result<Option<Plan>, Failed> {
        let model = env_or("VESPER_MODEL", &settings::text("web_model"));
        if model.is_empty() {
            return Err(fatal("no model is set. Right-click the avatar > Settings"));
        }
        let mut given = false;
        let first = WebAi::ask(prompt, image, true, &model, abandoned, &mut |a| {
            given = true;
            act(a)
        });
        match first {
            // some know no format, or no pictures
            Err(e) if !given && !e.last => WebAi::ask(prompt, None, false, &model, abandoned, act),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(a: &[Action]) -> Vec<&str> {
        a.iter().map(|a| a.text.as_str()).collect()
    }

    #[test]
    fn each_action_once_also_in_pieces() {
        let (mut h, mut seen) = (Handover::default(), vec![]);
        let mut act = |a| {
            seen.push(a);
            true
        };
        for part in [
            "Sure!\n```json\n{\"actions\":[{\"kind\":\"key\",\"target\":0,\"te",
            r#"xt":"a","x":0,"y":0},{"kind":"key","#,
            "\"target\":0,\"text\":\"b\",\"x\":0,\"y\":0}],\"done\":true,\"say\":\"\"}\n```",
        ] {
            assert!(h.add(part, &mut act));
        }
        assert!(h.finish(&mut act).unwrap().is_some());
        assert_eq!(keys(&seen), ["a", "b"]);
        let words = Handover { text: "I cannot do that".into(), given: 0 };
        assert_eq!(words.finish(&mut |_| true).unwrap_err().why, "it did not answer with a plan");
        // a step that was not streamed still comes, and a refusal ends the plan
        let whole = Handover { text: r#"{"actions":[{"kind":"key","text":"a"}],"done":true,"say":""}"#.into(), given: 0 };
        assert_eq!(whole.finish(&mut |_| false), Ok(None));
    }

    #[test]
    fn any_tool_ends_it() {
        let (c, g) = (CommandLineAi::new(true, None), CommandLineAi::new(false, None));
        assert!(c.event(&json!({"type": "stream_event", "event": {"content_block": {"type": "tool_use"}}})).unwrap_err().last);
        assert!(c.event(&json!({"type": "system", "subtype": "init", "tools": ["Bash"]})).unwrap_err().why.ends_with("(Bash)"));
        assert_eq!(c.event(&json!({"type": "system", "subtype": "init", "tools": []})), Ok(Event::Nothing));
        assert_eq!(c.event(&json!({"type": "stream_event", "event": {"delta": {"text": "x"}}})), Ok(Event::Words("x".into())));
        assert_eq!(c.event(&json!({"type": "result", "is_error": true, "result": "Not logged in"})), Ok(Event::Failed("Not logged in".into())));
        assert_eq!(c.event(&json!({"type": "result", "result": "…"})), Ok(Event::End));
        assert!(g.event(&json!({"event": "step_update", "step_update": {"step_type": "tool", "tool_name": "run_command"}})).unwrap_err().why.ends_with("(run_command)"));
        assert!(g.event(&json!({"event": "step_update", "step_update": {"step_type": "subagent"}})).is_err());
        assert!(g.event(&json!({"event": "init", "init": {"tools": []}})).is_err());
        assert_eq!(g.event(&json!({"event": "init", "init": {"agent": "vesper"}})), Ok(Event::Nothing));
        assert_eq!(g.event(&json!({"event": "step_update", "step_update": {"step_type": "agent_response", "text_delta": "x"}})), Ok(Event::Words("x".into())));
        assert_eq!(g.event(&json!({"event": "result", "result": {"status": "SUCCESS"}})), Ok(Event::End));
        assert_eq!(g.event(&json!({"event": "result", "result": {"error": "quota"}})), Ok(Event::Failed("quota".into())));
    }

    #[test]
    fn errors_in_words() {
        let c = CommandLineAi::new(true, None);
        assert!(c.explain("Not logged in · Please run /login").last && !c.explain("overloaded").last);
        assert_eq!(c.explain("You've hit your limit"), fatal("your Claude usage limit is reached"));
        assert_eq!(c.explain(""), failed("it stopped"));
        assert_eq!(c.explain(&"é\n".repeat(200)).why.chars().count(), 160);
        assert!(explain_codex(&json!({"codexErrorInfo": "usageLimitExceeded", "message": "x"})).last);
        assert!(!explain_codex(&json!({"message": "stream lost"})).last);
        assert_eq!(explain_codex(&Value::Null), failed("no reply"));
        assert!(explain_web("curl: (7) Failed to connect to localhost", "a").why.starts_with("nothing answers"));
        assert!(explain_web(r#"{"error":{"message":"Incorrect API key"}}"#, "a").last);
    }

    #[test]
    fn keys_stay_safe() {
        for yes in ["https://openrouter.ai/api/v1", "http://localhost:11434/v1", "http://127.0.0.1/v1", "http://[::1]:1234/v1"] {
            assert!(may_carry_key(yes), "{yes}");
        }
        for no in ["http://192.168.1.5/v1", "http://localhost.evil.com/v1", "http://localhost@evil.com/v1", "http://localhost:80@evil.com", "http://evil.com\\@localhost/", "localhost:11434"] {
            assert!(!may_carry_key(no), "{no}");
        }
    }

    /// A real curl against a small server: a big picture gets through, the key is there, the answer comes back in pieces.
    #[test]
    fn web_address() {
        use std::io::Read;
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", server.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let (mut to, _) = server.accept().unwrap();
            let (mut got, mut piece) = (vec![], [0u8; 65536]);
            let mut whole = usize::MAX;
            while got.len() < whole {
                let n = to.read(&mut piece).unwrap();
                assert!(n > 0, "curl hung up after {} bytes", got.len());
                got.extend_from_slice(&piece[..n]);
                let head = String::from_utf8_lossy(&got[..got.len().min(4000)]).to_lowercase();
                if let (Some(end), Some(at)) = (head.find("\r\n\r\n"), head.find("content-length: ")) {
                    whole = end + 4 + head[at + 16..].split("\r\n").next().unwrap().parse::<usize>().unwrap();
                    if head.contains("expect: 100-continue") && got.len() < whole {
                        to.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
                    }
                }
            }
            let line = |text: &str| format!("data: {}\n\n", json!({"choices": [{"delta": {"content": text}}]}));
            let answer = line("{\"actions\":[{\"kind\":\"key\",\"text\":\"a\"}],") + &line("\"done\":true,\"say\":\"ok\"}") + "data: [DONE]\n\n";
            to.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).as_bytes()).unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        let picture = [&[0x89u8, 0x50][..], &[7u8; 400_000][..]].concat();
        let mut acts = vec![];
        let plan = WebAi::ask_at(&address, "secret-key", "write a", Some(&picture), true, "m", &|| false, &mut |a| {
            acts.push(a.text);
            true
        });
        let request = seen.join().unwrap();
        assert_eq!((plan.unwrap().unwrap().say.as_str(), acts), ("ok", vec!["a".to_string()]));
        assert!(request.to_lowercase().contains("authorization: bearer secret-key\r\n") && request.contains(&base64(&picture)));
    }

    /// A shell script that stands in for an AI's program.
    #[cfg(unix)]
    fn fake(name: &str, script: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vesper-fake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("draft"), format!("#!/bin/sh\nD='{}'\n{script}", dir.display())).unwrap();
        // copied by another process: a file we still hold open for writing cannot be started on Linux
        let program = dir.join(name);
        assert!(Command::new("cp").arg(dir.join("draft")).arg(&program).status().unwrap().success());
        assert!(Command::new("chmod").arg("+x").arg(&program).status().unwrap().success());
        (dir, program)
    }
    #[cfg(unix)]
    fn alive(pid: &str) -> bool {
        Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
    }

    #[cfg(unix)]
    #[test]
    fn streams_keeps_and_ends_the_program() {
        // the second half of each answer only comes after the first action was taken
        let (dir, program) = fake(
            "claude",
            r#"echo '{"type":"system","subtype":"init","tools":[]}'
while read -r line; do
  printf '%s\n' '{"type":"stream_event","event":{"delta":{"text":"{\"actions\":[{\"kind\":\"key\",\"text\":\"a\"},"}}}'
  i=0; while [ ! -e "$D/go" ]; do sleep 0.02; i=$((i+1)); [ $i -gt 500 ] && exit 1; done
  rm "$D/go"; echo $$ >> "$D/pids"
  printf '%s\n' '{"type":"stream_event","event":{"delta":{"text":"{\"kind\":\"key\",\"text\":\"b\"}],\"done\":true,\"say\":\"ok\"}"}}}'
  echo '{"type":"result","result":"ok"}'
done
"#,
        );
        let ai = CommandLineAi::new(true, Some(program));
        let (mut talk, mut seen) = (Talk::default(), vec![]);
        for _ in 0..2 {
            let plan = ai.plan("COMMAND: x", None, &mut talk, &|| false, &mut |a| {
                if a.text == "a" {
                    std::fs::write(dir.join("go"), "").unwrap();
                }
                seen.push(a);
                true
            });
            assert_eq!(plan.unwrap().unwrap().say, "ok");
        }
        assert_eq!(keys(&seen), ["a", "b", "a", "b"]);
        let pids = std::fs::read_to_string(dir.join("pids")).unwrap();
        let pids: Vec<&str> = pids.lines().collect();
        assert_eq!(pids[0], pids[1], "the second round goes to the same program");
        assert!(alive(pids[0]));

        // abandoned while it still thinks
        let asked = std::cell::Cell::new(None::<Instant>);
        let plan = ai.plan("COMMAND: x", None, &mut talk, &|| asked.get().is_some(), &mut |_| {
            asked.set(Some(Instant::now()));
            true
        });
        assert_eq!(plan, Ok(None));
        assert!(asked.get().unwrap().elapsed() < Duration::from_millis(500));
        assert!(talk.0.is_none() && !alive(pids[0]), "it is gone");
        ai.cool();
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The part of tests/fake-codex that the planner talks to, without Python.
    #[cfg(unix)]
    #[test]
    fn codex_keeps_one_server_and_its_thread() {
        let (dir, program) = fake(
            "codex",
            r#"case "$*" in
  "features list") echo 'shell_tool stable true'; echo 'other stable true'; exit;;
  *"mcp list"*) echo '[{"name":"mine","enabled":true},{"name":"off","enabled":false}]'; exit;;
esac
echo "$*" >> "$D/args"
say() { printf '%s\n' "$1"; }
turn=0
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"thread/start"'*) say "{\"id\":$id,\"result\":{\"thread\":{\"id\":\"t\"}}}";;
    *'"turn/start"'*)
      turn=$((turn+1)); say "{\"id\":$id,\"result\":{\"turn\":{\"id\":\"u$turn\"}}}"
      if [ -e "$D/tool" ]; then say "{\"method\":\"item/started\",\"params\":{\"threadId\":\"t\",\"turnId\":\"u$turn\",\"item\":{\"type\":\"commandExecution\"}}}"; continue; fi
      say '{"id":99,"method":"approve","params":{}}'; read -r refusal; printf '%s\n' "$refusal" >> "$D/refused"
      say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"t\",\"turnId\":\"u$turn\",\"item\":{\"type\":\"agentMessage\",\"text\":\"{\\\"actions\\\":[{\\\"kind\\\":\\\"key\\\",\\\"text\\\":\\\"a\\\"}],\\\"done\\\":true,\\\"say\\\":\\\"ok\\\"}\"}}}"
      say "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"t\",\"turn\":{\"id\":\"u$turn\"}}}";;
    *'"id"'*'"method"'*) say "{\"id\":$id,\"result\":{}}";;
  esac
done
"#,
        );
        let ai = Codex::new(Some(program));
        let (mut talk, mut seen) = (Talk::default(), vec![]);
        for _ in 0..2 {
            let plan = ai.plan("COMMAND: x", None, &mut talk, &|| false, &mut |a| {
                seen.push(a);
                true
            });
            assert_eq!(plan.unwrap().unwrap().say, "ok");
        }
        assert_eq!(keys(&seen), ["a", "a"]);
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert_eq!(args.lines().count(), 1, "one server");
        assert_eq!(args.trim(), r#"app-server -c web_search="disabled" -c skills.include_instructions=false -c features.shell_tool=false -c mcp_servers.mine.enabled=false"#);
        assert!(std::fs::read_to_string(dir.join("refused")).unwrap().contains("not allowed"));
        std::fs::write(dir.join("tool"), "").unwrap();
        let used = ai.plan("COMMAND: x", None, &mut talk, &|| false, &mut |_| true);
        assert_eq!(used, Err(failed("it tried to use a tool (commandExecution)")));
        assert!(talk.0.is_none());
        ai.cool();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
