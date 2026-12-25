//! Plays the game off screen from a script: cargo run --release --example tour OUT_DIR SCRIPT...
//! Steps: m X,Y (menu units) | click X,Y | move X,Y | key NAME | type TEXT | wait N | shot NAME | win | ending | set NAME N
use std::path::Path;
use trickshot::{app::*, audio::Audio, club::*, gfx::*, ui::*};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (out, data) = (Path::new(&a[0]), Path::new(&*std::env::var("DATA").unwrap_or("data".into()).leak()));
    let (mut g, mut c) = (Gpu::headless(data), Canvas::new(data));
    let mut app = App::new(data, Store::open(&out.join("save")), 12345);
    if std::env::var("ALL").is_ok() {
        let u = &mut app.store.me().unlocks;
        for r in 0..8 {
            u.beat_boss(r);
            u.win_cup(r);
        }
    }
    app.screen = Screen::Main;
    let mut i = Input::default();
    let mut audio = Audio::silent();
    let mut run = |i: &mut Input, app: &mut App, c: &mut Canvas| {
        app.frame(c, i, &mut audio);
        *i = Input { mouse: i.mouse, down: i.down, ..Input::default() };
    };
    for s in &a[1..] {
        let (cmd, arg) = s.split_once(' ').unwrap_or((s, ""));
        let xy = || -> [f32; 2] {
            let (x, y) = arg.split_once(',').unwrap();
            [x.parse().unwrap(), y.parse().unwrap()]
        };
        // Menu clicks may be given in the menu's own units.
        match cmd {
            "click" | "m" | "move" | "press" | "drag" => {
                let mut p = xy();
                if cmd == "m" {
                    p = [(c.w - W43) / 2.0 + p[0] * 1.8, p[1] * 1.8];
                }
                i.delta = [p[0] - i.mouse[0], p[1] - i.mouse[1]];
                i.mouse = p;
                run(&mut i, &mut app, &mut c);
                if matches!(cmd, "click" | "m" | "press") {
                    (i.hit[0], i.down[0]) = (true, true);
                    run(&mut i, &mut app, &mut c);
                }
                if matches!(cmd, "click" | "m") {
                    (i.up[0], i.down[0]) = (true, false);
                    run(&mut i, &mut app, &mut c);
                }
            }
            "release" => {
                (i.up[0], i.down[0]) = (true, false);
                run(&mut i, &mut app, &mut c);
            }
            "key" => {
                i.keys.push(match arg {
                    "esc" => Key::Esc,
                    "enter" => Key::Enter,
                    "up" => Key::Up,
                    "down" => Key::Down,
                    f => Key::F(f.parse().unwrap()),
                });
                run(&mut i, &mut app, &mut c);
            }
            // Any new setting: set view 1
            "set" => {
                let (k, v) = arg.split_once(' ').unwrap();
                let (o, n) = (&mut app.store.me().options, v.parse::<u8>().unwrap());
                match k {
                    "view" => o.view = n,
                    "filter" => o.filter = n,
                    "retro" => o.retro = n,
                    "glow" => o.glow = n,
                    "vignette" => o.vignette = n,
                    "grain" => o.grain = n,
                    "trails" => o.trails = n > 0,
                    "fps" => o.fps = n > 0,
                    _ => panic!("unknown setting {k}"),
                }
                run(&mut i, &mut app, &mut c);
            }
            "ending" => {
                app.screen = Screen::Ending(0);
                run(&mut i, &mut app, &mut c);
            }
            // Ends the frame at once, as if the first player had won it.
            "win" => {
                let p = app.play.as_mut().unwrap();
                p.m.players[1].frames = 0;
                p.m.players[0].frames = 5;
                p.m.winner = Some(0);
                run(&mut i, &mut app, &mut c);
            }
            "type" => {
                i.typed = arg.into();
                run(&mut i, &mut app, &mut c);
            }
            "wait" => (0..arg.parse::<u32>().unwrap()).for_each(|_| run(&mut i, &mut app, &mut c)),
            "shot" => {
                run(&mut i, &mut app, &mut c);
                g.finish = app.store.me().options.finish();
                g.render(&c);
                g.save(&out.join(format!("{arg}.png")));
            }
            _ => panic!("unknown step {s}"),
        }
        println!("{s:20} -> {:?}", app.screen);
    }
}
