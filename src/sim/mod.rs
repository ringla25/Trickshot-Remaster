//! Game simulation in the original's own units (1.0 = 32 px of the 800x600 screen).
//! No I/O, no rendering: everything here runs headless.
pub mod ai;
pub mod pack;
pub mod physics;
pub mod rack;
pub mod rules;
pub mod shot;
pub mod table;
pub mod trig;

/// The C runtime generator the original used, so seeded games can be compared.
#[derive(Clone, Copy, Debug)]
pub struct Rng(pub u32);

impl Rng {
    /// 0..=0x7fff
    pub fn next(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(214013).wrapping_add(2531011);
        (self.0 >> 16 & 0x7fff) as i32
    }
}
