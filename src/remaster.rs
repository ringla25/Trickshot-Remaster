//! Turns the original's files into the pictures, texts and sounds this game reads, on its owner's computer.
//!
//! `minimal` takes the pictures as they are. `Remake` has two halves around an upscaler (see `tools.rs`): `before`
//! writes what it should enlarge four times, `after` turns the result into the game's data.
use crate::disc::Disc;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

type Res<T> = Result<T, String>;

/// 8-bit picture with `n` values a pixel.
#[derive(Clone, PartialEq, Debug)]
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub n: usize,
    pub px: Vec<u8>,
}

fn clip(v: f32) -> u8 {
    v.clamp(0.0, 255.0) as u8
}

impl Pic {
    pub fn new(w: usize, h: usize, n: usize) -> Pic {
        Pic { w, h, n, px: vec![0; w * h * n] }
    }
    pub fn load(path: &Path) -> Res<Pic> {
        let bad = |e: String| format!("{}: {e}", path.display());
        let f = std::fs::File::open(path).map_err(|e| bad(e.to_string()))?;
        Self::decode(std::io::BufReader::new(f)).map_err(bad)
    }
    pub fn decode(r: impl std::io::BufRead + std::io::Seek) -> Res<Pic> {
        let mut r = png::Decoder::new(r).read_info().map_err(|e| e.to_string())?;
        let mut px = vec![0; r.output_buffer_size().ok_or("too large")?];
        let i = r.next_frame(&mut px).map_err(|e| e.to_string())?;
        if i.bit_depth != png::BitDepth::Eight {
            return Err("an unexpected kind of picture".into());
        }
        px.truncate(i.buffer_size());
        Ok(Pic { w: i.width as usize, h: i.height as usize, n: i.color_type.samples(), px })
    }
    pub fn save(&self, path: &Path) -> Res<()> {
        let go = || -> Result<(), Box<dyn std::error::Error>> {
            let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), self.w as u32, self.h as u32);
            e.set_color([png::ColorType::Grayscale, png::ColorType::Grayscale, png::ColorType::Rgb, png::ColorType::Rgba][self.n - 1]);
            e.set_depth(png::BitDepth::Eight);
            e.set_compression(png::Compression::Balanced);
            let mut w = e.write_header()?;
            w.write_image_data(&self.px)?;
            w.finish()?;
            Ok(())
        };
        go().map_err(|e| format!("{}: {e}", path.display()))
    }
    fn rgb(self) -> Pic {
        match self.n {
            4 => Pic { n: 3, px: self.px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect(), ..self },
            1 => Pic { n: 3, px: self.px.iter().flat_map(|p| [*p; 3]).collect(), ..self },
            _ => self,
        }
    }
    fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Pic {
        let n = self.n;
        Pic { w, h, n, px: (y..y + h).flat_map(|r| self.px[(r * self.w + x) * n..(r * self.w + x + w) * n].iter().copied()).collect() }
    }
    fn paste(&mut self, p: &Pic, x: usize, y: usize) {
        for r in 0..p.h {
            let to = ((y + r) * self.w + x) * self.n;
            self.px[to..to + p.w * p.n].copy_from_slice(&p.px[r * p.w * p.n..(r + 1) * p.w * p.n]);
        }
    }
    /// Repeats the picture around itself, so that the seam is enlarged like any other place.
    fn wrap(&self, dx: usize, dy: usize) -> Pic {
        let mut o = Pic::new(self.w + 2 * dx, self.h + 2 * dy, self.n);
        for y in 0..o.h {
            for x in 0..o.w {
                let from = ((y + self.h - dy) % self.h * self.w + (x + self.w - dx) % self.w) * self.n;
                let to = (y * o.w + x) * self.n;
                o.px[to..to + self.n].copy_from_slice(&self.px[from..from + self.n]);
            }
        }
        o
    }
    fn grey(&self) -> Vec<u8> {
        self.px.chunks_exact(self.n).map(|p| ((p[0] as u32 * 19595 + p[1] as u32 * 38470 + p[2] as u32 * 7471 + 0x8000) >> 16) as u8).collect()
    }
    /// 1 where the original has anything but black, which it uses for "nothing here".
    fn solid(&self) -> Vec<bool> {
        self.px.chunks_exact(self.n).map(|p| p[..3].iter().any(|c| *c > 0)).collect()
    }
    fn with_alpha(&self, a: &[u8]) -> Pic {
        Pic { w: self.w, h: self.h, n: 4, px: self.px.chunks_exact(self.n).zip(a).flat_map(|(p, a)| [p[0], p[1], p[2], *a]).collect() }
    }
}

#[derive(Clone, Copy)]
pub enum Filter {
    Linear,
    Cubic,
    Lanczos,
}

/// For every new pixel: where its sources start, and their weights.
fn weights(from: usize, to: usize, f: Filter) -> Vec<(usize, Vec<f64>)> {
    let scale = from as f64 / to as f64;
    let wide = scale.max(1.0);
    let reach = match f {
        Filter::Linear => 1.0,
        Filter::Cubic => 2.0,
        Filter::Lanczos => 3.0,
    } * wide;
    let sinc = |x: f64| if x == 0.0 { 1.0 } else { (x * std::f64::consts::PI).sin() / (x * std::f64::consts::PI) };
    let shape = |x: f64| {
        let x = x.abs();
        match f {
            Filter::Linear => (1.0 - x).max(0.0),
            Filter::Cubic if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
            Filter::Cubic if x < 2.0 => (((x - 5.0) * x + 8.0) * x - 4.0) * -0.5,
            Filter::Lanczos if x < 3.0 => sinc(x) * sinc(x / 3.0),
            _ => 0.0,
        }
    };
    (0..to)
        .map(|i| {
            let mid = (i as f64 + 0.5) * scale;
            let a = (mid - reach + 0.5).max(0.0) as usize;
            let b = ((mid + reach + 0.5) as usize).min(from);
            let w: Vec<f64> = (a..b).map(|k| shape((k as f64 - mid + 0.5) / wide)).collect();
            let sum: f64 = w.iter().sum();
            (a, w.into_iter().map(|v| v / sum).collect())
        })
        .collect()
}

/// Resizes planes of numbers: columns first, then rows; `round` is applied after each.
fn resized(px: &[f32], (w, h, n): (usize, usize, usize), nw: usize, nh: usize, f: Filter, round: fn(f32) -> f32) -> Vec<f32> {
    let mut mid = px.to_vec();
    if nw != w {
        let k = weights(w, nw, f);
        mid = vec![0.0; nw * h * n];
        for y in 0..h {
            for (x, (a, k)) in k.iter().enumerate() {
                for c in 0..n {
                    let s: f64 = k.iter().enumerate().map(|(i, k)| px[(y * w + a + i) * n + c] as f64 * k).sum();
                    mid[(y * nw + x) * n + c] = round(s as f32);
                }
            }
        }
    }
    if nh == h {
        return mid;
    }
    let mut out = vec![0.0; nw * nh * n];
    let row = nw * n;
    for (y, (a, k)) in weights(h, nh, f).iter().enumerate() {
        let mut sum = vec![0f64; row];
        for (i, k) in k.iter().enumerate() {
            for (s, v) in sum.iter_mut().zip(&mid[(a + i) * row..]) {
                *s += *v as f64 * k;
            }
        }
        out[y * row..(y + 1) * row].iter_mut().zip(sum).for_each(|(o, s)| *o = round(s as f32));
    }
    out
}
pub fn resize(p: &Pic, w: usize, h: usize, f: Filter) -> Pic {
    let px: Vec<f32> = p.px.iter().map(|v| *v as f32).collect();
    let px = resized(&px, (p.w, p.h, p.n), w, h, f, |v| (v + 0.5).floor().clamp(0.0, 255.0));
    Pic { w, h, n: p.n, px: px.into_iter().map(|v| v as u8).collect() }
}

/// Three box blurs that together come close to a bell of width `r`.
fn soft(px: &[u8], w: usize, h: usize, r: f32) -> Vec<u8> {
    let s2 = r * r / 3.0;
    let l = (((12.0 * s2 + 1.0).sqrt() - 1.0) / 2.0).floor();
    let r = l + (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * s2) / (6.0 * (s2 - (l + 1.0) * (l + 1.0)));
    let whole = r as isize;
    let k = ((1u32 << 24) as f32 / (r * 2.0 + 1.0)) as u32;
    let edge = ((1u32 << 24) - (whole as u32 * 2 + 1) * k) / 2;
    let line = |v: &mut Vec<u8>| {
        let n = v.len() as isize;
        for _ in 0..3 {
            let at = |i: isize| v[i.clamp(0, n - 1) as usize] as u32;
            *v = (0..n)
                .map(|i| {
                    let sum: u32 = (i - whole..=i + whole).map(at).sum();
                    ((sum * k + (at(i - whole - 1) + at(i + whole + 1)) * edge + (1 << 23)) >> 24) as u8
                })
                .collect();
        }
    };
    let mut out = px.to_vec();
    for y in 0..h {
        let mut v = out[y * w..(y + 1) * w].to_vec();
        line(&mut v);
        out[y * w..(y + 1) * w].copy_from_slice(&v);
    }
    for x in 0..w {
        let mut v: Vec<u8> = (0..h).map(|y| out[y * w + x]).collect();
        line(&mut v);
        (0..h).for_each(|y| out[y * w + x] = v[y]);
    }
    out
}

/// Bell-shaped blur of numbers.
fn bell(a: &[f32], w: usize, h: usize, r: f32) -> Vec<f32> {
    let mut k: Vec<f32> = (0..).map(|i| i as f32 - 3.0 * r).take_while(|x| *x < 3.0 * r + 1.0).map(|x| (-x * x / (2.0 * r * r)).exp()).collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    let half = (k.len() / 2) as isize;
    let go = |a: &[f32], x: usize, y: usize, dx: isize, dy: isize| -> f32 {
        k.iter()
            .enumerate()
            .map(|(j, k)| {
                let d = j as isize - half;
                let x = (x as isize + d * dx).clamp(0, w as isize - 1) as usize;
                let y = (y as isize + d * dy).clamp(0, h as isize - 1) as usize;
                a[y * w + x] * k
            })
            .sum()
    };
    let mut a = a.to_vec();
    for (dx, dy) in [(0, 1), (1, 0)] {
        a = (0..w * h).map(|i| go(&a, i % w, i / w, dx, dy)).collect();
    }
    a
}

/// The value at place `rank` (0 lowest, 1 highest) among the neighbours within `r`.
fn ranked(m: &[bool], w: usize, h: usize, r: isize, half: bool) -> Vec<bool> {
    let all = ((2 * r + 1) * (2 * r + 1)) as usize;
    (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            let on = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|(dx, dy)| m[(y + dy).clamp(0, h as isize - 1) as usize * w + (x + dx).clamp(0, w as isize - 1) as usize]).count();
            if half { on > all / 2 } else { on == all }
        })
        .collect()
}

/// PCX, 8 bits with a palette or 3 planes.
fn pcx(b: &[u8]) -> Option<Pic> {
    let n = |at: usize| Some(b.get(at)? .to_owned() as usize | (*b.get(at + 1)? as usize) << 8);
    let (w, h) = ((n(8)? + 1).checked_sub(n(4)?)?, (n(10)? + 1).checked_sub(n(6)?)?);
    let (planes, line) = (*b.get(65)? as usize, n(66)?);
    if b[0] != 10 || b[3] != 8 || !(planes == 1 || planes == 3) || w > 4096 || h > 4096 || line < w {
        return None;
    }
    let mut v = Vec::with_capacity(h * planes * line);
    let mut at = 128;
    while v.len() < h * planes * line {
        // Files that end early are black from there, as the original shows them.
        let Some(&c) = b.get(at) else { break };
        at += 1;
        if b[2] == 1 && c >= 0xc0 {
            v.extend(std::iter::repeat_n(*b.get(at).unwrap_or(&0), (c & 63) as usize));
            at += 1;
        } else {
            v.push(c);
        }
    }
    v.resize(v.len().max(h * planes * line), 0);
    let pal = b.len().checked_sub(768)?;
    let mut o = Pic::new(w, h, 3);
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                o.px[(y * w + x) * 3 + c] = if planes == 3 { v[(y * 3 + c) * line + x] } else { b[pal + v[y * line + x] as usize * 3 + c] };
            }
        }
    }
    Some(o)
}

/// The original's own texture format: palette, then the sizes, the largest first in what we need.
fn txp(d: &[u8]) -> Option<Pic> {
    let n = |at: usize| Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?));
    let (l, mut at) = match n(0)? {
        0x507854 => (8, 776),
        0x1507854 => (n(772)? >> 24, 776),
        _ => return None,
    };
    if l != 8 {
        return None;
    }
    let mut v = Vec::with_capacity(65536);
    while v.len() < 65536 {
        let c = *d.get(at)? as usize;
        at += 1;
        let run = (c & 127) + 1;
        if c & 128 != 0 {
            v.extend(std::iter::repeat_n(*d.get(at)?, run));
            at += 1;
        } else {
            v.extend(d.get(at..at + run)?);
            at += run;
        }
    }
    let px = v[..65536].iter().flat_map(|&i| { let p = 4 + i as usize * 3; [d[p], d[p + 1], d[p + 2]] }).collect();
    Some(Pic { w: 256, h: 256, n: 3, px })
}

fn sheet(d: &Disc, name: &str) -> Res<Pic> {
    txp(d.get(&format!("gfx/{name}.gfx"))?).ok_or_else(|| format!("{name} on the disc cannot be read."))
}
fn picture(d: &Disc, name: &str) -> Res<Pic> {
    pcx(d.get(&format!("gfx/{name}.pcx"))?).ok_or_else(|| format!("{name} on the disc cannot be read."))
}

/// What to enlarge with which model, and what it becomes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    /// Sheet whose black is see-through.
    Keyed,
    Sheet,
    /// Texture that repeats.
    Tile,
    Page,
    Full(usize, usize),
}
fn list() -> Vec<(String, &'static str, What)> {
    let mut l: Vec<(String, &'static str, What)> = Vec::new();
    let mut add = |names: &[&str], n: std::ops::RangeInclusive<usize>, m, w| {
        for i in n {
            l.extend(names.iter().map(|s| (if i > 0 { format!("{s}{i}") } else { s.to_string() }, m, w)));
        }
    };
    add(&["pockets"], 1..=2, STD, What::Keyed);
    add(&["cues"], 0..=0, STD, What::Keyed);
    add(&["end"], 1..=3, STD, What::Keyed);
    add(&["trophy"], 1..=9, STD, What::Keyed);
    add(&["main", "smallchars"], 0..=0, ART, What::Keyed);
    add(&["balls"], 1..=3, ART, What::Keyed);
    add(&["numbers"], 1..=2, ART, What::Keyed);
    add(&["flags", "flags2"], 0..=0, ART, What::Sheet);
    add(&["font"], 1..=5, ART, What::Page);
    add(&["bdrop1", "smoke", "chrome"], 0..=0, STD, What::Tile);
    add(&["menu", "splash"], 0..=0, STD, What::Full(1920, 1440));
    add(&["phoenix", "bulldog"], 0..=0, ART, What::Full(1920, 1440));
    add(&["profile"], 1..=10, STD, What::Full(1920, 1440));
    add(&["char"], 1..=8, STD, What::Full(1280, 1600));
    add(&["diag"], 1..=8, STD, What::Full(768, 900));
    for i in 1..=20 {
        add(&["baize"], i..=i, if [1, 14, 15, 16].contains(&i) { STD } else { ART }, What::Full(1840, 1140));
    }
    l
}
pub const STD: &str = "upscayl-standard-4x";
pub const ART: &str = "digital-art-4x";

/// Does every job on as many threads as there are cores; `tell` hears the finished part.
fn all<T: Sync>(jobs: &[T], tell: &(dyn Fn(f32) + Sync), f: impl Fn(&T) -> Res<()> + Sync) -> Res<()> {
    let (next, done, fault) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(None));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()).min(8) {
            s.spawn(|| {
                while let Some(j) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if fault.lock().unwrap().is_some() {
                        return;
                    }
                    if let Err(e) = f(j) {
                        *fault.lock().unwrap() = Some(e);
                    }
                    tell((done.fetch_add(1, Ordering::Relaxed) + 1) as f32 / jobs.len() as f32);
                }
            });
        }
    });
    fault.into_inner().unwrap().map_or(Ok(()), Err)
}

/// First half of the remake: `work/MODEL/NAME.png` for the upscaler to enlarge into `work/MODEL.out/NAME.png`.
pub fn before(d: &Disc, work: &Path) -> Res<()> {
    for m in [STD, ART] {
        for f in [m.to_string(), format!("{m}.out")] {
            std::fs::create_dir_all(work.join(f)).map_err(|e| e.to_string())?;
        }
    }
    all(&list(), &|_| {}, |(name, model, what)| {
        let p = match what {
            What::Full(..) => picture(d, name)?,
            What::Tile => sheet(d, name)?.wrap(16, 16),
            _ => sheet(d, name)?,
        };
        p.save(&work.join(model).join(format!("{name}.png")))
    })?;
    let e = sheet(d, "edges")?;
    (0..8).try_for_each(|i| e.crop(0, i * 32, 256, 32).wrap(16, 0).save(&work.join(STD).join(format!("edge{i}.png"))))
}

/// The enlarged picture, once it is sure that the graphics card did it right.
fn grown(work: &Path, model: &str, name: &str) -> Res<Pic> {
    let small = Pic::load(&work.join(model).join(format!("{name}.png")))?.rgb();
    let p = Pic::load(&work.join(format!("{model}.out")).join(format!("{name}.png")))?.rgb();
    let fault = || Err(format!("The graphics card made a wrong picture of {name}. The Minimal version does not need it."));
    if (p.w, p.h) != (small.w * 4, small.h * 4) {
        return fault();
    }
    // Some cards return black or noise without any error. Seen from afar, both pictures must look the same.
    let far = |p: &Pic, k: usize| -> Vec<i64> {
        let mut sum = vec![0i64; (small.w / 8 + 1) * 3 * (small.h / 8 + 1)];
        for (i, v) in p.px.iter().enumerate() {
            let (x, y) = (i / 3 % p.w / k, i / 3 / p.w / k);
            sum[(y * (small.w / 8 + 1) + x) * 3 + i % 3] += *v as i64;
        }
        sum.iter().map(|v| v / (k * k) as i64).collect()
    };
    let off: i64 = far(&small, 8).iter().zip(far(&p, 32)).map(|(a, b)| (a - b).abs()).sum();
    // The model draws the wooden edges freely; if it fails, it fails on the others too.
    if off * 64 / small.px.len() as i64 > 12 && !name.starts_with("edge") {
        return fault();
    }
    Ok(p)
}

fn keyed(small: &Pic, up: &Pic) -> Pic {
    let s = Pic { w: small.w, h: small.h, n: 1, px: small.solid().iter().map(|s| *s as u8 * 255).collect() };
    let m = resize(&s, up.w, up.h, Filter::Cubic);
    let m: Vec<u8> = soft(&m.px, up.w, up.h, 1.2).iter().map(|v| ((*v as i32 - 96) * 4).clamp(0, 255) as u8).collect();
    up.with_alpha(&m)
}

type Boxes = &'static [[usize; 4]];
/// Round shapes on the pocket sheets, then the pieces of cloth round a hole.
const POCKETS: [(Boxes, Boxes); 2] = [
    (&[[76, 0, 143, 33], [0, 76, 42, 96]], &[[144, 0, 198, 54], [200, 0, 254, 54]]),
    (&[[163, 54, 256, 100]], &[[180, 0, 256, 54], [199, 199, 256, 256]]),
];

/// Round shapes cut out with one-bit edges: redraws the outline smoothly and carries the colour out to it.
fn soften(p: &mut Pic, small: &Pic, which: usize) {
    let ((boxes, mouths), hole) = (POCKETS[which], which == 0);
    let hard = small.solid();
    for (n, &[x0, y0, x1, y1]) in boxes.iter().chain(mouths).enumerate() {
        let (w, h) = ((x1 - x0) * 4, (y1 - y0) * 4);
        let at = |i: usize| ((y0 * 4 + i / w) * 1024 + x0 * 4 + i % w) * 4;
        let m: Vec<bool> = (0..w * h).map(|i| hard[(y0 + i / w / 4) * 256 + x0 + i % w / 4]).collect();
        let solid = ranked(&m, w, h, 4, false);
        let num = |b: &[bool]| -> Vec<f32> { b.iter().map(|b| *b as u8 as f32).collect() };
        let ws = num(&solid);
        let near = bell(&ws, w, h, 4.0);
        let cover: Vec<f32> = bell(&num(&m), w, h, 5.0).iter().map(|v| ((v - 0.5) * 12.0 + 0.5).clamp(0.0, 1.0)).collect();
        let mut rgb: Vec<[f32; 3]> = (0..w * h).map(|i| [0, 1, 2].map(|c| p.px[at(i) + c] as f32)).collect();
        for c in 0..3 {
            let v: Vec<f32> = rgb.iter().zip(&ws).map(|(p, w)| p[c] * w).collect();
            let v = bell(&v, w, h, 4.0);
            for i in 0..w * h {
                if !(solid[i] || near[i] < 1e-3) {
                    rgb[i][c] = v[i] / near[i].max(1e-4);
                }
            }
        }
        for i in 0..w * h {
            let q = &mut p.px[at(i)..at(i) + 4];
            if n < boxes.len() {
                q.copy_from_slice(&[clip(rgb[i][0]), clip(rgb[i][1]), clip(rgb[i][2]), clip(cover[i] * 255.0)]);
            } else {
                // Only its shadow, as black.
                let light = rgb[i].iter().sum::<f32>() / 3.0 / 255.0;
                let a = if hole { 1.0 - light * cover[i] } else { (1.0 - light) * cover[i] };
                q.copy_from_slice(&[0, 0, 0, clip(a * 255.0)]);
            }
        }
    }
    // Nothing of the gutters between tiles.
    let mut none = |ys: std::ops::Range<usize>, xs: std::ops::Range<usize>| {
        for y in ys.start..ys.end.min(1024) {
            for x in xs.start..xs.end.min(1024) {
                p.px[(y * 1024 + x) * 4 + 3] = 0;
            }
        }
    };
    for &[x0, y0, x1, y1] in mouths {
        none(y0 * 4..(y1 + 1) * 4, x1 * 4 - 4..x1 * 4 + 8);
        none(y1 * 4 - 4..y1 * 4 + 4, x0 * 4..x1 * 4);
    }
    if hole {
        none(0..216, 792..804);
        for y in 0..216 {
            for x in 572..580 {
                p.px[(y * 1024 + x) * 4 + 3] = p.px[(y * 1024 + 580) * 4 + 3];
            }
        }
    }
}

/// The lamp maps are dithered 8-bit falloffs: rebuilds them as smooth light.
fn lamp(p: &Pic) -> Pic {
    let (w, h) = (p.w, p.h);
    let g: Vec<f32> = p.px.chunks_exact(3).map(|p| (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0).collect();
    let on: Vec<bool> = g.iter().map(|v| *v > 0.0).collect();
    let s: Vec<f32> = ranked(&on, w, h, 2, true).iter().map(|b| *b as u8 as f32).collect();
    let lit: Vec<f32> = g.iter().zip(&s).map(|(g, s)| g * s).collect();
    let light: Vec<f32> = bell(&lit, w, h, 5.0).iter().zip(bell(&s, w, h, 5.0)).map(|(a, b)| a / b.max(1e-3)).collect();
    let up = |v: &[f32]| resized(v, (w, h, 1), 1024, 1024, Filter::Cubic, |v| v);
    let edge = bell(&up(&s), 1024, 1024, 1.5);
    let px = up(&light).iter().zip(edge).flat_map(|(l, e)| [clip(l * ((e - 0.3) * 2.5).clamp(0.0, 1.0)); 3]).collect();
    Pic { w: 1024, h: 1024, n: 3, px }
}

/// The game's own lettering at four times the size, and a clean sans (Liberation) in place of the tiny bitmap letters.
fn letters(d: &Disc, pages: &[Vec<u8>], out: &Path) -> Res<()> {
    let mut atlas = Pic::new(1024, 1024 * 6, 1);
    for (i, p) in pages.iter().enumerate() {
        atlas.px[i << 20..(i + 1) << 20].copy_from_slice(p);
    }
    let small = Pic::decode(std::io::Cursor::new(include_bytes!("assets/small.png")))?;
    atlas.paste(&small, 0, 5120);
    atlas.save(&out.join("font.png"))?;
    let exe = d.get("trickshot.exe")?;
    let mut t = include_str!("assets/small.txt").to_string();
    for (font, base, space) in [(1, 0x41858, 7), (2, 0x40058, 14)] {
        for c in 33..256usize {
            let v = |k: usize| f32::from_le_bytes(exe[base + c * 24 + k * 4..][..4].try_into().unwrap());
            let (y, u0, v0, u1, v1, page) = (v(0), v(1), v(2), v(3), v(4), exe[base + c * 24 + 20] as f32);
            if u0 != u1 && page < 5.0 && c != 0x7f {
                t += &format!("{font} {c} {:.0} {:.0} {:.0} {:.0} 0 {:.2} {:.2}\n", u0 * 4.0, v0 * 4.0 + page * 1024.0, u1 * 4.0, v1 * 4.0 + page * 1024.0, -y, u1 - u0 + 1.0);
            }
        }
        t += &format!("{font} 32 0 0 0 0 0 0 {space}\n");
    }
    write(&out.join("font.txt"), t.as_bytes())
}

fn write(to: &Path, data: &[u8]) -> Res<()> {
    std::fs::create_dir_all(to.parent().unwrap()).and_then(|_| std::fs::write(to, data)).map_err(|e| format!("{}: {e}", to.display()))
}

/// Sounds as they are; texts unlocked and brought up to date with this version's menus.
fn words_and_sounds(d: &Disc, out: &Path) -> Res<()> {
    for n in d.names() {
        if let Some(s) = n.strip_prefix("audio/").filter(|s| s.ends_with(".wav")) {
            write(&out.join("sound").join(s), d.get(n)?)?;
        }
        let Some(t) = n.strip_prefix("txt/src/").filter(|t| t.ends_with(".txt")) else { continue };
        let mut b = d.get(n)?.to_vec();
        // The manual is the only one that is not locked.
        if !t.starts_with("manual") {
            let mut k = 0xa3b7_ed95u32;
            for w in b.chunks_exact_mut(4) {
                let v = u32::from_le_bytes(w.try_into().unwrap()) ^ k;
                w.copy_from_slice(&v.to_le_bytes());
                k = k.wrapping_mul(k.wrapping_sub(1));
            }
        }
        let mut s: String = b.iter().filter(|c| **c != b'\r').map(|c| windows_1252(*c)).collect();
        if t == "menu.txt" {
            s = menus(&s);
        } else if t == "manual1.txt" {
            s = s.replace(" and turn the CD music on or off.", ".");
        }
        write(&out.join("text").join(t), s.as_bytes())?;
    }
    Ok(())
}
/// The original's menus with what this version adds: the online room, the screen, the picture.
fn menus(s: &str) -> String {
    let old: Vec<&str> = s.split('\n').collect();
    let (mut out, mut at): (Vec<&str>, usize) = (Vec::new(), 0);
    for l in include_str!("assets/menu.txt").lines() {
        if let Some(new) = l.strip_prefix('+') {
            out.push(new);
        } else if let Some((from, gone)) = l.strip_prefix("@ ").and_then(|l| l.split_once(' ')) {
            let (from, gone): (usize, usize) = (from.parse().unwrap(), gone.parse().unwrap());
            out.extend(old.get(at..from).unwrap_or_default());
            at = from + gone;
        }
    }
    out.extend(old.get(at..).unwrap_or_default());
    out.join("\n")
}
fn windows_1252(c: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20ac, 0xfffd, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0xfffd, 0x17d, 0xfffd, 0xfffd, 0x2018,
        0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0xfffd, 0x17e, 0x178,
    ];
    match c {
        0x80..=0x9f => char::from_u32(HIGH[c as usize - 0x80] as u32).unwrap(),
        c => c as char,
    }
}

/// Second half of the remake: the game's data from the enlarged pictures.
pub fn after(d: &Disc, work: &Path, out: &Path, tell: &(dyn Fn(f32) + Sync)) -> Res<()> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let pages = Mutex::new(vec![Vec::new(); 5]);
    let mut jobs = list();
    jobs.extend(["edges", "glow1", "glow2"].map(|n| (n.to_string(), "", What::Sheet)));
    all(&jobs, tell, |(name, model, what)| {
        let to = out.join(format!("{name}.png"));
        if name == "edges" {
            let mut strips = Pic::new(1024, 1024, 3);
            for i in 0..8 {
                strips.paste(&grown(work, STD, &format!("edge{i}"))?.crop(64, 0, 1024, 128), 0, i * 128);
            }
            return strips.save(&to);
        }
        if name.starts_with("glow") {
            return lamp(&sheet(d, name)?).save(&to);
        }
        let up = grown(work, model, name)?;
        match *what {
            What::Keyed => {
                let small = sheet(d, name)?;
                let mut p = keyed(&small, &up);
                if let Some(n) = name.strip_prefix("pockets") {
                    soften(&mut p, &small, (n == "2") as usize);
                }
                p.save(&to)
            }
            What::Sheet => up.save(&to),
            What::Tile => up.crop(64, 64, 1024, 1024).save(&to),
            What::Page => {
                let n = name[4..].parse::<usize>().unwrap() - 1;
                pages.lock().unwrap()[n] = up.grey().iter().map(|v| ((*v as f32 - 80.0) * 2.2).clamp(0.0, 255.0) as u8).collect();
                Ok(())
            }
            What::Full(w, h) => (if (up.w, up.h) == (w, h) { up } else { resize(&up, w, h, Filter::Lanczos) }).save(&to),
        }
    })?;
    letters(d, &pages.into_inner().unwrap(), out)?;
    words_and_sounds(d, out)
}

/// The original's pictures, pixel for pixel. Only the letters are stretched, to share a sheet with the clean ones.
pub fn minimal(d: &Disc, out: &Path, tell: &(dyn Fn(f32) + Sync)) -> Res<()> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let pages = Mutex::new(vec![Vec::new(); 5]);
    let mut jobs = list();
    jobs.extend(["edges", "glow1", "glow2"].map(|n| (n.to_string(), "", What::Sheet)));
    all(&jobs, tell, |(name, _, what)| {
        let to = out.join(format!("{name}.png"));
        match what {
            What::Full(..) => picture(d, name)?.save(&to),
            What::Page => {
                let n = name[4..].parse::<usize>().unwrap() - 1;
                pages.lock().unwrap()[n] = resize(&sheet(d, name)?, 1024, 1024, Filter::Linear).grey();
                Ok(())
            }
            What::Keyed => {
                let p = sheet(d, name)?;
                let a: Vec<u8> = p.solid().iter().map(|s| *s as u8 * 255).collect();
                let mut p = p.with_alpha(&a);
                // Cloth round a hole is drawn as a shadow, so that any cloth shows through.
                if let Some(n) = name.strip_prefix("pockets") {
                    let hole = n == "1";
                    for &[x0, y0, x1, y1] in POCKETS[!hole as usize].1 {
                        for y in y0..y1 {
                            for x in x0..x1 {
                                let q = &mut p.px[(y * 256 + x) * 4..][..4];
                                let light = (q[0] as u32 + q[1] as u32 + q[2] as u32) / 3;
                                let a = if q[3] == 0 { if hole { 255 } else { 0 } } else { 255 - light };
                                q.copy_from_slice(&[0, 0, 0, a as u8]);
                            }
                        }
                        // The table reaches half a pixel past the hole's edges, on top round to the sheet's last row.
                        if hole {
                            let mut copy = |from: usize, to: usize| {
                                if p.px[to * 4 + 3] == 0 {
                                    p.px.copy_within(from * 4..from * 4 + 4, to * 4);
                                }
                            };
                            (y0..y1).for_each(|y| copy(y * 256 + x0, y * 256 + x0 - 1));
                            (x0 - 1..x1).for_each(|x| copy(x, 255 * 256 + x));
                        }
                    }
                }
                p.save(&to)
            }
            _ => sheet(d, name)?.save(&to),
        }
    })?;
    letters(d, &pages.into_inner().unwrap(), out)?;
    words_and_sounds(d, out)
}

/// Every file below `dir`, as names from there.
pub fn files(dir: &Path, name: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut all: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
    all.sort_by_key(|e| e.file_name());
    for e in all {
        let n = format!("{name}{}", e.file_name().to_string_lossy());
        if e.path().is_dir() {
            files(&e.path(), &format!("{n}/"), out);
        } else {
            out.push((n, e.path()));
        }
    }
}
