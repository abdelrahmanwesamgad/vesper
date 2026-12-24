//! Microphone and speech recognition, on this computer only.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SizedSample};
use regex::Regex;
use sha2::{Digest, Sha256};
use sherpa_onnx::{KeywordSpotter, KeywordSpotterConfig, OfflineRecognizer, OfflineRecognizerConfig, OnlineRecognizer, OnlineRecognizerConfig, OnlineStream};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// Everything heard since `listen` or the last `next`, again and again while it grows.
    Words(String),
    /// The voice fell silent and its last word is out; the seconds it took to read it.
    Still(f32),
    /// 0.0 to 1.0, about 20 times a second while listening: the bat moves with it.
    Loudness(f32),
    /// The speech model is being fetched for the first time, 0.0 to 1.0.
    Loading(f32),
    /// It cannot hear any more; the reason for the user.
    Failed(String),
}

pub struct Ear {
    send: Sender<Msg>,
}

enum Msg {
    Listen(Vec<String>),
    Doze(Vec<String>),
    Next,
    Stop,
    Quit,
    /// From the microphone with this number; an older one is not listened to.
    Sound(u64, Vec<f32>),
    Broken(u64, ErrorKind),
}

impl Ear {
    /// Opens the microphone at the first `listen`, not here.
    pub fn new(tell: Sender<Heard>) -> Ear {
        let (send, inbox) = channel();
        let own = send.clone();
        let failed = tell.clone();
        if let Err(e) = std::thread::Builder::new().name("ear".into()).spawn(move || Worker::new(own, inbox, tell).run()) {
            let _ = failed.send(Heard::Failed(format!("Vesper cannot listen: {e}")));
        }
        Ear { send }
    }
    /// Turns sound into words until `stop`. `hints`: names that are more likely (apps, buttons on the screen, Vesper).
    pub fn listen(&self, hints: Vec<String>) {
        let _ = self.send.send(Msg::Listen(hints));
    }
    /// Costs almost nothing: waits until something like "Hey Vesper" is said, then goes on by itself as after `listen`, from the
    /// name on, so no word of "Hey Vesper, open Notepad" is lost.
    pub fn doze(&self, hints: Vec<String>) {
        let _ = self.send.send(Msg::Doze(hints));
    }
    /// The words so far are used up: what comes next is a new sentence. Loses no sound.
    pub fn next(&self) {
        let _ = self.send.send(Msg::Next);
    }
    pub fn stop(&self) {
        let _ = self.send.send(Msg::Stop);
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        let _ = self.send.send(Msg::Quit);
    }
}

// The thread: what is wanted, the microphone and the model.

struct Worker {
    own: Sender<Msg>,
    inbox: Receiver<Msg>,
    tell: Sender<Heard>,
    /// None: stopped. Else (doze, hints).
    want: Option<(bool, Vec<String>)>,
    models: Option<Models>,
    session: Option<Session>,
    mic: Option<Mic>,
    mics: u64,
    heard_at: Instant,
    retry_at: Instant,
    told: bool,
    quit: bool,
}

impl Worker {
    fn new(own: Sender<Msg>, inbox: Receiver<Msg>, tell: Sender<Heard>) -> Worker {
        let now = Instant::now();
        Worker { own, inbox, tell, want: None, models: None, session: None, mic: None, mics: 0, heard_at: now, retry_at: now, told: false, quit: false }
    }

    fn run(mut self) {
        while !self.quit {
            let msg = match self.want {
                None => self.inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(_) => self.inbox.recv_timeout(Duration::from_millis(500)),
            };
            match msg {
                Ok(msg) => self.handle(msg),
                // some devices just fall silent when they are taken away
                Err(RecvTimeoutError::Timeout) => {
                    if self.mic.is_some() && self.heard_at.elapsed() > Duration::from_secs(3) {
                        self.mic = None;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.ensure();
        }
    }

    fn handle(&mut self, msg: Msg) {
        let tell = &self.tell;
        let mut say = |h| {
            let _ = tell.send(h);
        };
        match msg {
            Msg::Listen(hints) => {
                self.same_language();
                self.want = Some((false, hints));
                self.session = None;
                self.told = false;
                self.retry_at = Instant::now();
            }
            Msg::Doze(hints) => {
                self.same_language();
                match (&mut self.session, &self.models) {
                    (Some(s), Some(_)) if s.dozing() => s.set_hints(&hints),
                    _ => self.session = None,
                }
                self.want = Some((true, hints));
            }
            Msg::Next => {
                if let (Some(s), Some(m)) = (&mut self.session, &self.models) {
                    s.next(m);
                }
            }
            Msg::Stop => {
                if let (Some(s), Some(m)) = (&mut self.session, &self.models) {
                    s.push_out(m, &mut say); // the last words may still come
                }
                (self.want, self.session, self.mic) = (None, None, None);
            }
            Msg::Quit => self.quit = true,
            Msg::Sound(id, pcm) => {
                if self.mic.as_ref().is_some_and(|mic| mic.id == id) {
                    self.heard_at = Instant::now();
                    if let (Some(s), Some(m)) = (&mut self.session, &self.models) {
                        s.feed(m, &pcm, &mut say);
                    }
                }
            }
            Msg::Broken(id, kind) => {
                // the other kinds leave the stream running
                if !matches!(kind, ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged) && self.mic.as_ref().is_some_and(|mic| mic.id == id) {
                    self.mic = None;
                }
            }
        }
    }

    /// The user may have chosen another language since: between two that the same model knows nothing has to be loaded.
    fn same_language(&mut self) {
        let now = crate::texts::speech();
        if self.models.as_ref().is_some_and(|m| m.speech != now) {
            self.session = None;
            self.models.take_if(|m| folders(m.speech)[1].dir != folders(now)[1].dir);
            self.models.iter_mut().for_each(|m| m.speech = now);
        }
    }

    /// Brings microphone, model and session to what is wanted.
    fn ensure(&mut self) {
        if self.want.is_none() || self.quit {
            return;
        }
        // with the model on the disk the microphone opens first: what is said while it loads is not lost
        if self.models.is_some() || folders(crate::texts::speech()).iter().all(|f| f.missing().is_empty()) {
            self.open();
        }
        if self.models.is_none() {
            let mut tick = |part: f32| {
                let _ = self.tell.send(Heard::Loading(part));
                while let Ok(msg) = self.inbox.try_recv() {
                    self.handle(msg);
                }
                !self.quit
            };
            match Models::load(crate::texts::speech(), &mut tick) {
                Ok(models) => self.models = Some(models),
                Err(why) => {
                    let _ = self.tell.send(Heard::Failed(why));
                    (self.want, self.mic) = (None, None);
                    return;
                }
            }
            self.heard_at = Instant::now();
            if self.want.is_none() {
                return;
            }
            self.open();
        }
        let (Some((doze, hints)), Some(models), Some(mic)) = (&self.want, &self.models, &self.mic) else { return };
        match &mut self.session {
            Some(s) => s.set_rate(models, mic.rate),
            None => self.session = Some(Session::new(models, hints, *doze, mic.rate)),
        }
    }

    fn open(&mut self) {
        if self.mic.is_some() || Instant::now() < self.retry_at {
            return;
        }
        self.mics += 1;
        match Mic::open(self.mics, &self.own) {
            Ok(mic) => {
                self.mic = Some(mic);
                self.heard_at = Instant::now();
                self.told = false;
            }
            Err(why) => {
                self.retry_at = Instant::now() + Duration::from_secs(2);
                if !std::mem::replace(&mut self.told, true) {
                    let _ = self.tell.send(Heard::Failed(why));
                }
            }
        }
    }
}

struct Mic {
    _stream: cpal::Stream,
    rate: i32,
    id: u64,
}

impl Mic {
    fn open(id: u64, send: &Sender<Msg>) -> Result<Mic, String> {
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or("No microphone was found. Plug one in and try again.")?;
        let supported = device.default_input_config().map_err(mic_error)?;
        let mut config = supported.config();
        // left alone it hands over the sound only every 2 seconds
        if host.id().name() == "PulseAudio" {
            config.buffer_size = cpal::BufferSize::Fixed(config.sample_rate / 20);
        }
        use cpal::SampleFormat as F;
        let stream = match supported.sample_format() {
            F::F32 => input::<f32>(&device, config, id, send.clone()),
            F::F64 => input::<f64>(&device, config, id, send.clone()),
            F::I16 => input::<i16>(&device, config, id, send.clone()),
            F::I24 => input::<cpal::I24>(&device, config, id, send.clone()),
            F::I32 => input::<i32>(&device, config, id, send.clone()),
            F::U8 => input::<u8>(&device, config, id, send.clone()),
            F::U16 => input::<u16>(&device, config, id, send.clone()),
            other => return Err(format!("The microphone uses a sound format Vesper cannot read ({other:?}).")),
        }
        .map_err(mic_error)?;
        stream.play().map_err(mic_error)?;
        Ok(Mic { _stream: stream, rate: config.sample_rate as i32, id })
    }
}

fn input<T: SizedSample>(device: &cpal::Device, config: cpal::StreamConfig, id: u64, send: Sender<Msg>) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = (config.channels as usize).max(1);
    let broken = send.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mono = data.chunks_exact(channels).map(|f| f.iter().map(|&s| <f32 as cpal::Sample>::from_sample(s)).sum::<f32>() / channels as f32);
            let _ = send.send(Msg::Sound(id, mono.collect()));
        },
        move |e| {
            let _ = broken.send(Msg::Broken(id, e.kind()));
        },
        None,
    )
}

fn mic_error(e: cpal::Error) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied if cfg!(windows) => "The microphone is not allowed. Turn it on in Settings, Privacy, Microphone, also for desktop apps.".into(),
        ErrorKind::PermissionDenied => "The microphone is not allowed. Check the privacy and sound settings of your system.".into(),
        ErrorKind::DeviceBusy => "The microphone is busy. Close the program that is using it and try again.".into(),
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => "No microphone was found. Plug one in and try again.".into(),
        _ => format!("The microphone does not work: {e}"),
    }
}

// The model files.

type File = (&'static str, u64, &'static str);

const BASE: &str = "https://github.com/abdelrahmanwesamgad/vesper/releases/download/models-1/";
const MANY_BASE: &str = "https://github.com/abdelrahmanwesamgad/vesper/releases/download/models-2/";
const ARABIC_BASE: &str = "https://github.com/abdelrahmanwesamgad/vesper/releases/download/models-3/";

/// Name, size, SHA-256: for spoken English.
const ENGLISH: [File; 5] = [
    ("encoder.int8.onnx", 155_278_641, "aad87c04ae3a6332f14560f602b830bafa669e6d8f0db9879debc7c5071765c8"),
    ("decoder.onnx", 11_309_084, "fd2ac10c5936a1411f7a68e669e8cfec882b17791dd2ca44ab9baf69bb8ab855"),
    ("joiner.int8.onnx", 2_581_422, "82e88dad29301e29144565cd3b7347fa163f07ddb30ea60346b7c4c536adf4ba"),
    ("tokens.txt", 59_240, "ad0df596d9cc60c90795409549ccf7d1c4f901bdc060dd6b2b067d9ef2fddfaf"),
    ("bpe.vocab", 52_207, "577ff5270e755b74f0177ab0e8db6d65204f5cb6b2d55ca86610aad81ce91be1"),
];
/// For its name, whatever language the user speaks.
const NAME: [File; 4] = [
    ("kws-encoder.int8.onnx", 4_600_657, "2ca84d6bfe73e1ea3c9c49f600f7cad1c9ddd423c53c906b8bfe802444dd78d5"),
    ("kws-decoder.onnx", 759_829, "63a22dd60f40fff082ac3e09afa507f6787da36df76ded2fbe145fa233e22c21"),
    ("kws-joiner.int8.onnx", 86_629, "190d4067b4cc20b72a42a1916e69d92052000fb7051a427ebb1bc72a69207dc1"),
    ("kws-tokens.txt", 1_928, "2d3f32311f9b692b964da3c90e830258d3e78e013cb0c992dbfb15cd5a1a71b0"),
];

/// For German, Spanish, French, Italian, Portuguese and Russian.
const MANY: [File; 4] = [
    ("encoder.int8.onnx", 653312901, "269c3819b33395c9a85b68afa6378d76cb52ccb2f38cb9e657285c23e0a1ebe8"),
    ("decoder.int8.onnx", 11845274, "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5"),
    ("joiner.int8.onnx", 6355277, "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98"),
    ("tokens.txt", 93939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
];

const ARABIC: [File; 4] = [
    ("encoder.int8.onnx", 131_091_387, "09f2c14a3f0fa3f99182d6129fe8eca74ca89826335047bebfcaa60ae9f3b13a"),
    ("decoder.int8.onnx", 3_955_863, "396ec592952edb3cd129cda92c9e71ec5c47b51cb1e6cd9f631accc9a608789f"),
    ("joiner.int8.onnx", 1_408_183, "0dd981f261e96cd111626a64e558f8978714c3244109674ba4604d4162b7deea"),
    ("tokens.txt", 12_924, "b5d39b52143723e71d997ed5dd8a68aa5facbd0a7c84a47669f83b0033d33164"),
];

struct Folder {
    dir: PathBuf,
    /// Ours to fill; else it is the user's and used as it is.
    fetch: bool,
    base: &'static str,
    files: &'static [File],
}

/// What Vesper needs to hear its name and this language.
fn folders(speech: &str) -> [Folder; 2] {
    let one = |own: &str, name: &str, base, files| match std::env::var_os(own).filter(|d| !d.is_empty()) {
        Some(dir) => Folder { dir: dir.into(), fetch: false, base, files },
        None => Folder { dir: crate::os::data_dir().join("models").join(name), fetch: true, base, files },
    };
    let words = match speech {
        "en" => one("VESPER_MODELS", "en-1", BASE, &ENGLISH),
        "ar" => one("VESPER_MODELS_ARABIC", "ar-1", ARABIC_BASE, &ARABIC),
        _ => one("VESPER_MODELS_MANY", "many-1", MANY_BASE, &MANY),
    };
    [one("VESPER_MODELS", "en-1", BASE, &NAME), words]
}

impl Folder {
    fn missing(&self) -> Vec<File> {
        self.files
            .iter()
            .copied()
            // a folder of the user's own may hold another model under these names
            .filter(|&(name, size, _)| !std::fs::metadata(self.dir.join(name)).is_ok_and(|m| m.is_file() && (!self.fetch || m.len() == size)))
            .collect()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn intact(path: &Path, size: u64, sha: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let (mut hash, mut buf, mut total) = (Sha256::new(), vec![0; 1 << 16], 0);
    loop {
        match file.read(&mut buf) {
            Ok(0) => return total == size && hex(&hash.finalize()) == sha,
            Ok(n) => {
                hash.update(&buf[..n]);
                total += n as u64;
            }
            Err(_) => return false,
        }
    }
}

/// `tick` gets the part that is there, 0 to 1, about 5 times a second; false stops.
fn fetch(dir: &Path, base: &str, files: &[(&str, u64, &str)], total: u64, tick: &mut dyn FnMut(f32) -> bool) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("The folder for the speech model cannot be made: {e}"))?;
    let mut done = total - files.iter().map(|f| f.1).sum::<u64>();
    for &(name, size, sha) in files {
        let part = dir.join(format!("{name}.part"));
        let length = || std::fs::metadata(&part).map_or(0, |m| m.len());
        let mut tries = 0;
        loop {
            if length() > size {
                let _ = std::fs::remove_file(&part);
            }
            let mut failed = None;
            if length() < size {
                let mut curl = crate::ai::quiet_curl();
                // relative names: curl on Windows loses letters like é in arguments, not in the folder it starts in
                curl.current_dir(dir).args(["-fsSL", "--retry", "5", "--retry-delay", "2", "--connect-timeout", "20"]);
                curl.args(["--speed-limit", "1000", "--speed-time", "60", "-C", "-", "-o"]).arg(format!("{name}.part")).arg(format!("{base}{name}"));
                let mut child = curl.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The speech model cannot be downloaded: curl does not start ({e})."))?;
                while matches!(child.try_wait(), Ok(None)) {
                    if !tick((done + length().min(size)) as f32 / total as f32) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("The download was stopped.".into());
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                let out = child.wait_with_output().map_err(|e| format!("The speech model cannot be downloaded: {e}"))?;
                if !out.status.success() {
                    eprintln!("speech model: {}", String::from_utf8_lossy(&out.stderr).trim());
                    failed = Some(out.status.code());
                }
            }
            tries += 1;
            match failed {
                None if intact(&part, size, sha) => break,
                None => {
                    let _ = std::fs::remove_file(&part);
                    if tries == 2 {
                        return Err("The downloaded speech model is damaged. Please try again later.".into());
                    }
                }
                // the server cannot go on where the part ends: from the start
                Some(Some(33 | 36)) if tries == 1 => {
                    let _ = std::fs::remove_file(&part);
                }
                Some(Some(23)) => return Err("The speech model cannot be saved. Is the disk full?".into()),
                Some(_) => return Err("The speech model could not be downloaded. Check the internet connection and try again.".into()),
            }
        }
        std::fs::rename(&part, dir.join(name)).map_err(|e| format!("The speech model cannot be saved: {e}"))?;
        done += size;
        tick(done as f32 / total as f32);
    }
    Ok(())
}

enum Recognizer {
    /// Writes word by word.
    English(OnlineRecognizer),
    /// Reads a sentence as a whole and knows by itself which language it is.
    Many(OfflineRecognizer),
}

/// What was said since the last command.
enum Said {
    Stream(OnlineStream),
    /// The sound, and how much of it was read.
    Whole(Vec<f32>, usize),
}

impl Said {
    fn take(&mut self, rate: i32, pcm: &[f32]) {
        match self {
            Said::Stream(s) => s.accept_waveform(rate, pcm),
            Said::Whole(sound, _) => sound.extend(pcm),
        }
    }
}

struct Models {
    rec: Recognizer,
    kws: KeywordSpotter,
    /// What the user speaks: "en" has its own model.
    speech: &'static str,
    /// The last second of the last whole sentence, and its rate, for `helped`. Only in memory.
    earlier: RefCell<(i32, Vec<f32>)>,
}

const SCORE: f32 = 1.5;
const PATHS: i32 = 4;
const THREADS: i32 = 2;
/// Phones, boost, threshold. The greeting is wanted: "vespa" alone is an ordinary word.
/// Measured with 6 voices, quiet, noisy and far away: heard in 48 of 48 recordings, and once in 27 minutes of other talk.
/// With the library's 4 paths it was 34 of 48, with 8 paths 43, and far away in a noisy room 34.
/// Right after other talk: 45 of 48 with a threshold of 0.1, 48 with 0.05, and as often woken by other talk. Lower brings nothing more.
const KEYWORDS: &str = "HH EY1 V EH1 S P ER0 :3.0 #0.05 @HEY_VESPER
HH AY1 V EH1 S P ER0 :3.0 #0.05 @HI_VESPER
OW2 K EY1 V EH1 S P ER0 :3.0 #0.05 @OK_VESPER
V EH1 S P ER0 S T AA1 P :3.0 #0.05 @VESPER_STOP
";
/// The same in the mouth of someone who speaks another language: no H, a full E at the end. With 49 recordings (7 languages, mostly
/// computer voices with a strong accent) heard in 34 instead of 25. More versions (F, B or W for the V) brought nothing.
const ACCENTS: &str = "EY1 V EH1 S P ER0 :3.0 #0.05 @HEY_VESPER
EH1 V EH1 S P EH1 R :3.0 #0.05 @HEY_VESPER
HH EY1 V EH1 S P EH1 R :3.0 #0.05 @HEY_VESPER
EY1 V EH1 S P EH1 R :3.0 #0.05 @HEY_VESPER
";

impl Models {
    fn load(speech: &'static str, tick: &mut dyn FnMut(f32) -> bool) -> Result<Models, String> {
        let folders = folders(speech);
        let missing = folders.each_ref().map(Folder::missing);
        let size = |files: &[File]| files.iter().map(|f| f.1).sum::<u64>();
        let all = missing.iter().map(|m| size(m)).sum::<u64>().max(1);
        let mut before = 0;
        for (folder, missing) in folders.iter().zip(&missing).filter(|(_, m)| !m.is_empty()) {
            if !folder.fetch {
                return Err(format!("The speech model in {} is not complete: {} is missing.", folder.dir.display(), missing[0].0));
            }
            let of = size(missing);
            fetch(&folder.dir, folder.base, missing, of, &mut |part| tick((before as f32 + part * of as f32) / all as f32))?;
            before += of;
        }
        Models::create(&folders[0].dir, &folders[1].dir, speech, &if speech == "en" { KEYWORDS.into() } else { [KEYWORDS, ACCENTS].concat() }).ok_or_else(|| {
            for folder in folders.iter().filter(|f| f.fetch) {
                // the sizes were right: look inside, so that the next try fetches what is broken
                for &(name, size, sha) in folder.files {
                    if !intact(&folder.dir.join(name), size, sha) {
                        let _ = std::fs::remove_file(folder.dir.join(name));
                    }
                }
            }
            format!("The speech model in {} cannot be loaded.", folders[1].dir.display())
        })
    }

    /// A new sentence. `hot`: the names that are more likely.
    fn sentence(&self, hot: &str) -> Said {
        match &self.rec {
            Recognizer::English(r) => Said::Stream(r.create_stream_with_hotwords(hot)),
            Recognizer::Many(_) => Said::Whole(vec![], 0),
        }
    }

    /// The words so far, or None if there is nothing new to read. `end`: the voice fell silent.
    fn read(&self, said: &mut Said, rate: i32, end: bool) -> Option<String> {
        match (&self.rec, said) {
            (Recognizer::English(r), Said::Stream(s)) => {
                if end {
                    // the model writes a last word only after more than a second of silence ("open notepa"): it gets that at once
                    s.accept_waveform(rate, &hush(rate as usize * 3 / 2));
                }
                let mut new = false;
                while r.is_ready(s) {
                    r.decode(s);
                    new = true;
                }
                new.then(|| r.get_result(s).map(|r| r.text).unwrap_or_default())
            }
            (Recognizer::Many(r), Said::Whole(sound, read)) => {
                let new = sound.len() - *read;
                // someone who talks on sees the words now and then
                if new == 0 || !end && new < rate as usize * 5 / 2 {
                    return None;
                }
                *read = sound.len();
                let voice = spoken(sound, rate as usize);
                let words = self.helped(r, voice, rate).unwrap_or_else(|| whole(r, voice, rate).0);
                let second = rate as usize;
                // Polish and Ukrainian are taken for Russian after one second
                let keep = match self.speech { "pl" => 2, "uk" => 3, _ => 1 };
                if end && voice.len() > second * 3 / 2 && words.split_whitespace().count() > 2 {
                    *self.earlier.borrow_mut() = (rate, voice[voice.len().saturating_sub(second * keep)..].to_vec());
                }
                Some(words)
            }
            _ => None,
        }
    }

    /// One or two words do not tell which language they are: "zurück" became "Swick". After an earlier sentence of the same
    /// person they do, so its end is read once more in front of them, and then left out. More of it takes longer.
    fn helped(&self, r: &OfflineRecognizer, voice: &[f32], rate: i32) -> Option<String> {
        let (its_rate, earlier) = &*self.earlier.borrow();
        if earlier.is_empty() || *its_rate != rate || voice.len() > rate as usize * 5 / 2 {
            return None;
        }
        let sound = [earlier, hush(rate as usize / 4).as_slice(), voice].concat();
        let (_, tokens, times) = whole(r, &sound, rate);
        let seam = earlier.len() as f32 / rate as f32 + 0.1;
        after(&tokens, &times, seam)
    }

    /// The next sentence: only sound that was not read yet is kept.
    fn next(&self, said: &mut Said) {
        match (&self.rec, said) {
            (Recognizer::English(r), Said::Stream(s)) => r.reset(s), // keeps the hotwords too
            (_, Said::Whole(sound, read)) => drop(sound.drain(..std::mem::take(read))),
            _ => {}
        }
    }

    fn create(name: &Path, words: &Path, speech: &'static str, keywords: &str) -> Option<Models> {
        let file = |name: &str| Some(words.join(name).to_string_lossy().into_owned());
        let rec = if speech == "en" {
            let mut c = OnlineRecognizerConfig::default();
            c.model_config.transducer.encoder = file("encoder.int8.onnx");
            c.model_config.transducer.decoder = file("decoder.onnx");
            c.model_config.transducer.joiner = file("joiner.int8.onnx");
            c.model_config.tokens = file("tokens.txt");
            c.model_config.num_threads = THREADS;
            c.model_config.modeling_unit = Some("bpe".into());
            c.model_config.bpe_vocab = file("bpe.vocab");
            c.decoding_method = Some("modified_beam_search".into()); // hotwords need it
            c.max_active_paths = PATHS;
            c.hotwords_score = SCORE;
            Recognizer::English(OnlineRecognizer::create(&c)?)
        } else {
            let mut c = OfflineRecognizerConfig::default();
            c.model_config.transducer.encoder = file("encoder.int8.onnx");
            c.model_config.transducer.decoder = file("decoder.int8.onnx");
            c.model_config.transducer.joiner = file("joiner.int8.onnx");
            c.model_config.tokens = file("tokens.txt");
            c.model_config.num_threads = THREADS;
            c.model_config.model_type = Some("nemo_transducer".into());
            c.decoding_method = Some("modified_beam_search".into());
            c.max_active_paths = PATHS;
            // up to 250 MB less memory in the same time; the library may not find a file with other letters in its path
            let lean = crate::os::data_dir().join("models").join("lean.cfg");
            if lean.to_str().is_some_and(str::is_ascii) && std::fs::write(&lean, "EnableCpuMemArena=0\nEnableMemPattern=0\n").is_ok() {
                c.model_config.provider = Some(format!("cpu:{}", lean.display()));
            }
            Recognizer::Many(OfflineRecognizer::create(&c)?)
        };
        let file = |f: &str| Some(name.join(f).to_string_lossy().into_owned());
        let mut k = KeywordSpotterConfig::default();
        k.model_config.transducer.encoder = file("kws-encoder.int8.onnx");
        k.model_config.transducer.decoder = file("kws-decoder.onnx");
        k.model_config.transducer.joiner = file("kws-joiner.int8.onnx");
        k.model_config.tokens = file("kws-tokens.txt");
        k.keywords_buf = Some(keywords.into());
        k.max_active_paths = 12;
        Some(Models { rec, kws: KeywordSpotter::create(&k)?, speech, earlier: Default::default() })
    }
}

// Hints.

const DIGITS: [&str; 10] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];

/// What the model can spell of a name, or None. ':' and '#' can abort the process and one bad phrase drops the whole list.
fn phrase(name: &str) -> Option<String> {
    if name.chars().any(|c| c.is_alphabetic() && !c.is_ascii()) {
        return None;
    }
    let mut s = String::new();
    for c in name.chars() {
        match c {
            'a'..='z' | 'A'..='Z' => s.push(c.to_ascii_uppercase()),
            '0'..='9' => s.extend([" ", &DIGITS[c as usize - '0' as usize].to_ascii_uppercase(), " "]),
            '\'' | '’' => s.push('\''),
            _ => s.push(' '),
        }
    }
    let words: Vec<&str> = s.split(' ').map(|w| w.trim_matches('\'')).filter(|w| !w.is_empty()).collect();
    let s = words.join(" ");
    (s.len() > 2 && s.len() <= 40 && words.len() <= 6).then_some(s)
}

/// "PowerPoint" -> "Power Point".
fn apart(name: &str) -> String {
    let mut out = String::new();
    let mut small = false;
    for c in name.chars() {
        if small && c.is_uppercase() {
            out.push(' ');
        }
        small = c.is_lowercase();
        out.push(c);
    }
    out
}

/// One phrase a line, as the recognizer wants them.
fn hotwords(hints: &[String]) -> String {
    let mut list = vec!["VESPER".to_string(), "HEY VESPER".to_string()];
    for name in hints {
        for form in [phrase(name), phrase(&apart(name))].into_iter().flatten() {
            if list.len() < 200 && !list.contains(&form) {
                list.push(form);
            }
        }
    }
    list.join("\n")
}

/// From the letters of a name, run together, to the way it is written.
fn names(hints: &[String]) -> HashMap<String, String> {
    let mut out = HashMap::from([("vesper".to_string(), "Vesper".to_string())]);
    for name in hints {
        // "Notepad++" or "C#" must not take the place of "notepad" or "c"
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || " -_.'".contains(c)) {
            continue;
        }
        let key: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '\'').map(|c| c.to_ascii_lowercase()).collect();
        let said: String = key.chars().map(|c| c.to_digit(10).map_or(c.to_string(), |d| DIGITS[d as usize].into())).collect();
        for key in [key, said] {
            if key.len() > 2 {
                out.entry(key).or_insert_with(|| name.trim().to_string());
            }
        }
    }
    out
}

/// The detector also wakes in the middle of other talk: then there are many words and nothing like the name. Of 34 calls this
/// refused none, of 13 wrong ones in 35 minutes of talk 6.
fn may_be_a_call(words: &str) -> bool {
    static NAME: OnceLock<Regex> = OnceLock::new();
    let name = NAME.get_or_init(|| Regex::new(r"(?i)[vfbwвфб]\w{0,2}s[tpb]|[вфб]\w{0,2}с[пбт]|sper|spar|спер").expect("valid regex"));
    words.split_whitespace().count() <= 3 || name.is_match(words)
}

/// The model for all other languages writes capitals and points itself; only the names are ours.
fn written_in_many(raw: &str, names: &HashMap<String, String>) -> String {
    let words: Vec<&str> = raw.split_whitespace().filter(|w| !(w.starts_with('<') && w.ends_with('>'))).collect();
    let letters = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (mut out, mut i) = (vec![], 0);
    while i < words.len() {
        let found = (1..=5.min(words.len() - i)).rev().find_map(|n| {
            let run = &words[i..i + n];
            // a point or comma inside means that it is no name; one after it stays
            let whole = run[..n - 1].iter().all(|w| w.ends_with(char::is_alphanumeric));
            let end = run[n - 1].trim_start_matches(|c: char| c.is_alphanumeric() || "-_'’".contains(c));
            names.get(&run.iter().map(|w| letters(w)).collect::<String>()).filter(|_| whole).map(|name| (n, format!("{name}{end}")))
        });
        let (n, word) = found.unwrap_or_else(|| (1, words[i].to_string()));
        out.push(word);
        i += n;
    }
    let all = out.join(" ");
    // a command is no sentence: "öffne Chrome."
    all.strip_suffix(['.', '。']).filter(|s| !s.ends_with('.')).unwrap_or(&all).to_string()
}

/// The recognizer's capitals as ordinary words.
fn written(raw: &str, names: &HashMap<String, String>) -> String {
    let plain: String = raw.replace("<unk>", " ").chars().map(|c| if c.is_ascii_alphanumeric() || c == '\'' { c.to_ascii_lowercase() } else { ' ' }).collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < words.len() {
        // the longest run of words that is a name
        let found = (1..=5.min(words.len() - i)).rev().find_map(|n| names.get(&words[i..i + n].concat()).map(|name| (n, name.clone())));
        let (n, word) = found.unwrap_or_else(|| {
            let w = words[i];
            (1, if w == "i" || w.starts_with("i'") { format!("I{}", &w[1..]) } else { w.to_string() })
        });
        out.push(word);
        i += n;
    }
    out.join(" ")
}

// From sound to words. The microphone and `vesper hear` both come through here.

/// Seconds of sound kept while dozing.
const KEPT: f32 = 2.0;
/// Seconds without a new word after which the stream starts again.
const QUIET: f32 = 20.0;
/// The name woke it but no word follows: it was something else.
const NOTHING: f32 = 4.0;

enum Mode {
    Doze { streams: [OnlineStream; 2], ring: VecDeque<f32> },
    Listen { said: Said, woken: bool },
}

struct Session {
    mode: Mode,
    rate: i32,
    hot: String,
    names: HashMap<String, String>,
    /// Words of this sentence that an earlier stream had.
    before: String,
    raw: String,
    sent: String,
    /// Samples since the last new word.
    quiet: usize,
    /// Sum of squares and count for the loudness.
    level: (f32, usize),
    voice: Voice,
    gain: Gain,
    /// A word came after the last `push_out`.
    fresh: bool,
}

/// Makes a quiet microphone as loud as the model wants it. Measured: the same voices woke it 23 of 24 times at a normal
/// level, 16 at a tenth of it and 7 at a thirtieth; three times too loud is fine, thirty times is not.
#[derive(Default)]
struct Gain {
    peak: f32,
}

impl Gain {
    fn for_piece(&mut self, piece: &[f32], rate: i32) -> f32 {
        let peak = piece.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        // it forgets a loud voice within some seconds: half every 3 s
        let kept = 0.5f32.powf(piece.len() as f32 / rate as f32 / 3.0);
        self.peak = peak.max(self.peak * kept);
        (0.7 / self.peak.max(1e-6)).clamp(1.0, 25.0)
    }
}

/// Tells when a voice falls silent, in blocks of 50 ms: much softer than it was, whatever the room and the microphone.
#[derive(Default)]
struct Voice {
    peak: f32,
    /// Soft blocks since the last loud one; None before anything was said.
    soft: Option<u32>,
}

impl Voice {
    fn fell_silent(&mut self, rms: f32) -> bool {
        self.peak = rms.max(self.peak * 0.995); // half after 7 s
        self.soft = if rms > self.peak * 0.15 { Some(0) } else { self.soft.map(|n| n + 1) };
        self.soft.take_if(|n| *n >= 6).is_some()
    }
}

/// The words from this second on, None if there are none. A word whose first piece begins a little earlier is whole.
fn after(tokens: &[String], times: &[f32], second: f32) -> Option<String> {
    let mark = |t: &str| !t.chars().any(char::is_alphanumeric);
    let mut from = tokens.iter().zip(times).position(|(t, at)| *at >= second && !mark(t))?;
    while from > 0 && !tokens[from].starts_with([' ', '▁']) && !mark(&tokens[from - 1]) {
        from -= 1;
    }
    Some(tokens[from..].concat().replace('▁', " ").trim().to_string())
}

/// A sound read as a whole: the words, and their pieces with the second each begins at.
fn whole(r: &OfflineRecognizer, sound: &[f32], rate: i32) -> (String, Vec<String>, Vec<f32>) {
    let s = r.create_stream();
    s.accept_waveform(rate, sound);
    r.decode(&s);
    s.get_result().map(|r| (r.text, r.tokens, r.timestamps.unwrap_or_default())).unwrap_or_default()
}

/// The sound from shortly before the voice until shortly after it. The model measures a sound by its own average: with a second
/// of silence around it, it wrote nothing for a short command.
fn spoken(sound: &[f32], rate: usize) -> &[f32] {
    let block = (rate / 20).max(1);
    let loud: Vec<f32> = sound.chunks(block).map(|b| b.iter().map(|x| x * x).sum::<f32>() / b.len() as f32).collect();
    let least = loud.iter().copied().fold(0.0, f32::max) * 0.0025; // a twentieth of the loudest
    let first = loud.iter().position(|l| *l > least).unwrap_or(0);
    let last = loud.iter().rposition(|l| *l > least).unwrap_or(0);
    &sound[first.saturating_sub(4) * block..((last + 7) * block).min(sound.len())]
}

/// A quiet room: the model takes it better than nothing at all.
fn hush(samples: usize) -> Vec<f32> {
    let mut x = 1u32;
    let next = |_| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x as f32 / u32::MAX as f32 - 0.5) * 0.002
    };
    (0..samples).map(next).collect()
}

impl Session {
    fn new(models: &Models, hints: &[String], doze: bool, rate: i32) -> Session {
        let hot = hotwords(hints);
        let mode = if doze { Session::asleep(models, rate) } else { Mode::Listen { said: models.sentence(&hot), woken: false } };
        Session { mode, rate, hot, names: names(hints), before: String::new(), raw: String::new(), sent: String::new(), quiet: 0, level: (0.0, 0), voice: Voice::default(), gain: Gain::default(), fresh: false }
    }

    fn asleep(models: &Models, rate: i32) -> Mode {
        // The library starts a detector anew after every 1.5 s of quiet, and right after that it is deaf for a moment. Two that are
        // not in step heard 193 of 275 calls, one alone 140. It does not hear a name right at its start either.
        let streams = [1.0, 1.08].map(|quiet| {
            let stream = models.kws.create_stream();
            stream.accept_waveform(rate, &hush((rate as f32 * quiet) as usize));
            stream
        });
        Mode::Doze { streams, ring: VecDeque::new() }
    }

    fn dozing(&self) -> bool {
        matches!(self.mode, Mode::Doze { .. })
    }

    fn set_hints(&mut self, hints: &[String]) {
        (self.hot, self.names) = (hotwords(hints), names(hints));
    }

    /// Another microphone with another rate: the library ends the process if a stream sees two.
    fn set_rate(&mut self, models: &Models, rate: i32) {
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        self.before.clone_from(&self.sent);
        self.raw.clear();
        match &mut self.mode {
            Mode::Doze { .. } => self.mode = Session::asleep(models, rate),
            Mode::Listen { said, .. } => *said = models.sentence(&self.hot),
        }
    }

    fn seconds(&self, s: f32) -> usize {
        (s * self.rate as f32) as usize
    }

    fn feed(&mut self, models: &Models, pcm: &[f32], tell: &mut dyn FnMut(Heard)) {
        // in one big piece the name and the words after it would be handled as if they came together
        for piece in pcm.chunks(self.seconds(0.1).max(1)) {
            let gain = self.gain.for_piece(piece, self.rate);
            let louder: Vec<f32> = piece.iter().map(|x| x * gain).collect();
            self.hear(models, &louder, piece, tell);
        }
    }

    fn hear(&mut self, models: &Models, pcm: &[f32], plain: &[f32], tell: &mut dyn FnMut(Heard)) {
        let kept = self.seconds(KEPT);
        // read as a whole, the room before the voice must not be louder than after it
        let sound = if matches!(models.rec, Recognizer::Many(_)) { plain } else { pcm };
        match &mut self.mode {
            Mode::Doze { streams, ring } => {
                ring.extend(sound);
                ring.drain(..ring.len().saturating_sub(kept));
                let mut called = None;
                for stream in streams.iter() {
                    stream.accept_waveform(self.rate, pcm);
                    while called.is_none() && models.kws.is_ready(stream) {
                        models.kws.decode(stream);
                        called = models.kws.get_result(stream).map(|r| r.keyword).filter(|k| !k.is_empty());
                    }
                }
                if let Some(called) = called {
                    let sound: Vec<f32> = ring.iter().copied().collect();
                    // English is asked for the name in its words later, by the window
                    if let Recognizer::Many(r) = &models.rec {
                        let words = whole(r, spoken(&sound, self.rate as usize), self.rate).0;
                        if !may_be_a_call(&words) {
                            streams.iter().for_each(|s| models.kws.reset(s));
                            return;
                        }
                    }
                    (self.level, self.voice) = ((0.0, 0), Voice::default());
                    self.loudness(&sound, &mut |_| {});
                    let mut said = models.sentence(&self.hot);
                    self.quiet = 0;
                    self.before.clear();
                    self.raw.clear();
                    self.sent.clear();
                    if matches!(said, Said::Whole(..)) {
                        // these models write the name in many ways ("LSP", "Hellfesper", in Arabic "how do I close"): only what comes after it is read
                        let stop = called == "VESPER_STOP";
                        said.take(self.rate, &sound[sound.len().saturating_sub(self.seconds(if stop { 0.0 } else { 0.3 }))..]);
                        self.before = if stop { "Vesper stop" } else { "Vesper" }.into();
                        self.sent.clone_from(&self.before);
                        tell(Heard::Words(self.sent.clone()));
                    } else {
                        said.take(self.rate, &sound);
                    }
                    self.mode = Mode::Listen { said, woken: true };
                    self.decode(models, false, tell);
                }
            }
            Mode::Listen { said, .. } => {
                said.take(self.rate, sound);
                let silent = self.loudness(pcm, tell);
                self.quiet += pcm.len();
                // at the end of the voice push_out reads it: here it would be thrown away as sound without a voice
                if !silent {
                    self.decode(models, false, tell);
                }
                // the second is for rooms so loud that the voice does not stand out
                if silent || self.fresh && self.quiet > self.seconds(0.7) {
                    let began = Instant::now();
                    self.push_out(models, tell);
                    tell(Heard::Still(began.elapsed().as_secs_f32()));
                }
                self.rest(models);
            }
        }
    }

    /// True: the voice fell silent.
    fn loudness(&mut self, pcm: &[f32], tell: &mut dyn FnMut(Heard)) -> bool {
        let step = (self.rate as usize / 20).max(1);
        let mut silent = false;
        for &x in pcm {
            self.level = (self.level.0 + x * x, self.level.1 + 1);
            if self.level.1 >= step {
                let rms = (self.level.0 / step as f32).sqrt();
                tell(Heard::Loudness(loudness(rms)));
                silent |= self.voice.fell_silent(rms);
                self.level = (0.0, 0);
            }
        }
        silent
    }

    fn decode(&mut self, models: &Models, end: bool, tell: &mut dyn FnMut(Heard)) {
        let rate = self.rate;
        let Mode::Listen { said, .. } = &mut self.mode else { return };
        if let Said::Whole(sound, read) = said {
            // nobody has spoken yet: half a second before the voice is enough
            if self.voice.soft.is_none() && !end {
                if *read == 0 {
                    sound.drain(..sound.len().saturating_sub(rate as usize / 2));
                }
                return;
            }
        }
        let Some(raw) = models.read(said, rate, end) else { return };
        if raw == self.raw {
            return;
        }
        self.raw = raw;
        let now = if models.speech == "en" { written(&self.raw, &self.names) } else { written_in_many(&self.raw, &self.names) };
        let all = [self.before.as_str(), &now].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
        if all != self.sent {
            self.sent = all.clone();
            self.quiet = 0;
            self.fresh = true;
            tell(Heard::Words(all));
        }
    }

    fn rest(&mut self, models: &Models) {
        let Mode::Listen { said, woken } = &mut self.mode else { return };
        let quiet = self.quiet as f32 / self.rate as f32;
        // reading a sentence as a whole takes longer the longer it is
        let long = matches!(said, Said::Whole(sound, read) if sound.len() == *read && *read > 20 * self.rate as usize);
        if *woken && self.sent.is_empty() && quiet > NOTHING {
            self.mode = Session::asleep(models, self.rate);
        } else if quiet > QUIET || long {
            models.next(said);
            self.before.clone_from(&self.sent);
            self.raw.clear();
            self.quiet = 0;
        }
    }

    fn next(&mut self, models: &Models) {
        if let Mode::Listen { said, woken } = &mut self.mode {
            models.next(said);
            *woken = false;
            self.before.clear();
            self.raw.clear();
            self.sent.clear();
            self.quiet = 0;
        }
    }

    /// The voice fell silent: the last words come now.
    fn push_out(&mut self, models: &Models, tell: &mut dyn FnMut(Heard)) {
        self.decode(models, true, tell);
        self.fresh = false;
    }
}

/// -50 dB is nothing, -10 dB is all; speech at a normal distance is near the middle.
fn loudness(rms: f32) -> f32 {
    ((20.0 * rms.max(1e-6).log10() + 50.0) / 40.0).clamp(0.0, 1.0)
}

/// `vesper hear`: a WAV file through the same code as the microphone, in pieces of 20 ms.
pub fn hear_file(path: &str, hints: &[String], doze: bool, real: bool) -> Result<String, String> {
    if !Path::new(path).is_file() {
        return Err(format!("no such file: {path}"));
    }
    let wave = sherpa_onnx::Wave::read(path).ok_or("not a WAV file that can be read (16-bit mono)")?;
    let mut shown = |part: f32| {
        eprint!("\rfetching the speech model: {:.0} %", part * 100.0);
        true
    };
    let loading = Instant::now();
    let models = Models::load(crate::texts::speech(), &mut shown)?;
    println!("model loaded in {:.2} s", loading.elapsed().as_secs_f32());
    let (rate, sound) = (wave.sample_rate(), wave.samples());
    let mut session = Session::new(&models, hints, doze, rate);
    let (start, mut computing, mut at) = (Instant::now(), Duration::ZERO, 0.0);
    let mut last = String::new();
    for piece in sound.chunks((rate as usize / 50).max(1)) {
        at += piece.len() as f32 / rate as f32;
        if real {
            std::thread::sleep(Duration::from_secs_f32(at).saturating_sub(start.elapsed()));
        }
        let began = Instant::now();
        let mut words = None;
        session.feed(&models, piece, &mut |h| {
            if let Heard::Words(w) = h {
                words = Some(w);
            }
        });
        computing += began.elapsed();
        if let Some(w) = words {
            println!("{at:6.2} s  (computed {:6.3} s)  {w}", computing.as_secs_f32());
            last = w;
        }
    }
    let began = Instant::now();
    session.push_out(&models, &mut |h| {
        if let Heard::Words(w) = h {
            println!("   end    (computed {:6.3} s)  {w}", (computing + began.elapsed()).as_secs_f32());
            last = w;
        }
    });
    computing += began.elapsed();
    let slept = if session.dozing() { " (the name was not heard)" } else { "" };
    Ok(format!("heard: {last}{slept}\n{at:.2} s of sound, computed in {:.3} s", computing.as_secs_f32()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn other_talk_is_no_call() {
        for words in ["LSP", "", "كيف أسكر؟", "Hi Festa.", "und dann sagte ich Hey Vesper", "потом я сказал эй веспер"] {
            assert!(may_be_a_call(words), "{words}");
        }
        for words in ["El micrófono no está permitido.", "a la que volver. Lo ha pasado al", "Aucun moniteur n'est partagé"] {
            assert!(!may_be_a_call(words), "{words}");
        }
    }

    #[test]
    fn hints_are_what_the_model_can_spell() {
        assert_eq!(phrase("Notepad++").as_deref(), Some("NOTEPAD"));
        assert_eq!(phrase("7-Zip: a#b").as_deref(), Some("SEVEN ZIP A B"));
        assert_eq!((phrase("الإعدادات"), phrase("José"), phrase("ab"), phrase("")), (None, None, None, None));
        assert_eq!(hotwords(&list(&["PowerPoint", "Vesper"])), "VESPER\nHEY VESPER\nPOWERPOINT\nPOWER POINT");
        let many: Vec<String> = (0..500).map(|i| format!("app{}", "x".repeat(i % 30) + &char::from(b'a' + (i % 26) as u8).to_string())).collect();
        assert!(hotwords(&many).lines().count() <= 200);
    }

    #[test]
    fn words_are_written_as_names_are() {
        let names = names(&list(&["PowerPoint", "VS Code", "Notepad++", "1Password"]));
        assert_eq!(written("HEY VESPER OPEN POWER POINT AND V S CODE", &names), "hey Vesper open PowerPoint and VS Code");
        assert_eq!(written("OPEN NOTEPAD THEN ONE PASSWORD I'M DONE", &names), "open notepad then 1Password I'm done");
        assert_eq!(written("", &names), "");
    }

    #[test]
    fn words_after_a_second_are_whole() {
        let cut = |all: &[(&str, f32)]| {
            let (tokens, times): (Vec<String>, Vec<f32>) = all.iter().map(|(t, at)| (t.to_string(), *at)).unzip();
            after(&tokens, &times, 2.0)
        };
        assert_eq!(cut(&[(" quel", 1.0), ("que", 1.2), (" chose", 1.5), (".", 2.1), (" O", 1.9), ("uvre", 2.2), (" Chrome", 2.6), (".", 2.9)]).as_deref(), Some("Ouvre Chrome."));
        assert_eq!(cut(&[(" tun", 1.5), (".", 1.8), (" Zu", 2.2), ("rück", 2.4)]).as_deref(), Some("Zurück"));
        assert_eq!((cut(&[(" tun", 1.5), (".", 2.3)]), cut(&[])), (None, None));
    }

    #[test]
    fn other_languages_keep_their_own_writing() {
        let names = names(&list(&["PowerPoint", "Notepad++", "Chrome"]));
        let w = |raw: &str| written_in_many(raw, &names);
        assert_eq!(w("Hey vesper, öffne chrome."), "Hey Vesper, öffne Chrome");
        assert_eq!(w("<de> Öffne Power Point und schließe Excel!"), "Öffne PowerPoint und schließe Excel!");
        assert_eq!((w("افتح الإعدادات"), w("Warte..."), w("")), ("افتح الإعدادات".into(), "Warte...".into(), "".into()));
        assert_eq!(w("Power. Point"), "Power. Point");
    }

    #[test]
    fn loudness_moves_the_bat() {
        assert!(loudness(0.0) == 0.0 && loudness(1.0) == 1.0 && (0.3..0.7).contains(&loudness(0.03)));
    }

    #[test]
    fn a_quiet_microphone_is_made_louder() {
        let mut g = Gain::default();
        let mut hear = |peak: f32, seconds: usize| (0..seconds * 10).map(|_| g.for_piece(&[peak, -peak / 2.0].repeat(800), 16000)).last().unwrap();
        assert_eq!(hear(0.0, 5), 25.0);
        assert_eq!(hear(0.07, 1), 10.0);
        assert_eq!(hear(0.9, 1), 1.0, "a loud one stays as it is");
        assert!(hear(0.05, 1) < 2.0 && hear(0.05, 15) == 14.0, "back to the quiet one slowly");
    }

    #[test]
    fn the_quiet_around_a_voice_is_cut_off() {
        let sound = [vec![0.001; 16000], vec![0.3; 8000], vec![0.001; 16000]].concat();
        let voice = spoken(&sound, 16000);
        assert_eq!((voice.len(), voice[3199], voice[3200]), (3200 + 8000 + 4800, 0.001, 0.3));
        assert_eq!((spoken(&[0.1; 900], 16000).len(), spoken(&[], 16000).len()), (900, 0));
    }

    #[test]
    fn a_voice_falls_silent_once() {
        let mut v = Voice::default();
        let mut hear = |rms: f32, blocks: usize| (0..blocks).filter(|_| v.fell_silent(rms)).count();
        assert_eq!(hear(0.0, 40) + hear(0.001, 40), 0, "nothing was said");
        assert_eq!(hear(0.1, 10) + hear(0.004, 5) + hear(0.05, 3), 0, "a short gap in a sentence");
        assert_eq!((hear(0.004, 6), hear(0.004, 100)), (1, 0));
        assert_eq!((hear(0.02, 5), hear(0.0005, 20)), (0, 1), "the same person, softer");
    }

    #[test]
    fn fetches_only_whole_files() {
        let dir = std::env::temp_dir().join(format!("vesper-ear-{}", std::process::id()));
        let from = dir.join("from");
        std::fs::create_dir_all(&from).unwrap();
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(from.join("a.bin"), &bytes).unwrap();
        let sha = hex(&Sha256::digest(&bytes));
        let base = format!("file:///{}/", from.display().to_string().replace('\\', "/").trim_start_matches('/'));
        let to = dir.join("مجلد é");
        let mut parts = vec![];
        let good = [("a.bin", bytes.len() as u64, sha.as_str())];
        fetch(&to, &base, &good, bytes.len() as u64, &mut |p| {
            parts.push(p);
            true
        })
        .unwrap();
        assert!(std::fs::read(to.join("a.bin")).unwrap() == bytes && parts.last() == Some(&1.0));
        // a part of it is there already
        std::fs::rename(to.join("a.bin"), to.join("whole")).unwrap();
        std::fs::write(to.join("a.bin.part"), &bytes[..70_000]).unwrap();
        fetch(&to, &base, &good, bytes.len() as u64, &mut |_| true).unwrap();
        assert!(std::fs::read(to.join("a.bin")).unwrap() == bytes);
        std::fs::remove_file(to.join("a.bin")).unwrap();
        let wrong = [("a.bin", bytes.len() as u64, "00")];
        assert!(fetch(&to, &base, &wrong, bytes.len() as u64, &mut |_| true).unwrap_err().contains("damaged"));
        assert!(!to.join("a.bin").exists() && !to.join("a.bin.part").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
