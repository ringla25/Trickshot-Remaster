//! A match as bytes, so that every computer in an online game holds the same one.
use super::physics::Ball;
use super::rules::*;
use super::shot::{Cue, MAX_POWER, MIN_POWER};
use super::Rng;

pub struct Reader<'a>(pub &'a [u8]);
impl Reader<'_> {
    pub fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (a, b) = self.0.split_first_chunk::<N>()?;
        self.0 = b;
        Some(*a)
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    pub fn below(&mut self, n: usize) -> Option<usize> {
        self.u8().map(usize::from).filter(|v| *v < n)
    }
    pub fn flag(&mut self) -> Option<bool> {
        self.below(2).map(|v| v == 1)
    }
    pub fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    pub fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    /// A finite number no farther from 0 than `most`.
    pub fn f32(&mut self, most: f32) -> Option<f32> {
        self.take().map(f32::from_le_bytes).filter(|v| v.abs() <= most)
    }
    pub fn text(&mut self, most: usize) -> Option<String> {
        let n = self.u8()? as usize;
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(std::str::from_utf8(a).ok()?.chars().filter(|c| !c.is_control()).take(most).collect())
    }
}

pub fn put_text(out: &mut Vec<u8>, s: &str) {
    let mut n = s.len().min(255);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    out.push(n as u8);
    out.extend(&s.as_bytes()[..n]);
}

pub fn put_cue(out: &mut Vec<u8>, c: &Cue) {
    out.extend(c.heading.to_le_bytes());
    out.extend(c.elevation.to_le_bytes());
    out.push(c.kind as u8);
    for v in [c.power, c.want[0], c.want[1], c.tip[0], c.tip[1]] {
        out.extend(v.to_le_bytes());
    }
}
pub fn read_cue(r: &mut Reader) -> Option<Cue> {
    let (heading, elevation) = (r.u16()?, r.u16()?);
    let kind = r.below(8)?;
    let power = r.f32(MAX_POWER)?;
    let mut v = [0.0; 4];
    for x in &mut v {
        *x = r.f32(16.1)?;
    }
    (elevation <= 0x4000 && power >= MIN_POWER).then_some(Cue { heading, elevation, power, kind, want: [v[0], v[1]], tip: [v[2], v[3]] })
}

const TARGETS: usize = OPEN as usize + 1;

impl Match {
    /// Everything that matters between shots.
    pub fn pack(&self) -> Vec<u8> {
        let mut o = self.rng.0.to_le_bytes().to_vec();
        o.push(self.turn as u8);
        for b in [self.is_break, self.placement == Placement::Pending, self.over, self.must_nominate, self.reds_gone, self.clearance, self.red_potted] {
            o.push(b as u8);
        }
        o.push(self.winner.map_or(255, |w| w as u8));
        o.push(self.nominated.unwrap_or(255));
        o.extend([self.lowest, self.left, self.foul_value, self.players.len() as u8, self.kinds.len() as u8]);
        for p in &self.players {
            o.extend([p.target, p.free_ball as u8, p.free_shot as u8, p.ball_in_hand as u8, p.lives, p.score, p.run, p.best_run, p.frames]);
        }
        for ((b, k), again) in self.world.balls.iter().zip(&self.kinds).zip(&self.respot) {
            o.extend([*k, *again as u8, b.on_table as u8]);
            o.extend(b.x.to_le_bytes());
            o.extend(b.y.to_le_bytes());
        }
        o
    }

    /// Takes over a packed state of this same game; `None` and no change if it is not one.
    pub fn unpack(&mut self, r: &mut Reader) -> Option<()> {
        let mut m = self.clone();
        let n = m.players.len();
        m.rng = Rng(r.u32()?);
        m.turn = r.below(n)?;
        m.is_break = r.flag()?;
        m.placement = if r.flag()? { Placement::Pending } else { Placement::None };
        for b in [&mut m.over, &mut m.must_nominate, &mut m.reds_gone, &mut m.clearance, &mut m.red_potted] {
            *b = r.flag()?;
        }
        let w = r.u8()? as usize;
        m.winner = (w < n).then_some(w);
        let k = r.u8()?;
        m.nominated = (k < 6).then_some(k);
        (m.lowest, m.left, m.foul_value) = (r.u8()?, r.u8()?, r.u8()?);
        (r.u8()? as usize == n && r.u8()? as usize == m.kinds.len() && m.respot.len() == m.kinds.len()).then_some(())?;
        for p in &mut m.players {
            p.target = r.below(TARGETS)? as Kind;
            (p.free_ball, p.free_shot, p.ball_in_hand) = (r.flag()?, r.flag()?, r.flag()?);
            (p.lives, p.score, p.run, p.best_run, p.frames) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?, r.u8()?);
        }
        for i in 0..m.kinds.len() {
            m.kinds[i] = r.below(TARGETS)? as Kind;
            m.respot[i] = r.flag()?;
            let on_table = r.flag()?;
            let orient = m.world.balls[i].orient;
            let mut b = Ball::at(r.f32(20.0)?, r.f32(20.0)?);
            (b.orient, b.on_table) = (orient, on_table);
            m.world.balls[i] = b;
        }
        m.world.events.clear();
        (m.world.first_hit, m.world.moving, m.world.held, m.world.contact_override) = (None, false, None, None);
        *self = m;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_match_survives_the_trip_and_garbage_changes_nothing() {
        for game in Game::ALL {
            let players = vec![Player::new("A", false), Player::new("B", false)];
            let a = Match::new(game, players.clone(), US_RULES, 5);
            let mut b = Match::new(game, players, US_RULES, 99);
            let p = a.pack();
            assert!(p.len() < 700);
            b.unpack(&mut Reader(&p)).unwrap();
            assert_eq!(b.pack(), p);
            for n in 0..p.len() {
                assert!(b.unpack(&mut Reader(&p[..n])).is_none());
            }
            let mut bad = p.clone();
            let end = bad.len();
            bad[end - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
            assert!(b.unpack(&mut Reader(&bad)).is_none());
            assert_eq!(b.pack(), p);
        }
    }
}
