//! KDE's clipboard, the way clipboard managers use it: its portal tells only of what is new, and before Frameworks 6.30 no app
//! gets a picture that came through the portal. This is Wayland's own language: object, request, arguments in fours of bytes.
use super::portal::{Content, waiting};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, recvmsg, sendmsg};
use std::collections::{HashMap, VecDeque};
use std::io::{IoSlice, IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// Klipper marks with it what it puts on an empty clipboard. KWin ignores such an offer while something else is there.
const FILLS_IN: &str = "application/x-kde-onlyReplaceEmpty";

// the numbers of the objects, in the order in which they come to be
const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const LISTED: u32 = 3;
const SEAT: u32 = 4;
const MANAGER: u32 = 5;
const DEVICE: u32 = 6;
const TOLD: u32 = 7;
const SOURCE: u32 = 8;

pub struct Clip {
    socket: UnixStream,
    heard: Vec<u8>,
    pipes: VecDeque<OwnedFd>,
    /// what lies there: its object, and its kinds
    on: u32,
    pub kinds: Vec<String>,
}

fn word(n: u32) -> Vec<u8> {
    n.to_ne_bytes().into()
}
fn string(s: &str) -> Vec<u8> {
    let mut all = [&word(s.len() as u32 + 1), s.as_bytes()].concat();
    all.resize(4 + (s.len() / 4 + 1) * 4, 0);
    all
}
fn number(from: &[u8]) -> Option<u32> {
    Some(u32::from_ne_bytes(from.get(..4)?.try_into().ok()?))
}
fn text(from: &[u8]) -> Option<String> {
    let end = 4 + (number(from)? as usize).checked_sub(1)?;
    String::from_utf8(from.get(4..end)?.to_vec()).ok()
}

impl Clip {
    fn new(socket: UnixStream) -> Self {
        Self { socket, heard: vec![], pipes: VecDeque::new(), on: 0, kinds: vec![] }
    }

    fn tell(&self, object: u32, request: u32, args: &[Vec<u8>], pipe: Option<&OwnedFd>) -> Option<()> {
        let args = args.concat();
        let all = [word(object), word((args.len() as u32 + 8) << 16 | request), args].concat();
        let pipes: Vec<_> = pipe.iter().map(|p| p.as_fd()).collect();
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut more = SendAncillaryBuffer::new(&mut space);
        if !pipes.is_empty() {
            more.push(SendAncillaryMessage::ScmRights(&pipes));
        }
        let sent = sendmsg(&self.socket, &[IoSlice::new(&all)], &mut more, SendFlags::NOSIGNAL).ok()?;
        (&self.socket).write_all(&all[sent..]).ok()
    }

    /// Object, event, arguments.
    fn next(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        loop {
            if let (Some(object), Some(about)) = (number(&self.heard), self.heard.get(4..).and_then(number)) {
                let size = (about >> 16) as usize;
                if size < 8 {
                    return None;
                }
                if self.heard.len() >= size {
                    let args = self.heard.drain(..size).skip(8).collect();
                    return Some((object, about & 0xffff, args));
                }
            }
            let mut piece = [0; 4096];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(28))];
            let mut more = RecvAncillaryBuffer::new(&mut space);
            let got = recvmsg(&self.socket, &mut [IoSliceMut::new(&mut piece)], &mut more, RecvFlags::CMSG_CLOEXEC).ok()?.bytes;
            for m in more.drain() {
                if let RecvAncillaryMessage::ScmRights(pipes) = m {
                    self.pipes.extend(pipes);
                }
            }
            if got == 0 {
                return None;
            }
            self.heard.extend(&piece[..got]);
        }
    }

    pub fn open() -> Option<Self> {
        let path = std::path::Path::new(&std::env::var_os("XDG_RUNTIME_DIR")?).join(std::env::var_os("WAYLAND_DISPLAY")?);
        let mut clip = Self::new(UnixStream::connect(path).ok()?);
        clip.socket.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        clip.tell(DISPLAY, 1, &[word(REGISTRY)], None)?;
        clip.tell(DISPLAY, 0, &[word(LISTED)], None)?;
        let (mut seat, mut manager) = (None, None);
        loop {
            match clip.next()? {
                (REGISTRY, 0, about) => match (number(&about)?, text(&about[4..])?) {
                    (n, name) if name == "wl_seat" => seat = Some(n),
                    // "ext_" is the newer name of "zwlr_", they are used alike
                    (n, name) if name.ends_with("_data_control_manager_v1") => manager = Some((n, name)),
                    _ => {}
                },
                (LISTED, ..) => break,
                _ => {}
            }
        }
        let (manager, name) = manager?;
        clip.tell(REGISTRY, 0, &[word(seat?), string("wl_seat"), word(1), word(SEAT)], None)?;
        clip.tell(REGISTRY, 0, &[word(manager), string(&name), word(1), word(MANAGER)], None)?;
        clip.tell(MANAGER, 1, &[word(DEVICE), word(SEAT)], None)?;
        clip.tell(DISPLAY, 0, &[word(TOLD)], None)?;
        let mut offers: HashMap<u32, Vec<String>> = HashMap::new();
        loop {
            match clip.next()? {
                (DISPLAY, 0, _) => return None, // an error
                (DEVICE, 0, offer) => drop(offers.insert(number(&offer)?, vec![])),
                (DEVICE, 1, offer) => clip.on = number(&offer)?,
                (TOLD, ..) => break,
                (offer, 0, kind) => offers.get_mut(&offer).into_iter().for_each(|o| o.extend(text(&kind))),
                _ => {}
            }
        }
        clip.kinds = offers.remove(&clip.on).unwrap_or_default();
        clip.kinds.retain(|k| k != FILLS_IN);
        Some(clip)
    }

    /// Asks the app for one kind of what lies there.
    pub fn read(&self, kind: &str) -> Option<std::fs::File> {
        let (from, to) = std::io::pipe().ok()?;
        self.tell(self.on, 0, &[string(kind)], Some(&to.into()))?;
        Some(OwnedFd::from(from).into())
    }
}

/// Puts this on the clipboard and hands it to the apps that ask, until something else is there.
pub fn offer(content: Content) -> Option<()> {
    let mut clip = Clip::open()?;
    clip.socket.set_read_timeout(None).ok()?;
    if content.is_empty() {
        return clip.tell(DEVICE, 0, &[word(0)], None);
    }
    clip.tell(MANAGER, 0, &[word(SOURCE)], None)?;
    for kind in content.keys() {
        clip.tell(SOURCE, 0, &[string(kind)], None)?;
    }
    clip.tell(DEVICE, 0, &[word(SOURCE)], None)?;
    std::thread::spawn(move || {
        loop {
            match clip.next() {
                Some((SOURCE, 0, kind)) => {
                    let (Some(to), Some(content)) = (clip.pipes.pop_front(), text(&kind).and_then(|k| content.get(&k).cloned())) else { continue };
                    // on its own: an app that does not read to the end must not hold up the others
                    std::thread::spawn(move || waiting(to.into()).write_all(&content));
                }
                None | Some((SOURCE, 1, _) | (DISPLAY, 0, _)) => break,
                _ => {}
            }
        }
    });
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_wayland() {
        let (a, b) = UnixStream::pair().unwrap();
        let (here, mut there) = (Clip::new(a), Clip::new(b));
        let (_from, to) = std::io::pipe().unwrap();
        for kind in ["image/png", "text/html...", ""] {
            here.tell(SOURCE, 0, &[string(kind)], Some(&to.try_clone().unwrap().into())).unwrap();
        }
        for kind in ["image/png", "text/html...", ""] {
            let (object, event, args) = there.next().unwrap();
            assert_eq!((object, event, args.len() % 4, text(&args).as_deref()), (SOURCE, 0, 0, Some(kind)));
        }
        assert_eq!(there.pipes.len(), 3);
        drop(here);
        assert!(there.next().is_none());
    }
}
