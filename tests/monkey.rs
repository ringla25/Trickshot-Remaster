//! Presses everything at random in every screen; the only demand is that nothing breaks.
use std::collections::BTreeSet;
use std::path::Path;
use trickshot::{app::*, audio::Audio, club::*, gfx::*, sim::Rng, ui::*};

fn run(seed: u32, everything: bool) -> BTreeSet<String> {
    let data = Path::new("data");
    let home = std::env::temp_dir().join(format!("trickshot-monkey-{}-{seed}", std::process::id()));
    let mut app = App::new(data, Store::open(&home), seed);
    if everything {
        let u = &mut app.store.me().unlocks;
        (0..8).for_each(|r| {
            u.beat_boss(r);
            u.win_cup(r);
        });
    }
    let (mut c, mut audio, mut rng) = (Canvas::new(data), Audio::silent(), Rng(seed * 7919 + 3));
    let mut seen = BTreeSet::new();
    let mut i = Input::default();
    for t in 0..60_000 {
        let r = |rng: &mut Rng, n: i32| rng.next() as i32 % n;
        if r(&mut rng, 6) == 0 {
            // Mostly where menus keep their links, sometimes anywhere.
            let m = match r(&mut rng, 4) {
                0 => [r(&mut rng, 1920) as f32, r(&mut rng, 1080) as f32],
                1 => [240.0 + 1.8 * (100 + r(&mut rng, 600)) as f32, 1.8 * (185 + r(&mut rng, 360)) as f32],
                2 => [r(&mut rng, 255) as f32, r(&mut rng, 1080) as f32],
                _ => [240.0 + 1.8 * 165.0, 1.8 * (187 + 25 * r(&mut rng, 14)) as f32],
            };
            i.delta = [m[0] - i.mouse[0], m[1] - i.mouse[1]];
            i.mouse = m;
            i.hit[(r(&mut rng, 9) == 0) as usize] = true;
        }
        i.down[0] = i.hit[0] || r(&mut rng, 3) != 0 && i.down[0];
        i.wheel = if r(&mut rng, 40) == 0 { r(&mut rng, 5) as f32 - 2.0 } else { 0.0 };
        if r(&mut rng, 40) == 0 {
            i.keys.push([Key::Esc, Key::Enter, Key::Back, Key::Left, Key::Right, Key::Up, Key::Down, Key::F(1), Key::F(4), Key::F(5), Key::F(6), Key::PageDown][r(&mut rng, 12) as usize]);
            i.typed = ["a", "\u{17e}\u{107}", "?", " ", "Charlie"][r(&mut rng, 5) as usize].into();
        }
        c.clear();
        app.frame(&mut c, &i, &mut audio);
        i = Input { mouse: i.mouse, down: i.down, ..Input::default() };
        let name = format!("{:?}", app.screen);
        seen.insert(name.split('(').next().unwrap().to_string());
        app.quit = false;
        if t % 5000 == 0 {
            app.save();
            // Progress must survive a round trip.
            let again = Store::open(&home);
            assert_eq!(format!("{:?}", again.members[again.current]), format!("{:?}", app.store.members[app.store.current]), "seed {seed}");
        }
    }
    let _ = std::fs::remove_dir_all(&home);
    seen
}

#[test]
fn random_input_breaks_nothing() {
    let seen: BTreeSet<String> = std::thread::scope(|s| {
        let jobs: Vec<_> = (1..=8).map(|n| s.spawn(move || run(n, n % 2 == 0))).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    println!("{} screens: {seen:?}", seen.len());
    assert!(seen.len() >= 30);
}
