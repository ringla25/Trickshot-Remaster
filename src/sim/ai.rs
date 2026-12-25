//! The computer player's shot search (0x4021e0 and helpers), including its deliberate errors.
use super::rules::*;
use super::trig::{angle, cos, diff, len, sin};

/// Skill of the eight room levels, by the player's grade 0..=5 (0x449adc).
pub const SKILL: [[u8; 6]; 8] = [
    [0, 0, 1, 1, 2, 2],
    [1, 2, 2, 3, 3, 4],
    [2, 3, 3, 4, 4, 5],
    [0, 1, 1, 2, 2, 3],
    [2, 2, 3, 3, 4, 4],
    [0, 0, 0, 1, 1, 2],
    [3, 3, 4, 4, 5, 5],
    [1, 1, 2, 2, 3, 3],
];

/// How sure the computer is about a shot; higher is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hope {
    Desperate,
    OffCushion,
    Direct,
    Pot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub ball: usize,
    pub pocket: u8,
    pub hope: Hope,
    pub cost: f32,
    /// Where the cue ball must be at contact.
    pub ghost: [f32; 2],
    pub power: f32,
    pub tip: [f32; 2],
    /// Top players' contact heading, which the table then honours exactly.
    pub exact: Option<u16>,
}

struct Pot {
    plan: Plan,
    blocked: bool,
    cue_heading: u16,
    pot_heading: u16,
    to_ghost: f32,
    to_pocket: f32,
}

impl Match {
    /// Would potting ball `j` along with `i` be welcome?
    fn pot_together(&self, i: usize, j: usize) -> bool {
        let (a, b) = (self.kinds[i], self.kinds[j]);
        match self.game {
            Game::UsPool | Game::EuroPool if matches!(self.me().target, OPEN | ANY) => a != BLACK && b != BLACK,
            Game::UsPool | Game::EuroPool => a == b,
            Game::Snooker | Game::MiniSnooker => self.me().free_ball || self.me().target == RED && a == b,
            _ => true,
        }
    }

    fn at_pocket(&self, x: f32, y: f32) -> bool {
        self.world.table.nearest_pocket(x, y).1 < self.world.table.ball * self.world.table.ball * 1.5
    }

    /// Runs from (x, y) until it leaves the bed or meets a ball other than `skip`.
    /// Returns the nearest pocket, its squared distance and the length travelled.
    fn run_out(&self, skip: usize, x: f32, y: f32, dx: f32, dy: f32) -> (u8, f32, f32) {
        let (t, d) = (&self.world.table, self.world.table.ball);
        let (mut px, mut py) = (x, y);
        loop {
            px += dx;
            py += dy;
            if px.abs() > t.half_w || py.abs() > t.half_h || dx == 0.0 && dy == 0.0 {
                break;
            }
            let hit = (1..self.world.balls.len()).any(|j| {
                let b = &self.world.balls[j];
                b.on_table && j != skip && (b.x - px) * (b.x - px) + (b.y - py) * (b.y - py) < d * d * 1.21
            });
            if hit {
                break;
            }
        }
        let (p, d2) = t.nearest_pocket(px, py);
        (p as u8, d2, len(px - x, py - y))
    }

    /// Does the cue ball's tangent line lead into a pocket (0x401fe0)?
    fn scratches(&self, s: &Pot) -> bool {
        let b = &self.world.balls[s.plan.ball];
        let [gx, gy] = s.plan.ghost;
        let a = angle(b.x - gx, b.y - gy);
        let (l, r) = (a.wrapping_add(0x4000), a.wrapping_sub(0x4000));
        let dl = diff(l, s.cue_heading) as u32;
        let dr = diff(r, s.cue_heading) as u32;
        let a = if dl <= dr { l } else { r };
        // The original passes the ghost's x for both coordinates.
        let (_, d2, run) = self.run_out(s.plan.ball, gx, gx, sin(a) * 0.25, cos(a) * 0.25);
        run < self.world.table.half_h && d2 < self.world.table.ball * self.world.table.ball * 1.5
    }

    /// Room around the other legal balls: farther apart means a safer leave (0x401d20).
    fn spread(&self, i: usize) -> f32 {
        let b = &self.world.balls[i];
        (1..self.world.balls.len())
            .filter(|&j| j != i && self.world.balls[j].on_table && self.legal(j))
            .fold(1.0, |s, j| s + len(self.world.balls[j].x - b.x, self.world.balls[j].y - b.y))
    }

    /// Picks the shot for the computer player to move. `level` is 0..=5.
    pub fn plan(&mut self, level: u8, cloth: usize) -> Option<Plan> {
        if self.over || !self.world.balls[0].on_table || !self.world.balls[1..].iter().any(|b| b.on_table) {
            return None;
        }
        let play_safe = self.game.is_snooker() && self.snookers_needed(self.turn) != 0;
        let found = if play_safe { None } else { self.best_pot(level) };
        let mut plan = match found {
            Some(p) => p,
            None => self.any_hit()?,
        };
        self.add_errors(&mut plan, level);
        let me = self.me();
        let cue = super::shot::CUE_POWER[me.cue];
        plan.power = ((me.force as f32 * 0.00390625 + 1.0) * plan.power * [1.2, 1.0, 0.8][cloth] / (cue * cue))
            .clamp(super::shot::MIN_POWER, super::shot::MAX_POWER);
        Some(plan)
    }

    fn add_errors(&mut self, plan: &mut Plan, level: u8) {
        let t = &self.world.table;
        let (w, h) = (t.half_w - t.radius(), t.half_h - t.radius());
        if self.is_break {
            if self.game.is_snooker() {
                plan.power = 0.07;
            } else {
                plan.power = 0.12;
                let y = (self.rng.next() as u8 as f64 - 128.0) * 0.002;
                plan.ghost = [0.0, y as f32];
                plan.tip[1] = ((self.rng.next() & 15) - 8) as f32;
            }
            return;
        }
        let sloppy = 4 - level as i32;
        if sloppy > 0 {
            let mut ex = (self.rng.next() % (sloppy * 100)) as f64;
            let mut ey = (self.rng.next() % (sloppy * 100)) as f64;
            if self.rng.next() & 1 != 0 {
                ex = -ex;
            }
            if self.rng.next() & 1 != 0 {
                ey = -ey;
            }
            plan.ghost[0] = (ex * 0.0003 + plan.ghost[0] as f64) as f32;
            plan.ghost[1] = (ey * 0.0003 + plan.ghost[1] as f64) as f32;
        }
        plan.ghost = [plan.ghost[0].clamp(-w, w), plan.ghost[1].clamp(-h, h)];
    }

    fn best_pot(&mut self, level: u8) -> Option<Plan> {
        let pots = self.open_pots();
        let mut best: Option<Plan> = None;
        for mut s in pots {
            if s.blocked {
                continue;
            }
            let cut = diff(s.cue_heading, s.pot_heading).abs();
            let reach = s.to_pocket + s.to_pocket + s.to_ghost + 10.0;
            let power = (s.to_pocket + s.to_ghost) as f64 * (cut / 2 + 0x1000) as f64 * 6e-7;
            s.plan.power = (power as f32).max(0.02);
            if cut < 0x800 {
                let draw = ((self.rng.next() & 15) - 8) as f32;
                s.plan.tip[1] = draw;
                s.plan.power = ((1.0 - draw as f64 * 0.02) * s.plan.power as f64) as f32;
            }
            let [px, py] = self.world.table.pockets[s.plan.pocket as usize];
            let square = diff(s.pot_heading, angle(px, py)).abs();
            let mut cost = (square + 0x8000) as f32 * (cut + 0x2000) as f32 * reach;
            if matches!(s.plan.pocket, 1 | 4) {
                if square > 0x3000 {
                    continue;
                }
                cost *= 1.25;
            }
            if level >= 2 && self.scratches(&s) {
                continue;
            }
            let whim = (self.rng.next() & 0x7f) as f64 * 0.003921569 + 1.0;
            if level == 5 {
                s.plan.exact = Some(s.pot_heading);
            }
            let worth = if self.game.is_snooker() { POINTS[s.plan.ball] as f64 } else { 1.0 };
            s.plan.cost = (whim * cost as f64 / worth) as f32;
            s.plan.hope = Hope::Pot;
            if best.is_none_or(|b| s.plan.cost < b.cost) {
                best = Some(s.plan);
            }
        }
        best
    }

    /// Every legal ball and pocket with a clear line from ball to pocket.
    fn open_pots(&self) -> Vec<Pot> {
        let (t, balls) = (&self.world.table, &self.world.balls);
        let (d, r) = (t.ball, t.radius());
        let near = d * d * 1.21;
        let mut out = Vec::new();
        for i in (1..balls.len()).filter(|&i| balls[i].on_table && self.legal(i)) {
            for (p, &[px, py]) in t.pockets.iter().enumerate() {
                let b = &balls[i];
                let (mut dx, mut dy) = ((px as f64 * 0.95) as f32 - b.x, (py as f64 * 0.95) as f32 - b.y);
                let mut dist = len(dx, dy);
                if dist < d {
                    (dx, dy) = (px - b.x, py - b.y);
                    dist = len(dx, dy);
                }
                let heading = angle(dx, dy);
                let (gx, gy) = (b.x - d * sin(heading), b.y - d * cos(heading));
                let from_cue = angle(gx - balls[0].x, gy - balls[0].y);
                if diff(from_cue, heading).abs() > 0x3800 || self.at_pocket(gx, gy) {
                    continue;
                }
                let step = r * 0.25;
                let (mut x, mut y, mut left, mut clear) = (b.x, b.y, dist, true);
                while left > 0.0 && clear {
                    x += sin(heading) * step;
                    y += cos(heading) * step;
                    clear = !(0..balls.len()).any(|j| {
                        let o = &balls[j];
                        j != i
                            && o.on_table
                            && (o.x - x) * (o.x - x) + (o.y - y) * (o.y - y) < near
                            && !(self.at_pocket(o.x, o.y) && self.pot_together(i, j))
                    });
                    left -= step;
                }
                let edge = (r as f64 * 0.9) as f32;
                if !clear || gx.abs() > t.half_w - edge || gy.abs() > t.half_h - edge {
                    continue;
                }
                let (cx, cy) = (gx - balls[0].x, gy - balls[0].y);
                let (to_ghost, cue_heading) = (len(cx, cy), angle(cx, cy));
                let (mut x, mut y, mut left, mut blocked) = (balls[0].x, balls[0].y, to_ghost, false);
                while left > 0.0 && !blocked {
                    x += sin(cue_heading) * step;
                    y += cos(cue_heading) * step;
                    blocked = (1..balls.len()).any(|j| {
                        let o = &balls[j];
                        j != i && o.on_table && (o.x - x) * (o.x - x) + (o.y - y) * (o.y - y) < near
                    });
                    left -= step;
                }
                out.push(Pot {
                    plan: Plan {
                        ball: i,
                        pocket: p as u8,
                        hope: Hope::Direct,
                        cost: 1e12,
                        ghost: [gx, gy],
                        power: 0.0,
                        tip: [0.0; 2],
                        exact: None,
                    },
                    blocked,
                    cue_heading,
                    pot_heading: heading,
                    to_ghost,
                    to_pocket: dist,
                });
            }
        }
        out
    }

    /// No pot on: sweep 256 directions for a legal first contact, off cushions if needed.
    fn any_hit(&self) -> Option<Plan> {
        let (t, balls) = (&self.world.table, &self.world.balls);
        let (d, r) = (t.ball, t.radius());
        let (w, h) = (t.half_w - r, t.half_h - r);
        let mut best: Option<Plan> = None;
        let (mut best_score, mut fewest, mut longest) = (1e12f32, 0xffu8, 0f32);
        let strength = if matches!(self.game, Game::NineBall | Game::Killer | Game::SpeedBall) { 10.0f64 } else { 1.0 };
        for n in 0..256u32 {
            let a = (n << 8) as u16;
            let (mut dx, mut dy) = (sin(a) * r * 0.5, cos(a) * r * 0.5);
            let (mut x, mut y) = (dx + balls[0].x, dy + balls[0].y);
            let (mut gone, mut bounces, mut mark) = (0f32, 0u8, [0f32; 2]);
            let stop = 'path: loop {
                if gone > d && self.at_pocket(x, y) {
                    break None;
                }
                let (left, right, top, bottom) = (x < -w, w < x, y < -h, h < y);
                if left || right {
                    dx = -dx;
                    x = if left { -w } else { w };
                }
                if top || bottom {
                    dy = -dy;
                    y = if top { -h } else { h };
                }
                if bounces == 0 {
                    mark = [x, y];
                }
                bounces += (left || right || top || bottom) as u8;
                for i in 1..balls.len() {
                    if !balls[i].on_table {
                        continue;
                    }
                    let legal = self.legal(i);
                    let (ex, ey) = (balls[i].x - x, balls[i].y - y);
                    let d2 = ex * ex + ey * ey;
                    if legal && d2 < d * d {
                        break 'path Some(i);
                    }
                    if !legal && d2 < d * d * 1.44 || gone > 50.0 {
                        break 'path None;
                    }
                }
                gone += r * 0.5;
                x += dx;
                y += dy;
            };
            let make = |ball: usize, hope, cost, power| {
                let b = &balls[ball];
                let (pocket, ..) = self.run_out(ball, b.x, b.y, b.x - mark[0], b.y - mark[1]);
                Plan { ball, pocket, hope, cost, ghost: mark, power, tip: [0.0; 2], exact: None }
            };
            match stop {
                Some(i) if fewest >= bounces => {
                    let mut rival = self.clone();
                    rival.turn = self.next_player();
                    let score = bounces as f64 * 10000.0 + 5000.0 / rival.spread(i) as f64 + gone as f64;
                    let score = score as f32;
                    if best_score > score || best.is_none_or(|b| b.hope == Hope::Desperate) {
                        let power = (bounces as f64 * 0.02 + gone as f64 * 0.002 + 0.01) * strength;
                        let hope = if bounces == 0 { Hope::Direct } else { Hope::OffCushion };
                        best = Some(make(i, hope, score, power as f32));
                        (fewest, best_score) = (bounces, score);
                    }
                }
                None if gone > longest && best_score == 1e12 => {
                    longest = gone;
                    let i = (1..balls.len()).find(|&i| balls[i].on_table)?;
                    best = Some(make(i, Hope::Desperate, 1e12, (gone as f64 * 0.002 + 0.01) as f32));
                }
                _ => {}
            }
        }
        best
    }
}
