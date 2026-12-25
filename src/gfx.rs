//! Drawing: a list of textured triangles and balls, rendered with Vulkan or OpenGL to a window or to a PNG.
use crate::remaster;
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use wgpu::util::DeviceExt;

/// The picture is composed for this size and scaled to the window.
pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;
/// Width of the original's 4:3 picture at the same height.
pub const W43: f32 = 1440.0;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;

pub type Color = [f32; 4];
pub const WHITE: Color = [1.0; 4];
/// 0xAARRGGBB, as the original writes colours.
pub const fn argb(c: u32) -> Color {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, (c >> 24) as f32 / 255.0]
}
pub fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}
pub fn shade(c: Color, k: f32) -> Color {
    [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0), c[3]]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blend {
    Over,
    /// Light: adds to what is there.
    Add,
    /// Shadow: darkens by the source colour.
    Dim,
    /// Opaque woven baize.
    Cloth,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Vert {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: Color,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Ball {
    /// x, y, radius, unused.
    pub at: [f32; 4],
    pub orient: [[f32; 3]; 3],
    pub color: Color,
    pub band: [f32; 4],
    pub disc: [f32; 4],
    pub tint: [f32; 4],
    pub light: [f32; 4],
}

pub type Tex = usize;
#[derive(Clone, Copy, Debug)]
enum Cmd {
    Tris { tex: Tex, blend: Blend, from: u32, to: u32 },
    Balls { from: u32, to: u32 },
    Clip(Option<[f32; 4]>),
}

#[derive(Clone, Copy, Debug)]
struct Glyph {
    uv: [f32; 4],
    off: [f32; 2],
    advance: f32,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Font {
    Small = 0,
    Medium = 1,
    Large = 2,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Collects one frame. Positions go through `origin` and `zoom` first.
pub struct Canvas {
    verts: Vec<Vert>,
    balls: Vec<Ball>,
    cmds: Vec<Cmd>,
    pub origin: [f32; 2],
    pub zoom: f32,
    names: HashMap<String, Tex>,
    wanted: Vec<String>,
    glyphs: [HashMap<u8, Glyph>; 3],
    /// Middles of the menu lines drawn this frame, for the keyboard.
    pub spots: Vec<[f32; 2]>,
    /// Width of the composition: `W`, or `W43` for the original layout.
    pub w: f32,
    /// Fills the window even if that widens the picture.
    pub stretch: bool,
}

impl Canvas {
    pub fn new(data: &Path) -> Self {
        let mut glyphs: [HashMap<u8, Glyph>; 3] = Default::default();
        for l in std::fs::read_to_string(data.join("font.txt")).unwrap_or_default().lines() {
            let n: Vec<f32> = l.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            if n.len() == 9 {
                glyphs[n[0] as usize].insert(
                    n[1] as u8,
                    Glyph { uv: [n[2], n[3], n[4], n[5]], off: [n[6], n[7]], advance: n[8] },
                );
            }
        }
        let mut c = Canvas {
            verts: Vec::new(),
            balls: Vec::new(),
            cmds: Vec::new(),
            origin: [0.0; 2],
            zoom: 1.0,
            names: HashMap::new(),
            wanted: Vec::new(),
            glyphs,
            spots: Vec::new(),
            w: W,
            stretch: false,
        };
        c.tex("");
        c
    }

    /// Texture by file name; loaded when first drawn. The empty name is plain white.
    pub fn tex(&mut self, name: &str) -> Tex {
        if let Some(&t) = self.names.get(name) {
            return t;
        }
        let t = self.wanted.len();
        self.wanted.push(name.into());
        self.names.insert(name.into(), t);
        t
    }

    pub fn clear(&mut self) {
        self.verts.clear();
        self.balls.clear();
        self.cmds.clear();
        self.spots.clear();
        self.whole();
    }
    pub fn view(&mut self, x: f32, y: f32, zoom: f32) {
        self.origin = [x, y];
        self.zoom = zoom;
    }
    pub fn whole(&mut self) {
        self.view(0.0, 0.0, 1.0);
    }
    pub fn classic(&self) -> bool {
        self.w < W
    }
    /// The menus' 800x600 units, in the middle.
    pub fn menu(&mut self) {
        self.view((self.w - W43) / 2.0, 0.0, 1.8);
    }
    /// Where the picture sits in the window: x, y, and the scale each way.
    pub fn fit(&self, [w, h]: [u32; 2]) -> [f32; 4] {
        let (kx, ky) = (w as f32 / self.w, h as f32 / H);
        if self.stretch {
            return [0.0, 0.0, kx, ky];
        }
        let k = kx.min(ky);
        [(w as f32 - self.w * k) / 2.0, (h as f32 - H * k) / 2.0, k, k]
    }
    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }
    fn at(&self, p: [f32; 2]) -> [f32; 2] {
        [self.origin[0] + p[0] * self.zoom, self.origin[1] + p[1] * self.zoom]
    }
    pub fn clip(&mut self, r: Option<[f32; 4]>) {
        let r = r.map(|[x, y, w, h]| {
            let p = self.at([x, y]);
            [p[0], p[1], w * self.zoom, h * self.zoom]
        });
        self.cmds.push(Cmd::Clip(r));
    }

    /// Convex polygon.
    pub fn fan(&mut self, tex: Tex, blend: Blend, v: &[([f32; 2], [f32; 2], Color)]) {
        let from = self.verts.len() as u32;
        for k in 1..v.len().max(1) - 1 {
            for i in [0, k, k + 1] {
                self.verts.push(Vert { pos: self.at(v[i].0), uv: v[i].1, color: v[i].2 });
            }
        }
        let to = self.verts.len() as u32;
        match self.cmds.last_mut() {
            Some(Cmd::Tris { tex: t, blend: b, to: end, .. }) if *t == tex && *b == blend && *end == from => *end = to,
            _ => self.cmds.push(Cmd::Tris { tex, blend, from, to }),
        }
    }
    /// Texture rectangle `uv` (x0, y0, x1, y1 in 0..1) into x, y, w, h.
    pub fn image(&mut self, tex: Tex, blend: Blend, [x, y, w, h]: [f32; 4], uv: [f32; 4], c: Color) {
        let [a, b, e, f] = uv;
        self.fan(
            tex,
            blend,
            &[([x, y], [a, b], c), ([x + w, y], [e, b], c), ([x + w, y + h], [e, f], c), ([x, y + h], [a, f], c)],
        );
    }
    /// Same, turned by `angle` radians about its centre.
    pub fn turned(&mut self, tex: Tex, blend: Blend, [x, y, w, h]: [f32; 4], uv: [f32; 4], c: Color, angle: f32) {
        let (s, k) = angle.sin_cos();
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let r = |dx: f32, dy: f32| [cx + dx * k - dy * s, cy + dx * s + dy * k];
        let [a, b, e, f] = uv;
        let (hw, hh) = (w / 2.0, h / 2.0);
        self.fan(
            tex,
            blend,
            &[(r(-hw, -hh), [a, b], c), (r(hw, -hh), [e, b], c), (r(hw, hh), [e, f], c), (r(-hw, hh), [a, f], c)],
        );
    }
    /// Piece of a 256-unit sheet, measured in the original's pixels.
    pub fn sprite(&mut self, name: &str, blend: Blend, at: [f32; 4], [x, y, w, h]: [f32; 4], c: Color) {
        let t = self.tex(name);
        self.image(t, blend, at, [x / 256.0, y / 256.0, (x + w) / 256.0, (y + h) / 256.0], c);
    }
    pub fn rect(&mut self, at: [f32; 4], c: Color) {
        self.image(0, Blend::Over, at, [0.5; 4], c);
    }
    /// Rectangle shaded from the top colour to the bottom one.
    pub fn gradient(&mut self, blend: Blend, [x, y, w, h]: [f32; 4], top: Color, bottom: Color) {
        let u = [0.5, 0.5];
        self.fan(0, blend, &[([x, y], u, top), ([x + w, y], u, top), ([x + w, y + h], u, bottom), ([x, y + h], u, bottom)]);
    }
    pub fn across(&mut self, blend: Blend, [x, y, w, h]: [f32; 4], left: Color, right: Color) {
        let u = [0.5, 0.5];
        self.fan(0, blend, &[([x, y], u, left), ([x + w, y], u, right), ([x + w, y + h], u, right), ([x, y + h], u, left)]);
    }
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, blend: Blend, ca: Color, cb: Color) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (nx, ny) = (-dy / l * width / 2.0, dx / l * width / 2.0);
        let u = [0.5, 0.5];
        self.fan(
            0,
            blend,
            &[
                ([a[0] + nx, a[1] + ny], u, ca),
                ([b[0] + nx, b[1] + ny], u, cb),
                ([b[0] - nx, b[1] - ny], u, cb),
                ([a[0] - nx, a[1] - ny], u, ca),
            ],
        );
    }
    /// Disc shaded from the middle colour to the rim colour.
    pub fn disc(&mut self, [x, y]: [f32; 2], r: f32, blend: Blend, mid: Color, rim: Color) {
        let mut v = vec![([x, y], [0.5; 2], mid)];
        for i in 0..=48 {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 48.0).sin_cos();
            v.push(([x + c * r, y + s * r], [0.5; 2], rim));
        }
        self.fan(0, blend, &v);
    }
    pub fn ring(&mut self, [x, y]: [f32; 2], r0: f32, r1: f32, from: f32, to: f32, blend: Blend, inner: Color, outer: Color) {
        let n = ((to - from).abs() / std::f32::consts::TAU * 64.0).ceil().max(2.0) as usize;
        let p = |i: usize, r: f32| {
            let (s, c) = (from + (to - from) * i as f32 / n as f32).sin_cos();
            [x + c * r, y + s * r]
        };
        for i in 0..n {
            let u = [0.5; 2];
            self.fan(0, blend, &[(p(i, r0), u, inner), (p(i, r1), u, outer), (p(i + 1, r1), u, outer), (p(i + 1, r0), u, inner)]);
        }
    }
    /// Filled rectangle with round corners.
    pub fn round(&mut self, [x, y, w, h]: [f32; 4], r: f32, top: Color, bottom: Color) {
        let r = r.min(w / 2.0).min(h / 2.0);
        let mut v = Vec::with_capacity(36);
        for (k, (cx, cy)) in [(x + w - r, y + r), (x + w - r, y + h - r), (x + r, y + h - r), (x + r, y + r)].iter().enumerate() {
            for i in 0..=8 {
                let a = (k as f32 - 1.0 + i as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
                let p = [cx + a.cos() * r, cy + a.sin() * r];
                let t = (p[1] - y) / h;
                v.push((p, [0.5; 2], std::array::from_fn(|j| top[j] + (bottom[j] - top[j]) * t)));
            }
        }
        self.fan(0, Blend::Over, &v);
    }
    /// Outline of the same shape, lighter at the top: the original's chrome frame.
    pub fn frame(&mut self, [x, y, w, h]: [f32; 4], r: f32, t: f32, top: Color, bottom: Color) {
        let edge = |inset: f32| {
            let r = (r - inset).max(0.0);
            let mut v = Vec::with_capacity(37);
            for (k, (cx, cy)) in [
                (x + w - inset - r, y + inset + r),
                (x + w - inset - r, y + h - inset - r),
                (x + inset + r, y + h - inset - r),
                (x + inset + r, y + inset + r),
            ]
            .iter()
            .enumerate()
            {
                for i in 0..=8 {
                    let a = (k as f32 - 1.0 + i as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
                    v.push([cx + a.cos() * r, cy + a.sin() * r]);
                }
            }
            v
        };
        let (o, m, i) = (edge(0.0), edge(t / 2.0), edge(t));
        let col = |p: [f32; 2], k: f32| {
            let s = (p[1] - y) / h;
            let c: Color = std::array::from_fn(|j| top[j] + (bottom[j] - top[j]) * s);
            shade(c, k)
        };
        for n in 0..o.len() {
            let q = (n + 1) % o.len();
            for (a, b, ka, kb) in [(&o, &m, 0.55, 1.15), (&m, &i, 1.15, 0.6)] {
                let u = [0.5; 2];
                self.fan(
                    0,
                    Blend::Over,
                    &[(a[n], u, col(a[n], ka)), (a[q], u, col(a[q], ka)), (b[q], u, col(b[q], kb)), (b[n], u, col(b[n], kb))],
                );
            }
        }
    }
    pub fn ball(&mut self, mut b: Ball) {
        let p = self.at([b.at[0], b.at[1]]);
        (b.at[0], b.at[1], b.at[2]) = (p[0], p[1], b.at[2] * self.zoom);
        let from = self.balls.len() as u32;
        self.balls.push(b);
        match self.cmds.last_mut() {
            Some(Cmd::Balls { to, .. }) if *to == from => *to += 1,
            _ => self.cmds.push(Cmd::Balls { from, to: from + 1 }),
        }
    }

    pub fn width(&self, font: Font, s: &str) -> f32 {
        let mut it = s.chars();
        let mut w = 0.0;
        while let Some(c) = it.next() {
            if c == '#' && it.clone().next().is_some_and(|d| "0123456789bhncp".contains(d)) {
                it.next();
                continue;
            }
            w += self.glyph(font, c).map_or(0.0, |g| g.advance);
        }
        w
    }
    fn glyph(&self, font: Font, c: char) -> Option<Glyph> {
        let code = match c {
            '\u{2019}' | '\u{2018}' => b'\'',
            '\u{2013}' => b'-',
            '\u{201c}' | '\u{201d}' => b'"',
            c if (c as u32) < 256 => c as u32 as u8,
            _ => b'?',
        };
        self.glyphs[font as usize].get(&code).copied()
    }
    /// Text with the original's colour codes: #0..#9 pick a colour, #n returns to the first one, #b brightens.
    pub fn text(&mut self, font: Font, align: Align, x: f32, y: f32, s: &str, color: Color) -> f32 {
        const PALETTE: [u32; 10] = [
            0xff000000, 0xffffffff, 0xffff8080, 0xff80ff80, 0xffff0000, 0xff8060ff, 0xffffff00, 0xff808080, 0xffffc000, 0xffc0c0c0,
        ];
        let t = self.tex("font");
        let w = self.width(font, s);
        let mut x = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let mut c = color;
        let mut it = s.chars();
        while let Some(ch) = it.next() {
            if ch == '#' {
                match it.clone().next() {
                    Some(d) if d.is_ascii_digit() => c = fade(argb(PALETTE[d as usize - 48]), color[3]),
                    Some('n') => c = color,
                    Some('b' | 'h') => c = shade(c, 1.6),
                    Some('c' | 'p') => {}
                    _ => {
                        if let Some(g) = self.glyph(font, ch) {
                            self.put(t, g, x, y, c);
                            x += g.advance;
                        }
                        continue;
                    }
                }
                it.next();
                continue;
            }
            if let Some(g) = self.glyph(font, ch) {
                self.put(t, g, x, y, c);
                x += g.advance;
            }
        }
        x
    }
    fn put(&mut self, t: Tex, g: Glyph, x: f32, y: f32, c: Color) {
        let [a, b, e, f] = g.uv;
        if e > a {
            let at = [x + g.off[0], y + g.off[1], (e - a) / 4.0, (f - b) / 4.0];
            self.image(t, Blend::Over, at, [a / 1024.0, b / 6144.0, e / 1024.0, f / 6144.0], c);
        }
    }
    /// Text with a soft halo, for titles and selected items.
    pub fn glow(&mut self, font: Font, align: Align, x: f32, y: f32, s: &str, color: Color, halo: Color) {
        let r = if font == Font::Large { 2.4 } else { 1.5 };
        for (k, a) in [(1.0, 0.16), (2.0, 0.07)] {
            for i in 0..12 {
                let (s1, c1) = (i as f32 * std::f32::consts::TAU / 12.0).sin_cos();
                let clean: String = s.replace("#b", "").replace("#n", "");
                self.text(font, align, x + c1 * r * k, y + s1 * r * k, &clean, fade(halo, a));
            }
        }
        self.text(font, align, x, y, s, color);
    }
    /// Breaks text into lines no wider than `w`.
    pub fn wrap(&self, font: Font, s: &str, w: f32) -> Vec<String> {
        let mut out = Vec::new();
        let mut line = String::new();
        for word in s.split(' ') {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && self.width(font, &next) > w {
                out.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = next;
            }
        }
        out.push(line);
        out
    }
}

/// How the finished picture is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    /// Pixels drawn for each pixel shown, along one side.
    pub scale: f32,
    pub glow: f32,
    pub vignette: f32,
    pub grain: f32,
    pub sharpen: f32,
    /// 0 off, 1 screen lines, 2 big pixels.
    pub retro: u8,
    /// Rows: red, green, blue out of red, green, blue, one.
    pub colors: [[f32; 4]; 3],
}
pub const SAME: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
impl Default for Finish {
    fn default() -> Self {
        Finish { scale: 1.0, glow: 0.0, vignette: 0.0, grain: 0.0, sharpen: 0.0, retro: 0, colors: SAME }
    }
}
/// First `a`, then `b`.
pub fn blend_colors(a: [[f32; 4]; 3], b: [[f32; 4]; 3]) -> [[f32; 4]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| b[i][k] * a[k][j]).sum::<f32>() + if j == 3 { b[i][3] } else { 0.0 }))
}

struct Post {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    pipes: [wgpu::RenderPipeline; 3],
    show: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    values: wgpu::Buffer,
    sampler: wgpu::Sampler,
    /// Picture to halo, halo to spare, spare to halo, everything to the window.
    binds: [wgpu::BindGroup; 4],
    halo: [wgpu::TextureView; 2],
}

struct Loaded {
    bind: wgpu::BindGroup,
}

pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    queue: wgpu::Queue,
    data: PathBuf,
    pipes: [wgpu::RenderPipeline; 4],
    ball_pipe: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    base: wgpu::BindGroup,
    tex_layout: wgpu::BindGroupLayout,
    sheets: wgpu::BindGroup,
    loaded: HashMap<Tex, Loaded>,
    multi: wgpu::TextureView,
    pub picture: wgpu::Texture,
    post: Post,
    pub finish: Finish,
    /// Where the last picture went, in window pixels.
    area: [f32; 4],
    frames: u32,
    pub size: [u32; 2],
}

fn read_png(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let mut d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut buf).ok()?;
    let mut out = Vec::with_capacity((i.width * i.height * 4) as usize);
    match i.color_type {
        png::ColorType::Rgba => {
            for p in buf[..i.buffer_size()].chunks_exact(4) {
                let a = p[3] as u32;
                out.extend([(p[0] as u32 * a / 255) as u8, (p[1] as u32 * a / 255) as u8, (p[2] as u32 * a / 255) as u8, p[3]]);
            }
        }
        // Grey sheets are glyph masks.
        png::ColorType::GrayscaleAlpha => buf[..i.buffer_size()].chunks_exact(2).for_each(|p| out.extend([p[0]; 4])),
        _ => return None,
    }
    Some((i.width, i.height, out))
}

/// Halves an RGBA picture; the colours are premultiplied, so plain averages are right.
fn halve(w: u32, h: u32, p: &[u8]) -> (u32, u32, Vec<u8>) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut o = vec![0; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let at = |x: u32, y: u32| p[((y.min(h - 1) * w + x.min(w - 1)) * 4 + c) as usize] as u32;
                let (a, b) = (x * 2, y * 2);
                o[((y * nw + x) * 4 + c) as usize] = ((at(a, b) + at(a + 1, b) + at(a, b + 1) + at(a + 1, b + 1) + 2) / 4) as u8;
            }
        }
    }
    (nw, nh, o)
}

impl Gpu {
    pub fn headless(data: &Path) -> Self {
        let one = |b| Self::new(&Self::instance(b), None, data, [W as u32, H as u32]);
        let gl = std::env::var("TRICKSHOT_GPU").is_ok_and(|v| v == "gl");
        let first = if gl { Err(String::new()) } else { one(wgpu::Backends::VULKAN) };
        first.or_else(|_| one(wgpu::Backends::GL)).expect("no graphics")
    }
    pub fn instance(backends: wgpu::Backends) -> wgpu::Instance {
        wgpu::Instance::new(&wgpu::InstanceDescriptor { backends, ..Default::default() })
    }
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>, data: &Path, size: [u32; 2]) -> Result<Self, String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
        }))
        .map_err(|e| e.to_string())?;
        // What even an old card has, with textures as large as this one can hold.
        let has = adapter.limits();
        if has.max_texture_dimension_2d < 6144 {
            return Err("the graphics card cannot hold the pictures".into());
        }
        let limits = wgpu::Limits { max_texture_dimension_2d: has.max_texture_dimension_2d.min(16384), max_vertex_attributes: 16, max_inter_stage_shader_components: has.max_inter_stage_shader_components.min(60), ..wgpu::Limits::downlevel_webgl2_defaults() }.using_alignment(has);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let module = device.create_shader_module(wgpu::include_wgsl!("assets/draw.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let texture = |view_dimension| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension,
            multisampled: false,
        };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
        };
        let base_layout = layout(&[
            entry(
                0,
                wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            ),
            entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
        ]);
        let tex_layout = layout(&[entry(0, texture(wgpu::TextureViewDimension::D2))]);
        let sheet_layout = layout(&[entry(0, texture(wgpu::TextureViewDimension::D2Array))]);
        let screen = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&[2.0 / W, -2.0 / H, -1.0, 1.0f32]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let base = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &base_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let pipe = |vs, fs, second: &wgpu::BindGroupLayout, buffers: &[wgpu::VertexBufferLayout], blend, topology| {
            let l = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[&base_layout, second],
                push_constant_ranges: &[],
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&l),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                depth_stencil: None,
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview: None,
                cache: None,
            })
        };
        let vert = [wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vert>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
        }];
        let ball = [wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Ball>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3,
                4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4],
        }];
        let mix = |src, dst| {
            let color = wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
            Some(wgpu::BlendState {
                color,
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            })
        };
        use wgpu::BlendFactor as F;
        let list = wgpu::PrimitiveTopology::TriangleList;
        let over = mix(F::One, F::OneMinusSrcAlpha);
        let pipes = [
            pipe("vs", "fs", &tex_layout, &vert, over, list),
            pipe("vs", "fs", &tex_layout, &vert, mix(F::One, F::One), list),
            pipe("vs", "fs", &tex_layout, &vert, mix(F::Zero, F::OneMinusSrc), list),
            pipe("vs", "cloth", &tex_layout, &vert, None, list),
        ];
        let ball_pipe = pipe("ball_vs", "ball_fs", &sheet_layout, &ball, over, wgpu::PrimitiveTopology::TriangleStrip);
        let names = ["balls1", "balls2", "balls3", "numbers1", "numbers2", "main"];
        let levels = 6;
        // One layer spare: wgpu's OpenGL side takes six square layers for a cube map, and samples black.
        let layers = names.len() as u32 + 1;
        let sheets = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 1024, height: 1024, depth_or_array_layers: layers },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (layer, n) in names.iter().enumerate() {
            if let Some(mut p) = read_png(&data.join(format!("{n}.png"))) {
                // The original's own sheets are smaller, and all layers must be alike.
                if (p.0, p.1) != (1024, 1024) {
                    let small = remaster::Pic { w: p.0 as usize, h: p.1 as usize, n: 4, px: p.2 };
                    p = (1024, 1024, remaster::resize(&small, 1024, 1024, remaster::Filter::Linear).px);
                }
                upload(&queue, &sheets, layer as u32, levels, p);
            }
        }
        let view = sheets.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sheets = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &sheet_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
        });
        let (multi, picture) = targets(&device, size);
        let post = Post::new(&device, &picture);
        let data = data.to_path_buf();
        Ok(Gpu {
            adapter,
            device,
            queue,
            data,
            pipes,
            ball_pipe,
            screen,
            base,
            tex_layout,
            sheets,
            loaded: HashMap::new(),
            multi,
            picture,
            post,
            finish: Finish::default(),
            area: [0.0, 0.0, size[0] as f32, size[1] as f32],
            frames: 0,
            size,
        })
    }

    /// Size of the picture before it is scaled to the window.
    fn inner(&self) -> [u32; 2] {
        let most = self.device.limits().max_texture_dimension_2d as f32;
        let k = self.finish.scale.min(most / self.size[0].max(self.size[1]) as f32);
        self.size.map(|s| ((s as f32 * k).round() as u32).max(1))
    }
    pub fn resize(&mut self, size: [u32; 2]) {
        if size[0] > 0 && size[1] > 0 {
            self.size = size;
        }
        let want = self.inner();
        if want != [self.picture.width(), self.picture.height()] {
            (self.multi, self.picture) = targets(&self.device, want);
            (self.post.binds, self.post.halo) = Post::bind(&self.device, &self.post.layout, &self.post.values, &self.post.sampler, &self.picture);
        }
    }
    pub fn name(&self) -> String {
        let i = self.adapter.get_info();
        // The card alone; drivers add their own details in brackets.
        let card = i.name.split(" (").next().unwrap_or_default();
        format!("{}, {card}", if i.backend == wgpu::Backend::Gl { "OpenGL" } else { "Vulkan" })
    }

    fn load(&mut self, c: &Canvas, t: Tex) {
        if self.loaded.contains_key(&t) {
            return;
        }
        let name = &c.wanted[t];
        let (w, h, p) = if name.is_empty() {
            (1, 1, vec![255; 4])
        } else {
            read_png(&self.data.join(format!("{name}.png"))).unwrap_or_else(|| {
                eprintln!("missing picture: {name}");
                (1, 1, vec![0; 4])
            })
        };
        let levels = (w.min(h).ilog2() + 1).min(6);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        upload(&self.queue, &tex, 0, levels, (w, h, p));
        let view = tex.create_view(&Default::default());
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.tex_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
        });
        self.loaded.insert(t, Loaded { bind });
    }

    /// Renders the canvas into `picture`.
    pub fn render(&mut self, c: &Canvas) {
        for cmd in &c.cmds {
            if let Cmd::Tris { tex, .. } = cmd {
                self.load(c, *tex);
            }
        }
        self.resize(self.size);
        let [ax, ay, akx, aky] = c.fit(self.size);
        self.area = [ax, ay, c.w * akx, H * aky];
        let inner = [self.picture.width(), self.picture.height()];
        let [ox, oy, kx, ky] = c.fit(inner);
        let (w, h) = (inner[0] as f32, inner[1] as f32);
        self.queue.write_buffer(
            &self.screen,
            0,
            bytemuck::cast_slice(&[2.0 * kx / w, -2.0 * ky / h, 2.0 * ox / w - 1.0, 1.0 - 2.0 * oy / h]),
        );
        let buffer = |bytes: &[u8]| {
            let contents = if bytes.is_empty() { &[0u8; 128][..] } else { bytes };
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents,
                usage: wgpu::BufferUsages::VERTEX,
            })
        };
        let verts = buffer(bytemuck::cast_slice(&c.verts));
        let balls = buffer(bytemuck::cast_slice(&c.balls));
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let resolve = self.picture.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.multi,
                    depth_slice: None,
                    resolve_target: Some(&resolve),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.base, &[]);
            let full = [ox, oy, c.w * kx, H * ky];
            let set = |pass: &mut wgpu::RenderPass, r: [f32; 4]| {
                let x0 = r[0].clamp(0.0, w) as u32;
                let y0 = r[1].clamp(0.0, h) as u32;
                let x1 = (r[0] + r[2]).clamp(0.0, w).ceil() as u32;
                let y1 = (r[1] + r[3]).clamp(0.0, h).ceil() as u32;
                pass.set_scissor_rect(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
            };
            set(&mut pass, full);
            for cmd in &c.cmds {
                match *cmd {
                    Cmd::Tris { tex, blend, from, to } => {
                        pass.set_pipeline(&self.pipes[blend as usize]);
                        pass.set_bind_group(1, &self.loaded[&tex].bind, &[]);
                        pass.set_vertex_buffer(0, verts.slice(..));
                        pass.draw(from..to, 0..1);
                    }
                    Cmd::Balls { from, to } => {
                        pass.set_pipeline(&self.ball_pipe);
                        pass.set_bind_group(1, &self.sheets, &[]);
                        pass.set_vertex_buffer(0, balls.slice(..));
                        pass.draw(0..4, from..to);
                    }
                    Cmd::Clip(None) => set(&mut pass, full),
                    Cmd::Clip(Some(r)) => set(&mut pass, [ox + r[0] * kx, oy + r[1] * ky, r[2] * kx, r[3] * ky]),
                }
            }
        }
        self.queue.submit([enc.finish()]);
    }

    /// Shows `picture` in the window.
    pub fn present(&mut self, frame: wgpu::SurfaceTexture, format: wgpu::TextureFormat) {
        self.finish_into(&frame.texture.create_view(&Default::default()), format);
        frame.present();
    }

    fn finish_into(&mut self, out: &wgpu::TextureView, format: wgpu::TextureFormat) {
        let f = self.finish;
        self.frames = (self.frames + 1) % 997;
        let mut v = vec![
            self.size[0] as f32, self.size[1] as f32, 1.0 / self.picture.width() as f32, 1.0 / self.picture.height() as f32,
        ];
        v.extend(self.area);
        v.extend([f.glow, f.vignette, f.grain, f.sharpen, f.retro as f32, self.frames as f32, 0.0, 0.0]);
        v.extend(f.colors.concat());
        self.queue.write_buffer(&self.post.values, 0, bytemuck::cast_slice(&v));
        if !self.post.show.iter().any(|s| s.0 == format) {
            let p = Post::pipe(&self.device, &self.post.module, &self.post.layout, "show", format);
            self.post.show.push((format, p));
        }
        let show = &self.post.show.iter().find(|s| s.0 == format).unwrap().1;
        let mut enc = self.device.create_command_encoder(&Default::default());
        let mut draw = |to: &wgpu::TextureView, pipe: &wgpu::RenderPipeline, bind: &wgpu::BindGroup| {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: to,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        };
        let p = &self.post;
        if f.glow > 0.0 {
            draw(&p.halo[0], &p.pipes[0], &p.binds[0]);
            draw(&p.halo[1], &p.pipes[1], &p.binds[1]);
            draw(&p.halo[0], &p.pipes[2], &p.binds[2]);
        }
        draw(out, show, &p.binds[3]);
        self.queue.submit([enc.finish()]);
    }

    /// What the window would show, as RGBA.
    pub fn pixels(&mut self) -> Vec<u8> {
        let [w, h] = self.size;
        let shown = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.finish_into(&shown.create_view(&Default::default()), FORMAT);
        let row = (w * 4).next_multiple_of(256);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            shown.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            shown.size(),
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("reading the picture back"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("waiting for the graphics card");
        let d = buf.slice(..).get_mapped_range();
        d.chunks(row as usize).flat_map(|r| r[..(w * 4) as usize].iter().copied()).collect()
    }

    pub fn save(&mut self, path: &Path) {
        self.try_save(path).expect("writing the screenshot");
    }
    pub fn try_save(&mut self, path: &Path) -> std::io::Result<()> {
        let mut p = self.pixels();
        p.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        let f = std::fs::File::create(path)?;
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), self.size[0], self.size[1]);
        e.set_color(png::ColorType::Rgba);
        e.set_compression(png::Compression::Fast);
        e.write_header().and_then(|mut w| w.write_image_data(&p)).map_err(std::io::Error::other)
    }
}

impl Post {
    fn new(device: &wgpu::Device, picture: &wgpu::Texture) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("assets/post.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let tex = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, tex),
                entry(3, tex),
            ],
        });
        let values = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 112,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipes = ["bright", "blur_x", "blur_y"].map(|f| Self::pipe(device, &module, &layout, f, FORMAT));
        let (binds, halo) = Self::bind(device, &layout, &values, &sampler, picture);
        Post { module, layout, pipes, show: Vec::new(), values, sampler, binds, halo }
    }
    fn pipe(device: &wgpu::Device, module: &wgpu::ShaderModule, layout: &wgpu::BindGroupLayout, fs: &str, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        let l = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[layout], push_constant_ranges: &[] });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&l),
            vertex: wgpu::VertexState { module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(format.into())] }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        })
    }
    fn bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, values: &wgpu::Buffer, sampler: &wgpu::Sampler, picture: &wgpu::Texture) -> ([wgpu::BindGroup; 4], [wgpu::TextureView; 2]) {
        // The halo is as wide on every screen, so its size does not follow the window's.
        let ratio = picture.width() as f32 / picture.height() as f32;
        let small = || {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: ((270.0 * ratio) as u32).clamp(1, 2048), height: 270, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            t.create_view(&Default::default())
        };
        let (a, b, p) = (small(), small(), picture.create_view(&Default::default()));
        let make = |pic: &wgpu::TextureView, halo: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: values.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(pic) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(halo) },
                ],
            })
        };
        let spare = small();
        ([make(&p, &spare), make(&a, &spare), make(&b, &spare), make(&p, &a)], [a, b])
    }
}

fn targets(device: &wgpu::Device, [width, height]: [u32; 2]) -> (wgpu::TextureView, wgpu::Texture) {
    let make = |sample_count, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        })
    };
    let multi = make(SAMPLES, wgpu::TextureUsages::empty()).create_view(&Default::default());
    (multi, make(1, wgpu::TextureUsages::TEXTURE_BINDING))
}

fn upload(queue: &wgpu::Queue, tex: &wgpu::Texture, layer: u32, levels: u32, (mut w, mut h, mut p): (u32, u32, Vec<u8>)) {
    for mip_level in 0..levels {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level,
                origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            &p,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        (w, h, p) = halve(w, h, &p);
    }
}
