//! 16-bit angles and lookup tables, as in the original (0x42a920, 0x42aa00).
//! Angle 0 points along +y and 0x4000 along +x: x = sin(a), y = cos(a).
//! The tables come from `libm`, not the system, so that two computers in one game hold the same ones.
use std::sync::OnceLock;

struct Tables {
    sin: Vec<f32>,
    atan: Vec<u16>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| Tables {
        sin: (0..0x10000).map(|i| libm::sin(i as f64 * 9.587379924285257e-05) as f32).collect(),
        atan: (0..=0x8000)
            .map(|i| (libm::atan2(i as f64, 32769.0) * 10430.378350470453 + 0.5) as u16)
            .collect(),
    })
}

pub fn sin(a: u16) -> f32 {
    tables().sin[a as usize]
}

pub fn cos(a: u16) -> f32 {
    tables().sin[a.wrapping_add(0x4000) as usize]
}

/// Heading of the vector (x, y).
pub fn angle(x: f32, y: f32) -> u16 {
    let (ax, ay) = (x.abs(), y.abs());
    let t = &tables().atan;
    let a = if ax < ay {
        t[(ax / ay * 32768.0) as usize]
    } else if ax != 0.0 {
        0x4000 - t[(ay / ax * 32768.0) as usize]
    } else {
        return 0x4000;
    };
    match (x < 0.0, y < 0.0) {
        (false, false) => a,
        (false, true) => 0x8000u16.wrapping_sub(a),
        (true, false) => a.wrapping_neg(),
        (true, true) => a.wrapping_add(0x8000),
    }
}

/// Signed shortest turn from `a` to `b`.
pub fn diff(a: u16, b: u16) -> i32 {
    let d = b as i32 - a as i32;
    if d > 0x8000 {
        d - 0x10000
    } else if d < -0x8000 {
        d + 0x10000
    } else {
        d
    }
}

pub fn rotate(x: f32, y: f32, a: u16) -> (f32, f32) {
    if a == 0 {
        return (x, y);
    }
    let (s, c) = (sin(a), cos(a));
    (x * c - y * s, x * s + y * c)
}

pub fn len(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// Multiply by a double constant and round, like the x87 in single-precision mode.
pub fn mul(a: f32, c: f64) -> f32 {
    (a as f64 * c) as f32
}
