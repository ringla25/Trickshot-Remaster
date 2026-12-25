//! Immediate-mode controls: each call draws a control and reports what the player did to it.
use crate::gfx::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Esc,
    Enter,
    Back,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    F(u8),
}

/// One 60 Hz frame of input. Positions are in the 1920x1080 picture.
#[derive(Clone, Default, Debug)]
pub struct Input {
    pub mouse: [f32; 2],
    pub delta: [f32; 2],
    /// Left and right button held, just pressed, just released.
    pub down: [bool; 2],
    pub hit: [bool; 2],
    pub up: [bool; 2],
    pub wheel: f32,
    pub keys: Vec<Key>,
    pub typed: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub name: &'static str,
    pub volume: f32,
}

pub const VIOLET: Color = argb(0xff8060ff);
pub const GREY: Color = argb(0xff808080);

pub struct Ui<'a> {
    pub c: &'a mut Canvas,
    pub i: &'a Input,
    pub sounds: &'a mut Vec<Sound>,
}

impl Ui<'_> {
    pub fn sound(&mut self, name: &'static str, volume: f32) {
        self.sounds.push(Sound { name, volume });
    }
    /// Pointer in the units of the current view.
    pub fn mouse(&self) -> [f32; 2] {
        [(self.i.mouse[0] - self.c.origin[0]) / self.c.zoom, (self.i.mouse[1] - self.c.origin[1]) / self.c.zoom]
    }
    pub fn over(&self, [x, y, w, h]: [f32; 4]) -> bool {
        let m = self.mouse();
        m[0] >= x && m[0] < x + w && m[1] >= y && m[1] < y + h
    }
    pub fn clicked(&mut self, at: [f32; 4]) -> bool {
        let yes = self.i.hit[0] && self.over(at);
        if yes {
            self.sound("click", 0.7);
        }
        yes
    }
    pub fn key(&self, k: Key) -> bool {
        self.i.keys.contains(&k)
    }
    pub fn small(&mut self, x: f32, y: f32, s: &str, c: Color) {
        self.c.text(Font::Small, Align::Left, x, y, s, c);
    }
    pub fn centre(&mut self, font: Font, x: f32, y: f32, s: &str, c: Color) {
        self.c.text(font, Align::Center, x, y, s, c);
    }

    /// Brushed metal button; violet when `on`, dark when not `ready`.
    pub fn button(&mut self, at: [f32; 4], label: &str, on: bool, ready: bool) -> bool {
        let [x, y, w, h] = at;
        let hot = ready && self.over(at);
        let k = if !ready { 0.3 } else if hot { 1.0 } else { 0.72 };
        let t = self.c.tex("chrome");
        if on {
            self.c.gradient(Blend::Over, at, argb(0xff9478ff), argb(0xff6a48e8));
        } else {
            self.c.image(t, Blend::Over, at, [x / 256.0, y / 128.0, (x + w) / 256.0, (y + h) / 128.0], [k, k, k, 1.0]);
            self.c.across(Blend::Dim, at, [0.0, 0.0, 0.0, 1.0], [0.3, 0.3, 0.3, 1.0]);
        }
        self.c.rect([x, y, w, 0.7], fade(WHITE, 0.5 * k));
        self.c.rect([x, y + h - 0.7, w, 0.7], [0.0, 0.0, 0.0, 0.6]);
        let ink = if on { WHITE } else if ready { argb(0xff000000) } else { argb(0xff808080) };
        // Squeeze a label that is wider than its button.
        let wide = self.c.width(Font::Small, label);
        let (zoom, origin) = (self.c.zoom, self.c.origin);
        let k = ((w - 4.0) / wide).min(1.0);
        self.c.zoom = zoom * k;
        self.c.text(Font::Small, Align::Center, (x + w / 2.0) / k, (y + h / 2.0) / k - 6.0, label, ink);
        (self.c.zoom, self.c.origin) = (zoom, origin);
        ready && self.clicked(at)
    }
    /// Dark see-through box with a brushed rim.
    pub fn panel(&mut self, [x, y, w, h]: [f32; 4]) {
        self.c.round([x, y, w, h], 7.0, [0.04, 0.02, 0.07, 0.88], [0.0, 0.0, 0.0, 0.9]);
        self.c.frame([x, y, w, h], 7.0, 2.5, argb(0xffe0e0e8), argb(0xff505058));
    }
    /// Black marble slab with a bevelled rim.
    pub fn marble(&mut self, at: [f32; 4]) {
        let [x, y, w, h] = at;
        let t = self.c.tex("bdrop1");
        // One tile over the whole slab, dimmed so that writing on it stays readable.
        let tall = h / w;
        self.c.image(t, Blend::Over, at, [0.0, 0.5 - tall / 2.0, 1.0, 0.5 + tall / 2.0], [0.55, 0.55, 0.6, 1.0]);
        let (lo, hi) = (argb(0xff303030), argb(0xffa0a0a0));
        self.c.rect([x, y, w, 2.0], hi);
        self.c.rect([x, y, 2.0, h], hi);
        self.c.rect([x, y + h - 2.0, w, 2.0], lo);
        self.c.rect([x + w - 2.0, y, 2.0, h], lo);
    }
    pub fn stars(&mut self, x: f32, y: f32, n: u8, size: f32) {
        for k in 0..5 {
            let on = k < n;
            let (cx, cy) = (x + (k as f32 + 0.5) * size * 1.05, y + size / 2.0);
            let col = if on { argb(0xffb8a4ff) } else { argb(0x60806cc0) };
            for arm in 0..5 {
                let p = |a: f32, r: f32| {
                    let t = a * std::f32::consts::PI / 5.0;
                    [cx + t.sin() * r * size / 2.0, cy - t.cos() * r * size / 2.0]
                };
                let a = arm as f32 * 2.0;
                let v = [[cx, cy], p(a - 1.0, 0.42), p(a, 1.0), p(a + 1.0, 0.42)].map(|q| (q, [0.5; 2], col));
                let t = self.c.tex("");
                self.c.fan(t, Blend::Over, &v);
            }
        }
    }
    /// Text box; edits `s` while `active`.
    pub fn entry(&mut self, at: [f32; 4], s: &mut String, max: usize, active: bool) -> bool {
        let [x, y, _, h] = at;
        self.c.round(at, h / 2.0, [0.0, 0.0, 0.0, 0.85], [0.05, 0.03, 0.12, 0.85]);
        self.c.frame(at, h / 2.0, 1.5, if active { WHITE } else { GREY }, GREY);
        if active {
            for ch in self.i.typed.chars().filter(|c| *c != '#' && ((' '..='~').contains(c) || ('\u{a0}'..='\u{ff}').contains(c))) {
                if s.chars().count() < max {
                    s.push(ch);
                }
            }
            if self.key(Key::Back) {
                s.pop();
            }
        }
        let end = self.c.text(Font::Small, Align::Left, x + 8.0, y + h / 2.0 - 6.0, s, VIOLET);
        if active {
            self.c.rect([end + 1.0, y + 3.0, 4.0, h - 6.0], fade(VIOLET, 0.8));
        }
        self.clicked(at)
    }
}

/// Drifting haze.
pub fn smoke(c: &mut Canvas, tick: u32, density: u8, tint: Color) {
    if density == 0 {
        return;
    }
    let (t, at) = (tick as f32 / 60.0, [0.0, 0.0, c.w, H]);
    let s = c.tex("smoke");
    let a = density as f32 * 0.09;
    for (k, sx, sy) in [(1.0, 0.011, -0.017), (1.7, -0.014, -0.011)] {
        let (u, v) = (t * sx + (t * 0.11).sin() * 0.05, t * sy);
        let [r, g, b, _] = tint;
        c.image(s, Blend::Add, at, [u, v, u + 1.78 * k, v + k], [r * a, g * a, b * a, 1.0]);
    }
}
/// Coloured club light, additive.
pub fn beam(c: &mut Canvas, at: [f32; 2], r: f32, col: Color, k: f32) {
    c.disc(at, r, Blend::Add, [col[0] * k, col[1] * k, col[2] * k, 1.0], [0.0, 0.0, 0.0, 1.0]);
}
