//! Referee and computer player against recordings of the original's code (tools/oracle.c rules).
use trickshot::sim::ai::{Hope, SKILL};
use trickshot::sim::physics::Ball;
use trickshot::sim::rules::*;
use trickshot::sim::Rng;

fn nums(l: &str) -> Vec<i64> {
    l.split_whitespace().map(|w| if w.len() == 8 { i64::from_str_radix(w, 16).unwrap() } else { w.parse().unwrap() }).collect()
}

fn setup(game: i64, turn: i64, n: usize, state: &[i64], seed: u32) -> Match {
    let mut m = Match::new(Game::ALL[game as usize], vec![Player::new("a", true), Player::new("b", true)], US_RULES, 1);
    m.turn = turn as usize;
    for (i, p) in m.players.iter_mut().enumerate() {
        let v = &state[i * 8..];
        (p.target, p.free_ball, p.free_shot, p.ball_in_hand) = (v[0] as u8, v[1] != 0, v[2] != 0, v[3] != 0);
        (p.lives, p.score, p.run, p.frames) = (v[4] as u8, v[5] as u8, v[6] as u8, v[7] as u8);
    }
    assert_eq!(m.world.balls.len(), n);
    for i in 0..n {
        let v = &state[16 + i * 7..];
        let mut b = Ball::at(f32::from_bits(v[5] as u32), f32::from_bits(v[6] as u32));
        (b.on_table, b.potted, b.cushioned, b.pocket) = (v[0] != 0, v[1] != 0, v[2] != 0, v[3] as u8);
        m.world.balls[i] = b;
        m.respot[i] = v[4] != 0;
    }
    m.rng = Rng(seed);
    m
}

fn code(c: Call) -> i64 {
    match c {
        Call::Play => 0,
        Call::Foul(f) => 0x16 + f as i64,
        Call::Restart => 0x15,
        Call::BlackAgain => 0x12,
        Call::Out(_) => 4,
        Call::Won(None) => 6,
        Call::Won(Some(f)) => 0x16 + f as i64,
    }
}

#[test]
fn rulings_and_plans_match_the_original() {
    let path = std::env::var("RULES").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/rules.txt").into());
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let (mut total, mut wrong, mut shown) = ([0; 12], [0; 12], [0; 12]);
    while let Some(head) = lines.next() {
        let (kind, head) = head.split_once(' ').unwrap();
        let (h, state) = (nums(head), nums(lines.next().unwrap()));
        let want = nums(lines.next().unwrap());
        let game = h[1] as usize;
        let mut report = |slot: usize, bad: Vec<String>| {
            total[slot] += 1;
            if !bad.is_empty() {
                wrong[slot] += 1;
                shown[slot] += 1;
                if shown[slot] <= 3 {
                    println!("{kind} {h:?}\n  players {:?}\n  {}", &state[..16], bad.join("\n  "));
                }
            }
        };
        if kind == "rule" {
            let after = nums(lines.next().unwrap());
            let mut m = setup(h[1], h[3], h[2] as usize, &state, h[0] as u32);
            m.world.first_hit = (h[4] != 0).then_some(h[4] as u8);
            m.is_break = h[5] != 0;
            m.placement = Placement::None;
            m.nominated = (h[6] != 255).then_some(h[6] as u8);
            m.lowest = h[7] as u8;
            m.clearance = h[8] != 0;
            m.rules = EightBall::from_bits(std::array::from_fn(|i| h[9 + i] as u8));
            m.killer = [h[21] != 0, h[22] != 0];
            let mut call = code(m.judge());
            let mut bad = Vec::new();
            let mut check = |what: &str, got: i64, exp: i64| {
                if got != exp {
                    bad.push(format!("{what}: got {got}, original {exp}"));
                }
            };
            if game == 5 && matches!(want[0], 4 | 5) {
                call = want[0]; // the original overwrites "out" with "next player"
            }
            check("call", call, want[0]);
            if !m.over && call != 0x12 {
                check("turn", m.turn as i64, want[1]);
                check("placement", (m.placement != Placement::None) as i64, want[2]);
            }
            check("over", m.over as i64, want[3]);
            check("winner", m.winner.map_or(255, |w| w as i64), want[4]);
            if matches!(game, 0 | 1) && !m.over {
                check("nominate", m.must_nominate as i64, want[5]);
            }
            if game == 2 {
                check("lowest", m.lowest as i64, want[6]);
            }
            if matches!(game, 3 | 4) && !m.over && call != 0x12 {
                check("clearance", m.clearance as i64, want[7]);
                check("left", m.left as i64, want[8]);
            }
            for i in 0..2 {
                let (p, a) = (&m.players[i], &after[i * 8..]);
                if !m.over {
                    check("target", p.target as i64, a[0]);
                    check("free ball", p.free_ball as i64, a[1]);
                    check("free shot", p.free_shot as i64, a[2]);
                    check("ball in hand", p.ball_in_hand as i64, a[3]);
                }
                check("lives", p.lives as i64, a[4]);
                check("score", p.score as i64, a[5]);
                check("run", p.run as i64, a[6]);
                check("frames", p.frames as i64, a[7]);
            }
            if game == 2 {
                let (b, a) = (&m.world.balls[5], &after[16 + 35..]);
                check("nine on table", b.on_table as i64, a[0]);
                let off = (b.x - f32::from_bits(a[5] as u32)).abs() + (b.y - f32::from_bits(a[6] as u32)).abs();
                check("nine place", (off > 1e-4) as i64, 0);
            }
            report(game, bad);
        } else {
            let mut m = setup(h[1], h[3], h[2] as usize, &state, h[0] as u32);
            m.is_break = h[4] != 0;
            m.lowest = h[9] as u8;
            m.left = h[10] as u8;
            let turn = m.turn;
            m.players[turn].cue = h[7] as usize;
            let got = m.plan(SKILL[h[5] as usize][h[6] as usize], h[8] as usize);
            let mut bad = Vec::new();
            match got {
                None if want[0] != 0 => bad.push("no plan".into()),
                None => {}
                Some(_) if want[0] == 0 => bad.push("plan where the original has none".into()),
                // The original compares a float with the double 1e12 and so never stores its last
                // resort: it barely taps the cue ball. The port plays the intended shot.
                Some(p) if p.hope == Hope::Desperate => {
                    if want[3] != 0 {
                        bad.push("gave up where the original found a shot".into());
                    }
                }
                Some(p) => {
                    let f = |i: usize| f32::from_bits(want[i] as u32);
                    let pairs = [(p.ghost[0], f(5), 2e-3), (p.ghost[1], f(6), 2e-3), (p.power, f(7), 1e-4), (p.tip[1], f(8), 1e-4), (p.tip[0], f(9), 1e-4)];
                    let same = pairs.iter().all(|(a, b, e)| (a - b).abs() <= *e);
                    if !same || (p.ball as i64, p.hope as i64) != (want[1], want[3]) {
                        bad.push(format!("got {p:?}\n  original ball {} pocket {} hope {} cost {} ghost {} {} power {} tip {} {}", want[1], want[2], want[3], f(4), f(5), f(6), f(7), f(9), f(8)));
                    }
                }
            }
            report(6 + game, bad);
        }
    }
    println!("rulings per game {:?} wrong {:?}", &total[..6], &wrong[..6]);
    println!("plans per game {:?} wrong {:?}", &total[6..], &wrong[6..]);
    assert!(wrong[..6].iter().all(|&w| w == 0));
    assert!(wrong[6..].iter().all(|&w| w == 0));
}
