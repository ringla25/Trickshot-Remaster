//! Sound mixer.
use crate::device::{Device, RATE};
use crate::ui::Sound;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

const CHUNK: usize = 480;

struct Clip {
    rate: f32,
    channels: usize,
    data: Vec<i16>,
}

/// 16-bit PCM WAV only, which is all the game ships.
fn wav(path: &Path) -> Option<Clip> {
    let b = std::fs::read(path).ok()?;
    let word = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    (b.get(..4)? == b"RIFF" && b.get(8..12)? == b"WAVE").then_some(())?;
    let (mut at, mut rate, mut channels) = (12, 0, 0);
    loop {
        let (id, size) = (b.get(at..at + 4)?, word(at + 4)? as usize);
        let body = at + 8;
        if id == b"fmt " {
            let f = word(body)?;
            channels = (f >> 16) as usize;
            rate = word(body + 4)?;
            (f & 0xffff == 1 && word(body + 12)? >> 16 == 16 && (1..=2).contains(&channels) && rate > 0).then_some(())?;
        } else if id == b"data" {
            (channels > 0).then_some(())?;
            let end = body.saturating_add(size).min(b.len());
            let data = b[body..end].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
            return Some(Clip { rate: rate as f32, channels, data });
        }
        at = body.checked_add(size)?.checked_add(size & 1)?;
    }
}

enum Msg {
    Play(Sound),
    /// How loud, and which of the two lists.
    Hush(bool),
}

pub struct Audio {
    tx: Option<Sender<Msg>>,
}

struct Voice {
    clip: String,
    at: f32,
    volume: f32,
}

impl Audio {
    pub fn silent() -> Self {
        Audio { tx: None }
    }
    /// Plays nothing; the second part returns what was asked for since the last call.
    pub fn tapped() -> (Self, impl Fn() -> Vec<Sound>) {
        let (tx, rx) = channel();
        let heard = move || rx.try_iter().filter_map(|m| if let Msg::Play(s) = m { Some(s) } else { None }).collect();
        (Audio { tx: Some(tx) }, heard)
    }
    pub fn open(data: &Path) -> Self {
        let (tx, rx) = channel();
        let data = data.to_path_buf();
        std::thread::spawn(move || run(&data, rx));
        Audio { tx: Some(tx) }
    }
    pub fn play(&self, s: Sound) {
        if let Some(t) = &self.tx {
            let _ = t.send(Msg::Play(s));
        }
    }
    /// Everything quiet for a while.
    pub fn hush(&self, on: bool) {
        if let Some(t) = &self.tx {
            let _ = t.send(Msg::Hush(on));
        }
    }
}

fn run(data: &Path, rx: Receiver<Msg>) {
    let files = |dir: &str| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(data.join(dir)).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.retain(|p| p.extension().is_some_and(|e| e == "wav"));
        v.sort();
        v
    };
    let clips: HashMap<String, Clip> =
        files("sound").iter().filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), wav(p)?))).collect();
    let (mut hush, mut level) = (false, 1.0f32);
    let mut device = match Device::open() {
        Ok(d) => d,
        Err(e) => return eprintln!("{e}; playing without sound"),
    };
    let mut voices: Vec<Voice> = Vec::new();
    loop {
        loop {
            match rx.try_recv() {
                Ok(Msg::Play(s)) if voices.len() < 24 && clips.contains_key(s.name) => {
                    voices.push(Voice { clip: s.name.into(), at: 0.0, volume: s.volume })
                }
                Ok(Msg::Play(_)) => {}
                Ok(Msg::Hush(on)) => hush = on,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => return,
            }
        }
        // A quarter of a second from silence to full.
        let step = CHUNK as f32 / RATE as f32 * 4.0;
        level += (if hush { 0.0 } else { 1.0 } - level).clamp(-step, step);
        let mut mix = [0f32; CHUNK * 2];
        let mut add = |c: &Clip, at: &mut f32, vol: f32| -> bool {
            let step = c.rate / RATE as f32;
            let len = c.data.len() / c.channels;
            for out in mix.chunks_exact_mut(2) {
                let i = *at as usize;
                if i + 1 >= len {
                    return false;
                }
                let f = at.fract();
                for (ch, o) in out.iter_mut().enumerate() {
                    let s = |k: usize| c.data[k * c.channels + ch % c.channels] as f32;
                    *o += (s(i) * (1.0 - f) + s(i + 1) * f) * vol;
                }
                *at += step;
            }
            true
        };
        voices.retain_mut(|v| add(&clips[&v.clip], &mut v.at, v.volume));
        let pcm16: Vec<i16> = mix.iter().map(|s| (s * level).clamp(-32768.0, 32767.0) as i16).collect();
        if let Err(e) = device.write(&pcm16) {
            return eprintln!("{e}; playing without sound");
        }
    }
}
