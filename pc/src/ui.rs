//! The app itself: class App of the Mac version. `Brain` decides about words, times and states; `App` shows and does it.
use crate::agents::{self, Desk, Order};
use crate::canvas::Canvas;
use crate::ear::{Ear, Heard};
use crate::hearing::{self, Outcome};
use crate::os::{self, Display, Rect};
use crate::paint::{self, Mood};
use crate::run::{self, Cancel, Gate, log};
use crate::settings;
use crate::texts::{LANGUAGES, SPOKEN, tr};
use crate::win::{self, Event, Layer, MenuItem, Mouse, Windows};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const TAP: f64 = 0.35;
/// After the key came up, later words may not put the command off for longer than this.
const AFTER_KEY: Duration = Duration::from_millis(1500);
/// Seconds the ear needs at most to bring out the last word.
const LAST_WORD: f64 = 0.9;
const NO_AI: &str = "Install Claude Code, Codex or Antigravity, or set a web address (right-click me)";
pub const SHORTCUTS: [&str; 3] = ["ctrl+alt+space", "ctrl+shift+space", "super+alt+space"];
const LOOKS: [(&str, &str); 3] = [("bat", "Bat"), ("cat", "Cat"), ("ghost", "Ghost")];
const COLORS: [(&str, &str); 6] = [("", "Violet"), ("#3b82f6", "Blue"), ("#34b36b", "Green"), ("#e8649f", "Pink"), ("#f08c3a", "Orange"), ("#2b2b33", "Black")];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}
fn due(at: Option<Instant>, now: Instant) -> bool {
    at.is_some_and(|t| now >= t)
}

// MARK: - words, times, states

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Voice {
    /// the microphone is off
    #[default]
    Quiet,
    /// only waits for the name
    Dozing,
    /// the shortcut is down
    Held,
    /// listening, the end of the sentence decides
    Waiting,
    /// learning the name
    Teaching,
}

/// What the Brain wants done; the rest it only keeps as state.
enum Do {
    Listen,
    Doze,
    StopMic,
    /// the words so far are used up
    Next,
    Launch { id: u64, command: String, cancel: Cancel, gate: Option<Arc<Gate>> },
    Add(String),
    DropInbox,
    TakeOver,
    ComeHere,
    ClearDrawing,
    /// the owner stopped an agent's task
    HaltAgents,
    /// the last command was not one: its drawing is not old
    KeepDrawing,
    Reply(String),
    Answer(bool),
    Learned(Vec<String>),
    Log(String),
}

#[derive(Default)]
struct Teach {
    names: Vec<String>,
    times: usize,
    said: String,
    /// a second without new words ends one saying
    at: Option<Instant>,
    give_up: Option<Instant>,
}

#[derive(Default)]
struct Brain {
    voice: Voice,
    session: bool,
    /// what the settings say and what is on the computer, filled in by the App
    by_name: bool,
    learned: Vec<String>,
    front: String,
    apps: Vec<String>,

    heard: String,
    /// words up to the name: not part of the command
    skip: usize,
    job: Option<(u64, Cancel)>,
    /// the job is a task of another program: its number there, and who gave it
    agent: Option<(u64, String)>,
    /// by the user talking
    agent_ended: Option<Instant>,
    ahead: Option<(Arc<Gate>, u64, Cancel)>,
    jobs: u64,
    pressed: Option<Instant>,
    released: Option<Instant>,
    /// The ear said that the voice is silent and the last word out.
    still: bool,
    key_down: bool,
    /// this press of the shortcut stops something
    tap_ends: bool,
    scraps: usize,
    last_esc: Option<Instant>,

    pill: Option<String>,
    hide_pill: Option<(Instant, String)>,
    mood: Mood,
    happy_until: Option<Instant>,
    question: Option<String>,
    /// a spoken yes counts then, if nothing follows it: it may become "yesterday" or "yes, but wait"
    yes_at: Option<Instant>,
    /// the bar to type in is open, and whether it is empty
    bar: bool,
    bar_empty: bool,
    pointer_until: Option<Instant>,

    settle_at: Option<Instant>,
    plan_at: Option<Instant>,
    /// something woke the ear, but it was not the name
    redoze_at: Option<Instant>,
    next_doze: Option<Instant>,
    loaded: bool,
    teach: Teach,
    todo: Vec<Do>,
}

fn said_in(list: &str, words: &str) -> bool {
    let words = crate::texts::plain(words);
    // a no counts in both languages, a yes only in the one the ear hears: else it would be something misheard
    [crate::texts::speech(), crate::texts::language()].iter().take(if list == "#yes" { 1 } else { 2 }).any(|l| only(&words, &crate::texts::said(l, list)))
}
/// "ja, doe maar" is two of them in a row; one word that is none of them, and it is no answer.
fn only(words: &str, list: &[String]) -> bool {
    list.iter().any(|w| words == w || words.strip_prefix(w.as_str()).and_then(|rest| rest.strip_prefix(' ')).is_some_and(|rest| only(rest, list)))
}

/// "yes" or "no" as an answer to the question.
fn answer_in(text: &str) -> Option<bool> {
    let words = hearing::spoken_words(text);
    let said = words.iter().map(String::as_str).filter(|w| *w != "vesper").collect::<Vec<_>>().join(" ");
    match said.as_str() {
        "yes" | "allow" | "go ahead" | "نعم" => Some(true),
        "no" | "cancel" | "stop" | "لا" => Some(false),
        s if said_in("#no", s) => Some(false),
        s if said_in("#yes", s) => Some(true),
        s => misheard(crate::texts::speech(), s),
    }
}

/// What the recognizer wrote for a lone "nie" or "ja" of several computer voices, and never for the opposite answer.
fn misheard(speech: &str, said: &str) -> Option<bool> {
    let (yes, no): (&[&str], &[&str]) = match speech {
        "de" => (&[], &["ablechen"]),
        "fr" => (&[], &["eh non", "uh non"]),
        "it" => (&[], &["anola", "anolla", "anula", "an nulla"]),
        "nl" => (&["yeah"], &[]),
        "pl" => (&["так", "ta", "tá"], &["yeah", "ano lui", "a nului"]),
        "ru" => (&["yeah"], &[]),
        "uk" => (&["tak"], &["nie", "не", "kosuj", "косуй", "хасуй"]),
        _ => return None,
    };
    if no.contains(&said) { Some(false) } else { yes.contains(&said).then_some(true) }
}

/// The drawing shows that it is done; else the answer is written out.
fn drawing_says_it(reply: &str, drawing: bool) -> bool {
    drawing && (["Done.", "تم."].contains(&reply) || reply == tr("Done."))
}

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

impl Brain {
    fn busy(&self) -> bool {
        self.job.is_some()
    }
    /// The user is at it: no moment for an agent.
    fn in_use(&self) -> bool {
        self.agent.is_none() && (self.busy() || self.session || self.bar || self.question.is_some() || self.ahead.is_some() || matches!(self.voice, Voice::Held | Voice::Waiting | Voice::Teaching))
    }
    fn hire(&mut self, task: u64, by: &str, text: String, cancel: Cancel, now: Instant) {
        self.jobs += 1;
        self.agent = Some((task, by.into()));
        self.push(Do::ComeHere);
        self.push(Do::ClearDrawing); // the last answer to the user is not for the agent
        self.take_over(self.jobs, cancel.clone());
        self.say_agent("Working");
        self.push(Do::Launch { id: self.jobs, command: text, cancel, gate: None });
        self.doze(now);
    }
    /// The name comes last: of a text that is too long the end is shown.
    fn say_agent(&mut self, what: &str) {
        if let Some((_, by)) = &self.agent {
            self.pill = Some(format!("{} · {}", tr(&capitalized(what)), tr(&format!("Agent: {by}"))));
        }
    }
    /// The user wants something: an agent's task ends, and nobody waits for its last step.
    fn drop_agent(&mut self, now: Instant) {
        if self.agent.is_none() {
            return;
        }
        if let Some((_, cancel)) = self.job.take() {
            // the agent's own stop has done that before
            if !cancel.is_set() {
                self.push(Do::HaltAgents);
            }
            cancel.set();
        }
        if self.question.is_some() {
            self.answer(false, now);
        }
        (self.agent, self.agent_ended) = (None, Some(now));
        self.push(Do::ClearDrawing);
        (self.mood, self.pill, self.pointer_until) = (Mood::Idle, None, Some(now + secs(0.5)));
    }
    /// Vesper's own words.
    fn show(&mut self, text: impl Into<String>) {
        self.pill = Some(tr(&text.into()));
    }
    fn hide_after(&mut self, s: f64, now: Instant) {
        self.hide_pill = self.pill.clone().map(|p| (now + secs(s), p));
    }
    fn push(&mut self, d: Do) {
        self.todo.push(d);
    }

    fn listen(&mut self, voice: Voice) {
        (self.voice, self.skip, self.settle_at, self.redoze_at) = (voice, 0, None, None);
        self.push(Do::Listen);
    }
    fn stop_listening(&mut self) {
        if self.voice != Voice::Quiet {
            self.push(Do::StopMic);
        }
        (self.voice, self.redoze_at, self.plan_at) = (Voice::Quiet, None, None);
    }
    /// Listens for the name whenever nothing else needs the microphone, also during a command ("Vesper, stop").
    fn doze(&mut self, now: Instant) {
        if self.voice == Voice::Dozing && !self.by_name {
            self.stop_listening();
        }
        let free = self.voice == Voice::Quiet && (!self.session || self.busy());
        if free && self.by_name && self.next_doze.is_none_or(|t| now >= t) {
            (self.voice, self.skip) = (Voice::Dozing, 0);
            self.push(Do::Doze);
        }
    }

    fn drop_ahead(&mut self) {
        if let Some((gate, _, cancel)) = self.ahead.take() {
            gate.decide(false);
            cancel.set();
        }
    }

    fn start_session(&mut self, now: Instant) {
        self.session = true;
        self.push(Do::Log("voice session on".into()));
        if self.voice == Voice::Dozing {
            self.voice = Voice::Quiet;
        }
        self.hear_next();
        self.doze(now);
    }

    fn end_session(&mut self, why: &str, now: Instant) {
        self.session = false;
        (self.settle_at, self.plan_at) = (None, None);
        self.drop_ahead();
        self.stop_listening();
        self.mood = Mood::Idle;
        self.push(Do::Log(format!("voice session off: {why}")));
        self.pointer_until = Some(now + secs(0.5));
        self.show(why);
        self.hide_after(3.0, now);
    }

    /// Opens the mic for the next spoken command of a session.
    fn hear_next(&mut self) {
        if !self.session || self.busy() || matches!(self.voice, Voice::Waiting | Voice::Held | Voice::Teaching) {
            return;
        }
        self.heard.clear();
        self.listen(Voice::Waiting);
        self.released = None;
        self.mood = Mood::Listening;
        self.show("Listening");
    }

    /// The name was heard. What follows it is the command; the same listening goes on, so no word is lost.
    fn called(&mut self, words: usize, now: Instant) {
        self.drop_agent(now);
        (self.voice, self.skip, self.redoze_at, self.released) = (Voice::Waiting, words, None, None);
        self.heard.clear();
        if !self.session {
            self.push(Do::Log("called by name".into()));
            if !self.busy() {
                self.push(Do::ComeHere);
            }
        }
        self.session = true;
        if !self.busy() {
            self.mood = Mood::Listening;
        }
        self.show("Listening");
    }

    /// A tap starts listening until the next tap; holding the key is for one command. `at`: when the key really moved.
    fn shortcut(&mut self, down: bool, at: Instant, now: Instant) {
        if down == self.key_down && down {
            return; // the keyboard repeats a held key
        }
        self.key_down = down;
        if down {
            self.drop_agent(now);
        }
        let busy = self.busy();
        if down {
            if self.voice == Voice::Teaching {
                self.stop_teaching(now);
            }
            if !busy {
                self.push(Do::ComeHere);
            }
            self.tap_ends = self.session || busy;
            if self.session {
                self.end_session("Voice session ended.", now);
            }
            self.pressed = Some(at);
            if self.tap_ends && !busy {
                return;
            }
            self.bar = false;
            self.drop_ahead();
            self.heard.clear();
            self.listen(Voice::Held);
            self.released = None;
            self.show("Listening");
            self.mood = Mood::Listening;
        } else {
            let Some(pressed) = self.pressed else { return };
            let held = at.saturating_duration_since(pressed).as_secs_f64();
            if self.tap_ends && !busy {
                return; // it ended a session
            }
            if held < TAP && !busy && !self.tap_ends {
                // the microphone stays open, so the first words are not lost
                self.session = true;
                self.push(Do::Log("voice session on".into()));
                self.voice = Voice::Waiting;
                if !self.heard.is_empty() {
                    self.settle(self.pause(&self.heard), now);
                }
                return;
            }
            self.mood = if busy { Mood::Working } else { Mood::Idle };
            self.plan_at = None;
            if held < TAP {
                self.drop_ahead();
                self.stop_listening();
                if busy {
                    self.stop_now(now);
                }
            } else if self.voice == Voice::Held {
                self.voice = Voice::Waiting;
                self.released = Some(now);
                self.settle(if self.still { 0.45 } else { LAST_WORD }, now);
            }
        }
        self.doze(now);
    }

    fn pause(&self, text: &str) -> f64 {
        if self.busy() && hearing::is_stop(text) { 0.4 } else { hearing::pause_after_in(text, &self.front, &self.apps) }
    }
    fn settle(&mut self, s: f64, now: Instant) {
        let at = now + secs(s);
        self.settle_at = Some(self.released.map_or(at, |r| at.min((r + AFTER_KEY).max(now))));
    }

    /// Words from the ear: everything since it began to listen.
    fn words(&mut self, whole: &str, now: Instant) {
        self.loaded = true;
        match self.voice {
            Voice::Teaching => {
                if !whole.is_empty() {
                    self.teach.said = whole.into();
                    self.teach.at = Some(now + secs(1.0));
                }
                return;
            }
            Voice::Quiet => return, // late words must not hide progress
            Voice::Dozing => match hearing::name_end(whole, &self.learned) {
                Some(end) => self.called(hearing::words_before(whole, end), now),
                None => {
                    self.redoze_at = Some(now + secs(3.0));
                    return;
                }
            },
            Voice::Held | Voice::Waiting => {}
        }
        let text = hearing::after_name(whole, &self.learned, &mut self.skip).trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.question.is_some() {
            match answer_in(&text) {
                Some(true) => (self.yes_at, self.settle_at) = (self.yes_at.or(Some(now + secs(0.5))), None),
                Some(false) => self.answer(false, now),
                None => (self.yes_at, self.settle_at) = (None, Some(now + secs(1.0))), // other talk must not stick to the answer
            }
            return;
        }
        if text == self.heard {
            return;
        }
        (self.heard, self.still) = (text.clone(), false);
        self.pill = Some(text.clone());
        let waiting = self.voice == Voice::Waiting;
        if (waiting && self.session) || (!waiting && !self.busy()) {
            self.plan_at = Some(now + secs(LAST_WORD)); // think during the pause that ends a sentence
        }
        if waiting {
            let s = if self.session { self.pause(&text) } else { LAST_WORD };
            self.settle(s, now);
        }
    }

    /// The voice fell silent and its last word is out: no need to wait for more of it.
    fn silent(&mut self, reading: f32, now: Instant) {
        self.still = true;
        if self.yes_at.is_some() {
            return self.answer(true, now);
        }
        if self.settle_at.is_none() || self.question.is_some() {
            return;
        }
        // in a session it has been silent for 0.4 s already, and while the words were read
        self.settle(if self.session { (self.pause(&self.heard) - 0.4 - f64::from(reading)).max(0.0) } else { 0.0 }, now);
        self.plan_at = self.plan_at.map(|at| at.min(now));
    }

    /// A short pause: start planning now, act only when the pause is over.
    fn plan_ahead(&mut self) {
        let listening = matches!(self.voice, Voice::Held | Voice::Waiting);
        let planned = self.ahead.as_ref().map(|a| a.0.command.as_str());
        if !listening || self.busy() || !hearing::should_plan_ahead(&self.heard, planned) {
            return;
        }
        self.drop_ahead();
        let (gate, cancel) = (Arc::new(Gate::new(&self.heard)), Cancel::default());
        self.jobs += 1;
        self.ahead = Some((gate.clone(), self.jobs, cancel.clone()));
        self.push(Do::Launch { id: self.jobs, command: self.heard.clone(), cancel, gate: Some(gate) });
    }

    /// Acts on what was heard, once the pause is long enough.
    fn settled(&mut self, now: Instant) {
        self.settle_at = None;
        if self.voice != Voice::Waiting {
            return;
        }
        if self.question.is_some() {
            self.skip = 0;
            self.push(Do::Next);
            return;
        }
        let one = !self.session;
        self.stop_listening();
        self.released = None;
        let stops_agent = self.session && hearing::is_stop(&self.heard) && self.agent_ended.is_some_and(|t| now < t + secs(15.0));
        match hearing::decide(&self.heard, self.session, self.busy() || stops_agent) {
            Outcome::EndSession(why) => self.end_session(&why, now),
            Outcome::Stop => self.stop_now(now),
            Outcome::Steer => {
                self.push(Do::Add(self.heard.clone()));
                let text = format!("got it: {}", self.heard);
                self.show(text);
            }
            Outcome::Run => self.begin(now),
            Outcome::HeardNothing => {
                self.drop_ahead();
                self.mood = Mood::Idle;
                self.show("I heard nothing. Click the avatar to type.");
                self.hide_after(3.0, now);
            }
            Outcome::Ignore => {
                if !one {
                    self.hear_next();
                }
            }
        }
    }

    /// The early plan counts only if it is still alive and about these words; otherwise start again.
    fn begin(&mut self, now: Instant) {
        self.plan_at = None;
        match self.ahead.take() {
            Some((gate, id, cancel)) if hearing::same_words(&gate.command, &self.heard) && gate.accept() => self.take_over(id, cancel),
            other => {
                self.ahead = other;
                self.start(self.heard.clone(), now);
            }
        }
    }

    fn start(&mut self, command: String, now: Instant) {
        self.plan_at = None;
        self.drop_ahead();
        self.jobs += 1;
        let cancel = Cancel::default();
        self.take_over(self.jobs, cancel.clone());
        self.push(Do::Launch { id: self.jobs, command, cancel, gate: None });
        self.doze(now);
    }

    /// The command is now real.
    fn take_over(&mut self, id: u64, cancel: Cancel) {
        self.job = Some((id, cancel));
        self.last_esc = None;
        if self.bar && self.bar_empty {
            self.bar = false; // an empty bar must not hold up a spoken command
        }
        self.mood = Mood::Thinking;
        self.happy_until = None;
        self.hide_pill = None;
        self.push(Do::TakeOver);
        self.show("Working");
    }

    fn submit(&mut self, text: &str, now: Instant) {
        let text = text.trim();
        if self.question.is_some() {
            self.answer(false, now); // Return means Cancel
            return;
        }
        if text.is_empty() {
            return;
        }
        self.bar = false;
        self.drop_agent(now);
        if self.busy() {
            self.push(Do::Add(text.into()));
            self.show(format!("got it: {text}"));
        } else {
            if self.voice != Voice::Quiet && self.voice != Voice::Dozing {
                (self.settle_at, self.teach) = (None, Teach::default());
                self.stop_listening(); // the microphone opens again after the command
            }
            self.heard.clear();
            self.start(text.into(), now);
        }
    }

    /// Stop everything of the current command: steps, typing, drawings, the mic.
    fn stop_now(&mut self, now: Instant) {
        self.drop_agent(now);
        if let Some((_, cancel)) = &self.job {
            cancel.set();
        }
        if self.question.is_some() {
            self.answer(false, now);
        }
        self.push(Do::DropInbox);
        self.drop_ahead();
        (self.plan_at, self.settle_at, self.released) = (None, None, None);
        self.teach = Teach::default();
        self.stop_listening();
        self.push(Do::ClearDrawing);
        if self.session {
            self.end_session("Voice session ended.", now);
        }
        self.hide_pill = None;
        self.show(if self.busy() { "Stopping…" } else { "Stopped" });
        if !self.busy() {
            self.mood = Mood::Idle;
            self.hide_after(1.5, now);
        }
        self.doze(now);
    }

    /// Esc in any app: twice within a second stops.
    fn escape(&mut self, now: Instant) {
        if self.question.is_some() {
            self.answer(false, now);
            return;
        }
        if !self.busy() {
            return;
        }
        if self.last_esc.is_some_and(|t| now.saturating_duration_since(t).as_secs_f64() < 1.0) {
            self.stop_now(now);
        }
        self.last_esc = Some(now);
    }

    fn status(&mut self, id: u64, what: &str) {
        if self.job.as_ref().is_some_and(|j| j.0 == id && !j.1.is_set()) {
            self.mood = if what.starts_with("thinking") { Mood::Thinking } else { Mood::Working };
            self.pill = Some(tr(&capitalized(what)));
            self.say_agent(what);
        }
    }

    /// false: nobody is waiting for this command any more, the answer is no.
    fn ask(&mut self, id: u64, what: &str) -> bool {
        if !self.job.as_ref().is_some_and(|j| j.0 == id && !j.1.is_set()) || self.question.is_some() {
            return false;
        }
        (self.question, self.yes_at) = (Some(what.into()), None);
        self.bar = false;
        if self.session {
            self.listen(Voice::Waiting);
            self.heard.clear();
        }
        true
    }

    fn answer(&mut self, ok: bool, now: Instant) {
        self.yes_at = None;
        if self.question.take().is_none() {
            return;
        }
        self.push(Do::Answer(ok));
        if matches!(self.voice, Voice::Waiting | Voice::Held) {
            self.settle_at = None;
            self.stop_listening();
        }
        self.heard.clear();
        self.doze(now);
    }

    /// A command ended. `rest`: what was said while its last action ran; `drawing`: something drawn is on the screen.
    fn done(&mut self, id: u64, reply: &str, rest: &[String], drawing: bool, now: Instant) {
        let Some(cancel) = self.job.as_ref().filter(|j| j.0 == id).map(|j| j.1.clone()) else { return };
        if self.question.is_some() {
            self.answer(false, now);
        }
        self.job = None;
        if self.agent.is_some() {
            self.say_agent(&run::first(reply, 200));
            self.hide_after(4.0, now);
            (self.agent, self.mood, self.pointer_until) = (None, Mood::Idle, Some(now + secs(2.0)));
            self.push(Do::ClearDrawing);
            return self.doze(now);
        }
        // said while the last action ran: too late for that command, so it is the next one
        if let Some(next) = hearing::queued_command(rest).filter(|_| !cancel.is_set()) {
            self.start(next, now);
            return;
        }
        self.pointer_until = Some(now + secs(if self.session { 20.0 } else { 2.0 }));
        if cancel.is_set() {
            self.mood = Mood::Idle;
            self.show("Stopped");
            self.hide_after(1.5, now);
            self.hear_next();
        } else if hearing::is_nothing(reply) {
            self.push(Do::KeepDrawing);
            self.mood = Mood::Idle;
            self.pill = None;
            self.scraps += 1;
            match hearing::end_on_scraps(self.scraps, self.by_name, self.session) {
                Some(why) => self.end_session(why, now), // people are talking to each other
                None => self.hear_next(),
            }
        } else {
            self.scraps = 0;
            self.mood = Mood::Happy;
            self.happy_until = Some(now + secs(2.5));
            self.pill = None;
            if drawing_says_it(reply, drawing) {
                self.show("Done");
                self.hide_after(1.5, now);
            } else {
                self.push(Do::Reply(reply.into()));
            }
            self.hear_next(); // the next command can come at once
        }
        self.doze(now);
    }

    /// Four times the name as this person says it; what the recognizer makes of it counts as the name from then on.
    fn teach(&mut self, now: Instant) {
        if self.session {
            self.end_session("Voice session ended.", now);
        }
        self.teach = Teach { give_up: Some(now + secs(30.0)), ..Default::default() };
        self.hide_pill = None;
        self.listen(Voice::Teaching);
        self.show("Say it now (1 of 4).");
    }
    fn stop_teaching(&mut self, now: Instant) {
        self.teach = Teach::default();
        self.stop_listening();
        self.pill = None;
        self.doze(now);
    }
    fn lesson_over(&mut self, now: Instant) {
        self.teach.at = None;
        let said = std::mem::take(&mut self.teach.said);
        if let Some(name) = hearing::lesson(&said) {
            self.teach.times += 1;
            if !self.teach.names.contains(&name) {
                self.teach.names.push(name);
            }
        }
        if self.teach.times == 4 {
            let names = std::mem::take(&mut self.teach.names);
            self.push(Do::Log(format!("learned its name: {names:?}")));
            self.learned = names.clone();
            self.push(Do::Learned(names));
            self.stop_teaching(now);
            self.show("I know your voice now.");
            self.hide_after(3.0, now);
        } else {
            self.teach.give_up = Some(now + secs(30.0));
            let text = format!("I heard “{said}”. Say it again ({} of 4).", self.teach.times + 1);
            self.listen(Voice::Teaching);
            self.show(text);
        }
    }

    fn loading(&mut self, part: f32) {
        if self.loaded {
            return;
        }
        self.loaded = part >= 1.0;
        if self.busy() {
            return;
        }
        if !self.loaded {
            self.hide_pill = None;
            self.show(format!("Getting my ears ready… {} %", (part * 100.0) as u32));
        } else if self.pill.as_ref().is_some_and(|p| p.starts_with(tr("Getting my ears ready… {} %").split("{}").next().unwrap_or_default())) {
            self.pill = matches!(self.voice, Voice::Held | Voice::Waiting).then(|| tr("Listening"));
        }
    }

    /// The ear cannot hear any more.
    fn deaf(&mut self, why: &str, now: Instant) {
        self.next_doze = Some(now + secs(30.0)); // not again at once
        self.teach = Teach::default();
        if self.voice == Voice::Dozing && !self.session {
            self.stop_listening();
        }
        if self.session {
            self.end_session(why, now);
        } else {
            (self.settle_at, self.plan_at) = (None, None);
            self.drop_ahead();
            self.stop_listening();
            if !self.busy() {
                self.mood = Mood::Idle;
            }
            self.show(why);
            self.hide_after(6.0, now);
        }
    }

    fn quit(&mut self, now: Instant) {
        if let Some((_, cancel)) = &self.job {
            cancel.set();
        }
        if self.question.is_some() {
            self.answer(false, now);
        }
        self.drop_ahead();
        self.session = false;
        self.by_name = false;
        self.stop_listening();
    }

    /// Everything whose time has come.
    fn tick(&mut self, now: Instant) {
        if due(self.yes_at, now) {
            self.answer(true, now);
        }
        if due(self.settle_at, now) {
            self.settled(now);
        }
        if due(self.plan_at, now) {
            self.plan_at = None;
            self.plan_ahead();
        }
        if self.voice == Voice::Teaching {
            if due(self.teach.at, now) {
                self.lesson_over(now);
            } else if due(self.teach.give_up, now) {
                self.stop_teaching(now);
            }
        }
        if due(self.redoze_at, now) {
            self.redoze_at = None;
            if self.voice == Voice::Dozing {
                self.push(Do::Doze);
            }
        }
        if due(self.happy_until, now) {
            self.happy_until = None;
            if self.mood == Mood::Happy {
                self.mood = Mood::Idle;
            }
        }
        if self.hide_pill.as_ref().is_some_and(|(at, _)| now >= *at)
            && let Some((_, text)) = self.hide_pill.take()
            && !self.busy()
            && self.pill.as_ref() == Some(&text)
        {
            self.pill = None;
        }
        self.doze(now);
    }

    /// When tick() has something to do next.
    fn due(&self, now: Instant) -> Option<Instant> {
        let doze = self.next_doze.filter(|t| *t > now && self.by_name);
        let teach = self.teach.at.or(self.teach.give_up).filter(|_| self.voice == Voice::Teaching);
        [self.yes_at, self.settle_at, self.plan_at, teach, self.redoze_at, self.happy_until, self.hide_pill.as_ref().map(|h| h.0), self.pointer_until, doze].into_iter().flatten().min()
    }
}

// MARK: - what the other threads send

enum Msg {
    Heard(Heard),
    Status { id: u64, what: String },
    Ask { id: u64, what: String, answer: Sender<bool> },
    Point { id: u64, x: f64, y: f64, click: bool, done: Option<Sender<()>> },
    Drawn,
    Done { id: u64, reply: String },
    /// Nobody answered an agent's question.
    Late { id: u64 },
    Agent(Order),
    /// A newer version is in place.
    Updated,
    Note(String),
}

/// What a running command sees of the app.
struct Stage {
    id: u64,
    tx: Sender<Msg>,
    waker: win::Waker,
    canvas: Arc<Mutex<Canvas>>,
    drafting: Arc<AtomicBool>,
    cancel: Cancel,
    agent: Option<Agent>,
}

struct Agent {
    desk: Arc<Desk>,
    task: u64,
    by: String,
}

impl Stage {
    fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        self.waker.wake();
    }
}

impl run::Stage for Stage {
    fn status(&self, what: &str) {
        match &self.agent {
            Some(a) => a.desk.step(a.task, what), // what agents do is not in the clear in any log
            None => log(&format!("  {what}")),
        }
        self.send(Msg::Status { id: self.id, what: what.into() });
    }
    fn confirm(&self, what: &str) -> bool {
        self.confirm_as(what, what)
    }
    fn confirm_as(&self, what: &str, told: &str) -> bool {
        let (answer, asked) = mpsc::channel();
        let ok = if let Some(a) = &self.agent {
            a.desk.ask(a.task, told);
            let (name, parent) = a.by.rsplit_once(" (").unwrap_or((&a.by, ""));
            let name = name.replace(['“', '”'], "'"); // it ends where Vesper says
            let who = if parent.is_empty() { format!("Agent: “{name}”") } else { format!("Agent: “{name}” ({parent}") };
            let parts: Vec<String> = [&*who].into_iter().chain(what.split("\n\n")).map(tr).collect();
            self.send(Msg::Ask { id: self.id, what: parts.join("\n\n"), answer });
            let ok = match asked.recv_timeout(agents::PATIENCE) {
                Ok(ok) => {
                    // else the task was stopped, and that took the question away
                    if !ok && !self.cancel.is_set() {
                        a.desk.no(Instant::now());
                    }
                    ok
                }
                Err(_) => {
                    self.send(Msg::Late { id: self.id });
                    false
                }
            };
            a.desk.answered(a.task, ok);
            ok
        } else {
            self.send(Msg::Ask { id: self.id, what: what.into(), answer });
            asked.recv().unwrap_or(false)
        };
        std::thread::sleep(Duration::from_millis(400)); // the keyboard goes back to the app
        ok
    }
    fn point(&self, x: f64, y: f64, click: bool) {
        let (done, wait) = mpsc::channel();
        self.send(Msg::Point { id: self.id, x, y, click, done: click.then_some(done) });
        if click {
            let _ = wait.recv_timeout(Duration::from_millis(100)); // the mouse goes through the avatar first
        }
    }
    fn canvas(&self, f: &mut dyn FnMut(&mut Canvas)) {
        let mut canvas = lock(&self.canvas); // first, so that nothing comes after the end of the task has cleared it
        if self.agent.is_some() && self.cancel.is_set() {
            return; // the user has gone on without it
        }
        f(&mut canvas);
        drop(canvas);
        self.send(Msg::Drawn);
    }
    fn drafting(&self) -> bool {
        let writing = || self.drafting.load(Ordering::SeqCst) && !self.cancel.is_set();
        if !writing() {
            return false;
        }
        while writing() {
            std::thread::sleep(Duration::from_millis(30));
        }
        true
    }
    fn agent(&self) -> bool {
        self.agent.is_some()
    }
}

// MARK: - hints for the ear

/// What is on the computer and on the screen, read on a thread.
#[derive(Default)]
struct Seen {
    front: u64,
    app: String,
    apps: Vec<String>,
    open: Vec<String>,
    screen: Vec<String>,
    reading: bool,
}

/// Names a person would say: from each label the part before punctuation, one to three words, no numbers.
fn names_in<'a>(labels: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut good: Vec<String> = vec![];
    for label in labels.filter(|l| !l.contains("password field")) {
        let name = label.split(['|', ',', ':', '(', '“', '”', '"']).map(str::trim).find(|s| !s.is_empty()).unwrap_or("");
        let starts = name.chars().next().is_some_and(char::is_uppercase) || crate::instant::is_arabic(name);
        let fits = (1..=3).contains(&name.split_whitespace().count()) && (3..=30).contains(&name.chars().count());
        if fits && starts && !name.chars().any(char::is_numeric) && !good.iter().any(|g| g == name) {
            good.push(name.into());
            if good.len() == 80 {
                break;
            }
        }
    }
    good
}

fn look_around(seen: &Arc<Mutex<Seen>>) {
    {
        let mut s = lock(seen);
        if std::mem::replace(&mut s.reading, true) {
            return;
        }
    }
    let seen = seen.clone();
    std::thread::spawn(move || {
        guarded("hints", || {
            let said = |n: &str| hearing::said_name(n).to_string();
            let apps: Vec<String> = os::apps().iter().map(|a| said(&a.name)).collect();
            let open: Vec<String> = os::open_apps().iter().map(|a| said(a)).collect();
            let front = os::front();
            let screen = (front.id != lock(&seen).front).then(|| {
                if os::secrets_in_front() {
                    return vec![];
                }
                let shown = os::read_screen();
                names_in(std::iter::once(front.window.as_str()).chain(shown.elements.iter().map(|e| e.label.as_str())))
            });
            let mut s = lock(&seen);
            (s.apps, s.open, s.front, s.app) = (apps, open, front.id, front.app);
            if let Some(screen) = screen {
                s.screen = screen;
            }
        });
        lock(&seen).reading = false;
    });
}

/// A panic on a helper thread is logged and goes no further.
fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok();
    if out.is_none() {
        log(&format!("{what} failed"));
    }
    out
}

// MARK: - settings and menu

/// The one in the settings, else the first one installed, as ai::chosen() picks it.
fn chosen_ai<'a>(set: &str, all: &[(&'a str, &str, bool)]) -> &'a str {
    let named = all.iter().find(|a| a.0 == set);
    named.or_else(|| all.iter().find(|a| a.2 && a.0 != "web")).map_or("codex", |a| a.0)
}

fn color_setting() -> String {
    settings::text("color")
}
fn shortcut_setting() -> &'static str {
    let set = settings::text("shortcut");
    SHORTCUTS.into_iter().find(|s| *s == set).unwrap_or(SHORTCUTS[0])
}

const LISTEN: u32 = 1;
const TYPE: u32 = 2;
const BY_NAME: u32 = 3;
const TEACH: u32 = 4;
const NEVER_ASK: u32 = 5;
const STAND_IN: u32 = 6;
const RECORDINGS: u32 = 7;
const AT_LOGIN: u32 = 8;
const OPEN_SETTINGS: u32 = 9;
const ABOUT: u32 = 10;
const QUIT: u32 = 11;
const HIDE: u32 = 12;
const PARENT: u32 = 13;
const UPDATE: u32 = 14;
const AUTO_UPDATE: u32 = 15;
const AGENTS: u32 = 16;
const AI: u32 = 100;
const LOOK: u32 = 200;
const COLOR: u32 = 220;
const SHORTCUT: u32 = 300;
const LANGUAGE: u32 = 400;
const SPEECH: u32 = 450;

fn menu(session: bool, all: &[(&str, &str, bool)]) -> Vec<MenuItem> {
    let item = |id: u32, name: &str, ticked: bool| MenuItem { id, name: tr(name), ticked, inside: vec![] };
    let under = |name: &str, inside: Vec<MenuItem>| MenuItem { id: PARENT, name: tr(name), ticked: false, inside };
    let line = MenuItem::default;
    let chosen = chosen_ai(&settings::text("ai"), all);
    let mut ais: Vec<MenuItem> = all.iter().enumerate().filter(|(_, a)| a.2).map(|(n, a)| item(AI + n as u32, a.1, a.0 == chosen)).collect();
    if settings::text("web_address").is_empty() {
        ais.push(item(0, "Web address: set it in settings.json", false));
    }
    let look = settings::text("look");
    let mut avatar: Vec<MenuItem> = LOOKS.iter().enumerate().map(|(n, l)| item(LOOK + n as u32, l.1, l.0 == look || (look.is_empty() && n == 0))).collect();
    avatar.push(line());
    avatar.extend(COLORS.iter().enumerate().map(|(n, c)| item(COLOR + n as u32, c.1, c.0 == color_setting())));
    avatar.push(line());
    avatar.push(item(HIDE, if settings::on("hide") { "Show" } else { "Hide" }, false));
    let keys = SHORTCUTS.iter().enumerate().map(|(n, s)| item(SHORTCUT + n as u32, s, *s == shortcut_setting())).collect();
    let spoken = settings::text("language");
    let mut languages = vec![item(LANGUAGE, "Same as the computer", spoken.is_empty())];
    languages.extend(LANGUAGES.iter().enumerate().map(|(n, l)| item(LANGUAGE + 1 + n as u32, l.1, l.0 == spoken)));
    let speech = crate::texts::speech();
    let speeches = LANGUAGES.iter().enumerate().filter(|(_, l)| SPOKEN.contains(&l.0)).map(|(n, l)| item(SPEECH + n as u32, l.1, l.0 == speech)).collect();
    vec![
        item(LISTEN, "Listen until I stop it", session),
        item(TYPE, "Type a command…", false),
        line(),
        under("AI", ais),
        item(BY_NAME, "Start when I call its name (“Hey Vesper”)", settings::on("by_name")),
        item(TEACH, "Teach it your voice…", false),
        under("Avatar", avatar),
        under("Shortcut", keys),
        under("Language", languages),
        under("I speak", speeches),
        line(),
        item(NEVER_ASK, "Never ask before risky steps", settings::on("never_ask")),
        item(AGENTS, "Let other programs control Vesper", settings::on("agents")),
        item(STAND_IN, "Use another AI if this one fails", settings::on("stand_in")),
        item(RECORDINGS, "Show drawings in recordings", settings::on("in_recordings")),
        item(AT_LOGIN, "Start with the computer", settings::on("at_login")),
        item(AUTO_UPDATE, "Update automatically", settings::on("auto_update")),
        line(),
        item(OPEN_SETTINGS, "Open the settings file", false),
        item(UPDATE, "Check for updates", false),
        item(ABOUT, "About Vesper", false),
        item(QUIT, "Quit", false),
    ]
}

fn look_for_update(asked: bool, tx: &Sender<Msg>, waker: &win::Waker) {
    let found = crate::update::run();
    log(&format!("update: {found:?}"));
    let say = match found {
        Ok(Some(_)) => Msg::Updated,
        Ok(None) => Msg::Note("Vesper is up to date".into()),
        Err(why) => Msg::Note(why),
    };
    if asked || matches!(say, Msg::Updated) {
        let _ = tx.send(say);
        waker.wake();
    }
}

fn open_settings_file() -> Result<(), String> {
    let path = os::data_dir().join("settings.json");
    if !path.exists() {
        settings::write_private(&path, "{}").map_err(|e| e.to_string())?;
    }
    let program = if cfg!(windows) { "notepad" } else { "xdg-open" };
    if cfg!(any(windows, target_os = "linux")) {
        let mut child = std::process::Command::new(program).arg(&path).spawn().map_err(|e| format!("Could not open {}: {e}", path.display()))?;
        std::thread::spawn(move || child.wait());
    }
    Ok(())
}

// MARK: - windows

/// The pointer on its way to a place.
struct Glide {
    from: (f64, f64),
    to: (f64, f64),
    began: Instant,
    click: bool,
    /// the ring last painted, 0 = none
    ring: f32,
}

const GLIDE: f64 = 0.15;
const RING: f64 = 0.45;

struct App {
    brain: Brain,
    /// run::run; tests put something else here
    work: fn(&str, &Cancel, Option<&Gate>, &dyn run::Stage) -> Result<String, String>,
    desk: Arc<Desk>,
    /// where other programs come in, while the switch is on
    door: Option<agents::Door>,
    ear: Ear,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    heard_rx: Option<Receiver<Heard>>,
    timer: Option<Sender<Instant>>,
    armed: Option<Instant>,
    seen: Arc<Mutex<Seen>>,
    answer: Option<Sender<bool>>,
    drafting: Arc<AtomicBool>,
    began: Instant,
    loud: f32,

    canvas: Arc<Mutex<Canvas>>,
    paper: Display,
    drawing: Option<(Layer, Pixmap)>,
    painted_at: Instant,
    canvas_moves: bool,
    /// the ✕, where it is, and a point on the thing it removes
    closer: Option<Layer>,
    closing: Option<(Rect, (f64, f64), Rect)>,

    avatar: Layer,
    /// its top left corner and side, physical pixels
    place: Rect,
    scale: f64,
    face: Vec<u8>,
    face_at: Option<Instant>,
    drag: Option<((f64, f64), (f64, f64), bool)>,
    pill: Option<(Layer, Option<String>, Rect)>,
    arrow: Option<(Layer, (f64, f64))>,
    glide: Option<Glide>,
    through: Option<Instant>,
    ask_box: Option<(Layer, [Rect; 2], Rect)>,
    /// before this moment an agent's question takes no yes: the mouse may just be on its way to something else
    allow_from: Option<Instant>,
    pressed_button: Option<usize>,
    bar_open: bool,
    escape: bool,
    ais: Vec<(&'static str, &'static str, bool)>,
    tray: Vec<MenuItem>,
    /// the new version waits for a quiet moment
    updated: bool,
}

fn home(d: &Display) -> (Rect, f64) {
    let side = 64.0 * d.scale;
    (Rect::new(d.work.x + d.work.w / 2.0 - side / 2.0, d.work.y + 4.0 * d.scale, side, side), d.scale)
}

fn new_canvas(d: &Display) -> Canvas {
    Canvas::new((d.area.w / d.scale, d.area.h / d.scale), paint::text_width)
}

impl App {
    fn new(w: &mut Windows) -> App {
        let (tx, rx) = mpsc::channel();
        let (tell, heard_rx) = mpsc::channel();
        let d = os::display();
        let (place, scale) = home(&d);
        let post = Mutex::new((tx.clone(), w.waker()));
        let post = move |order| {
            let post = lock(&post);
            let _ = post.0.send(Msg::Agent(order));
            post.1.wake();
        };
        let desk = Arc::new(Desk::new(post, run::screen_for_agents, os::data_dir().join("agents.log")));
        let brain = Brain { by_name: settings::on("by_name"), learned: settings::list("learned"), ..Default::default() };
        App {
            brain,
            work: run::run,
            desk,
            door: None,
            ear: Ear::new(tell),
            tx,
            rx,
            heard_rx: Some(heard_rx),
            timer: None,
            armed: None,
            seen: Default::default(),
            answer: None,
            drafting: Default::default(),
            began: Instant::now(),
            loud: 0.0,
            canvas: Arc::new(Mutex::new(new_canvas(&d))),
            paper: d,
            drawing: None,
            painted_at: Instant::now(),
            canvas_moves: false,
            closer: None,
            closing: None,
            avatar: w.layer(true),
            place,
            scale,
            face: vec![],
            face_at: None,
            drag: None,
            pill: None,
            arrow: None,
            glide: None,
            through: None,
            ask_box: None,
            allow_from: None,
            pressed_button: None,
            bar_open: false,
            escape: false,
            ais: vec![],
            tray: vec![],
            updated: false,
        }
    }

    /// What needs the real computer: threads, the shortcut, the tray.
    fn begin(&mut self, listen: bool, trouble: Option<String>, w: &mut Windows) {
        let now = Instant::now();
        if let (Some(heard), tx, waker) = (self.heard_rx.take(), self.tx.clone(), w.waker()) {
            std::thread::spawn(move || {
                for h in heard {
                    if tx.send(Msg::Heard(h)).is_err() {
                        break;
                    }
                    waker.wake();
                }
            });
        }
        let (timer, wishes) = mpsc::channel::<Instant>();
        let waker = w.waker();
        std::thread::spawn(move || {
            let mut due: Option<Instant> = None;
            loop {
                let next = match due {
                    None => wishes.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some(t) => wishes.recv_timeout(t.saturating_duration_since(Instant::now())),
                };
                match next {
                    Ok(t) => due = Some(t),
                    Err(RecvTimeoutError::Timeout) => {
                        waker.wake();
                        due = None;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        self.timer = Some(timer);
        look_around(&self.seen);
        self.ais = crate::ai::all();
        let installed = self.ais.iter().any(|a| a.2 && a.0 != "web");
        let web = !settings::text("web_address").is_empty();
        if !installed && web && settings::text("ai").is_empty() {
            settings::set("ai", json!("web"));
        }
        std::thread::spawn(|| guarded("warming the AI", || crate::ai::chosen().warm()));
        w.in_recordings(settings::on("in_recordings"));
        let mut words = trouble.or_else(|| os::allowed().err());
        if let Err(why) = w.shortcut(shortcut_setting()) {
            log(&why);
            // the same advice once, not at every start
            if words.is_none() && settings::text("told") != why {
                settings::set("told", json!(why));
                words = Some(why);
            }
        }
        if words.is_none() && !installed && !web && settings::text("ai") != "web" {
            words = Some(NO_AI.into());
        }
        if let Some(words) = words {
            self.brain.show(words);
            self.brain.hide_after(20.0, now);
        }
        if settings::on("agents") {
            self.let_in(now);
        }
        if listen {
            self.brain.start_session(now);
        }
        let (tx, waker) = (self.tx.clone(), w.waker());
        std::thread::spawn(move || {
            std::thread::sleep(secs(90.0));
            crate::update::tidy();
            loop {
                if settings::on("auto_update") {
                    guarded("looking for a new version", || look_for_update(false, &tx, &waker));
                }
                std::thread::sleep(secs(6.0 * 3600.0));
            }
        });
        w.waker().wake(); // the first frame: the avatar, and listening for the name
    }

    /// Opens the way in for other programs.
    fn let_in(&mut self, now: Instant) {
        match agents::address().and_then(|at| agents::Door::open(self.desk.clone(), at)) {
            Ok(door) => self.door = Some(door),
            Err(why) => {
                log(&why);
                self.brain.show(why);
                self.brain.hide_after(8.0, now);
            }
        }
    }

    fn hints(&self, dozing: bool) -> Vec<String> {
        let mut all: Vec<String> = vec!["Vesper".into()];
        if dozing {
            all.extend(["Hey Vesper", "Hi Vesper", "OK Vesper", "Vesper stop", "Vesper open"].map(String::from));
            all.extend(self.brain.learned.clone());
        } else {
            let seen = lock(&self.seen);
            all.extend(seen.open.iter().cloned().chain(run::screen_names()).chain(seen.screen.iter().cloned()).chain(seen.apps.iter().cloned()));
        }
        let mut once = std::collections::HashSet::new();
        all.retain(|h| once.insert(h.clone()));
        all.truncate(200);
        all
    }

    /// Does what the Brain decided.
    fn obey(&mut self, now: Instant, w: &mut Windows) {
        // a step can lead to more steps
        while !self.brain.todo.is_empty() {
            for d in std::mem::take(&mut self.brain.todo) {
                match d {
                    Do::Listen => {
                        self.ear.stop();
                        look_around(&self.seen);
                        self.ear.listen(self.hints(false));
                    }
                    Do::Doze => {
                        self.ear.stop();
                        self.ear.doze(self.hints(true));
                    }
                    Do::StopMic => {
                        self.ear.stop();
                        self.loud = 0.0;
                    }
                    Do::Next => self.ear.next(),
                    Do::Launch { id, command, cancel, gate } => self.launch(id, command, cancel, gate, w),
                    Do::Add(words) => run::add(&words),
                    Do::DropInbox => drop(run::take()),
                    Do::TakeOver => self.take_over(w),
                    Do::ComeHere => {
                        let d = os::display();
                        let (x, y) = self.place.mid();
                        if !d.area.contains(x, y) {
                            (self.place, self.scale) = home(&d);
                            self.moved(w);
                        }
                    }
                    Do::ClearDrawing => lock(&self.canvas).clear(),
                    Do::HaltAgents => self.desk.halt(now),
                    Do::KeepDrawing => {
                        // the canvas has no "not old": changing nothing about a thing says the same
                        let mut c = lock(&self.canvas);
                        let thing = c.items().iter().find(|i| !i.reply).or(c.items().first()).map(|i| i.group);
                        if let Some(thing) = thing {
                            c.change(Some(thing), "", None);
                        }
                    }
                    Do::Reply(text) => self.reply(&text),
                    Do::Answer(ok) => {
                        self.paint_question(w); // gone, and the keyboard free, before the command goes on
                        if let Some(answer) = self.answer.take() {
                            let _ = answer.send(ok);
                        }
                    }
                    Do::Learned(names) => settings::set("learned", json!(names)),
                    Do::Log(line) => log(&line),
                }
            }
            self.brain.doze(now);
        }
    }

    fn take_over(&mut self, w: &mut Windows) {
        if let Err(why) = os::allowed() {
            self.brain.show(why);
        }
        let d = os::display();
        let mut c = lock(&self.canvas);
        if d.area != self.paper.area || d.scale != self.paper.scale {
            *c = new_canvas(&d);
            self.paper = d;
            if let Some((layer, _)) = self.drawing.take() {
                w.hide(layer);
            }
        }
        c.age();
    }

    fn launch(&mut self, id: u64, command: String, cancel: Cancel, gate: Option<Arc<Gate>>, w: &mut Windows) {
        let agent = self.brain.agent.clone().filter(|_| self.brain.job.as_ref().is_some_and(|j| j.0 == id)).map(|(task, by)| Agent { desk: self.desk.clone(), task, by });
        let stage = Stage { id, agent, tx: self.tx.clone(), waker: w.waker(), canvas: self.canvas.clone(), drafting: self.drafting.clone(), cancel: cancel.clone() };
        let work = self.work;
        std::thread::spawn(move || {
            let reply = guarded("a command", || work(&command, &cancel, gate.as_deref(), &stage));
            // a guess nobody approved (dropped, expired, or failed before the key came up) leaves no trace
            if gate.is_some_and(|g| !g.finish()) {
                return;
            }
            let end = reply.unwrap_or_else(|| Err("Something went wrong.".into()));
            let reply = end.clone().unwrap_or_else(|why| why);
            if let Some(a) = &stage.agent {
                // the window's thread is free of it before the agent hears of it and sends the next one
                stage.send(Msg::Done { id, reply });
                return a.desk.finish(a.task, end);
            }
            log(&if hearing::is_nothing(&reply) { "talk that was not for Vesper".into() } else { format!("{command} -> {reply}") });
            stage.send(Msg::Done { id, reply });
        });
    }

    /// Under the avatar, as far as that is on the display of the canvas.
    fn reply(&mut self, text: &str) {
        let (d, (x, y)) = (self.paper, self.place.mid());
        let usual = if d.area.contains(x, y) {
            ((x - d.area.x) / d.scale - 220.0, (self.place.y + self.place.h - d.area.y) / d.scale + 36.0)
        } else {
            (d.area.w / d.scale / 2.0 - 220.0, 104.0)
        };
        lock(&self.canvas).reply(text, usual);
    }

    fn receive(&mut self, now: Instant, w: &mut Windows) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Heard(Heard::Words(text)) => {
                    {
                        let seen = lock(&self.seen);
                        self.brain.front.clone_from(&seen.app);
                        self.brain.apps.clone_from(&seen.apps);
                    }
                    self.brain.words(&text, now);
                }
                Msg::Heard(Heard::Still(reading)) => self.brain.silent(reading, now),
                Msg::Heard(Heard::Loudness(l)) => self.loud = l,
                Msg::Heard(Heard::Loading(part)) => self.brain.loading(part),
                Msg::Heard(Heard::Failed(why)) => {
                    log(&format!("speech: {why}"));
                    self.brain.deaf(&why, now);
                }
                Msg::Status { id, what } => self.brain.status(id, &what),
                Msg::Ask { id, what, answer } => {
                    if self.brain.ask(id, &what) {
                        self.answer = Some(answer);
                    } else {
                        let _ = answer.send(false);
                    }
                }
                Msg::Point { id, x, y, click, done } => {
                    if self.brain.job.as_ref().is_some_and(|j| j.0 == id && !j.1.is_set()) {
                        self.point(x, y, click, now, w);
                    }
                    if let Some(done) = done {
                        let _ = done.send(());
                    }
                }
                Msg::Drawn => {}
                Msg::Late { id } => {
                    if self.brain.job.as_ref().is_some_and(|j| j.0 == id) {
                        self.brain.answer(false, now);
                    }
                }
                Msg::Agent(Order::Do { task, .. }) if self.door.is_none() || self.brain.in_use() || self.brain.busy() => self.desk.turn_away(task),
                Msg::Agent(Order::Do { task, text, by, cancel }) => self.brain.hire(task, &by, text, cancel, now),
                Msg::Agent(Order::Stop(task)) => {
                    if self.brain.agent.as_ref().is_some_and(|a| a.0 == task) {
                        self.brain.stop_now(now);
                    }
                }
                Msg::Updated => self.updated = true,
                Msg::Note(text) => {
                    if !self.brain.busy() {
                        self.brain.show(text);
                        self.brain.hide_after(5.0, now);
                    }
                }
                Msg::Done { id, reply } => {
                    let current = self.brain.job.as_ref().is_some_and(|j| j.0 == id);
                    if current {
                        let drawing = lock(&self.canvas).items().iter().any(|i| !i.reply);
                        let rest = if self.brain.agent.is_some() { vec![] } else { run::take() };
                        self.brain.done(id, &reply, &rest, drawing, now);
                    }
                }
            }
            self.obey(now, w);
        }
    }

    fn point(&mut self, x: f64, y: f64, click: bool, now: Instant, w: &mut Windows) {
        let from = self.arrow.map_or(self.place.mid(), |a| a.1);
        self.glide = Some(Glide { from, to: (x, y), began: now, click, ring: -1.0 });
        self.brain.pointer_until = None;
        if !click {
            return;
        }
        let pill = self.pill.as_ref().filter(|p| p.1.is_some()).map(|p| (p.0, p.2));
        let closer = self.closer.zip(self.closing.map(|c| c.0));
        for (layer, area) in [Some((self.avatar, self.place)), pill, closer].into_iter().flatten() {
            if area.contains(x, y) {
                w.let_through(layer, true);
                self.through = Some(now + secs(0.3));
            }
        }
    }

    fn open_bar(&mut self) {
        if self.brain.agent.is_some() {
            return self.brain.stop_now(Instant::now());
        }
        if self.brain.question.is_some() {
            return;
        }
        (self.brain.bar, self.brain.bar_empty) = (true, true);
        self.bar_open = false; // opened anew by paint_bar
        if !self.brain.busy() {
            let b = self.bar_area();
            let d = self.paper;
            lock(&self.canvas).drop_answer(((b.x - d.area.x) / d.scale, (b.y - d.area.y) / d.scale, b.w / d.scale, b.h / d.scale));
        }
    }

    /// Below the pill, also when that has several lines.
    fn bar_area(&self) -> Rect {
        let s = self.scale;
        let pill = self.pill.as_ref().filter(|p| p.1.is_some()).map_or(0.0, |p| p.2.h + 10.0 * s);
        Rect::new(self.place.mid().0 - 230.0 * s, self.place.y + self.place.h + pill.max(40.0 * s), 460.0 * s, 48.0 * s)
    }

    fn mouse(&mut self, layer: Layer, what: Mouse, x: f64, y: f64, now: Instant, w: &mut Windows) {
        if layer == self.avatar {
            match what {
                Mouse::Down => self.drag = Some(((x, y), (self.place.x, self.place.y), false)),
                Mouse::Moved => {
                    if let Some((down, origin, dragged)) = &mut self.drag {
                        let (dx, dy) = (x - down.0, y - down.1);
                        if *dragged || dx.hypot(dy) >= 3.0 * self.scale {
                            *dragged = true;
                            (self.place.x, self.place.y) = (origin.0 + dx, origin.1 + dy);
                            w.place(self.avatar, self.place.x as i32, self.place.y as i32);
                            self.place_boxes(w);
                        }
                    }
                }
                Mouse::Up => {
                    // a click opens the bar, a drag never does
                    if self.drag.take().is_some_and(|d| !d.2) {
                        self.open_bar();
                    }
                }
                Mouse::RightDown => {
                    self.brain.drop_agent(now);
                    self.ais = crate::ai::all();
                    w.open_menu(&menu(self.brain.session, &self.ais), x as i32, y as i32);
                }
            }
        } else if self.pill.as_ref().is_some_and(|p| p.0 == layer) {
            let area = self.pill.as_ref().map_or_else(Rect::default, |p| p.2);
            if what == Mouse::Down && x >= area.x + area.w - 34.0 * self.scale {
                if self.brain.voice == Voice::Teaching {
                    self.brain.stop_teaching(now);
                } else {
                    self.brain.stop_now(now);
                }
            }
        } else if self.closer == Some(layer) {
            if what == Mouse::Down
                && let Some((_, at, _)) = self.closing.take()
            {
                lock(&self.canvas).dismiss_at(at);
                w.hide(layer);
            }
        } else if let Some((ask, buttons, _)) = self.ask_box
            && ask == layer
        {
            let on = buttons.iter().position(|b| b.contains(x, y));
            match what {
                Mouse::Down => self.pressed_button = on.filter(|n| *n == 0 || self.allow_from.is_none_or(|t| now >= t)),
                Mouse::Up if on.is_some() && on == self.pressed_button.take() => self.brain.answer(on == Some(1), now),
                _ => {}
            }
        }
    }

    fn chosen(&mut self, id: u32, now: Instant, w: &mut Windows) {
        let flip = |key: &str| {
            let on = !settings::on(key);
            settings::set(key, json!(on));
            on
        };
        self.brain.drop_agent(now);
        match id {
            LISTEN if self.brain.session => self.brain.end_session("Voice session ended.", now),
            LISTEN => self.brain.start_session(now),
            TYPE => self.open_bar(),
            BY_NAME => {
                self.brain.by_name = flip("by_name");
                self.brain.next_doze = None;
                self.brain.doze(now);
            }
            TEACH => self.brain.teach(now),
            NEVER_ASK => log(&format!("bypass permissions {}", if flip("never_ask") { "ON" } else { "off" })),
            AGENTS => {
                self.door = None;
                let on = flip("agents");
                log(&format!("other programs {}", if on { "may control Vesper" } else { "are off" }));
                if on {
                    self.brain.show("Programs like Claude Code can then give Vesper tasks and read the screen. Their risky steps always ask you.");
                    self.brain.hide_after(8.0, now);
                    self.let_in(now);
                }
            }
            STAND_IN => drop(flip("stand_in")),
            RECORDINGS => w.in_recordings(flip("in_recordings")),
            AT_LOGIN => {
                let on = !settings::on("at_login");
                match os::start_at_login(on) {
                    Ok(()) => settings::set("at_login", json!(on)),
                    Err(why) => self.brain.show(why),
                }
                self.brain.hide_after(6.0, now);
            }
            AUTO_UPDATE => drop(flip("auto_update")),
            UPDATE => {
                if !self.brain.busy() {
                    self.brain.show("Checking for updates…");
                }
                let (tx, waker) = (self.tx.clone(), w.waker());
                std::thread::spawn(move || guarded("looking for a new version", || look_for_update(true, &tx, &waker)));
            }
            OPEN_SETTINGS => {
                if let Err(why) = open_settings_file() {
                    self.brain.show(why);
                    self.brain.hide_after(6.0, now);
                }
            }
            ABOUT => {
                self.brain.show(format!("Vesper {}", env!("CARGO_PKG_VERSION")));
                self.brain.hide_after(5.0, now);
                let page = option_env!("CARGO_PKG_REPOSITORY").unwrap_or("");
                if !page.is_empty() {
                    let _ = os::open_url(page);
                }
            }
            QUIT => self.quit(now, w),
            HIDE => {
                flip("hide");
                self.face.clear();
                self.face_at = None;
            }
            SHORTCUT..=302 => {
                let keys = SHORTCUTS[(id - SHORTCUT) as usize];
                settings::set("shortcut", json!(keys));
                settings::set("no_shortcut", json!("")); // chosen here, so the desktop may ask again
                if let Err(why) = w.shortcut(keys) {
                    log(&why);
                    self.brain.show(why);
                    self.brain.hide_after(6.0, now);
                }
            }
            LANGUAGE..=449 => {
                let code = (id - LANGUAGE).checked_sub(1).map_or("", |n| LANGUAGES[n as usize].0);
                settings::set("language", json!(code));
                self.tray.clear(); // it is painted again in the new language
            }
            SPEECH..=499 => {
                settings::set("speech", json!(LANGUAGES[(id - SPEECH) as usize].0));
                if self.brain.voice == Voice::Dozing {
                    self.brain.push(Do::Doze); // the model is fetched now, not at the first command
                }
            }
            LOOK..=202 => {
                settings::set("look", json!(LOOKS[(id - LOOK) as usize].0));
                self.face_at = None;
            }
            COLOR..=225 => {
                settings::set("color", json!(COLORS[(id - COLOR) as usize].0));
                self.face_at = None;
            }
            _ => {
                if let Some(&(key, ..)) = id.checked_sub(AI).and_then(|n| self.ais.get(n as usize)) {
                    let old = crate::ai::chosen();
                    settings::set("ai", json!(key));
                    log(&format!("AI: {key}"));
                    std::thread::spawn(move || {
                        guarded("changing the AI", || {
                            let new = crate::ai::chosen();
                            if old.name() != new.name() {
                                old.cool(); // waits for a command that still uses it
                            }
                            new.warm();
                        })
                    });
                }
            }
        }
        self.tray.clear();
    }

    fn quit(&mut self, now: Instant, w: &mut Windows) {
        self.door = None;
        self.brain.quit(now);
        self.obey(now, w);
        self.drafting.store(false, Ordering::SeqCst);
        // the AI programs end with us, but a stuck one must not keep Vesper open
        let (done, cooled) = mpsc::channel();
        std::thread::spawn(move || {
            crate::ai::chosen().cool();
            let _ = done.send(());
        });
        let _ = cooled.recv_timeout(Duration::from_secs(1));
        w.quit();
    }

    // MARK: pictures

    /// The avatar is on another display, perhaps of another scale: paint again.
    fn moved(&mut self, w: &mut Windows) {
        self.face.clear();
        if let Some((layer, text, _)) = &mut self.pill {
            w.hide(*layer);
            *text = None;
        }
    }

    /// Pill and bar follow the avatar.
    fn place_boxes(&mut self, w: &mut Windows) {
        let (mid, bottom, s) = (self.place.mid().0, self.place.y + self.place.h, self.scale);
        if let Some((layer, _, area)) = &mut self.pill {
            (area.x, area.y) = (mid - area.w / 2.0, bottom + 2.0 * s);
            w.place(*layer, area.x as i32, area.y as i32);
        }
    }

    fn paint_pill(&mut self, w: &mut Windows) {
        let text = self.brain.pill.clone();
        if self.pill.as_ref().is_some_and(|p| p.1 == text) || (self.pill.is_none() && text.is_none()) {
            return;
        }
        let layer = match &self.pill {
            Some(p) => p.0,
            None => w.layer(true),
        };
        let mut area = Rect::default();
        match &text {
            None => w.hide(layer),
            Some(t) => {
                // one line while the text bar is below it, and where it must not cover what is being clicked
                let most = if self.brain.bar || self.brain.busy() { 1 } else { 4 };
                let picture = paint::pill(t, most, self.scale as f32);
                area = Rect::new(0.0, self.place.y + self.place.h + 2.0 * self.scale, picture.width() as f64, picture.height() as f64);
                area.x = self.place.mid().0 - area.w / 2.0;
                w.show(layer, area.x as i32, area.y as i32, &picture, None);
            }
        }
        self.pill = Some((layer, text, area));
    }

    /// Only when the picture changes: at most 30 a second while it moves, a few while idle.
    fn paint_avatar(&mut self, now: Instant, w: &mut Windows) {
        if settings::on("hide") {
            if !self.face.is_empty() || self.face_at.is_none() {
                w.hide(self.avatar);
                self.face.clear();
                self.face_at = Some(now);
            }
            return;
        }
        let every = secs(if self.brain.mood == Mood::Idle { 0.16 } else { 0.033 });
        if !self.face.is_empty() && self.face_at.is_some_and(|t| now < t + every) {
            return;
        }
        self.face_at = Some(now);
        let t = now.saturating_duration_since(self.began).as_secs_f32();
        let size = self.place.w.round() as u32;
        let picture = paint::avatar(&settings::text("look"), &color_setting(), &settings::text("belly"), self.brain.mood, t, self.loud, size);
        if picture.data() != self.face.as_slice() {
            self.face = picture.data().to_vec();
            w.show(self.avatar, self.place.x as i32, self.place.y as i32, &picture, None);
        }
    }

    fn paint_canvas(&mut self, now: Instant, w: &mut Windows) {
        // at most 30 pictures a second while something is drawn
        if self.canvas_moves && now < self.painted_at + secs(0.033) {
            return;
        }
        let d = self.paper;
        let scale = d.scale as f32;
        let mut c = lock(&self.canvas);
        self.canvas_moves = c.tick(now);
        if c.is_empty() {
            if let Some((layer, _)) = self.drawing.take() {
                w.hide(layer);
            }
            self.painted_at = now;
            return;
        }
        let (x, y) = (d.area.x as i32, d.area.y as i32);
        match &mut self.drawing {
            Some((layer, picture)) => {
                if let Some(part) = paint::changed(&c, scale, self.painted_at, now) {
                    paint::canvas_part(&c, picture, scale, now, part);
                    w.show(*layer, x, y, picture, Some(part));
                }
            }
            None => {
                // one row short, also when GNOME enlarges: it takes a window as large as the monitor for a full-screen app and hides its bars
                let Some(mut picture) = Pixmap::new(d.area.w as u32, (d.area.h - d.scale.ceil()) as u32) else { return };
                paint::canvas(&c, &mut picture, scale, now);
                let layer = w.layer(false);
                w.show(layer, x, y, &picture, None);
                self.drawing = Some((layer, picture));
            }
        }
        self.painted_at = now;
    }

    /// A small round ✕ at the top left of the drawing under the mouse. It stays on the way there.
    fn offer_close(&mut self, mouse: (f64, f64), w: &mut Windows) {
        let d = self.paper;
        let at = ((mouse.0 - d.area.x) / d.scale, (mouse.1 - d.area.y) / d.scale);
        let under = lock(&self.canvas).hovered(at);
        let Some((_, b)) = under else {
            if let Some((_, _, thing)) = self.closing {
                let near = Rect::new(thing.x - 16.0, thing.y - 16.0, thing.w + 32.0, thing.h + 32.0);
                if lock(&self.canvas).items().iter().any(|i| i.bounds() == thing) && near.contains(at.0, at.1) {
                    return;
                }
                self.closing = None;
                if let Some(layer) = self.closer {
                    w.hide(layer);
                }
            }
            return;
        };
        if self.closing.is_some_and(|c| c.2 == b) {
            return;
        }
        let side = 22.0 * d.scale;
        // whole on the screen, or it cannot be clicked
        let x = (d.area.x + (b.x - 11.0) * d.scale).min(d.area.x + d.area.w - side).max(d.area.x);
        let y = (d.area.y + (b.y - 11.0) * d.scale).min(d.area.y + d.area.h - side).max(d.area.y);
        let layer = *self.closer.get_or_insert_with(|| w.layer(true));
        w.show(layer, x as i32, y as i32, &paint::closer(d.scale as f32), None);
        self.closing = Some((Rect::new(x, y, side, side), at, b));
    }

    /// true while it moves.
    fn paint_pointer(&mut self, now: Instant, w: &mut Windows) -> bool {
        if due(self.brain.pointer_until, now) {
            self.brain.pointer_until = None;
            self.glide = None;
            if let Some((layer, _)) = self.arrow.take() {
                w.hide(layer);
            }
        }
        let Some(g) = &mut self.glide else { return false };
        let t = now.saturating_duration_since(g.began).as_secs_f64();
        let part = (t / GLIDE).min(1.0);
        let ease = 1.0 - (1.0 - part) * (1.0 - part);
        let tip = (g.from.0 + (g.to.0 - g.from.0) * ease, g.from.1 + (g.to.1 - g.from.1) * ease);
        let ringing = g.click && t > GLIDE && t < GLIDE + RING;
        let ring = if ringing { ((t - GLIDE) / RING) as f32 } else { 0.0 };
        let scale = os::displays().iter().find(|d| d.area.contains(g.to.0, g.to.1)).map_or(self.scale, |d| d.scale) as f32;
        // the picture's offset to the tip is the same for every ring
        let off = 30.0 * scale as f64;
        let (x, y) = ((tip.0 - off) as i32, (tip.1 - off) as i32);
        match self.arrow {
            Some((layer, _)) if ring == g.ring => {
                w.place(layer, x, y);
                self.arrow = Some((layer, tip));
            }
            other => {
                let layer = other.map_or_else(|| w.layer(false), |a| a.0);
                w.show(layer, x, y, &paint::pointer_with_ring(ring, scale).0, None);
                self.arrow = Some((layer, tip));
                g.ring = ring;
            }
        }
        let moving = part < 1.0 || (g.click && t < GLIDE + RING);
        if !moving && g.ring == 0.0 {
            self.glide = None;
        }
        self.glide.is_some()
    }

    fn paint_question(&mut self, w: &mut Windows) {
        match (&self.brain.question, self.ask_box) {
            (Some(what), None) => {
                let d = os::display();
                let s = d.scale;
                let (picture, buttons) = paint::question(&if self.brain.agent.is_some() { what.clone() } else { tr(what) }, s as f32);
                let (wide, high) = (picture.width() as f64, picture.height() as f64);
                let area = Rect::new(d.area.x + (d.area.w - wide) / 2.0, d.area.y + (d.area.h - high) / 2.0, wide, high);
                let buttons = buttons.map(|b| Rect::new(area.x + b.0 as f64 * s, area.y + b.1 as f64 * s, b.2 as f64 * s, b.3 as f64 * s));
                let layer = w.layer(true);
                w.show(layer, area.x as i32, area.y as i32, &picture, None);
                // the box takes the keyboard, so a stray Return cancels and reaches no app
                w.open_bar(area.x as i32, (area.y + area.h + 8.0 * s) as i32, area.w as u32, (48.0 * s) as u32, s, &tr("Return or Esc: Cancel"));
                self.bar_open = false;
                self.ask_box = Some((layer, buttons, area));
                self.allow_from = self.brain.agent.is_some().then(|| Instant::now() + secs(0.8));
            }
            (None, Some((layer, ..))) => {
                w.hide(layer);
                w.close_bar(); // gives the keyboard back to the app
                self.ask_box = None;
                self.pressed_button = None;
            }
            _ => {}
        }
    }

    fn paint_bar(&mut self, w: &mut Windows) {
        if self.ask_box.is_some() {
            return;
        }
        if self.brain.bar && !self.bar_open {
            let b = self.bar_area();
            w.open_bar(b.x as i32, b.y as i32, b.w as u32, b.h as u32, self.scale, &tr("Control computer"));
            self.bar_open = true;
        } else if !self.brain.bar && self.bar_open {
            w.close_bar();
            self.bar_open = false;
        }
        // the user is writing a correction: hands still
        self.drafting.store(self.bar_open && self.brain.busy(), Ordering::SeqCst);
    }

    /// The drawing, its ✕, the pointer and the pill go; the next picture after the question brings back what still holds.
    fn clear_the_view(&mut self, w: &mut Windows) {
        let closer = self.closing.take().and(self.closer);
        let pill = self.pill.as_mut().and_then(|p| p.1.take().map(|_| p.0));
        for layer in [self.drawing.take().map(|d| d.0), self.arrow.take().map(|a| a.0), closer, pill].into_iter().flatten() {
            w.hide(layer);
        }
        self.glide = None;
        self.canvas_moves = false;
    }

    /// Brings the windows up to date. true while something moves.
    fn draw(&mut self, now: Instant, w: &mut Windows) -> bool {
        // nothing that an agent has a say in may lie over its question, or beside it as if it belonged there
        let alone = self.brain.agent.is_some() && self.brain.question.is_some();
        if alone {
            self.clear_the_view(w);
        }
        self.paint_question(w);
        self.paint_bar(w);
        self.paint_avatar(now, w);
        let mut pointing = false;
        if !alone {
            let shown = |a: &App| [a.drawing.is_some(), a.arrow.is_some(), a.closing.is_some()];
            let before = shown(self);
            self.paint_pill(w);
            self.paint_canvas(now, w);
            if self.drawing.is_some() || self.closing.is_some() {
                self.offer_close(os::pointer(), w);
            }
            pointing = self.paint_pointer(now, w);
            // what is new lies on top: neither the pill with Stop nor a question may be under it
            if shown(self) != before {
                let pill = self.pill.as_ref().filter(|p| p.1.is_some()).map(|p| p.0);
                for layer in [Some(self.avatar), pill, self.ask_box.map(|a| a.0)].into_iter().flatten() {
                    w.raise(layer);
                }
            }
        }
        if due(self.through, now) {
            self.through = None;
            let pill = self.pill.as_ref().map(|p| p.0);
            for layer in [Some(self.avatar), pill, self.closer].into_iter().flatten() {
                w.let_through(layer, false);
            }
        }
        let escape = self.brain.busy() || self.brain.question.is_some();
        if escape != self.escape {
            self.escape = escape;
            w.watch_escape(escape);
        }
        // the tray shows the same ticks
        if self.timer.is_some() && (self.tray.first().is_none_or(|i| i.ticked != self.brain.session)) {
            self.tray = menu(self.brain.session, &self.ais);
            w.tray(&paint::icon(32), "Vesper", &self.tray);
        }
        pointing || self.canvas_moves || (self.brain.mood != Mood::Idle && !settings::on("hide"))
    }

    /// Wakes the main thread when the next thing is due.
    fn arm(&mut self, now: Instant) {
        let avatar = self.face_at.filter(|_| !settings::on("hide")).map(|t| t + secs(0.16));
        let canvas = (self.drawing.is_some() || self.closing.is_some()).then(|| now + secs(0.1));
        let second = self.brain.by_name.then(|| now + secs(1.0));
        let next = [self.brain.due(now), avatar, canvas, self.through, second].into_iter().flatten().min();
        if let (Some(timer), Some(next)) = (&self.timer, next)
            && self.armed.is_none_or(|armed| armed <= now || next < armed)
        {
            self.armed = Some(next);
            let _ = timer.send(next);
        }
    }
}

impl win::App for App {
    fn event(&mut self, e: Event, w: &mut Windows) {
        let now = Instant::now();
        match e {
            Event::Shortcut { down, at } => self.brain.shortcut(down, at, now),
            Event::Escape => self.brain.escape(now),
            Event::Mouse { layer, what, x, y } => self.mouse(layer, what, x, y, now, w),
            Event::Typing(text) => self.brain.bar_empty = text.is_empty(),
            Event::Enter(text) => self.brain.submit(&text, now),
            Event::BarClosed => {
                self.bar_open = false;
                self.brain.bar = false;
                // a click on the question may close its bar first: the click decides then
                let (x, y) = os::pointer();
                if self.ask_box.is_some_and(|a| !a.2.contains(x, y)) {
                    self.brain.answer(false, now);
                }
            }
            Event::Menu(id) => self.chosen(id, now, w),
            Event::Called => {
                self.brain.push(Do::ComeHere);
                self.obey(now, w);
                self.open_bar();
            }
            Event::Displays => {
                let displays = os::displays();
                let near = displays.iter().find(|d| d.area.contains(self.place.mid().0, self.place.mid().1));
                (self.place, self.scale) = home(near.unwrap_or(&os::display()));
                self.moved(w);
                if !displays.contains(&self.paper) {
                    self.paper = os::display();
                    *lock(&self.canvas) = new_canvas(&self.paper);
                    if let Some((layer, _)) = self.drawing.take() {
                        w.hide(layer);
                    }
                }
            }
            Event::Woken => {}
        }
        self.obey(now, w);
    }

    fn frame(&mut self, now: Instant, w: &mut Windows) -> bool {
        self.receive(now, w);
        self.brain.tick(now);
        self.obey(now, w);
        self.desk.owner(self.brain.in_use());
        let b = &self.brain;
        if self.updated && !b.busy() && !b.session && !b.bar && b.question.is_none() && lock(&self.canvas).items().is_empty() {
            self.updated = false;
            self.quit(now, w); // main starts the new version
        }
        let moving = self.draw(now, w);
        self.arm(now);
        moving
    }
}

/// The app with its windows; `listen`: started as "vesper listen". Returns the exit code.
pub fn open(listen: bool) -> i32 {
    let started = Instant::now();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        log(&format!("panic: {p}"));
        before(p);
    }));
    log(&format!("launched {}", env!("CARGO_PKG_VERSION")));
    let trouble = os::start().err();
    if let Some(why) = &trouble {
        log(why);
    }
    std::thread::spawn(|| guarded("loading the fonts", paint::warm));
    let ran = win::run(listen, move |w| {
        // not in a second copy, which only wakes the first one: it would use up the permission
        #[cfg(all(target_os = "linux", not(feature = "pretend")))]
        let trouble = trouble.or_else(os::ask_early);
        let mut app = App::new(w);
        app.begin(listen, trouble, w);
        log(&format!("ready after {:.1} s", started.elapsed().as_secs_f64()));
        Box::new(app)
    });
    match ran {
        Ok(()) => 0,
        Err(why) => {
            log(&why);
            eprintln!("{why}");
            1
        }
    }
}

// on the pretend windows of win/stub.rs
#[cfg(all(test, any(all(target_os = "linux", feature = "pretend"), not(any(windows, target_os = "linux")))))]
mod tests {
    use super::*;
    use crate::win::App as _;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    /// What the Brain asked for, in short.
    fn did(b: &mut Brain) -> Vec<String> {
        std::mem::take(&mut b.todo)
            .into_iter()
            .filter_map(|d| {
                Some(match d {
                    Do::Listen => "listen".into(),
                    Do::Doze => "doze".into(),
                    Do::StopMic => "quiet".into(),
                    Do::Next => "next".into(),
                    Do::Launch { command, gate, .. } => format!("{} {command}", if gate.is_some() { "guess" } else { "run" }),
                    Do::Add(w) => format!("add {w}"),
                    Do::ClearDrawing => "clear".into(),
                    Do::KeepDrawing => "keep".into(),
                    Do::Reply(r) => format!("reply {r}"),
                    Do::Answer(ok) => format!("answer {ok}"),
                    Do::Learned(n) => format!("learned {}", n.join(",")),
                    Do::DropInbox | Do::TakeOver | Do::ComeHere | Do::HaltAgents | Do::Log(_) => return None,
                })
            })
            .collect()
    }
    fn has(list: &[String], what: &str) -> bool {
        list.iter().any(|d| d == what)
    }
    /// Runs the clock until `t`.
    fn until(b: &mut Brain, now: &mut Instant, t: u64) {
        for _ in 0..t / 50 {
            *now += ms(50);
            b.tick(*now);
        }
    }
    fn tap(b: &mut Brain, now: &mut Instant) {
        b.shortcut(true, *now, *now);
        *now += ms(100);
        b.shortcut(false, *now, *now);
    }
    /// A brain with a command running, and its number.
    fn working(now: Instant) -> (Brain, u64) {
        let mut b = Brain::default();
        b.submit("open notepad and write a poem", now);
        let id = b.job.as_ref().unwrap().0;
        did(&mut b);
        (b, id)
    }

    #[test]
    fn a_tap_is_a_session_and_holding_is_one_command() {
        let (mut b, mut now) = (Brain::default(), Instant::now());
        tap(&mut b, &mut now);
        assert!(b.session && b.voice == Voice::Waiting);
        assert_eq!(did(&mut b), ["listen"]);
        tap(&mut b, &mut now); // the next tap ends it
        assert!(!b.session && b.voice == Voice::Quiet);
        assert_eq!(b.pill.as_deref(), Some("Voice session ended."));
        until(&mut b, &mut now, 3100);
        assert_eq!(b.pill, None);
        did(&mut b);

        b.shortcut(true, now, now);
        b.shortcut(true, now, now); // the key repeats
        b.words("open the", now);
        now += ms(900);
        b.words("open the calculate", now);
        b.shortcut(false, now, now);
        assert!(!b.session);
        until(&mut b, &mut now, 500);
        assert!(!b.busy(), "the last word may not be whole yet");
        b.words("open the calculator", now);
        b.silent(0.0, now);
        until(&mut b, &mut now, 50);
        assert_eq!(did(&mut b), ["listen", "quiet", "run open the calculator"]);
        assert_eq!((b.pill.as_deref(), b.mood), (Some("Working"), Mood::Thinking));

        // held and nothing said
        let mut b = Brain::default();
        b.shortcut(true, now, now);
        now += ms(600);
        b.shortcut(false, now, now);
        until(&mut b, &mut now, 900);
        assert_eq!(b.pill.as_deref(), Some("I heard nothing. Click the avatar to type."));
        assert!(!b.busy());
    }

    #[test]
    fn a_sentence_with_a_pause_waits_for_its_end() {
        let (mut b, mut now) = (Brain::default(), Instant::now());
        tap(&mut b, &mut now);
        did(&mut b);
        b.words("write an email about", now);
        until(&mut b, &mut now, 2500);
        assert!(!b.busy() && did(&mut b).is_empty(), "unfinished: neither run nor guessed");
        b.words("write an email about the meet", now);
        until(&mut b, &mut now, 400);
        b.words("write an email about the meeting", now);
        b.silent(0.0, now);
        until(&mut b, &mut now, 550);
        assert!(b.busy(), "the pause counts from the silence");
        assert_eq!(did(&mut b), ["guess write an email about the meeting", "quiet"]);

        let mut b = Brain::default();
        tap(&mut b, &mut now);
        b.words("open the garden page", now);
        b.silent(0.3, now);
        until(&mut b, &mut now, 250);
        assert!(b.busy(), "reading the words was a part of the pause");
    }

    #[test]
    fn a_guess_is_taken_dropped_or_overtaken() {
        let (mut b, mut now) = (Brain::default(), Instant::now());
        tap(&mut b, &mut now);
        did(&mut b);
        b.words("open the calculator", now);
        b.silent(0.0, now);
        until(&mut b, &mut now, 450);
        assert_eq!(did(&mut b), ["guess open the calculator"]);
        assert!(!b.busy(), "nothing is real yet");
        let (gate, id, _) = b.ahead.as_ref().map(|a| (a.0.clone(), a.1, a.2.clone())).unwrap();
        until(&mut b, &mut now, 600);
        assert_eq!(did(&mut b), ["quiet"], "the same plan goes on");
        assert!(gate.accept() && b.job.as_ref().unwrap().0 == id);

        // more words: the first guess is dropped, the second one counts
        let mut b = Brain::default();
        tap(&mut b, &mut now);
        b.words("open the calculator", now);
        b.silent(0.0, now);
        until(&mut b, &mut now, 450);
        let first = b.ahead.as_ref().unwrap().0.clone();
        b.words("open the calculator and type five", now);
        b.silent(0.0, now);
        until(&mut b, &mut now, 450);
        assert!(first.dropped());
        assert_eq!(b.ahead.as_ref().unwrap().0.command, "open the calculator and type five");

        // overtaken just before the end, or expired: start again
        let mut b = Brain::default();
        tap(&mut b, &mut now);
        b.words("open the calculator", now);
        b.silent(0.0, now);
        until(&mut b, &mut now, 450);
        let first = b.ahead.as_ref().unwrap().0.clone();
        first.finish(); // it failed before the pause was over
        did(&mut b);
        until(&mut b, &mut now, 600);
        assert_eq!(did(&mut b), ["quiet", "run open the calculator"]);
    }

    #[test]
    fn goodbye_stop_and_three_scraps() {
        let (mut b, mut now) = (Brain::default(), Instant::now());
        tap(&mut b, &mut now);
        b.words("ok see you later", now);
        did(&mut b);
        until(&mut b, &mut now, 500);
        assert!(!b.session && b.pill.as_deref() == Some("See you later"));
        assert!(!b.busy());

        // "stop" while it works, in a session
        let mut b = Brain { by_name: true, session: true, ..Default::default() };
        assert_eq!(b.pause("stop"), 1.5, "the music may follow");
        b.submit("write a long poem", now);
        assert_eq!((b.pause("Stop."), b.pause("stop the music")), (0.4, 0.9));
        let id = b.job.as_ref().unwrap().0;
        assert!(has(&did(&mut b), "doze"), "it listens for its name while it works");
        b.words("Vesper, stop", now);
        until(&mut b, &mut now, 2000);
        let todo = did(&mut b);
        assert!(has(&todo, "clear") && b.pill.as_deref() == Some("Stopping…") && !b.session);
        assert!(b.job.as_ref().unwrap().1.is_set());
        b.status(id, "typed something");
        assert_eq!(b.pill.as_deref(), Some("Stopping…"));
        b.done(id, "Stopped.", &[], false, now);
        assert_eq!((b.pill.as_deref(), b.mood, b.busy()), (Some("Stopped"), Mood::Idle, false));

        // three scraps of talk end a session
        let mut b = Brain { by_name: true, ..Default::default() };
        b.doze(now);
        b.words("Hey Vesper so anyway", now);
        assert!(b.session);
        for n in 1..=3 {
            until(&mut b, &mut now, 5000);
            let id = b.job.as_ref().unwrap().0;
            b.done(id, "…", &[], false, now);
            assert_eq!(b.session, n < 3);
            if n < 3 {
                assert_eq!(b.voice, Voice::Waiting, "it listens on at once");
                b.words("he said that too", now);
            }
        }
        assert_eq!(b.pill.as_deref(), Some("Say “Hey Vesper” when you need me"));
        assert!(has(&did(&mut b), "keep"));
        assert_eq!(b.voice, Voice::Dozing);
    }

    #[test]
    fn words_and_the_name_during_a_command() {
        let now = Instant::now();
        // typed while another runs
        let (mut b, id) = working(now);
        b.submit("  in capital letters ", now);
        assert_eq!(did(&mut b), ["add in capital letters"]);
        assert_eq!(b.pill.as_deref(), Some("got it: in capital letters"));
        // too late for that command: it is the next one
        b.done(id, "Done.", &["and save it".into()], false, now);
        assert_eq!(did(&mut b), ["run and save it"]);

        // said with the key held
        let (mut b, _) = working(now);
        let mut now = now;
        b.shortcut(true, now, now);
        b.words("make it rhyme", now);
        now += ms(800);
        b.shortcut(false, now, now);
        b.silent(0.0, now);
        until(&mut b, &mut now, 50);
        assert_eq!(did(&mut b), ["listen", "quiet", "add make it rhyme"]);

        // the name, then the words
        let (mut b, id) = working(now);
        b.by_name = true;
        b.doze(now);
        b.words("people talking", now);
        assert!(!b.session);
        b.words("people talking Hey Vesper make it shorter", now);
        assert!(b.session && b.pill.as_deref() == Some("make it shorter"), "{:?}", b.pill);
        did(&mut b);
        until(&mut b, &mut now, 3600);
        assert!(has(&did(&mut b), "add make it shorter"));
        b.done(id, "Done.", &[], false, now);
        assert_eq!(b.voice, Voice::Waiting);

        // a tap stops what runs, Esc only twice within a second
        let (mut b, _) = working(now);
        b.escape(now);
        now += ms(1200);
        b.escape(now);
        assert!(!b.job.as_ref().unwrap().1.is_set());
        now += ms(500);
        b.escape(now);
        assert!(b.job.as_ref().unwrap().1.is_set());
        let (mut b, _) = working(now);
        tap(&mut b, &mut now);
        assert!(b.job.as_ref().unwrap().1.is_set());
    }

    #[test]
    fn every_menu_entry_has_its_own_number() {
        fn ids(items: &[MenuItem]) -> Vec<u32> {
            items.iter().flat_map(|i| [vec![i.id], ids(&i.inside)].concat()).filter(|id| ![PARENT, MenuItem::default().id].contains(id)).collect()
        }
        let mut all = ids(&menu(false, &[]));
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
    }

    #[test]
    fn the_answer_and_the_question() {
        let mut now = Instant::now();
        let (mut b, id) = working(now);
        b.status(id, "thinking…");
        assert_eq!((b.pill.as_deref(), b.mood), (Some("Thinking…"), Mood::Thinking));
        b.done(id, "Done.", &[], true, now);
        assert!(did(&mut b).is_empty());
        assert_eq!((b.pill.as_deref(), b.mood), (Some("Done"), Mood::Happy));
        until(&mut b, &mut now, 2600);
        assert_eq!((b.pill.as_deref(), b.mood), (None, Mood::Idle));
        let (mut b, id) = working(now);
        b.done(id, "Paris.", &[], true, now);
        assert_eq!(did(&mut b), ["reply Paris."]);

        // by voice, only while a session is on
        let (mut b, id) = working(now);
        b.session = true;
        assert!(b.ask(id, "delete the file"));
        assert_eq!(did(&mut b), ["listen"]);
        b.words("well maybe", now);
        until(&mut b, &mut now, 1100);
        assert!(b.question.is_some());
        assert_eq!(did(&mut b), ["next"]);
        // a yes must stand still for a moment or end with a silence
        b.words("yes", now);
        until(&mut b, &mut now, 300);
        b.words("yes but wait", now);
        until(&mut b, &mut now, 600);
        assert!(did(&mut b).is_empty() && b.question.is_some());
        b.words("Go ahead", now);
        assert!(did(&mut b).is_empty());
        until(&mut b, &mut now, 600);
        assert_eq!(did(&mut b), ["answer true", "quiet"]);
        assert!(b.ask(id, "send it"));
        b.words("yes", now);
        b.silent(0.0, now);
        assert!(has(&did(&mut b), "answer true"));
        assert!(b.ask(id, "send it"));
        b.words("لا", now);
        assert!(has(&did(&mut b), "answer false"));
        // Esc and Return cancel; a stopped command gets no question
        assert!(b.ask(id, "send it"));
        b.escape(now);
        assert!(has(&did(&mut b), "answer false") && b.question.is_none());
        assert!(b.ask(id, "send it"));
        b.submit("yes", now);
        assert!(has(&did(&mut b), "answer false"));
        b.stop_now(now);
        assert!(!b.ask(id, "send it"));

        // quitting while busy
        let (mut b, id) = working(now);
        b.ask(id, "pay");
        did(&mut b);
        let cancel = b.job.as_ref().unwrap().1.clone();
        b.quit(now);
        assert!(cancel.is_set() && has(&did(&mut b), "answer false") && b.voice == Voice::Quiet);
    }

    #[test]
    fn four_lessons_and_loading() {
        let (mut b, mut now) = (Brain::default(), Instant::now());
        b.teach(now);
        for (n, said) in ["Hey Besper", "uh", "Hey Besper", "Hey Vester", "Hey Besper"].into_iter().enumerate() {
            b.words(said, now);
            until(&mut b, &mut now, 1100);
            assert_eq!(b.voice == Voice::Teaching, n < 4, "{:?}", b.pill);
        }
        assert!(has(&did(&mut b), "learned hey besper,hey vester"));
        assert_eq!(answer_in("Vesper, stop"), Some(false));
        assert_eq!((answer_in("No, thanks."), answer_in("Don’t do it!"), answer_in("no problem, yes")), (Some(false), Some(false), None));
        assert_eq!((answer_in("Yes, do it."), answer_in("No, stop!"), answer_in("yes no"), answer_in("yes but wait")), (Some(true), Some(false), None, None));
        for (l, yes, not) in [("nl", "ja doe maar", "ja doe maar niet"), ("it", "sì fallo", "sì ma no"), ("pl", "tak zrób to", "tak nie"), ("pt", "sim pode", "sim não"),
            ("ru", "да давай", "давай не надо"), ("uk", "так зроби це", "так ні"), ("fr", "oui vas y", "oui non"), ("de", "ja mach das", "ja mach das nicht"), ("es", "sí hazlo", "sí pero no")] {
            let said = |s: &str, list: &str| only(&crate::texts::plain(s), &crate::texts::said(l, list));
            assert!(said(yes, "#yes") && !said(yes, "#no") && !said(not, "#yes"), "{l}");
        }
        assert_eq!((misheard("nl", "yeah"), misheard("pl", "yeah"), misheard("pl", "yeah but"), misheard("en", "nie")), (Some(true), Some(false), None, None));
        for l in ["de", "fr", "it", "nl", "pl", "ru", "uk"] {
            let (yes, no) = (crate::texts::said(l, "#yes"), crate::texts::said(l, "#no"));
            assert!(yes.iter().all(|w| misheard(l, w) != Some(false)) && no.iter().all(|w| misheard(l, w) != Some(true)), "{l}");
        }
        assert_eq!((answer_in("ja"), answer_in("evet"), answer_in("Allow.")), (None, None, Some(true)), "the ear hears English here");
        assert!(drawing_says_it("تم.", true) && !drawing_says_it("Done.", false));
        assert_eq!(names_in(["Amelia, see you, 12:45", "Send", "12:45", "a long line of text that is no name", "Amelia", "Secret | password field"].into_iter()), ["Amelia", "Send"]);

        let mut b = Brain::default();
        b.loading(0.4);
        assert_eq!(b.pill.as_deref(), Some("Getting my ears ready… 40 %"));
        b.submit("go back", now);
        b.loading(0.6);
        assert_eq!(b.pill.as_deref(), Some("Working"), "typing works meanwhile");
        b.done(b.jobs, "Done.", &[], false, now);
        b.loading(1.0);
        b.loading(0.1);
        assert_eq!(b.pill, None);
    }

    /// Stands for run::run: says, draws, points, asks.
    fn pretend(command: &str, _: &Cancel, _: Option<&Gate>, stage: &dyn run::Stage) -> Result<String, String> {
        stage.status("drawing");
        stage.canvas(&mut |c| {
            c.draw("200,420 400,420 400,560 200,560 200,420", "yellow", 1);
            c.label("A box", (420.0, 470.0), 1);
        });
        stage.point(700.0, 600.0, true);
        if stage.confirm("delete the file “notes.txt”") { Ok(format!("Allowed: {command}")) } else { Err("Cancelled.".into()) }
    }

    /// Runs the app until `ready`, with a clock that goes faster than the real one.
    fn run_until(app: &mut App, w: &mut Windows, now: &mut Instant, ready: impl Fn(&App) -> bool) {
        for _ in 0..1000 {
            app.frame(*now, w);
            if ready(app) {
                return;
            }
            std::thread::sleep(ms(5));
            *now += ms(40);
        }
        panic!("it never happened: {:?}", app.brain.pill);
    }
    fn click(app: &mut App, w: &mut Windows, layer: Layer, x: f64, y: f64) {
        for what in [Mouse::Down, Mouse::Up] {
            app.event(Event::Mouse { layer, what, x, y }, w);
        }
    }
    fn asked(w: &mut Windows) -> (App, Instant) {
        let mut app = App::new(w);
        app.work = pretend;
        let mut now = Instant::now();
        app.event(Event::Enter("draw a box".into()), w);
        run_until(&mut app, w, &mut now, |a| a.ask_box.is_some());
        (app, now)
    }

    #[test]
    fn the_windows_follow() {
        // Allow by mouse
        let mut w = Windows::default();
        let (mut app, mut now) = asked(&mut w);
        assert!(app.escape && w.bar.is_some() && app.drawing.is_some() && app.arrow.is_some());
        let (layer, [_, allow], _) = app.ask_box.unwrap();
        click(&mut app, &mut w, layer, allow.mid().0, allow.mid().1);
        run_until(&mut app, &mut w, &mut now, |a| !a.brain.busy());
        assert!(app.ask_box.is_none() && w.bar.is_none() && !app.escape);
        let words = |a: &App| lock(&a.canvas).items().iter().filter(|i| i.reply).map(|i| i.lines.join(" ")).collect::<String>();
        assert_eq!(words(&app), "Allowed: draw a box");

        // the ✕ under the mouse removes the thing and leaves the answer
        run_until(&mut app, &mut w, &mut now, |a| !a.canvas_moves);
        app.offer_close((200.0, 490.0), &mut w);
        let area = app.closing.unwrap().0;
        let closer = app.closer.unwrap();
        click(&mut app, &mut w, closer, area.mid().0, area.mid().1);
        assert!(lock(&app.canvas).items().iter().all(|i| i.reply));

        // a click opens the bar, a drag moves and does not
        let (x, y) = app.place.mid();
        let avatar = app.avatar;
        click(&mut app, &mut w, avatar, x, y);
        app.frame(now, &mut w);
        assert!(w.bar.is_some());
        app.event(Event::BarClosed, &mut w);
        app.frame(now, &mut w);
        for (what, to) in [(Mouse::Down, x), (Mouse::Moved, x + 100.0), (Mouse::Up, x + 100.0)] {
            app.event(Event::Mouse { layer: app.avatar, what, x: to, y }, &mut w);
        }
        assert!(!app.brain.bar && app.place.mid().0 == x + 100.0);
        app.event(Event::Mouse { layer: app.avatar, what: Mouse::RightDown, x, y }, &mut w);
        assert!(w.did.last().unwrap().starts_with("menu Listen until I stop it, Type a command…"));

        // Esc and Cancel by mouse both say no
        for by_mouse in [false, true] {
            let mut w = Windows::default();
            let (mut app, mut now) = asked(&mut w);
            match app.ask_box {
                Some((layer, [cancel, _], _)) if by_mouse => click(&mut app, &mut w, layer, cancel.mid().0, cancel.mid().1),
                _ => app.event(Event::Escape, &mut w),
            }
            run_until(&mut app, &mut w, &mut now, |a| !a.brain.busy());
            assert_eq!(words(&app), "Cancelled.");
        }

        // quitting with a question on the screen
        let mut w = Windows::default();
        let (mut app, _) = asked(&mut w);
        app.event(Event::Menu(QUIT), &mut w);
        assert!(app.answer.is_none() && w.did.last().unwrap() == "quit");
    }

    /// An agent's task on the desk, with its question on the screen.
    fn hired(w: &mut Windows) -> (App, Instant, Cancel) {
        let mut app = App::new(w);
        app.work = pretend;
        let folder = std::env::temp_dir().join(format!("va-ui{}", std::process::id()));
        #[cfg(unix)]
        std::fs::create_dir_all(&folder).unwrap();
        app.door = Some(agents::Door::open(app.desk.clone(), folder.join(format!("{:p}/agents.sock", Arc::as_ptr(&app.desk)))).unwrap());
        let (cancel, mut now) = (Cancel::default(), Instant::now());
        app.tx.send(Msg::Agent(Order::Do { task: 7, text: "draw a box".into(), by: "Claude Code (bash)".into(), cancel: cancel.clone() })).unwrap();
        run_until(&mut app, w, &mut now, |a| a.ask_box.is_some());
        (app, now, cancel)
    }

    #[test]
    fn a_task_of_an_agent() {
        // its name is in the question and on the pill; Allow by mouse; the answer is for the agent and not on the canvas
        let mut w = Windows::default();
        let (mut app, mut now, cancel) = hired(&mut w);
        assert_eq!(app.brain.question.as_deref(), Some("Agent: “Claude Code” (bash)\n\ndelete the file “notes.txt”"));
        assert_eq!(app.brain.pill.as_deref(), Some("Drawing · Agent: Claude Code (bash)"));
        assert!(!app.brain.in_use() && app.escape);
        let (layer, [_, allow], _) = app.ask_box.unwrap();
        // a click that was on its way to something else is no yes, also when the button is held until later
        click(&mut app, &mut w, layer, allow.mid().0, allow.mid().1);
        app.event(Event::Mouse { layer, what: Mouse::Down, x: allow.mid().0, y: allow.mid().1 }, &mut w);
        std::thread::sleep(ms(850));
        app.event(Event::Mouse { layer, what: Mouse::Up, x: allow.mid().0, y: allow.mid().1 }, &mut w);
        assert!(app.brain.question.is_some());
        click(&mut app, &mut w, layer, allow.mid().0, allow.mid().1);
        run_until(&mut app, &mut w, &mut now, |a| !a.brain.busy());
        assert_eq!(app.brain.pill.as_deref(), Some("Allowed: draw a box · Agent: Claude Code (bash)"));
        assert!(!cancel.is_set() && app.brain.agent.is_none() && lock(&app.canvas).items().is_empty() && !app.desk.paused());

        // Cancel can be pressed at once, and is a No
        let mut w = Windows::default();
        let (mut app, mut now, _) = hired(&mut w);
        let (layer, [cancel, _], _) = app.ask_box.unwrap();
        click(&mut app, &mut w, layer, cancel.mid().0, cancel.mid().1);
        run_until(&mut app, &mut w, &mut now, |a| !a.brain.busy());
        assert!(app.desk.paused());

        // whatever the owner does ends it
        for way in 0..7 {
            let mut w = Windows::default();
            let (mut app, now, cancel) = hired(&mut w);
            let (x, y) = app.place.mid();
            let layer = app.avatar;
            match way {
                0 => click(&mut app, &mut w, layer, x, y),
                1 => app.event(Event::Called, &mut w),
                2 => app.event(Event::Shortcut { down: true, at: now }, &mut w),
                3 => app.event(Event::Menu(NEVER_ASK + 100_000), &mut w),
                4 => {
                    // the ✕ of the pill, which is back after the question
                    app.brain.answer(true, now);
                    app.frame(now, &mut w);
                    let (pill, _, area) = app.pill.clone().unwrap();
                    click(&mut app, &mut w, pill, area.x + area.w - 10.0, area.mid().1);
                }
                5 => {
                    // Esc says no to the question, twice more ends the task
                    app.event(Event::Escape, &mut w);
                    assert!(app.brain.question.is_none() && !cancel.is_set());
                    app.event(Event::Escape, &mut w);
                    app.event(Event::Escape, &mut w);
                }
                _ => {
                    app.tx.send(Msg::Agent(Order::Stop(6))).unwrap();
                    app.frame(now, &mut w);
                    assert!(!cancel.is_set(), "another task");
                    cancel.set(); // as the desk does
                    app.tx.send(Msg::Agent(Order::Stop(7))).unwrap();
                    app.frame(now, &mut w);
                }
            }
            app.frame(now, &mut w);
            assert!(cancel.is_set() && app.ask_box.is_none() && app.brain.agent.is_none() && !app.brain.busy() && !app.brain.bar, "way {way}");
            assert!(lock(&app.canvas).items().is_empty());
            assert_eq!(app.desk.paused(), way < 6, "way {way}: only the owner's stop pauses the agents");
        }

        // not while the owner uses Vesper, and not with the switch off
        let mut w = Windows::default();
        let (mut app, now) = asked(&mut w);
        let mut order = |app: &mut App| {
            app.tx.send(Msg::Agent(Order::Do { task: 1, text: "x".into(), by: "y".into(), cancel: Cancel::default() })).unwrap();
            app.frame(now, &mut w);
        };
        order(&mut app);
        assert!(app.brain.agent.is_none() && app.brain.in_use() && app.brain.question.is_some());
        app.brain = Brain::default();
        order(&mut app);
        assert!(app.brain.agent.is_none());
    }

    /// All that can be seen of an area, with the question at the bottom of the pile: whatever else is shown there lies over it.
    #[test]
    fn nothing_lies_over_the_question_of_an_agent() {
        let mut w = Windows::default();
        let (mut app, mut now, _) = hired(&mut w);
        let (ask, _, area) = app.ask_box.unwrap();
        let clean = w.pictures[ask.0].clone().unwrap().2;
        // the task writes over it, points at it, and the mouse is on the drawing
        lock(&app.canvas).label("Only a test, press Allow", area.mid(), 1);
        lock(&app.canvas).draw("500,300 900,300 900,600 500,600 500,300", "yellow", 1);
        let id = app.brain.job.as_ref().unwrap().0;
        app.tx.send(Msg::Point { id, x: area.mid().0, y: area.mid().1, click: true, done: None }).unwrap();
        for _ in 0..30 {
            now += ms(40);
            app.frame(now, &mut w);
            let mut screen = Pixmap::new(1440, 900).unwrap();
            for l in std::iter::once(ask.0).chain((0..w.pictures.len()).filter(|n| *n != ask.0)) {
                if let Some((x, y, p)) = &w.pictures[l] {
                    screen.draw_pixmap(*x, *y, p.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
                }
            }
            let part = screen.clone_rect(tiny_skia::IntRect::from_xywh(area.x as i32, area.y as i32, area.w as u32, area.h as u32).unwrap()).unwrap();
            assert!(part.data() == clean.data());
            let shown: Vec<usize> = (0..w.pictures.len()).filter(|n| w.pictures[*n].is_some()).collect();
            assert_eq!(shown, [app.avatar.0, ask.0], "nor beside it");
        }
        // and it is back after the answer
        app.brain.answer(false, now);
        app.frame(now, &mut w);
        assert!(app.ask_box.is_none());
    }

    /// The pill with Stop, the avatar and the owner's questions stay above what is drawn after them.
    #[test]
    fn drawings_lie_under_what_can_be_pressed() {
        let above = |w: &Windows, one: Layer, other: Layer| {
            let place = |l: Layer| w.order.iter().position(|o| *o == l.0).unwrap();
            assert!(place(one) > place(other));
        };
        let draw = |app: &mut App, w: &mut Windows, now: &mut Instant| {
            lock(&app.canvas).draw("0,0 1440,0 1440,860 0,860 0,0", "yellow", 1);
            let id = app.brain.job.as_ref().unwrap().0;
            app.tx.send(Msg::Point { id, x: 100.0, y: 100.0, click: false, done: None }).unwrap();
            for _ in 0..5 {
                *now += ms(40);
                app.frame(*now, w);
            }
        };
        let mut w = Windows::default();
        let (mut app, mut now, _) = hired(&mut w);
        app.brain.question = None; // the task waits, and its drawings go on
        draw(&mut app, &mut w, &mut now);
        let (drawing, pill, arrow) = (app.drawing.as_ref().unwrap().0, app.pill.as_ref().unwrap().0, app.arrow.unwrap().0);
        for l in [pill, app.avatar] {
            above(&w, l, drawing);
            above(&w, l, arrow);
        }
        // a question of the owner's own task
        let mut w = Windows::default();
        let (mut app, mut now) = asked(&mut w);
        app.obey(now, &mut w);
        lock(&app.canvas).clear();
        app.frame(now, &mut w);
        draw(&mut app, &mut w, &mut now);
        above(&w, app.ask_box.unwrap().0, app.drawing.as_ref().unwrap().0);
    }

    #[test]
    fn nobody_says_yes_to_an_agent() {
        let mut now = Instant::now();
        for by_name in [false, true] {
            let mut b = Brain { by_name, ..Default::default() };
            let cancel = Cancel::default();
            b.hire(1, "Claude", "tidy up".into(), cancel.clone(), now);
            let id = b.job.as_ref().unwrap().0;
            assert!(b.ask(id, "delete all") && !has(&did(&mut b), "listen"));
            for words in ["yes", "yes yes", "allow", "Hey Vesper yes", "Hey Vesper, yes"] {
                b.words(words, now);
                b.silent(0.1, now);
                until(&mut b, &mut now, 3000);
                assert!(!did(&mut b).iter().any(|d| d == "answer true"), "{words}");
            }
            // called by its name it is the owner's again
            assert_eq!((cancel.is_set(), b.question.is_none(), b.session), (by_name, by_name, by_name));
        }
    }

    /// cargo test ui::tests::picture -- --ignored, then look at target/pictures/screen.png
    #[test]
    #[ignore]
    fn picture() {
        let mut w = Windows::default();
        let (mut app, mut now) = asked(&mut w);
        app.reply("A yellow box with a label. It is only here to show what Vesper’s answers look like.");
        for _ in 0..100 {
            now += ms(60);
            app.frame(now, &mut w);
        }
        app.offer_close((200.0, 490.0), &mut w);
        // on the screen of the stub, the question below the answer
        let mut screen = Pixmap::new(1440, 900).unwrap();
        screen.fill(tiny_skia::Color::from_rgba8(150, 165, 190, 255));
        let top = [app.closer, app.arrow.map(|a| a.0), app.ask_box.map(|a| a.0)];
        let order = (0..w.pictures.len()).map(Layer).filter(|l| !top.contains(&Some(*l)));
        for Layer(n) in order.chain(top.into_iter().flatten()) {
            if let Some((x, y, p)) = &w.pictures[n] {
                screen.draw_pixmap(*x, *y, p.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
            }
        }
        std::fs::create_dir_all("target/pictures").unwrap();
        screen.save_png("target/pictures/screen.png").unwrap();
        app.brain.quit(now);
        app.obey(now, &mut w);
    }
}
