//! What was meant by what was heard: Vesper's name, unfinished sentences, goodbyes. No microphone here.
use regex::Regex;
use std::sync::OnceLock;

pub const GREETINGS: &[&str] = &["hey", "hi", "ok", "okay", "hello", "hay", "يا", "هاي"];

/// How many ignored scraps in a row end a session opened by name.
pub const SCRAPS_TO_END: usize = 3;

const NAMES: &[&str] = &["vesper", "vespers", "vesper's", "vespa", "vespar", "فيسبر", "فسبر", "ڤيسبر"];

/// Lowercase words from spoken text, keeping apostrophes inside contractions.
pub fn spoken_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('’', "'")
        .replace('\u{307}', "") // what a Turkish İ leaves behind would cut the word in two
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Normalizes Arabic alef and taa marbuta forms for matching.
pub fn plain_arabic(text: &str) -> String {
    text.chars()
        .filter(|c| !('\u{0653}'..='\u{0655}').contains(c))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            _ => c,
        })
        .collect()
}

/// True when a word after a greeting sounds close enough to "Vesper".
pub fn sounds_like_name(word: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?i)(?:(?:[vfbwckjm]|wh|ph)?[aeiou]+s+t?(?:[pbft]|th|ph)[aeiou]+r?s?|[vw][aeiou]+s[ck][aeiou]+r?)$")
            .expect("valid name regex")
    })
    .is_match(word)
}

fn word_spans(text: &str) -> Vec<(String, usize)> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() || c == '\'' || c == '’' {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take() {
            out.push((text[s..i].to_lowercase().replace('’', "'"), i));
        }
    }
    if let Some(s) = start {
        out.push((text[s..].to_lowercase().replace('’', "'"), text.len()));
    }
    out
}

fn skip_after_name(text: &str, idx: usize) -> usize {
    for (off, c) in text[idx..].char_indices() {
        if !c.is_whitespace() && !matches!(c, ',' | '.' | '!' | '?' | ':' | ';' | '،' | '؟' | '-' | '–' | '—' | '\u{200E}' | '\u{200F}') {
            return idx + off;
        }
    }
    text.len()
}

/// Where the name ends in `text` (byte index of the command after it), None if it was not said.
pub fn name_end(text: &str, learned: &[String]) -> Option<usize> {
    let words = word_spans(text);
    let taught: Vec<Vec<String>> = learned.iter().map(|s| spoken_words(s)).filter(|w| !w.is_empty()).collect();
    for i in 0..words.len() {
        if NAMES.contains(&words[i].0.as_str()) {
            return Some(skip_after_name(text, words[i].1));
        }
        for name in &taught {
            if words.len() - i >= name.len() && words[i..i + name.len()].iter().zip(name).all(|((w, _), n)| w == n) {
                return Some(skip_after_name(text, words[i + name.len() - 1].1));
            }
        }
        let Some((before, _)) = i.checked_sub(1).map(|b| &words[b]) else { continue };
        // looked at only after the detector has heard the name, and then this is how "hey Vesper" often gets written
        if before == "he" && ["whisper", "whispers", "whispered"].contains(&words[i].0.as_str()) {
            return Some(skip_after_name(text, words[i].1));
        }
        // after a greeting whatever sounds like it will do: "hey vista", "hi fesber", "ok whisper", "hey best per"
        if !GREETINGS.contains(&before.as_str()) {
            continue;
        }
        if sounds_like_name(&words[i].0) {
            return Some(skip_after_name(text, words[i].1));
        }
        if i + 1 < words.len() {
            let joined = format!("{}{}", words[i].0, words[i + 1].0);
            if sounds_like_name(&joined) {
                return Some(skip_after_name(text, words[i + 1].1));
            }
        }
    }
    None
}

/// What to remember from "Hey Vesper" said by someone it did not understand.
pub fn lesson(said: &str) -> Option<String> {
    let words = spoken_words(said);
    let letters: usize = words.iter().map(|w| w.chars().count()).sum();
    if (1..=4).contains(&words.len()) && letters >= 5 && !words.iter().all(|w| GREETINGS.contains(&w.as_str())) {
        Some(words.join(" "))
    } else {
        None
    }
}

/// After a pause the recognizer may start its text over; keep earlier pieces so nothing is lost.
#[derive(Clone, Debug, Default)]
pub struct Transcript {
    before: String,
    now: String,
}

impl Transcript {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(&mut self, text: &str) -> String {
        let old = spoken_words(&self.now);
        let new = spoken_words(text);
        if !old.is_empty() && !new.is_empty() && new.len() < old.len() && (new[0] != old[0] || new.len() * 2 < old.len()) {
            self.before.push_str(&self.now);
            self.before.push(' ');
        }
        if !new.is_empty() {
            self.now = text.to_string();
        }
        format!("{}{}", self.before, self.now)
    }
    pub fn clear(&mut self) {
        self.before.clear();
        self.now.clear();
    }
}

/// "PowerPoint", the way people say it, not "Microsoft PowerPoint".
pub fn said_name(app: &str) -> &str {
    for prefix in ["microsoft ", "google ", "adobe "] {
        if app.len() >= prefix.len() && app.is_char_boundary(prefix.len()) && app[..prefix.len()].eq_ignore_ascii_case(prefix) {
            return &app[prefix.len()..];
        }
    }
    app
}

fn normalize_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut need_space = false;
    for c in text.chars() {
        let c = match c {
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            '’' => '\'',
            '\u{0653}'..='\u{0655}' => continue,
            _ => c,
        };
        if c.is_ascii_alphanumeric() || c == '\'' {
            if need_space && !out.is_empty() {
                out.push(' ');
            }
            need_space = false;
            out.push(c.to_ascii_lowercase());
        } else if c.is_alphanumeric() {
            if need_space && !out.is_empty() {
                out.push(' ');
            }
            need_space = false;
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        } else {
            need_space = true;
        }
    }
    out
}

fn is_goodbye_normalized(said: &str) -> bool {
    let Some(first) = said.split(' ').next() else { return false };
    if goodbye_in(crate::texts::language(), said) || goodbye_in(crate::texts::speech(), said) {
        return true;
    }
    if !matches!(
        first,
        "ok" | "okay" | "alright" | "great" | "cool" | "thanks" | "thank" | "and" | "vesper"
            | "طيب" | "شكرا"
            | "bye" | "good" | "goodbye" | "byebye" | "see" | "talk" | "stop"
            | "باي" | "مع" | "وداعا" | "اشوفك"
    ) {
        return false;
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let polite = "(?:(?:ok|okay|alright|great|cool|thanks|thank you|and|vesper|طيب|شكرا) )*";
        let bye = "(?:(?:bye|good bye|goodbye)(?: bye)*(?: for now)?|bye-?bye|see (?:you|ya)(?: later| soon| tomorrow| around)?|talk to you later|stop listening|باي(?: باي)?|مع السلامه|وداعا|اشوفك بعدين)";
        Regex::new(&format!("^{polite}{bye}(?: {bye})*(?: vesper)?$")).expect("valid goodbye regex")
    })
    .is_match(said)
}

/// "ok danke tschüss vesper": nothing but polite words and a goodbye at the end.
fn goodbye_in(language: &str, said: &str) -> bool {
    let (polite, bye) = (crate::texts::said(language, "#polite"), crate::texts::said(language, "#bye"));
    let said = crate::texts::plain(said);
    let mut rest = said.strip_suffix(" vesper").unwrap_or(&said);
    loop {
        if bye.iter().any(|b| b == rest) {
            return true;
        }
        let Some(word) = polite.iter().map(String::as_str).chain(["vesper"]).find(|w| rest.strip_prefix(*w).is_some_and(|r| r.starts_with(' '))) else { return false };
        rest = rest[word.len()..].trim_start();
    }
}

pub fn is_goodbye(text: &str) -> bool {
    is_goodbye_normalized(&normalize_words(text))
}

fn is_pronoun(w: &str) -> bool {
    if matches!(
        w,
        "im" | "ive" | "youre" | "youve" | "youd" | "youll" | "hes" | "shes" | "weve" | "theyre" | "theyve" | "theyd" | "theyll"
    ) {
        return true;
    }
    let (base, rest) = match w.split_once('\'') {
        Some((b, r)) => (b, Some(r)),
        None => (w, None),
    };
    matches!(base, "i" | "you" | "he" | "she" | "we" | "they")
        && rest.is_none_or(|r| !r.is_empty() && !r.contains('\''))
}

/// Sentences that can be whole although their last word looks open.
fn whole_end(w: &[&str]) -> bool {
    let n = w.len();
    // "the file I was looking for": the/this/that … then a pronoun not after can/could/would and not last
    if let Some(t) = w.iter().position(|x| matches!(*x, "the" | "this" | "that"))
        && (t + 1..n.saturating_sub(1)).any(|j| !matches!(w[j - 1], "can" | "could" | "would") && is_pronoun(w[j]))
    {
        return true;
    }
    if n >= 3 && w[n - 2] == "me" && (w[n - 3].ends_with("show") || w[n - 3].ends_with("tell")) {
        return true;
    }
    if n >= 4
        && w[n - 3] == "to"
        && w[n - 2] == "click"
        && w[n - 1] == "on"
        && (matches!(w[n - 4], "button" | "link" | "one") || (w[n - 4].ends_with("thing") && !w[n - 4].contains('\'')))
    {
        return true;
    }
    if n >= 2 && w[n - 1] == "what" && matches!(w[n - 2], "now" | "so" | "then" | "or") {
        return true;
    }
    if n >= 3
        && matches!(w[n - 3], "don't" | "dont")
        && w[n - 2] == "know"
        && matches!(w[n - 1], "how" | "what" | "who" | "where" | "when" | "which")
    {
        return true;
    }
    if n >= 4 && w[n - 4] == "if" && w[n - 3] == "you" && matches!(w[n - 2], "want" | "need" | "have") && w[n - 1] == "to" {
        return true;
    }
    false
}

fn ends_with_any(said: &str, list: &[&str]) -> bool {
    list.iter().any(|&p| said.strip_suffix(p).is_some_and(|rest| rest.is_empty() || rest.ends_with(' ')))
}

const EXACT_LONG: &[&str] = &[
    "tell me", "show me", "please open", "can you please", "could you please", "can you show me",
    "could you show me", "can you tell me", "could you tell me", "ابغى", "انا ابغى", "اريد",
    "انا اريد", "اشرح لي", "ممكن تشرح لي", "اشرح لي كيف", "اكتب لي", "ارسم لي", "ما هو", "ما هي",
    "وش هو",
];

const OPEN_LONG: &[&str] = &[
    "and", "or", "but", "the", "an", "my", "your", "because", "just", "um", "uh", "gonna", "wanna",
    "and then", "can you", "could you", "would you", "want you", "do you", "what about",
    "how about", "how to", "how to do", "what does", "how does", "difference between",
    "tell me about", "more about", "something about", "you know about", "و", "على", "الى", "عن",
    "بين", "مع", "ان", "او", "اللي", "افتح لي", "تفتح لي", "ابغى افتح", "عايز افتح", "لو سمحت افتح",
];

const OPEN_IF_NOT_WHOLE: &[&str] = &[
    "can you open", "could you open", "would you open", "just open", "maybe open", "want to open",
    "like to open", "you to open", "you please open", "and open", "then open", "click on",
    "i would like", "i'd like", "id like", "email about", "message about", "summary about",
    "post about", "and can you show me", "and could you show me", "and can you tell me",
    "and could you tell me", "explain to me", "teach me", "ممكن تفتح",
];

const OPEN_OR_MEDIUM: &[&str] = &[
    "to", "of", "for", "with", "from", "into", "tell you", "i", "i'm", "im", "you're", "youre",
    "i'd", "i'll", "what", "what's", "whats", "which", "who", "how", "when", "where", "if",
    "called",
];

const MEDIUM_END: &[&str] = &["a", "is", "are", "so", "then", "need", "want", "hey", "في", "من", "ممكن", "عايز"];

const QUESTION_WORDS: &[&str] = &["what", "what's", "whats", "which", "who", "how", "when", "where", "وش", "ايش", "ايه"];

/// Seconds of silence after which these words count as a whole command.
pub fn pause_after(text: &str) -> f64 {
    pause_after_in(text, "", &[])
}

/// Like `pause_after`, with the front app and installed apps for single-word instant commands.
pub fn pause_after_in(text: &str, front: &str, apps: &[String]) -> f64 {
    let said = normalize_words(text);
    if is_goodbye_normalized(&said) {
        return 0.4;
    }
    let words: Vec<&str> = if said.is_empty() { vec![] } else { said.split(' ').collect() };
    // "what is this for" can be whole, "a summary of" cannot
    let whole = words.len() > 1 && words[..words.len() - 1].iter().any(|w| QUESTION_WORDS.contains(w))
        || whole_end(&words[words.len().saturating_sub(12)..]);
    if words.len() <= 4 && EXACT_LONG.contains(&said.as_str()) {
        return 3.5;
    }
    if ends_with_any(&said, OPEN_LONG) {
        return 3.5;
    }
    if !whole && ends_with_any(&said, OPEN_IF_NOT_WHOLE) {
        return 3.5;
    }
    if ends_with_any(&said, OPEN_OR_MEDIUM) {
        return if whole { 2.5 } else { 3.5 };
    }
    if ends_with_any(&said, MEDIUM_END) {
        return 2.5;
    }
    if words.len() == 1 && crate::instant::instant(text, front, apps).is_none() {
        1.5
    } else {
        0.9
    }
}

/// True when two utterances have the same command words, ignoring case and punctuation.
pub fn same_words(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    norm(a) == norm(b)
}

/// True when there are no spoken words to act on.
pub fn is_empty_command(text: &str) -> bool {
    spoken_words(text).is_empty()
}

/// True when the user says only a stop word while Vesper is working.
pub fn is_stop(text: &str) -> bool {
    stop_in(&[crate::texts::language(), crate::texts::speech()], text)
}

/// English and Arabic count in every language.
fn stop_in(languages: &[&str], text: &str) -> bool {
    let said = crate::texts::plain(&normalize_words(text));
    languages.iter().chain(&["en", "ar"]).any(|l| crate::texts::said(l, "#stop").contains(&said))
}

/// True when the user calls Vesper by name just to stop it ("Vesper, stop").
pub fn is_named_stop(text: &str, learned: &[String]) -> bool {
    name_end(text, learned).is_some_and(|end| is_stop(&text[end..]))
}

/// True when the AI answered that the speech was room talk not meant for Vesper.
pub fn is_nothing(reply: &str) -> bool {
    matches!(reply.trim(), "…" | "..." | "-")
}

/// Message to end a wake-word session after too many scraps of room talk in a row.
pub fn end_on_scraps(scraps: usize, by_name: bool, session: bool) -> Option<&'static str> {
    (scraps >= SCRAPS_TO_END && by_name && session).then_some("Say “Hey Vesper” when you need me")
}

/// Words said while a command finished, joined into the next command if any.
pub fn queued_command(words: &[String]) -> Option<String> {
    let joined: Vec<&str> = words.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    (!joined.is_empty()).then(|| joined.join(" "))
}

/// Reply shown when a goodbye ends the voice session.
pub fn goodbye_reply(text: &str) -> String {
    if crate::instant::is_arabic(text) { "مع السلامة".into() } else { crate::texts::tr("See you later") }
}

/// True when it is worth starting an early plan during a short pause.
pub fn should_plan_ahead(heard: &str, planned: Option<&str>) -> bool {
    !is_empty_command(heard)
        && !is_goodbye(heard)
        && pause_after(heard) < 2.0
        && planned.is_none_or(|p| !same_words(p, heard))
}

/// What to do with the words heard once the speaker pauses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// End the voice session with this message.
    EndSession(String),
    /// Cancel the running command now.
    Stop,
    /// Feed the words into the running command ("got it: …").
    Steer,
    /// Start a new command.
    Run,
    /// One-command mode heard nothing ("I heard nothing…").
    HeardNothing,
    /// Nothing to act on.
    Ignore,
}

/// Decides what happens to `heard` when the silence timer fires.
pub fn decide(heard: &str, session: bool, busy: bool) -> Outcome {
    let empty = is_empty_command(heard);
    if session {
        if is_goodbye(heard) {
            Outcome::EndSession(goodbye_reply(heard))
        } else if empty {
            Outcome::Ignore
        } else if busy && is_stop(heard) {
            Outcome::Stop
        } else if busy {
            Outcome::Steer
        } else {
            Outcome::Run
        }
    } else if busy {
        if empty { Outcome::Ignore } else { Outcome::Steer }
    } else if empty {
        Outcome::HeardNothing
    } else {
        Outcome::Run
    }
}

fn drop_words(text: &str, n: usize) -> &str {
    let mut skipped = 0;
    let mut in_word = false;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if in_word {
                in_word = false;
                skipped += 1;
            }
        } else if !in_word {
            if skipped >= n {
                return &text[i..];
            }
            in_word = true;
        }
    }
    ""
}

/// Number of whitespace-separated words before byte index `end`, to initialize `skip_words`.
pub fn words_before(text: &str, end: usize) -> usize {
    text.get(..end).map_or(0, |s| s.split_whitespace().count())
}

/// Command slice after the wake name, letting the recognizer rewrite up to 2 words before it.
pub fn after_name<'a>(whole: &'a str, learned: &[String], skip_words: &mut usize) -> &'a str {
    if *skip_words == 0 {
        return whole;
    }
    if let Some(end) = name_end(whole, learned) {
        let n = words_before(whole, end);
        if n.abs_diff(*skip_words) < 3 {
            *skip_words = n;
            return &whole[end..];
        }
    }
    drop_words(whole, *skip_words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn plain_lower(s: &str) -> String {
        s.to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() || c.is_whitespace() { c } else { ' ' })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn cmd_after(s: &str, learned: &[String]) -> Option<String> {
        name_end(s, learned).map(|i| s[i..].to_string())
    }

    #[test]
    fn wake_name_and_mishearings() {
        assert_eq!(cmd_after("hi vista open Safari", &[]).as_deref(), Some("open Safari"));
        assert_eq!(name_end("I like this vista", &[]), None);
        for (s, rest) in [
            ("hey fesber what", "what"),
            ("Hey, Vesta open", "open"),
            ("OK whisper stop", "stop"),
            ("hey besper", ""),
            ("Hey Esther what", "what"),
            ("hey best per go", "go"),
            ("so I said hey Vesper open Safari", "open Safari"),
            ("Vespa, stop", "stop"),
            ("hey vester open", "open"),
            ("hey west per go", "go"),
            ("hey vesper open", "open"),
            ("hey vespers open", "open"),
            ("a vesper open", "open"),
            ("hey messper open", "open"),
            ("hey vesca open", "open"),
            ("okay vesker open", "open"),
            ("he whispered open notepad", "open notepad"),
            ("he whisper stop", "stop"),
        ] {
            assert_eq!(cmd_after(s, &[]).as_deref(), Some(rest), "{s}");
            let low = plain_lower(s);
            assert_eq!(cmd_after(&low, &[]).as_deref(), Some(rest.to_lowercase().as_str()), "{low}");
            let up = low.to_uppercase();
            assert_eq!(cmd_after(&up, &[]).as_deref(), Some(rest.to_uppercase().as_str()), "{up}");
        }
        for s in [
            "hey just wait",
            "hey is there more",
            "hi first of all",
            "okay but this is",
            "hey best buy",
            "hello sister",
            "it is faster",
            "hey what is up",
            "she whispered it",
            "he vested it",
            "he must be late",
            "hey oscar open the door",
            "whisper to me",
            "the vesta is parked",
            "vester is here",
            "best per person",
            "west per capita",
            "messper is here",
            "a whisper",
            "a vesta",
        ] {
            assert_eq!(name_end(s, &[]), None, "{s}");
            assert_eq!(name_end(&plain_lower(s), &[]), None, "low {s}");
        }
        // same behaviour as Mac on these two
        assert!(name_end("hey whisper to me", &[]).is_some());
        assert!(name_end("the vespa is parked", &[]).is_some());

        let learned = vec!["hey computer".to_string()];
        assert_eq!(cmd_after("so hey computer open", &learned).as_deref(), Some("open"));
        assert_eq!(cmd_after("SO HEY COMPUTER OPEN", &learned).as_deref(), Some("OPEN"));
        assert_eq!(name_end("hey you", &learned), None);
        assert_eq!(cmd_after("يا فيسبر افتح الحاسبة", &[]).as_deref(), Some("افتح الحاسبة"));
        assert_eq!(plain_arabic("أإآة"), "اااه");
    }

    #[test]
    fn lessons_transcript_and_said_name() {
        assert_eq!(lesson("Hey, Best Purr!").as_deref(), Some("hey best purr"));
        assert_eq!(lesson("hey best purr").as_deref(), Some("hey best purr"));
        assert_eq!(lesson("HEY BEST PURR").as_deref(), Some("hey best purr"));
        assert_eq!(lesson("Hey"), None);
        assert_eq!(lesson("hey hi hello"), None);
        assert_eq!(lesson("so I said to him yesterday"), None);

        let mut t = Transcript::new();
        let last = ["Hey", "Hey Vesper", "Open", "Open Safari"].into_iter().map(|s| t.add(s)).last().unwrap();
        assert_eq!(last, "Hey Vesper Open Safari");
        t.clear();
        assert_eq!(t.add("open"), "open");
        let mut t2 = Transcript::new();
        let last2 = ["hey", "hey vesper", "open", "open safari"].into_iter().map(|s| t2.add(s)).last().unwrap();
        assert_eq!(last2, "hey vesper open safari");

        let mut u = Transcript::new();
        let last = ["Could you", "Could you just open", "Could you just", "Could you just open the notes"]
            .into_iter()
            .map(|s| u.add(s))
            .last()
            .unwrap();
        assert_eq!(last, "Could you just open the notes");

        assert_eq!(said_name("Microsoft PowerPoint"), "PowerPoint");
        assert_eq!(said_name("microsoft powerpoint"), "powerpoint");
        assert_eq!(said_name("Google Chrome"), "Chrome");
        assert_eq!(said_name("Adobe Acrobat"), "Acrobat");
        assert_eq!(said_name("Google"), "Google");
    }

    #[test]
    fn goodbyes() {
        for s in [
            "Bye bye", "bye", "OK, bye-bye!", "See you later", "see ya",
            "Thanks, see you later Vesper", "OK great goodbye", "stop listening",
            "مع السلامة", "باي باي",
        ] {
            assert!(is_goodbye(s), "{s}");
            let low = plain_lower(s);
            assert!(is_goodbye(&low), "low {low}");
            assert!(is_goodbye(&low.to_uppercase()), "up {low}");
        }
        for s in [
            "say bye to Sara", "write see you later", "type goodbye",
            "see you later alligator", "thank you", "open Goodbye", "stop",
        ] {
            assert!(!is_goodbye(s), "{s}");
            assert!(!is_goodbye(&plain_lower(s)), "low {s}");
        }
    }

    #[test]
    fn pauses_and_speed() {
        for s in [
            "Could you just", "You're", "And I'm gonna tell you what's",
            "yeah it's called skydive and", "can you", "It's like can you open",
            "a summary of", "OK what about", "Could you open PowerPoint and explain to me how",
            "explain how to", "what is the", "write an email about", "can you show me",
            "please open", "can you explain to me", "hey there brother could you teach me",
            "close this window and can you open", "read this email and can you tell me",
            "قارن بين", "أريد أن", "ممكن تفتح",
        ] {
            assert!(pause_after(s) > 3.0, "{s}");
            // without punctuation except apostrophes (speech without commas/periods) and without apostrophes too
            let no_punct = s.to_lowercase().replace('\'', "");
            assert!(pause_after(&no_punct) > 3.0, "plain {no_punct}");
        }
        for s in [
            "what is this button for", "show me how", "the file I was looking for",
            "find the file I'm looking for", "delete the ones I don't want",
            "now what", "zoom in if you need to", "press command A",
        ] {
            assert_eq!(pause_after(s), 2.5, "{s}");
            let no_punct = s.to_lowercase().replace('\'', "");
            assert_eq!(pause_after(&no_punct), 2.5, "plain {no_punct}");
        }
        for s in [
            "open Safari", "turn it on", "is it open", "is this file safe to open",
            "what can you open", "what is this email about", "open the file I told you about",
            "which button do I click on", "open Safari please", "open Chrome can you please",
            "I can't find it can you show me", "show me the button to click on", "ايش ممكن تفتح",
        ] {
            assert!(pause_after(s) < 1.0, "{s}");
            let no_punct = s.to_lowercase().replace('\'', "");
            assert!(pause_after(&no_punct) < 1.0, "plain {no_punct}");
        }
        assert!(pause_after("see you later") < 0.5);
        assert!(pause_after("SEE YOU LATER") < 0.5);
        assert_eq!(pause_after("hello"), 1.5);

        // speed: 5000 words under 20 ms even in a debug build
        for long in ["the cat ".repeat(2500), format!("ok {}", "the cat ".repeat(2500))] {
            let begun = Instant::now();
            let p = pause_after(&long);
            let ms = begun.elapsed().as_millis();
            assert_eq!(p, 0.9);
            assert!(ms < 20, "pause_after on 5000 words took {ms} ms");
        }
    }

    #[test]
    fn app_word_decisions() {
        assert!(same_words("Open Notes.", "open notes"));
        assert!(same_words("OPEN NOTES", "open notes"));
        assert!(!same_words("open notes", "open notes and type"));

        assert!(is_empty_command(""));
        assert!(is_empty_command("   ... , ! "));
        assert!(!is_empty_command("open"));
        assert!(!is_empty_command("2+2"));

        for s in ["stop", "Stop!", "CANCEL", "وقف", "توقف"] {
            assert!(is_stop(s), "{s}");
        }
        for (l, s) in [("de", "Stopp!"), ("de", "Hör auf."), ("es", "Déjalo"), ("fr", "Arrête-toi !"), ("it", "Basta."), ("pt", "Pare!"), ("ru", "Хватит"), ("tr", "İptal et"), ("nl", "Hou op!"), ("pl", "Przestań!"), ("uk", "Зупинись"), ("de", "stop"), ("de", "إلغاء")] {
            assert!(stop_in(&[l], s), "{l} {s}");
        }
        assert_eq!(spoken_words("İptal, Vesper"), ["iptal", "vesper"]);
        assert!(["para la música", "nein", "mach weiter", ""].iter().all(|s| !stop_in(&["de", "es"], s)));
        assert!(!is_stop("stop the music"));
        assert!(!is_stop("stop listening"));

        for s in ["Vesper, stop", "vesper stop", "HEY VESPER CANCEL", "Vespa, stop", "OK whisper stop", "يا فيسبر توقف"] {
            assert!(is_named_stop(s, &[]), "{s}");
        }
        assert!(!is_named_stop("stop", &[]));
        assert!(!is_named_stop("Vesper, stop the music", &[]));
        assert!(is_named_stop("hey computer stop", &["hey computer".into()]));

        assert!(is_nothing("…") && is_nothing(" ... ") && is_nothing("-"));
        assert!(!is_nothing("Done."));
        assert_eq!(end_on_scraps(2, true, true), None);
        assert_eq!(end_on_scraps(3, false, true), None);
        assert_eq!(end_on_scraps(3, true, true), Some("Say “Hey Vesper” when you need me"));
        assert_eq!(queued_command(&[]), None);
        assert_eq!(queued_command(&[" ".into()]), None);
        assert_eq!(queued_command(&["open".into(), "Notepad".into()]).as_deref(), Some("open Notepad"));
        assert_eq!(goodbye_reply("see you later"), "See you later");
        for (l, yes, no) in [("de", "danke tschüss vesper", "schreib tschüss"), ("fr", "merci au revoir", "salut"), ("es", "gracias adiós", "escribe adiós"),
            ("it", "grazie arrivederci", "apri ciao"), ("pt", "obrigado tchau", "escreva tchau"), ("ru", "спасибо до свидания", "напиши пока"),
            ("tr", "teşekkürler hoşça kal", "merhaba"), ("ar", "شكرا الى اللقاء", "سلام"), ("nl", "bedankt tot ziens", "schrijf doei"), ("pl", "dziękuję do widzenia", "napisz pa"), ("uk", "дякую до побачення", "напиши бувай"), ("en", "thanks goodbye", "say goodbye")] {
            assert!(goodbye_in(l, yes) && !goodbye_in(l, no), "{l}: {yes} / {no}");
        }
        assert!(goodbye_in("fr", &normalize_words("D’accord, merci. Arrête d’écouter !")) && !goodbye_in("ru", "пока"));
        assert_eq!(goodbye_reply("مع السلامة"), "مع السلامة");

        assert!(should_plan_ahead("open Safari", None));
        assert!(!should_plan_ahead("open Safari", Some("Open Safari.")));
        assert!(!should_plan_ahead("could you just", None));
        assert!(!should_plan_ahead("bye bye", None));
        assert!(!should_plan_ahead("   ", None));

        // settle decisions: session vs one-command, busy vs idle
        assert_eq!(decide("see you later", true, false), Outcome::EndSession("See you later".into()));
        assert_eq!(decide("مع السلامة", true, true), Outcome::EndSession("مع السلامة".into()));
        assert_eq!(decide("  ", true, false), Outcome::Ignore);
        assert_eq!(decide("stop", true, true), Outcome::Stop);
        assert_eq!(decide("no the other one", true, true), Outcome::Steer);
        assert_eq!(decide("open Notepad", true, false), Outcome::Run);
        assert_eq!(decide("no the other one", false, true), Outcome::Steer);
        assert_eq!(decide("  ", false, true), Outcome::Ignore);
        assert_eq!(decide("  ", false, false), Outcome::HeardNothing);
        assert_eq!(decide("open Notepad", false, false), Outcome::Run);

        // recognizer rewriting words before the wake name
        let first = "Hey, Vesper! Open Notepad";
        let end = name_end(first, &[]).unwrap();
        let mut skip = words_before(first, end);
        assert_eq!(skip, 2);
        assert_eq!(after_name("Hey Vesper open Notepad", &[], &mut skip), "open Notepad");
        assert_eq!(skip, 2);
        assert_eq!(after_name("so hey vesper open notepad", &[], &mut skip), "open notepad");
        assert_eq!(skip, 3);
        assert_eq!(after_name("well ok open notepad", &[], &mut skip), "notepad");
    }
}
