//! From cue position to cue-ball motion (0x410a60, 0x4129d0, 0x412d80).
use super::physics::{Ball, World};
use super::table::{Kind, FACES};
use super::trig::{angle, cos, diff, len, rotate, sin};

/// Power of the eight cues.
pub const CUE_POWER: [f32; 8] = [1.3, 1.1, 1.0, 1.2, 1.0, 1.1, 1.2, 1.0];
pub const MIN_POWER: f32 = 0.00142;
pub const MAX_POWER: f32 = 0.174;
/// Farthest hit point from the ball centre; past `MISCUE` the tip slips.
pub const TIP_LIMIT: f32 = 16.0;
pub const MISCUE: f32 = 10.0;

#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub heading: u16,
    /// 0x4000 is level, smaller is raised.
    pub elevation: u16,
    pub power: f32,
    pub kind: usize,
    /// Wanted hit point: x is side, y is height (positive hits low on screen).
    pub want: [f32; 2],
    /// Hit point after the obstruction limits.
    pub tip: [f32; 2],
}

impl Default for Cue {
    fn default() -> Self {
        Cue { heading: 0x4000, elevation: 0x4000, power: 0.05, kind: 0, want: [0.0; 2], tip: [0.0; 2] }
    }
}

impl Cue {
    /// Keeps the tip off balls and cushions behind the cue ball. Call once per frame:
    /// the height eases toward its limit.
    pub fn settle(&mut self, w: &World) {
        let cue = &w.balls[0];
        let ball = w.table.ball;
        let radius = w.table.radius();
        let reach = ball * 2.0;
        let mut low = -TIP_LIMIT;
        for b in w.balls[1..].iter().filter(|b| b.on_table) {
            let (dx, dy) = (b.x - cue.x, b.y - cue.y);
            let d = len(dx, dy);
            if d >= reach {
                continue;
            }
            let gap = d - ball;
            let behind = 0x8000 - diff(self.heading, angle(dx, dy)).abs();
            let width = (8192.0 - gap * 4096.0 / ball) as i32 & 0xffff;
            if behind < width {
                let k = ((reach - ball) - gap) / (reach - ball) * ((width - behind) as f32 / width as f32);
                low = low.max(k * 24.0 - 16.0);
            }
        }
        for (k, (local, rail)) in w.table.local.iter().zip(&w.table.rails).enumerate() {
            let d = if k < FACES {
                let (x, y) = rotate(cue.x, cue.y, local.angle);
                if !(x > local.p[0] && x < local.q[0]) {
                    continue;
                }
                local.p[1] - y
            } else {
                len(cue.x - rail.p[0], cue.y - rail.p[1])
            };
            if d >= reach {
                continue;
            }
            let (gap, span) = (d - radius, reach - radius);
            let behind = 0x8000 - diff(self.heading, rail.angle).abs();
            let width = (12288.0 - gap * 6144.0 / span) as i32 & 0xffff;
            if behind < width {
                let k = (span - gap) / span * ((width - behind) as f32 / width as f32);
                low = low.max(k * 24.0 - 16.0);
            }
        }
        low = low.max((1.0 - sin(self.elevation)) * 16.0 - 16.0);
        self.tip[0] = self.want[0];
        self.tip[1] += (low.max(self.want[1]) - self.tip[1]) * 0.125;
        if self.tip[0] * self.tip[0] + self.tip[1] * self.tip[1] > 256.0 {
            let a = angle(self.want[0], self.tip[1]);
            self.tip = [sin(a) * TIP_LIMIT, cos(a) * TIP_LIMIT];
        }
    }

    /// Gives the cue ball its starting motion.
    pub fn aim(&self, ball: &mut Ball, table: Kind) {
        let give = (CUE_POWER[self.kind] as f64 - 0.7) as f32;
        let flat = sin(self.elevation);
        let height = self.tip[1] - (1.0 - flat) * 16.0;
        let power = if table == Kind::Snooker { (self.power as f64 * 0.8) as f32 } else { self.power };
        let v = power * give * 3.0;
        let swerve = ((1.0 - flat as f64) * self.tip[0] as f64 * 300.0) as i32;
        let out = self.heading.wrapping_add(swerve as u16);
        let spin = (self.heading as i32).wrapping_add(swerve * 4) as u16;
        (ball.vx, ball.vy) = (v * sin(out) * flat, v * cos(out) * flat);
        ball.side = self.tip[0] * v * 0.03 / give * flat;
        let w = v * height * 0.03 / give;
        (ball.wx, ball.wy) = (w * sin(spin), w * cos(spin));
        ball.heading = self.heading;
    }

    pub fn miscues(&self) -> bool {
        self.tip[0] * self.tip[0] + self.tip[1] * self.tip[1] > MISCUE * MISCUE
    }

    /// Starts the shot. Returns true on a miscue.
    pub fn strike(&self, w: &mut World, forgiving: bool) -> bool {
        let kind = w.table.kind;
        let b = &mut w.balls[0];
        self.aim(b, kind);
        b.moving = true;
        let slip = !forgiving && self.miscues();
        if slip {
            b.vx *= 0.1;
            b.vy *= 0.1;
            let s = len(b.vx, b.vy);
            let a = (self.tip[0] * 1000.0 + self.heading as f32) as i32 as u16;
            b.vx += s * sin(a);
            b.vy += s * cos(a);
            (b.side, b.wx, b.wy) = (0.0, 0.0, 0.0);
        }
        slip
    }

    /// The cue ball's path with nothing in the way; the last 30 points run straight on.
    pub fn preview(&self, w: &World) -> Vec<[f32; 2]> {
        let mut b = w.balls[0];
        self.aim(&mut b, w.table.kind);
        let mut path = Vec::with_capacity(350);
        for n in 0..350 {
            path.push([b.x, b.y]);
            b.x += b.vx;
            b.y += b.vy;
            if n <= 320 {
                b.speed = len(b.vx, b.vy);
                b.heading = angle(b.vx, b.vy);
                b.spin_and_drag(w.cloth);
                if n == 320 {
                    (b.vx, b.vy) = (sin(b.heading), cos(b.heading));
                }
            }
        }
        path
    }
}
