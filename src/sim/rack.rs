//! Setting up frames and putting balls back (0x422cf0, 0x411e40, 0x411fc0, 0x412210, 0x4126d0).
use super::physics::{Ball, World};
use super::rules::*;
use super::table::Kind as Bed;
use super::trig::{angle, cos, len, sin};
use super::Rng;

const TRIANGLE: [[f32; 2]; 16] = [
    [0.0, 0.0],
    [0.0, 0.0],
    [1.0, -0.5],
    [1.0, 0.5],
    [2.0, -1.0],
    [2.0, 0.0],
    [2.0, 1.0],
    [3.0, -1.5],
    [3.0, -0.5],
    [3.0, 0.5],
    [3.0, 1.5],
    [4.0, -2.0],
    [4.0, -1.0],
    [4.0, 0.0],
    [4.0, 1.0],
    [4.0, 2.0],
];
const DIAMOND: [[f32; 2]; 10] = [
    [0.0, 0.0],
    [0.0, 0.0],
    [1.0, -0.5],
    [1.0, 0.5],
    [2.0, -1.0],
    [2.0, 0.0],
    [2.0, 1.0],
    [3.0, -0.5],
    [3.0, 0.5],
    [4.0, 0.0],
];
/// Cue ball, yellow, green, brown, blue, pink, black.
pub const SPOTS: [[f32; 2]; 7] =
    [[-8.5, 0.0], [-6.0, 2.5], [-6.0, -2.5], [-6.0, 0.0], [0.0, 0.0], [4.2, 0.0], [9.75, 0.0]];

const POOL_KINDS: [Kind; 16] = [0, 2, 2, 3, 3, 1, 2, 2, 3, 2, 3, 3, 3, 2, 3, 2];
const NINE_KINDS: [Kind; 16] = [0, 2, 2, 2, 2, 3, 2, 2, 2, 1, 3, 3, 3, 3, 3, 3];
const SNOOKER_KINDS: [Kind; 7] = [CUE, YELLOW, GREEN, BROWN, BLUE, PINK, BLACK];
/// The line behind which the cue ball is placed from hand.
pub const HEAD: f32 = -6.0;

impl Match {
    pub fn new(game: Game, players: Vec<Player>, rules: EightBall, seed: u32) -> Self {
        let bed = if game.is_snooker() { Bed::Snooker } else { Bed::Pool };
        let mut m = Match {
            game,
            world: World::new(bed),
            kinds: Vec::new(),
            respot: Vec::new(),
            players,
            turn: 0,
            is_break: true,
            placement: Placement::Pending,
            over: false,
            winner: None,
            rules,
            killer: [true, false],
            nominated: None,
            must_nominate: false,
            lowest: 1,
            reds_gone: false,
            clearance: false,
            red_potted: false,
            left: 0,
            foul_value: 4,
            clock: 0,
            rng: Rng(seed),
        };
        m.rack();
        m
    }

    /// Starts a new frame; frames won and settings stay.
    pub fn rack(&mut self) {
        let d = self.world.table.ball;
        let rng = &mut self.rng;
        let mut spot = |p: [f32; 2], x: f32| {
            let jx = rng.next() as f32 * 1e-6;
            let jy = rng.next() as f32 * 1e-6;
            Ball::at((p[0] * d) as f32 * 0.9 + jx + x, p[1] * d + jy)
        };
        let (balls, kinds): (Vec<Ball>, Vec<Kind>) = match self.game {
            Game::NineBall | Game::SpeedBall => {
                (DIAMOND.map(|p| spot(p, 4.0)).to_vec(), NINE_KINDS[..10].to_vec())
            }
            Game::Snooker | Game::MiniSnooker => {
                let reds = if self.game == Game::Snooker { 15 } else { 10 };
                let mut b: Vec<Ball> = SPOTS.map(|p| Ball::at(p[0], p[1])).to_vec();
                b.extend(TRIANGLE[1..=reds].iter().map(|&p| spot(p, 5.0)));
                let mut k = SNOOKER_KINDS.to_vec();
                k.resize(7 + reds, RED);
                (b, k)
            }
            _ => (TRIANGLE.map(|p| spot(p, 4.0)).to_vec(), POOL_KINDS.to_vec()),
        };
        self.world.balls = balls;
        if !self.game.is_snooker() {
            (self.world.balls[0].x, self.world.balls[0].y) = (HEAD, 0.0);
        }
        for b in &mut self.world.balls {
            for _ in 0..2 {
                b.turn((rng.next() << 1) as u16, (rng.next() << 1) as u16, rng.next() << 1);
            }
        }
        self.respot = kinds.iter().map(|&k| self.game.is_snooker() && k != RED).collect();
        self.kinds = kinds;
        self.world.first_hit = None;
        self.world.moving = false;
        self.world.events.clear();
        self.is_break = true;
        self.placement = Placement::Pending;
        (self.over, self.winner) = (false, None);
        (self.nominated, self.must_nominate) = (None, false);
        (self.reds_gone, self.clearance, self.red_potted) = (false, false, false);
        self.left = if self.game == Game::Snooker { 147 } else { 107 };
        (self.lowest, self.clock) = (1, 0);
        for p in &mut self.players {
            p.target = if self.game.is_snooker() { RED } else { OPEN };
            (p.free_ball, p.free_shot, p.ball_in_hand) = (false, false, false);
            (p.score, p.run) = (0, 0);
            p.lives = if self.game == Game::Killer { 3 } else { 0 };
        }
    }

    /// Moves ball `i` to `to` if free, else to one of five halvings back toward `from`.
    pub fn try_place(&mut self, i: usize, from: [f32; 2], to: [f32; 2], tight: bool) -> bool {
        let d = self.world.table.ball;
        let gap = if tight { d * d * 0.9 } else { d * d };
        let mut p = to;
        for _ in 0..=5 {
            let free = self.world.balls.iter().enumerate().all(|(j, b)| {
                j == i || !b.on_table || (b.x - p[0]) * (b.x - p[0]) + (b.y - p[1]) * (b.y - p[1]) >= gap
            });
            if free {
                let b = &mut self.world.balls[i];
                let (dx, dy) = (p[0] - b.x, p[1] - b.y);
                b.turn(angle(dx, dy).wrapping_neg(), (len(dx, dy) * 25000.0) as i32 as u16, 0);
                (b.x, b.y) = (p[0], p[1]);
                return true;
            }
            p = [(from[0] + p[0]) * 0.5, (from[1] + p[1]) * 0.5];
        }
        false
    }

    fn at(&mut self, i: usize, p: [f32; 2]) -> bool {
        self.try_place(i, p, p, false)
    }

    fn revive(&mut self, i: usize) {
        self.world.balls[i].stop();
    }

    /// Slides along the long axis from `x` until ball `i` fits.
    fn slide(&mut self, i: usize, x: f32, y: f32, step: f64) -> bool {
        let limit = self.world.table.half_w - self.world.table.radius();
        let mut x = x;
        while x.abs() < limit {
            if self.at(i, [x, y]) {
                return true;
            }
            x = (x as f64 + step) as f32;
        }
        false
    }

    /// Returns a potted snooker colour to its spot, the highest free spot, or behind its own.
    pub fn respot_colour(&mut self, i: usize) {
        self.revive(i);
        for k in std::iter::once(i).chain((1..7).rev()) {
            if self.at(i, SPOTS[k]) {
                return;
            }
        }
        let [x, mut y] = SPOTS[i];
        loop {
            if self.slide(i, x, y, 0.1) || matches!(self.kinds[i], PINK | BLACK) && self.slide(i, x, y, -0.1) {
                return;
            }
            y += self.world.table.ball;
        }
    }

    /// The 9-ball goes back to the foot spot.
    pub fn respot_nine(&mut self) {
        self.revive(5);
        let (x, mut y) = (DIAMOND[5][0] + 4.0, DIAMOND[5][1]);
        while !self.slide(5, x, y, 0.1) && !self.slide(5, x, y, -0.1) {
            y += self.world.table.radius();
        }
    }

    /// Cue ball in the D: at the centre if `centre`, otherwise at a random free point.
    pub fn cue_to_d(&mut self, centre: bool) {
        self.revive(0);
        if centre && self.at(0, [HEAD, 0.0]) {
            return;
        }
        for _ in 0..1000 {
            let a = self.rng.next() as u16;
            let r = self.rng.next() as f32 * 7.629_394_5e-5;
            if self.at(0, [HEAD - r * sin(a), r * cos(a)]) {
                return;
            }
        }
        self.cue_behind_line();
    }

    /// Cue ball at a random free point behind the head line (0x412480).
    pub fn cue_behind_line(&mut self) {
        self.revive(0);
        let t = &self.world.table;
        let (w, h) = (t.half_w - t.radius(), t.half_h - t.radius());
        loop {
            let x = (-w * self.rng.next() as f32 * 3.051_757_8e-5).min(HEAD);
            let y = h * self.rng.next() as f32 * 3.051_757_8e-5;
            let y = if self.rng.next() & 1 != 0 { -y } else { y };
            if self.at(0, [x, y]) {
                return;
            }
        }
    }

    /// Cue ball at a random free point anywhere (0x4123c0).
    pub fn cue_anywhere(&mut self) {
        self.revive(0);
        let t = &self.world.table;
        let (w, h) = (t.half_w - t.radius(), t.half_h - t.radius());
        loop {
            let x = w * self.rng.next() as f32 * 3.051_757_8e-5;
            let y = h * self.rng.next() as f32 * 3.051_757_8e-5;
            let x = if self.rng.next() & 1 != 0 { -x } else { x };
            let y = if self.rng.next() & 1 != 0 { -y } else { y };
            if self.at(0, [x, y]) {
                return;
            }
        }
    }

    /// Where the cue ball may go when placed by hand.
    pub fn may_place(&self, x: f32, y: f32) -> bool {
        let t = &self.world.table;
        let inside = x.abs() <= t.half_w - t.radius() && y.abs() <= t.half_h - t.radius();
        if !inside {
            return false;
        }
        let in_d = x <= HEAD && len(x - HEAD, y) <= 2.5;
        match self.game {
            Game::Snooker | Game::MiniSnooker => in_d,
            _ if self.is_break => if self.rules.cue_in_d && self.game.is_8ball() { in_d } else { x <= HEAD },
            Game::NineBall => true,
            g if g.is_8ball() && self.rules.cue_in_d && !self.me().ball_in_hand => in_d,
            _ => self.me().ball_in_hand || x <= HEAD,
        }
    }

    /// Snooker: brings potted colours back. Call after `judge`.
    pub fn respot_colours(&mut self) {
        for i in 1..self.kinds.len().min(7) {
            if self.game.is_snooker() && !self.world.balls[i].on_table && self.respot[i] {
                self.respot_colour(i);
            }
        }
    }
}
