//! Reads the original game from its owner's disc: a copy of the disc (.iso), the Trickshot.exe on it, a folder or drive
//! that holds it, or a folder where the original is installed. Nothing here writes or runs anything.
//!
//! Layers: disc image > Trickshot.exe > Microsoft cabinet > InstallShield 6 cabinets > the game's files.
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// The edition this remaster knows: its letters are measured at fixed places in the program.
const EXE: &str = "ab629095c1b11bcfa9763f44ee7e6d90884f1517c3691b8ab6a377d07477a690";

pub struct Disc {
    /// By lower-case name, as in "gfx/menu.pcx".
    files: BTreeMap<String, Vec<u8>>,
}

const DAMAGED: &str = "The disc copy is damaged or not complete.";

fn u16_(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}
fn u32_(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Adds one deflated block to `out`; it may refer back to what is there already.
fn inflate(z: &[u8], out: &mut Vec<u8>, most: usize) -> Option<usize> {
    use miniz_oxide::inflate::core::{decompress, inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF, DecompressorOxide};
    use miniz_oxide::inflate::TINFLStatus;
    let start = out.len();
    out.resize(start + most, 0);
    let (s, _, n) = decompress(&mut DecompressorOxide::new(), z, out, start, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF);
    out.truncate(start + n);
    (s == TINFLStatus::Done).then_some(n)
}

/// The files of a one-folder MSZIP cabinet.
fn cabinet(b: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
    let (files, folders, count, flags) = (u32_(b, 16)?, u16_(b, 26)?, u16_(b, 28)?, u16_(b, 30)?);
    if b.get(..4)? != b"MSCF" || folders != 1 || flags != 0 || count > 100 {
        return None;
    }
    let (mut at, blocks, kind) = (u32_(b, 36)?, u16_(b, 40)?, u16_(b, 42)?);
    if kind & 15 != 1 {
        return None;
    }
    let mut all = Vec::new();
    for _ in 0..blocks {
        let (packed, size) = (u16_(b, at + 4)?, u16_(b, at + 6)?);
        let z = b.get(at + 8..at + 8 + packed)?.strip_prefix(b"CK")?;
        if inflate(z, &mut all, size)? != size {
            return None;
        }
        at += 8 + packed;
    }
    let mut out = BTreeMap::new();
    let mut at = files;
    for _ in 0..count {
        let (size, from) = (u32_(b, at)?, u32_(b, at + 4)?);
        let name = b.get(at + 16..)?.split(|c| *c == 0).next()?;
        at += 17 + name.len();
        let name = String::from_utf8_lossy(name).replace('\\', "/").to_lowercase();
        out.insert(name.rsplit('/').next()?.into(), all.get(from..from.checked_add(size)?)?.to_vec());
    }
    Some(out)
}

/// The files of an InstallShield 6 set: `data1.hdr` lists what lies in `data1.cab`, `data2.cab`...
fn shield(set: &BTreeMap<String, Vec<u8>>) -> Option<BTreeMap<String, Vec<u8>>> {
    let h = set.get("data1.hdr")?;
    let d = u32_(h, 12)?;
    let t = d + u32_(h, d + 0xc)?;
    let (count, table) = (u32_(h, d + 0x28)?, t + u32_(h, d + 0x2c)?);
    let text = |at: usize| Some(String::from_utf8_lossy(h.get(at..)?.split(|c| *c == 0).next()?).into_owned());
    // Where a volume says its first and last files begin, and how long the parts are.
    let volume = |n: usize| -> Option<(&Vec<u8>, Vec<usize>)> {
        let b: &Vec<u8> = set.get(&format!("data{n}.cab"))?;
        let v: Option<Vec<usize>> = (0..16).map(|i| u32_(b, 20 + i * 4)).collect();
        Some((b, v?))
    };
    let mut out = BTreeMap::new();
    let mut names: BTreeMap<usize, String> = BTreeMap::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for i in 0..count.min(10_000) {
        let p = table + i * 0x57;
        let (flags, size, packed, at) = (u16_(h, p)?, u32_(h, p + 2)?, u32_(h, p + 10)?, u32_(h, p + 18)?);
        let (name, dir, linked, mut vol) = (u32_(h, p + 58)?, u16_(h, p + 62)?, *h.get(p + 84)?, u16_(h, p + 85)?);
        if flags & 8 != 0 || name == 0 || at == 0 || size > 64 << 20 {
            continue;
        }
        let dir = text(t + u32_(h, t + 4 * dir)?)?;
        let mut name = format!("{dir}/{}", text(t + name)?).replace('\\', "/").trim_start_matches('/').to_lowercase();
        // The texts are there once for each language, English second.
        if name.starts_with("txt/") {
            let n = seen.entry(name.clone()).or_insert(0);
            *n += 1;
            if *n != 2 {
                name = format!("other{n}/{name}");
            }
        }
        if linked & 1 != 0 {
            // Same as an earlier file.
            let mut j = i;
            while h.get(table + j * 0x57 + 84)? & 1 != 0 {
                j = Some(u32_(h, table + j * 0x57 + 76)?).filter(|k| *k < j)?;
            }
            let same: &Vec<u8> = out.get(names.get(&j)?)?;
            let same = same.clone();
            out.insert(name.clone(), same);
            names.insert(i, name);
            continue;
        }
        let need = if flags & 4 != 0 { packed } else { size };
        let mut data: Vec<u8> = Vec::with_capacity(need);
        if flags & 1 != 0 {
            // Continues in the next volume.
            while data.len() < need {
                let (b, v) = volume(vol)?;
                let k = if flags & 4 != 0 { 2 } else { 0 };
                let (from, len) = if i == v[3] && v[10] != 0 { (v[10], v[12 + k]) } else { (v[4], v[6 + k]) };
                if len == 0 {
                    return None;
                }
                data.extend(b.get(from..from + len)?);
                vol += 1;
            }
        } else {
            data.extend(volume(vol)?.0.get(at..at + need)?);
        }
        if flags & 2 != 0 {
            for (k, c) in data.iter_mut().enumerate() {
                *c = (*c ^ 0xd5).rotate_right(2).wrapping_sub((k % 0x47) as u8);
            }
        }
        if flags & 4 != 0 {
            let (z, mut at): (Vec<u8>, usize) = (std::mem::take(&mut data), 0);
            while at < z.len() {
                let len: usize = u16_(&z, at)?;
                // Each block stands alone.
                let mut one = Vec::new();
                inflate(z.get(at + 2..at + 2 + len)?, &mut one, 1 << 16)?;
                data.extend(one);
                at += 2 + len;
            }
        }
        if data.len() != size {
            return None;
        }
        out.insert(name.clone(), data);
        names.insert(i, name);
    }
    Some(out)
}

fn folder(dir: &Path, name: &str, files: &mut BTreeMap<String, Vec<u8>>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = format!("{name}{}", e.file_name().to_string_lossy().to_lowercase());
        if e.path().is_dir() {
            if name.len() < 20 {
                folder(&e.path(), &format!("{n}/"), files);
            }
        } else if e.metadata().is_ok_and(|m| m.len() < 64 << 20) {
            if let Ok(d) = std::fs::read(e.path()) {
                files.insert(n, d);
            }
        }
    }
}

impl Disc {
    pub fn open(path: &Path) -> Result<Disc, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.is_dir() {
            let inside = |n: &str| std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(n)));
            if inside("gfx").is_some() && inside("audio").is_some() {
                let mut files = BTreeMap::new();
                folder(path, "", &mut files);
                return Disc { files }.checked();
            }
            return match inside("trickshot.exe") {
                Some(p) => Disc::open(&p),
                None => Err("There is no Trickshot in this folder.".into()),
            };
        }
        if meta.len() > 1 << 30 {
            return Err("This file is too large to be the Trickshot disc.".into());
        }
        let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        // The cabinet lies in one piece in the program, and the program in one piece on the disc.
        let mut damaged = false;
        for at in b.windows(4).enumerate().filter(|(_, w)| *w == b"MSCF").map(|(i, _)| i) {
            match cabinet(&b[at..]) {
                Some(set) if set.contains_key("data1.hdr") => match shield(&set) {
                    Some(files) if files.contains_key("trickshot.exe") => return Disc { files }.checked(),
                    _ => damaged = true,
                },
                _ => damaged |= u32_(&b, at + 8).is_some_and(|n| n > 15_000_000 && n < 17_000_000),
            }
        }
        Err(if damaged { DAMAGED } else { "This is not the Trickshot disc." }.into())
    }

    fn checked(self) -> Result<Disc, String> {
        let exe = self.files.get("trickshot.exe").ok_or("There is no Trickshot here.")?;
        let sum: String = Sha256::digest(exe).iter().map(|b| format!("{b:02x}")).collect();
        if sum != EXE {
            return Err("This is another edition of Trickshot. Only the one from 2003 by Phoenix Games is supported.".into());
        }
        for n in ["gfx/menu.pcx", "gfx/balls1.gfx", "audio/click.wav", "txt/src/menu.txt"] {
            if !self.files.contains_key(n) {
                return Err(DAMAGED.into());
            }
        }
        Ok(self)
    }
    pub fn get(&self, name: &str) -> Result<&[u8], String> {
        self.files.get(name).map(Vec::as_slice).ok_or_else(|| format!("{name} is missing on the disc."))
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }
}

/// Places where the disc often is: a drive, or a copy among the downloads.
pub fn find() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        places.extend(('D'..='Z').map(|d| PathBuf::from(format!("{d}:\\"))));
    } else {
        for up in ["/run/media", "/media", "/mnt"] {
            for e in std::fs::read_dir(up).into_iter().flatten().flatten() {
                places.push(e.path());
                places.extend(std::fs::read_dir(e.path()).into_iter().flatten().flatten().map(|e| e.path()));
            }
        }
    }
    if let Some(h) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        places.extend(["Downloads", "Desktop", ""].map(|d| PathBuf::from(&h).join(d)));
    }
    let good = |p: &PathBuf| Disc::open(p).is_ok();
    places.iter().find_map(|d| {
        let mut all: Vec<PathBuf> = std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).collect();
        all.sort();
        all.into_iter().filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            n.contains("trickshot") && (n.ends_with(".iso") || n == "trickshot.exe") && p.is_file()
        }).find(good)
    })
}
