//! Whole games through the same per-frame code the window uses, without a window or a GPU.
use std::path::Path;
use trickshot::{club::*, gfx::Canvas, play::*, sim::rules::*, texts::Texts, ui::*};

struct Rig {
    c: Canvas,
    tx: Texts,
    i: Input,
}
impl Rig {
    fn new() -> Self {
        let data = Path::new("data");
        Rig { c: Canvas::new(data), tx: Texts::load(data), i: Input::default() }
    }
    fn tick(&mut self, p: &mut Play) -> Option<Leave> {
        self.c.clear();
        let mut sounds = Vec::new();
        let r = p.frame(&mut Ui { c: &mut self.c, i: &self.i, sounds: &mut sounds }, &self.tx);
        self.i = Input { mouse: self.i.mouse, down: self.i.down, ..Input::default() };
        r
    }
}

fn setup(game: Game, n: usize, robots: bool, seed: u32) -> Setup {
    let who = (0..n)
        .map(|i| {
            let mut p = Player::new(&format!("P{i}"), robots);
            p.skill = 5;
            p
        })
        .collect();
    table_setup(&Options::default(), game, who, Mode::Match, seed)
}

/// Plays to the end of the series, pressing Enter on every message.
fn finish(game: Game, n: usize, seed: u32) {
    let (mut r, mut p) = (Rig::new(), Play::new(setup(game, n, true, seed)));
    for t in 0..1_500_000 {
        if t % 60 == 0 {
            r.i.keys.push(Key::Enter);
        }
        if let Some(l) = r.tick(&mut p) {
            assert_eq!(l, Leave::Done);
            assert!(p.m.winner.is_some(), "{game:?} ended with no winner");
            let file = std::env::temp_dir().join(format!("trickshot-{}-{game:?}-{seed}", std::process::id()));
            p.last.as_ref().unwrap().save(&file).unwrap();
            let same = Shot::load(&file).is_some();
            std::fs::remove_file(&file).unwrap();
            assert!(same, "{game:?} shot does not load");
            println!("{game:?} seed {seed}: {:.1} min of play", t as f32 / 3600.0);
            return;
        }
        for b in p.m.world.balls.iter().filter(|b| b.on_table) {
            assert!(b.x.is_finite() && b.y.is_finite(), "{game:?} lost a ball");
        }
    }
    panic!("{game:?} seed {seed} never ends");
}

macro_rules! games { ($($name:ident $game:ident $n:expr;)*) => { $(
    #[test] fn $name() { for seed in [1, 77, 4242] { finish(Game::$game, $n, seed); } }
)* } }
games! {
    us_pool UsPool 2; euro_pool EuroPool 2; nine_ball NineBall 2; snooker Snooker 2;
    mini_snooker MiniSnooker 2; killer Killer 8; speed_ball SpeedBall 1;
}

#[test]
fn a_person_can_play_and_replay_a_shot() {
    let (mut r, mut p) = (Rig::new(), Play::new(setup(Game::NineBall, 2, false, 9)));
    r.i.mouse = [1400.0, 540.0];
    for _ in 0..5 {
        r.tick(&mut p);
    }
    r.i.hit[0] = true;
    r.i.keys.clear();
    r.tick(&mut p);
    let mut n = 0;
    while !(p.resting() && p.last.is_some()) {
        r.tick(&mut p);
        n += 1;
        if n % 60 == 0 {
            r.i.keys.push(Key::Enter);
        }
        assert!(n < 6000, "the shot never ends");
    }
    // What is saved must read back, and roll the same way each time.
    let file = std::env::temp_dir().join(format!("trickshot-test-{}", std::process::id()));
    p.last.as_ref().unwrap().save(&file).unwrap();
    let read = Shot::load(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let shot = p.last.clone().unwrap();
    let ends = [shot, read].map(|s| {
        let mut w = s.world.clone();
        s.cue.strike(&mut w, s.forgiving);
        for _ in 0..6000 {
            w.frame();
        }
        w.balls.iter().map(|b| [b.x.to_bits(), b.y.to_bits()]).collect::<Vec<_>>()
    });
    assert_eq!(ends[0], ends[1]);
}

#[test]
fn a_cup_always_has_a_champion() {
    let me = Member::new("Me");
    for seed in 0..40 {
        for room in 0..9 {
            let mut c = Cup::new(Path::new("data"), room, room_game(room, seed as usize % 3), &me, seed);
            let mut n = 0;
            while let Some(pair) = c.next() {
                if pair.contains(&0) { c.record([2, 1]) } else { c.skip() }
                n += 1;
                assert!(n < 40);
            }
            assert!(c.champion().is_some());
            assert_eq!(n, 15);
        }
    }
}
