//! Ball motion (0x40f6c0) and cushions/pockets (0x410410), ported step by step.
use super::table::{Kind, Table, FACES};
use super::trig::{angle, cos, diff, len, mul, rotate, sin};

/// Physics steps per 60 Hz frame.
pub const SUBSTEPS: u32 = 8;
pub const MAX_BALLS: usize = 22;

const CUSHION: [f32; 3] = [0.8, 0.85, 0.9];
const SIDE_DECAY: [f32; 3] = [0.9975, 0.998, 0.9985];
const DRAG: [f32; 3] = [0.25, 0.22, 0.2];

pub type Mat3 = [[f32; 3]; 3];

#[derive(Clone, Copy, Debug)]
pub struct Ball {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// Rolling velocity; differs from (vx, vy) while the ball slides.
    pub wx: f32,
    pub wy: f32,
    pub roll: f32,
    /// Side spin.
    pub side: f32,
    pub speed: f32,
    pub heading: u16,
    pub roll_heading: u16,
    pub on_table: bool,
    pub moving: bool,
    /// Went down during this shot.
    pub potted: bool,
    pub pocket: u8,
    /// Touched a cushion after the first contact of this shot.
    pub cushioned: bool,
    pub orient: Mat3,
    hits: u8,
    pending: [Option<(f32, f32)>; MAX_BALLS],
}

impl Default for Ball {
    fn default() -> Self {
        Ball {
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            wx: 0.0,
            wy: 0.0,
            roll: 0.0,
            side: 0.0,
            speed: 0.0,
            heading: 0,
            roll_heading: 0,
            on_table: true,
            moving: false,
            potted: false,
            pocket: 0,
            cushioned: false,
            orient: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            hits: 0,
            pending: [None; MAX_BALLS],
        }
    }
}

impl Ball {
    pub fn at(x: f32, y: f32) -> Self {
        Ball { x, y, ..Default::default() }
    }

    pub fn stop(&mut self) {
        let (x, y, orient) = (self.x, self.y, self.orient);
        *self = Ball { x, y, orient, ..Default::default() };
    }

    /// Rolls the ball `roll` angle units along `heading`, then turns it by `spin`.
    pub fn turn(&mut self, heading: u16, roll: u16, spin: i32) {
        for c in &mut self.orient {
            (c[0], c[1]) = rotate(c[0], c[1], heading);
            let (y, z) = (c[1], c[2]);
            let (s, k) = (sin(roll), cos(roll));
            (c[1], c[2]) = (y * k + z * s, z * k - y * s);
            (c[0], c[1]) = rotate(c[0], c[1], (spin - heading as i32) as u16);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Two balls met with this closing speed.
    Click { a: u8, b: u8, speed: f32 },
    Cushion { ball: u8, speed: f32 },
    Pocket { ball: u8, pocket: u8, speed: f32 },
}

#[derive(Clone, Debug)]
pub struct World {
    pub table: Table,
    pub balls: Vec<Ball>,
    /// Cloth speed 0 slow, 1 medium, 2 fast.
    pub cloth: usize,
    /// Cushion liveliness 0..2.
    pub cushion: usize,
    /// Ball the cue ball met first in this shot.
    pub first_hit: Option<u8>,
    pub moving: bool,
    /// Computer players shoot without cushion spin; the original zeroes it.
    pub plain_cushions: bool,
    /// Ball held in the hand: it ignores cushions.
    pub held: Option<u8>,
    /// Corrected contact heading for a computer player's planned pot.
    pub contact_override: Option<u16>,
    pub events: Vec<Event>,
}

impl World {
    pub fn new(kind: Kind) -> Self {
        World {
            table: Table::new(kind),
            balls: Vec::new(),
            cloth: 1,
            cushion: 1,
            first_hit: None,
            moving: false,
            plain_cushions: false,
            held: None,
            contact_override: None,
            events: Vec::new(),
        }
    }

    /// One 60 Hz frame.
    pub fn frame(&mut self) {
        self.moving = false;
        for b in &mut self.balls {
            if b.on_table && b.moving {
                let roll = (b.roll * (25000 * SUBSTEPS) as f32) as i32 as u16;
                let spin = (b.side * (25000 * SUBSTEPS) as f32) as i32;
                b.turn(b.roll_heading.wrapping_neg(), roll, spin);
            }
        }
        for _ in 0..SUBSTEPS {
            self.step();
        }
    }

    pub fn step(&mut self) {
        let (lx, ly) = (self.table.half_w - self.table.radius(), self.table.half_h - self.table.radius());
        for i in 0..self.balls.len() {
            if !self.balls[i].on_table || !self.balls[i].moving {
                continue;
            }
            self.apply_hits(i);
            self.balls[i].advance(self.cloth);
            self.moving |= self.balls[i].moving;
            let b = &self.balls[i];
            if b.x < -lx || b.x > lx || b.y < -ly || b.y > ly {
                self.edges(i);
            }
        }
        for b in &mut self.balls {
            b.hits = 0;
        }
        for i in 0..self.balls.len() {
            if !self.balls[i].on_table || self.held == Some(i as u8) {
                continue;
            }
            for j in i + 1..self.balls.len() {
                self.collide(i, j);
            }
        }
    }

    fn apply_hits(&mut self, i: usize) {
        if self.balls[i].hits == 0 {
            return;
        }
        for j in 0..self.balls.len() {
            if let Some((ix, iy)) = self.balls[i].pending[j].take() {
                let k = 2.0 / (self.balls[j].hits as f32 + 1.0);
                let b = &mut self.balls[i];
                let (dx, dy) = (k * ix, k * iy);
                b.vx += dx;
                b.vy += dy;
                b.x += dx;
                b.y += dy;
            }
        }
    }

    fn collide(&mut self, i: usize, j: usize) {
        let (a, b) = (self.balls[i], self.balls[j]);
        if !b.on_table || !(a.moving || b.moving) {
            return;
        }
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let d2 = dy * dy + dx * dx;
        if d2 >= self.table.ball * self.table.ball {
            return;
        }
        // Only when a tenth of a step ahead they are no farther apart.
        let nx = (mul(b.vx, 0.1) + b.x) - (mul(a.vx, 0.1) + a.x);
        let ny = (mul(b.vy, 0.1) + b.y) - (mul(a.vy, 0.1) + a.y);
        if ny * ny + nx * nx > d2 {
            return;
        }
        if i == 0 && self.first_hit.is_none() {
            self.first_hit = Some(j as u8);
        }
        let (rx, ry) = (a.vx - b.vx, a.vy - b.vy);
        let mut normal = angle(dx, dy);
        let rel = len(rx, ry);
        let off = diff(angle(rx, ry), normal).unsigned_abs() as u16;
        let push = (rel * cos(off)).abs();
        if i == 0 {
            if let Some(h) = self.contact_override.take() {
                normal = h;
            }
        }
        let (px, py) = (push * sin(normal), push * cos(normal));
        self.balls[i].pending[j] = Some((-px, -py));
        self.balls[j].pending[i] = Some((px, py));
        for k in [i, j] {
            self.balls[k].moving = true;
            self.balls[k].hits = self.balls[k].hits.wrapping_add(1);
        }
        self.events.push(Event::Click { a: i as u8, b: j as u8, speed: push });
    }

    /// Pockets first, then the 18 cushion faces and 12 jaw corners.
    fn edges(&mut self, i: usize) {
        if self.held == Some(i as u8) {
            return;
        }
        let (hw, hh) = (self.table.half_w, self.table.half_h);
        let inset = if self.table.kind == Kind::Snooker { 0.2 } else { 0.0 };
        let b = &mut self.balls[i];
        if b.x < inset - hw || hw - inset < b.x || b.y < inset - hh || hh - inset < b.y {
            let (p, d2) = self.table.nearest_pocket(b.x, b.y);
            b.pocket = p as u8;
            if (d2 as f64) < 0.6 {
                let [px, py] = self.table.pockets[p];
                b.vx = mul(mul(px, 1.02) - b.x, 0.0002) + b.vx;
                b.vy = mul(mul(py, 1.02) - b.y, 0.0002) + b.vy;
            }
            if (d2 as f64) < 0.3 {
                b.on_table = false;
                b.potted = true;
                self.events.push(Event::Pocket { ball: i as u8, pocket: p as u8, speed: b.speed });
                return;
            }
        }
        let radius = self.table.radius();
        for k in 0..self.table.rails.len() {
            let (local, rail) = (self.table.local[k], self.table.rails[k]);
            let b = &mut self.balls[i];
            let (mut lx, mut wall) = (b.x, 0);
            if k < FACES {
                let (x, y) = rotate(b.x, b.y, local.angle);
                lx = x;
                if !(x > local.p[0] && x < local.q[0] && radius + y > local.p[1]) {
                    continue;
                }
            } else {
                let (dx, dy) = (rail.p[0] - b.x, rail.p[1] - b.y);
                if dy * dy + dx * dx >= radius * radius {
                    continue;
                }
                wall = angle(dx, dy);
            }
            let turn = diff(rail.angle, b.heading);
            if turn.abs() > 0x4000 {
                continue; // already leaving
            }
            let face = if turn <= 0 { -1.0f32 } else { 1.0 };
            let along = cos(turn as u16).abs();
            let (mut vx, mut vy) = rotate(b.vx, b.vy, local.angle);
            vy = -(local.bounce * CUSHION[self.cushion] * vy);
            vx *= CUSHION[self.cushion];
            let kick = b.side / ((b.speed as f64 + 0.001) as f32) * along * 4096.0;
            let kick = (kick as i32).clamp(-0x2000, 0x2000);
            (b.vx, b.vy) = rotate(vx, vy, ((local.angle as i32).wrapping_add(kick) as u16).wrapping_neg());
            if k < FACES {
                let y = ((local.p[1] - radius) as f64 - 0.02) as f32;
                (b.x, b.y) = rotate(lx, y, local.angle.wrapping_neg());
            } else {
                let r = (radius as f64 + 0.02) as f32;
                b.x = rail.p[0] - sin(wall) * r;
                b.y = rail.p[1] - cos(wall) * r;
            }
            if self.plain_cushions {
                (b.wx, b.wy, b.side) = (0.0, 0.0, 0.0);
            } else {
                b.wx = mul(b.wx, 0.6);
                b.wy = mul(b.wy, 0.6);
                b.side = mul(b.side, 0.2);
                if b.speed as f64 > 0.002 {
                    b.side -= mul((1.0 - along) * face * b.speed * b.speed, 20.0);
                }
            }
            if i != 0 || self.first_hit.is_some() {
                b.cushioned = true;
            }
            self.events.push(Event::Cushion { ball: i as u8, speed: b.speed });
            return;
        }
    }
}

impl Ball {
    /// One substep of free motion: sliding turns into rolling, side spin curves the path.
    pub fn advance(&mut self, cloth: usize) {
        self.speed = len(self.vx, self.vy);
        while self.speed > 0.5 {
            self.vx *= 0.5;
            self.vy *= 0.5;
            self.speed = len(self.vx, self.vy);
        }
        self.heading = angle(self.vx, self.vy);
        self.x += self.vx;
        self.y += self.vy;
        self.spin_and_drag(cloth);
        let still = |v: f32| (v.abs() as f64) <= 0.0001;
        if still(self.vx) && still(self.vy) && still(self.side) && still(self.roll) {
            (self.vx, self.vy, self.roll, self.side) = (0.0, 0.0, 0.0, 0.0);
            self.moving = false;
        } else {
            self.moving = true;
        }
    }

    /// Shared with the aiming preview, which runs it on a copy of the cue ball.
    pub fn spin_and_drag(&mut self, cloth: usize) {
        let drag = DRAG[cloth];
        let (sx, sy) = (self.wx - self.vx, self.wy - self.vy);
        let grip = (0.0001 / ((sy * sy + sx * sx) as f64 + 0.001) as f32 as f64) as f32;
        self.wx = (self.vx - self.wx) * grip + self.wx;
        self.wy = (self.vy - self.wy) * grip + self.wy;
        self.side *= SIDE_DECAY[cloth];
        self.roll = len(self.wx, self.wy);
        self.roll_heading = angle(self.wx, self.wy);
        self.vx = (self.wx - self.vx) * drag * grip + self.vx;
        self.vy = (self.wy - self.vy) * drag * grip + self.vy;
        self.vx -= mul(drag * grip * self.vx, 0.025);
        self.vy -= mul(drag * grip * self.vy, 0.025);
        if (self.speed as f64) < 0.005 && grip as f64 > 0.09 {
            self.vx -= mul(drag * self.vx, 0.01);
            self.vy -= mul(drag * self.vy, 0.01);
        }
        let across = self.heading.wrapping_add(0x4000);
        self.vx -= mul(sin(across) * self.speed * self.side * drag, 0.02);
        self.vy -= mul(cos(across) * self.speed * self.side * drag, 0.02);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(w: &mut World) -> u32 {
        for n in 0..6000 {
            w.frame();
            if !w.moving {
                return n;
            }
        }
        panic!("balls never stopped");
    }

    #[test]
    fn head_on_hit_moves_the_object_ball() {
        let mut w = World::new(Kind::Pool);
        w.balls = vec![Ball::at(-6.0, 0.0), Ball::at(0.0, 0.0)];
        w.balls[0].vx = 0.03;
        w.balls[0].moving = true;
        run(&mut w);
        assert_eq!(w.first_hit, Some(1));
        assert!(w.balls[1].x != 0.0);
    }

    #[test]
    fn straight_shot_drops_in_the_corner() {
        let mut w = World::new(Kind::Pool);
        w.balls = vec![Ball::at(8.0, 3.65)];
        let h = angle(3.0, 3.0);
        (w.balls[0].vx, w.balls[0].vy, w.balls[0].moving) = (sin(h) * 0.05, cos(h) * 0.05, true);
        run(&mut w);
        assert!(!w.balls[0].on_table);
        assert_eq!(w.balls[0].pocket, 5);
    }

    #[test]
    fn balls_stay_on_the_table() {
        for seed in 0..200u32 {
            let mut w = World::new(if seed % 2 == 0 { Kind::Pool } else { Kind::Snooker });
            w.balls = (0..12).map(|i| Ball::at((i % 4) as f32 * 1.2 - 3.0, (i / 4) as f32 * 1.2 - 1.0)).collect();
            let h = (seed * 7919) as u16;
            (w.balls[0].vx, w.balls[0].vy, w.balls[0].moving) = (sin(h) * 0.4, cos(h) * 0.4, true);
            run(&mut w);
            for b in w.balls.iter().filter(|b| b.on_table) {
                assert!(b.x.abs() < w.table.half_w + 0.6 && b.y.abs() < w.table.half_h + 0.6, "seed {seed}: {b:?}");
            }
        }
    }
}
