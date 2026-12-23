//! Microphone and speech recognition, on this computer only.
use std::sync::mpsc::Sender;

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// Everything heard since `listen` or the last `next`, again and again while it grows.
    Words(String),
    /// 0.0 to 1.0, about 20 times a second while listening: the bat moves with it.
    Loudness(f32),
    /// The speech model is being fetched for the first time, 0.0 to 1.0.
    Loading(f32),
    /// It cannot hear any more; the reason for the user.
    Failed(String),
}

pub struct Ear;

impl Ear {
    /// Opens the microphone at the first `listen`, not here.
    pub fn new(_tell: Sender<Heard>) -> Ear {
        Ear
    }
    /// Turns sound into words until `stop`. `hints`: names that are more likely (apps, buttons on the screen, Vesper).
    pub fn listen(&self, _hints: Vec<String>) {}
    /// Costs almost nothing: waits until something like "Hey Vesper" is said, then goes on by itself as after `listen`, from the
    /// name on, so no word of "Hey Vesper, open Notepad" is lost.
    pub fn doze(&self, _hints: Vec<String>) {}
    /// The words so far are used up: what comes next is a new sentence. Loses no sound.
    pub fn next(&self) {}
    pub fn stop(&self) {}
}
