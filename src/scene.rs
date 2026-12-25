//! The table and the balls. Geometry comes from the original's own draw calls, recorded to `assets/table_*.txt`.
use crate::gfx::*;
use crate::sim::physics::Ball as Body;
use crate::sim::rules::{Game, BLACK, CUE, GROUP_A};
use crate::sim::table::Kind as Bed;

/// The 800x520 table fills the height; the rail for scores and controls takes what is left.
pub const SCALE: f32 = H / 520.0;
pub const LEFT: f32 = W - 800.0 * SCALE;
pub const UNIT: f32 = 32.0;

/// Corner and scale of the table for a composition `w` wide. In the original's layout it sits under an 80-unit bar.
pub fn place(w: f32) -> [f32; 3] {
    if w < W {
        [0.0, 0.0, 1.8]
    } else {
        [LEFT, -80.0 * SCALE, SCALE]
    }
}
pub fn table_view(c: &mut Canvas) {
    let [x, y, k] = place(c.w);
    c.view(x, y, k);
}
/// Table units to the original's screen pixels.
pub fn px(x: f32, y: f32) -> [f32; 2] {
    [x * UNIT + 400.0, y * UNIT + 340.0]
}
/// Window picture position to table units.
pub fn from_screen(p: [f32; 2], w: f32) -> [f32; 2] {
    let [x, y, k] = place(w);
    [((p[0] - x) / k - 400.0) / UNIT, ((p[1] - y) / k - 340.0) / UNIT]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// 0..64 plain colours, 64..84 printed baizes, 84..88 the player's own.
    pub baize: u8,
    pub finish: u8,
    /// 0 US, 1 and 2 European.
    pub page: u8,
    pub set: u8,
    pub lamp: bool,
    pub shine: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look { baize: 21, finish: 5, page: 0, set: 5, lamp: true, shine: true }
    }
}

const fn row(first: u32, second: [u32; 6]) -> ([u32; 6], [u32; 6]) {
    ([first; 6], second)
}
/// Cushion colours of the printed baizes, then the cloth at the six pockets (0x449d10).
const CUSHIONS: [([u32; 6], [u32; 6]); 20] = {
    let (cream, red, black) = (0xe0dcb8, 0x9b0000, 0x181c18);
    [
        row(0x105410, [0x105410, 0x105410, 0x105410, 0x204010, 0x105410, 0x105410]),
        ([0x189000, 0xf80070, 0xd8fc00, 0xf00000, 0x000490, 0x00fcf8], [0x303430, 0x182018, 0x303430, 0x303430, 0x303430, 0x303430]),
        row(0xc03030, [0xc03030, 0xf0c498, 0xc03030, 0xc03030, 0xf0c498, 0xc03030]),
        row(0xf87c18, [0xf7b878, 0xf87c18, 0xf87c18, 0xf7b878, 0xf87c18, 0xf87c18]),
        row(0x403450, [0x403450, 0x100028, 0x403450, 0x403450, 0x100028, 0x403450]),
        row(0x407070, [0x407070, 0x407070, cream, 0x407070, cream, cream]),
        row(0x10a070, [0x10a070; 6]),
        row(0xa80000, [0xa80000; 6]),
        row(0x3a006c, [red; 6]),
        row(cream, [0x006900, cream, red, 0x006900, cream, red]),
        row(cream, [0x00004a, cream, red, 0x00004a, cream, red]),
        row(black, [black, black, black, 0xddc100, 0xddc100, 0xddc100]),
        row(red, [red; 6]),
        row(black, [0x006900, 0x6c0000, 0x6c0000, 0x006900, 0x6c0000, 0x6c0000]),
        row(cream, [red, red, red, 0x000089, 0x000089, 0x000089]),
        row(cream, [0x00004a, red, red, red, red, red]),
        row(0xffffff, [0xffffff; 6]),
        row(0x6b0098, [0x6b0098; 6]),
        row(0xc00030, [0xc00030; 6]),
        row(0xffffff, [0xffffff; 6]),
    ]
};

pub fn plain(n: u8) -> Color {
    let v = |k: u8| ((n >> k & 3) * 0x30) as f32 / 255.0;
    if n == 0 {
        argb(0xff202020)
    } else {
        [v(4), v(2), v(0), 1.0]
    }
}
pub fn baize_picture(n: u8) -> Option<String> {
    match n {
        64..=83 => Some(format!("baize{}", n - 63)),
        84.. => Some(format!("custom{}", n - 83)),
        _ => None,
    }
}

struct Piece {
    blend: Blend,
    tex: String,
    v: Vec<([f32; 2], [f32; 2], Color)>,
    raw: u32,
}

pub struct Table {
    kind: Bed,
    pieces: Vec<Piece>,
}

impl Table {
    pub fn new(kind: Bed) -> Self {
        let src = match kind {
            Bed::Pool => include_str!("assets/table_pool.txt"),
            Bed::Snooker => include_str!("assets/table_snooker.txt"),
        };
        let pieces = src.lines().filter(|l| l.starts_with("fan")).map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let n = |s: &str| s.parse::<f32>().unwrap();
            let v: Vec<_> = w[3..]
                .chunks(5)
                .map(|p| ([n(p[0]), n(p[1])], [n(p[3]), n(p[4])], argb(u32::from_str_radix(p[2], 16).unwrap())))
                .collect();
            let raw = u32::from_str_radix(w[5], 16).unwrap();
            let flat = v.iter().all(|p| p.1 == v[0].1);
            let blend = [Blend::Over, Blend::Over, Blend::Add, Blend::Dim][w[1].parse::<usize>().unwrap()];
            Piece { blend, tex: if flat || w[2] == "none" { String::new() } else { w[2].into() }, v, raw }
        });
        Table { kind, pieces: pieces.collect() }
    }

    fn piece(&self, c: &mut Canvas, i: usize, look: &Look) {
        let p = &self.pieces[i];
        if p.tex.starts_with("glow") && !look.lamp {
            return;
        }
        let mid = p.v.iter().fold([0.0; 2], |a, v| [a[0] + v.0[0] / p.v.len() as f32, a[1] + v.0[1] / p.v.len() as f32]);
        let cloth = plain(look.baize);
        let picture = look.baize >= 64;
        let colours = CUSHIONS.get(look.baize as usize - 64 * picture as usize).filter(|_| picture);
        let column = if mid[0] < 266.0 { 0 } else if mid[0] < 534.0 { 1 } else { 2 };
        let tint = match p.raw {
            0xff303030 if !p.tex.is_empty() => Some(match colours {
                Some(k) => argb(0xff000000 | k.1[column + 3 * (mid[1] > 340.0) as usize]),
                None if picture => argb(0xffe0dcb8),
                None => cloth,
            }),
            0xff3c3c3c => Some(match colours {
                // Top left, top right, bottom left, bottom right, left, right.
                Some(k) => argb(
                    0xff000000
                        | k.0[if mid[0] < 60.0 {
                            4
                        } else if mid[0] > 740.0 {
                            5
                        } else {
                            2 * (mid[1] > 340.0) as usize + (mid[0] > 400.0) as usize
                        }],
                ),
                None if picture => argb(0xffe8dcc0),
                None => shade(cloth, 1.25),
            }),
            _ => None,
        };
        // Cloth round a hole: shade what lies there instead of laying a patch of one colour over the pattern.
        let mouth = p.raw == 0xff303030 && !p.tex.is_empty();
        let tint = if mouth { Some(WHITE) } else { tint };
        let edges = p.tex == "edges";
        let v: Vec<_> = p
            .v
            .iter()
            .map(|&(pos, uv, col)| {
                let uv = if edges {
                    // The recording used finish 5.
                    [uv[0], uv[1] - 0.625 + look.finish as f32 / 8.0]
                } else if p.tex.is_empty() {
                    [0.5; 2]
                } else if p.tex == "pockets1" && column == 1 && p.raw == 0xffffffff {
                    // Stop short of the next tile on the sheet.
                    [uv[0].min(0.5545), uv[1].clamp(0.001, 0.999)]
                } else {
                    uv.map(|k| k.clamp(0.001, 0.999))
                };
                (pos, uv, tint.unwrap_or(col))
            })
            .collect();
        let t = c.tex(&p.tex);
        if self.kind == Bed::Snooker && (1..7).contains(&i) {
            // The dark inside of a net: only the round part, so that it does not cover the cloth.
            let (a, b, d) = (&v[0], &v[1], &v[3]);
            // The rings are listed corners first, the nets row by row.
            let ring = &self.pieces[[7, 11, 8, 9, 12, 10][i - 1]].v;
            let mid = [(ring[0].0[0] + ring[2].0[0]) / 2.0, (ring[0].0[1] + ring[2].0[1]) / 2.0];
            let round: Vec<_> = (0..40)
                .map(|k| {
                    let (s, q) = (k as f32 * std::f32::consts::TAU / 40.0).sin_cos();
                    let at = [mid[0] + q * 17.5, mid[1] + s * 17.5];
                    let (x, y) = ((at[0] - a.0[0]) / (b.0[0] - a.0[0]), (at[1] - a.0[1]) / (d.0[1] - a.0[1]));
                    (at, [a.1[0] + (b.1[0] - a.1[0]) * x, a.1[1] + (d.1[1] - a.1[1]) * y], a.2)
                })
                .collect();
            c.fan(t, p.blend, &round);
            return;
        }
        c.fan(t, p.blend, &v);
    }

    /// Everything under the balls.
    pub fn draw(&self, c: &mut Canvas, look: &Look) {
        let t = c.tex(&baize_picture(look.baize).unwrap_or_default());
        let col = if look.baize < 64 { plain(look.baize) } else { WHITE };
        c.image(t, Blend::Cloth, [32.0, 112.0, 736.0, 456.0], [0.0, 0.0, 1.0, 1.0], col);
        if self.kind == Bed::Snooker {
            c.image(t, Blend::Cloth, [16.0, 96.0, 768.0, 488.0], [0.0, 0.0, 1.0, 1.0], col);
        }
        let line = argb(0xff282828);
        let end = if self.kind == Bed::Pool { 82 } else { self.pieces.len() };
        let mut arc = false;
        for i in 1..end.min(self.pieces.len()) {
            // The D is a separate strip in the original, drawn right after the line across the table.
            if !arc && self.pieces[i].blend == Blend::Add {
                use std::f32::consts::FRAC_PI_2 as Q;
                c.ring([208.0, 340.0], 79.4, 80.6, Q, 3.0 * Q, Blend::Add, line, line);
                arc = true;
            }
            // The black squares behind the holes would hide the cloth.
            if !self.backing(i) {
                self.piece(c, i, look);
            }
        }
    }
    fn backing(&self, i: usize) -> bool {
        let last = self.pieces.iter().position(|p| p.raw == 0xff303030 && !p.tex.is_empty()).unwrap_or(0);
        i < last && self.pieces[i].raw == 0xff000000 && self.pieces[i].tex.is_empty()
    }
    /// Metal pocket covers, over the balls.
    pub fn covers(&self, c: &mut Canvas, look: &Look) {
        if self.kind == Bed::Pool {
            for i in 81..self.pieces.len() {
                self.piece(c, i, look);
            }
        }
    }
}

/// Colour, stripe and number of a ball, as the original's tables give them.
#[derive(Clone, Copy, Debug)]
pub struct Skin {
    color: Color,
    band: [f32; 4],
    disc: [f32; 4],
    tint: [f32; 4],
}


/// Printed number of each slot: 8-ball rack and 9-ball rack.
const NUMBERS: [u8; 16] = [0, 1, 4, 9, 12, 8, 3, 2, 11, 5, 10, 15, 13, 6, 14, 7];
const NUMBERS9: [u8; 16] = [0, 1, 6, 7, 5, 9, 4, 2, 3, 8, 10, 11, 12, 13, 14, 15];

impl Skin {
    /// The colour one remembers the ball by.
    pub fn main(&self) -> Color {
        if self.band[3] > 0.0 { self.tint } else { self.color }
    }
    pub fn of(game: Game, look: &Look, slot: usize, kind: u8) -> Skin {
        let palette = crate::palette::POOL;
        let cream = argb(palette[0]);
        let none = [0.0; 4];
        let mut s = Skin { color: cream, band: none, disc: none, tint: WHITE };
        if kind == CUE && slot == 0 {
            return s;
        }
        if game.is_snooker() {
            const SLOT: [usize; 7] = [0, 2, 5, 8, 6, 7, 1];
            s.color = argb(crate::palette::SNOOKER[SLOT.get(slot).copied().unwrap_or(3)]);
            return s;
        }
        // Group A, black, group B.
        let group = if kind == BLACK { 1 } else if kind == GROUP_A { 0 } else { 2 };
        let set = look.set as usize & 7;
        let n = if matches!(game, Game::NineBall | Game::SpeedBall) { NUMBERS9[slot] } else { NUMBERS[slot] };
        let pick = |rows: &[[u8; 16]; 8]| rows[set][[1, 5, 3][group]] as usize;
        match look.page {
            0 => {
                if set == 5 {
                    let solid = [0usize, 2, 6, 3, 7, 4, 5, 8, 1][if n > 8 { n as usize - 8 } else { n as usize }];
                    if n > 8 {
                        s.band = [0.0, 0.0, 0.0, 2.0];
                        s.tint = argb(palette[solid]);
                    } else {
                        s.color = argb(palette[solid]);
                    }
                } else {
                    s.color = argb(palette[pick(&crate::palette::US)]);
                    let r = crate::palette::US_BANDS[set][group];
                    let sheet = if set == 7 { 4.0 } else { 0.0 };
                    s.band = [r[0] as f32, r[1] as f32, sheet, 1.0];
                }
                let (sheet, top, mode) = match set {
                    0..=3 => (3.0, set as f32 * 56.0, 2.0),
                    4 => (4.0, 0.0, 2.0),
                    5 => (5.0, 0.0, 1.0),
                    6 => (4.0, 56.0, 2.0),
                    _ => (4.0, 112.0, 2.0),
                };
                let col = if n < 10 { n as f32 - 1.0 } else { n as f32 - 10.0 };
                s.disc = [col * 28.0 + 14.0, top + if n < 10 { 14.0 } else { 42.0 }, sheet, mode];
                if mode == 2.0 {
                    s.tint = argb(crate::palette::INK[set][group]);
                }
            }
            1 => s.color = argb(palette[pick(&crate::palette::EURO)]),
            _ => {
                s.color = argb(palette[pick(&crate::palette::EURO2)]);
                let r = crate::palette::EURO2_BANDS[set][group];
                s.band = [r[0] as f32, r[1] as f32, if set < 6 { 1.0 } else { 2.0 }, 1.0];
            }
        }
        s
    }
}

pub const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// One ball anywhere on screen. `lamp` is where the light stands relative to the ball.
pub fn ball(c: &mut Canvas, s: &Skin, at: [f32; 2], r: f32, orient: [[f32; 3]; 3], lamp: [f32; 2], bright: f32, alpha: f32, shine: bool) {
    c.ball(Ball {
        at: [at[0], at[1], r, 0.0],
        orient,
        color: fade(s.color, alpha),
        band: s.band,
        disc: s.disc,
        tint: s.tint,
        light: [lamp[0], lamp[1], shine as u8 as f32, bright],
    });
}

fn lamp(p: [f32; 2]) -> [f32; 2] {
    [(400.0 - p[0]) / 420.0, (340.0 - p[1]) / 420.0]
}

/// Soft shadow thrown away from the lamp over the middle of the table.
pub fn shadow(c: &mut Canvas, x: f32, y: f32, r: f32, k: f32) {
    let p = px(x, y);
    let l = lamp(p);
    let none = [0.0, 0.0, 0.0, 1.0];
    for (off, size, dark) in [(0.42, 1.75, 0.42), (0.16, 1.28, 0.55)] {
        let d = dark * k;
        c.disc([p[0] - l[0] * r * off * 2.2, p[1] - l[1] * r * off * 2.2 + r * 0.05], r * size, Blend::Dim, [d, d, d, 1.0], none);
    }
}

pub fn radius(kind: Bed) -> f32 {
    if kind == Bed::Pool {
        16.0
    } else {
        13.0
    }
}

pub fn draw_balls(c: &mut Canvas, game: Game, kinds: &[u8], balls: &[Body], look: &Look) {
    let r = radius(if game.is_snooker() { Bed::Snooker } else { Bed::Pool });
    for b in balls.iter().filter(|b| b.on_table) {
        shadow(c, b.x, b.y, r, if look.lamp { 1.0 } else { 0.6 });
    }
    for (i, b) in balls.iter().enumerate().filter(|(_, b)| b.on_table) {
        let p = px(b.x, b.y);
        let s = Skin::of(game, look, i, kinds[i]);
        let l = lamp(p);
        let bright = if look.lamp { 1.12 - 0.34 * (l[0] * l[0] + l[1] * l[1]) } else { 0.92 };
        ball(c, &s, p, r, b.orient, l, bright, 1.0, look.shine);
    }
}
