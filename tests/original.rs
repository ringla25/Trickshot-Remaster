//! Compares the port with traces recorded from the original's own code (tools/oracle.c).
use trickshot::sim::physics::{Ball, World};
use trickshot::sim::shot::Cue;
use trickshot::sim::table::Kind;

fn hex(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).unwrap())
}

struct Row {
    on_table: bool,
    v: [f32; 7],
}

struct Trace<'a>(std::iter::Peekable<std::str::Lines<'a>>);

impl<'a> Trace<'a> {
    fn words(&mut self) -> Option<Vec<&'a str>> {
        Some(self.0.next()?.split(' ').collect())
    }
    fn balls(&mut self, n: usize) -> Vec<Row> {
        (0..n)
            .map(|_| {
                let w = self.words().unwrap();
                Row { on_table: w[0].parse::<u8>().unwrap() & 1 != 0, v: std::array::from_fn(|i| hex(w[i + 1])) }
            })
            .collect()
    }
}

fn kind(s: &str) -> Kind {
    if s == "0" { Kind::Pool } else { Kind::Snooker }
}

fn load(rows: &[Row]) -> Vec<Ball> {
    rows.iter()
        .map(|r| {
            let mut b = Ball::at(r.v[0], r.v[1]);
            [_, _, b.vx, b.vy, b.wx, b.wy, b.side] = r.v;
            b.on_table = r.on_table;
            b
        })
        .collect()
}

#[test]
fn matches_the_original() {
    let path = std::env::var("TRACE").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/physics.txt").into());
    let text = std::fs::read_to_string(path).unwrap();
    let mut t = Trace(text.lines().peekable());
    let (mut exact, mut rows, mut worst_step, mut bad) = (0, 0, 0f32, Vec::new());
    let (mut case, mut early, mut shots, mut shot_bad) = (0, 0, 0, Vec::new());
    while let Some(w) = t.words() {
        let n: usize;
        if w[0] == "case" {
            case += 1;
            n = w[4].parse().unwrap();
            let mut world = World::new(kind(w[1]));
            world.cloth = w[2].parse().unwrap();
            world.cushion = w[3].parse().unwrap();
            world.balls = load(&t.balls(n));
            world.balls[0].moving = true;
            let (mut done, mut first_off) = (0, None);
            while t.0.peek().is_some_and(|l| l.starts_with("frame")) {
                let f: u32 = t.words().unwrap()[1].parse().unwrap();
                while done < f {
                    world.frame();
                    done += 1;
                }
                let want = t.balls(n);
                let mut off = 0f32;
                for (b, r) in world.balls.iter().zip(&want) {
                    rows += 1;
                    if b.on_table != r.on_table {
                        off = 99.0;
                    } else if b.on_table {
                        let d = (b.x - r.v[0]).abs().max((b.y - r.v[1]).abs());
                        off = off.max(d);
                        exact += (d == 0.0) as u32;
                    }
                }
                if f == 1 {
                    worst_step = worst_step.max(off);
                }
                if off > 0.02 && first_off.is_none() {
                    first_off = Some((f, off));
                }
            }
            if let Some((f, off)) = first_off {
                early += (f < 150) as u32;
                bad.push(format!("case {case} n={n} frame {f} off {off}"));
            }
        } else {
            shots += 1;
            let mut world = World::new(kind(w[1]));
            world.balls = load(&t.balls(8));
            let want = [hex(w[6]), hex(w[7])];
            let mut cue = Cue {
                heading: w[2].parse().unwrap(),
                elevation: w[3].parse().unwrap(),
                power: hex(w[4]),
                kind: w[5].parse().unwrap(),
                want,
                tip: [0.0; 2],
            };
            for _ in 0..20 {
                cue.settle(&world);
            }
            let tip = t.words().unwrap();
            let r = &t.balls(1)[0].v;
            let mut b = world.balls[0];
            cue.aim(&mut b, world.table.kind);
            let got = [cue.tip[0], cue.tip[1], b.vx, b.vy, b.wx, b.wy, b.side];
            let exp = [hex(tip[1]), hex(tip[2]), r[2], r[3], r[4], r[5], r[6]];
            let lim = [1e-3, 1e-3, 1e-5, 1e-5, 1e-3, 1e-3, 1e-3];
            if got.iter().zip(&exp).zip(&lim).any(|((g, e), l)| (g - e).abs() > *l) {
                shot_bad.push(format!("shot {shots}: got {got:?}\n   want {exp:?}"));
            }
        }
    }
    println!("cases {case}, diverged {}, rows {rows}, exact {exact}, first-frame error {worst_step:e}", bad.len());
    println!("shots {shots}, wrong {}", shot_bad.len());
    for l in bad.iter().chain(shot_bad.iter().take(4)) {
        println!("{l}");
    }
    assert!(shot_bad.is_empty());
    assert_eq!(worst_step, 0.0);
    // Pool is chaotic: the original also leaves its own path when only the FPU precision changes.
    assert!(bad.len() <= 2 && early == 0, "{} cases diverged, {early} of them early", bad.len());
}
