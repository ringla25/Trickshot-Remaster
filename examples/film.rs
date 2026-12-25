//! Films the game off screen, frame by frame: film OUT_DIR SCRIPT_FILE
//! Steps, one a line: glide X,Y SEC | m X,Y (menu units) | click X,Y | press | release | key NAME | type TEXT | wait SEC
//! screen NAME | set NAME N | win | rack FILE (balls and speed of a known shot) | shoot SEC | rec NAME W H | cut | shot NAME
//! Every clip gets NAME.mp4, and NAME.txt with its sounds: frame, name, volume.
//! ROOM=1 runs a second player beside the first, meeting through a DHT inside this program: `mate STEP` is a step of theirs,
//! `mate code` types the room's code, and every clip also gets NAME_b.mp4, what they see.
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use trickshot::{app::*, audio::Audio, club::*, gfx::*, sim::trig::angle, ui::*};

struct Film {
    child: Child,
    mate: Option<Child>,
    n: u32,
    log: std::fs::File,
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (out, data) = (Path::new(&a[0]), Path::new("data"));
    let script = std::fs::read_to_string(&a[1]).unwrap();
    let (mut g, mut c) = (Gpu::headless(data), Canvas::new(data));
    let mut app = App::new(data, Store::open(&out.join("no-save")), 4321);
    app.autosave = false;
    app.store.me().name = "Alex".into();
    if std::env::var("ALL").is_ok() {
        let u = &mut app.store.me().unlocks;
        for r in 0..8 {
            u.beat_boss(r);
            u.win_cup(r);
        }
    }
    app.screen = Screen::Main;
    let mut other = std::env::var("ROOM").is_ok().then(|| {
        let hub = trickshot::net::dht::Hub::serve("127.0.0.1:0", Vec::new()).unwrap();
        let cfg = trickshot::net::Config { entry: vec![hub.to_string()], lan: false, router: false, memory: None };
        let mut b = App::new(data, Store::open(&out.join("no-save-b")), 99);
        b.store.me().name = "Sam".into();
        (b.autosave, b.screen, b.net) = (false, Screen::Main, Some(cfg.clone()));
        app.net = Some(cfg);
        (b, Canvas::new(data), Input::default(), Gpu::headless(data))
    });
    let mut due = std::time::Instant::now();
    let mut mate_keys: Vec<Input> = Vec::new();
    let mut mate_at = [0.0; 2];
    let mut i = Input::default();
    let (mut audio, heard) = Audio::tapped();
    let mut film: Option<Film> = None;
    let mut run = |i: &mut Input, app: &mut App, c: &mut Canvas, g: &mut Gpu, film: &mut Option<Film>, todo: &mut Vec<Input>| {
        app.frame(c, i, &mut audio);
        if let Some((b, c2, i2, g2)) = &mut other {
            if !todo.is_empty() {
                *i2 = todo.remove(0);
            }
            b.frame(c2, i2, &mut Audio::silent());
            *i2 = Input { mouse: i2.mouse, down: i2.down, ..Input::default() };
            if let Some(m) = film.as_mut().and_then(|f| f.mate.as_mut()) {
                g2.resize(g.size);
                g2.finish = b.store.me().options.finish();
                g2.render(c2);
                m.stdin.as_mut().unwrap().write_all(&g2.pixels()).unwrap();
            }
            // The network keeps real time.
            due = (due + std::time::Duration::from_micros(16_667)).max(std::time::Instant::now());
            std::thread::sleep(due.saturating_duration_since(std::time::Instant::now()));
        }
        *i = Input { mouse: i.mouse, down: i.down, ..Input::default() };
        let sounds = heard();
        if let Some(f) = film {
            for s in sounds {
                writeln!(f.log, "{} {} {}", f.n, s.name, s.volume).unwrap();
            }
            g.finish = app.store.me().options.finish();
            g.render(c);
            f.child.stdin.as_mut().unwrap().write_all(&g.pixels()).unwrap();
            f.n += 1;
        }
    };
    for s in script.lines().map(str::trim).filter(|s| !s.is_empty() && !s.starts_with('#')) {
        let (cmd, arg) = s.split_once(' ').unwrap_or((s, ""));
        let w: Vec<&str> = arg.split(' ').collect();
        let num = |k: usize| w[k].parse::<f32>().unwrap();
        let point = |c: &Canvas, t: &str| -> [f32; 2] {
            let (x, y) = t.split_once(',').unwrap();
            [(c.w - W43) / 2.0 + x.parse::<f32>().unwrap() * 1.8, y.parse::<f32>().unwrap() * 1.8]
        };
 let mate = |c: &Canvas, todo: &mut Vec<Input>, at: &mut [f32; 2]| {
            let (cmd, rest) = arg.split_once(' ').unwrap_or((arg, ""));
            let push = |todo: &mut Vec<Input>, at: [f32; 2], f: &dyn Fn(&mut Input)| {
                let mut n = Input { mouse: at, ..Input::default() };
                f(&mut n);
                todo.push(n);
            };
            match cmd {
                "glide" => {
                    let (t, sec) = rest.split_once(' ').unwrap();
                    let (from, to) = (*at, point(c, t));
                    let n = (sec.parse::<f32>().unwrap() * 60.0) as u32;
                    for k in 1..=n {
                        let t = k as f32 / n as f32;
                        let t = t * t * (3.0 - 2.0 * t);
                        let was = *at;
                        *at = [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
                        let d = [at[0] - was[0], at[1] - was[1]];
                        push(todo, *at, &|i| i.delta = d);
                    }
                }
                "click" => {
                    push(todo, *at, &|i| (i.hit[0], i.down[0]) = (true, true));
                    push(todo, *at, &|i| i.up[0] = true);
                }
                "enter" => push(todo, *at, &|i| i.keys.push(Key::Enter)),
                "wait" => (0..(rest.parse::<f32>().unwrap() * 60.0) as u32).for_each(|_| push(todo, *at, &|_| ())),
                "code" | "type" => {
                    let text = if cmd == "code" { app.room_code().unwrap().to_string() } else { rest.to_string() };
                    for ch in text.chars() {
                        push(todo, *at, &|i| i.typed = ch.to_string());
                        (0..4).for_each(|_| push(todo, *at, &|_| ()));
                    }
                }
                k => panic!("unknown mate step {k}"),
            }
        };
        match cmd {
            "mate" => mate(&c, &mut mate_keys, &mut mate_at),
            "glide" | "m" => {
                let (from, to) = (i.mouse, point(&c, w[0]));
                let n = if cmd == "m" { 1 } else { (num(1) * 60.0) as u32 };
                for k in 1..=n {
                    let t = k as f32 / n as f32;
                    let t = t * t * (3.0 - 2.0 * t);
                    let p = [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
                    i.delta = [p[0] - i.mouse[0], p[1] - i.mouse[1]];
                    i.mouse = p;
                    run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys);
                }
            }
            "click" | "press" | "release" => {
                if cmd != "release" {
                    (i.hit[0], i.down[0]) = (true, true);
                    run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys);
                }
                if cmd != "press" {
                    (i.up[0], i.down[0]) = (true, false);
                    run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys);
                }
            }
            "key" => {
                i.keys.push(match arg {
                    "esc" => Key::Esc,
                    "enter" => Key::Enter,
                    "up" => Key::Up,
                    "down" => Key::Down,
                    f => Key::F(f.parse().unwrap()),
                });
                run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys);
            }
            // A letter every few frames, as a person would.
            "type" => {
                for ch in arg.chars() {
                    i.typed = ch.to_string();
                    run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys);
                    (0..4).for_each(|_| run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys));
                }
            }
            "wait" => (0..(num(0) * 60.0) as u32).for_each(|_| run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys)),
            "set" => {
                let (o, n) = (&mut app.store.me().options, w[1].parse::<u8>().unwrap());
                match w[0] {
                    "view" => o.view = n,
                    "filter" => o.filter = n,
                    "retro" => o.retro = n,
                    "glow" => o.glow = n,
                    "vignette" => o.vignette = n,
                    "grain" => o.grain = n,
                    "trails" => o.trails = n > 0,
                    "disco" => o.table_disco = n > 0,
                    "smoke" => o.table_smoke = n > 0,
                    "baize" => o.baize = [n; 2],
                    "finish" => o.finish = [n; 2],
                    "us_set" => o.us_set = n,
                    "colour" => o.colour = n,
                    "contrast" => o.contrast = n,
                    k => panic!("unknown setting {k}"),
                }
            }
            "screen" => {
                app.screen = match arg {
                    "login" => Screen::Login,
                    "picture" => Screen::Picture,
                    "display" => Screen::Display,
                    "effects" => Screen::Effects,
                    "rooms" => Screen::Rooms,
                    "cups" => Screen::CupRooms,
                    "speed" => Screen::Speed,
                    "ending" => Screen::Ending(0),
                    "online" => Screen::Online,
                    "options" => Screen::Options,
                    k => match k.strip_prefix("foyer") {
                        Some(n) => Screen::Foyer(n.parse().unwrap()),
                        None => panic!("unknown screen {k}"),
                    },
                };
            }
            "win" => {
                let p = app.play.as_mut().unwrap();
                p.m.players[1].frames = 0;
                p.m.players[0].frames = 5;
                p.m.winner = Some(0);
            }
            // Puts the balls where a known shot had them, and sets the cue to give the same speed.
            "rack" => {
                let p = app.play.as_mut().unwrap();
                let rows: Vec<Vec<f32>> =
                    std::fs::read_to_string(arg).unwrap().lines().map(|l| l.split(' ').map(|v| v.parse().unwrap()).collect()).collect();
                let (speed, balls) = rows.split_last().unwrap();
                for (b, at) in p.m.world.balls.iter_mut().zip(balls) {
                    (b.x, b.y, b.on_table) = (at[0], at[1], true);
                }
                let mut probe = p.m.world.balls[0];
                p.cue.power = 0.1;
                p.cue.heading = angle(speed[0], speed[1]);
                p.cue.aim(&mut probe, p.m.world.table.kind);
                let v = |x: f32, y: f32| (x * x + y * y).sqrt();
                p.cue.power = 0.1 * v(speed[0], speed[1]) / v(probe.vx, probe.vy);
                println!("cue power {} heading {}", p.cue.power, p.cue.heading);
            }
            "track" => {
                let mut o = std::io::BufWriter::new(std::fs::File::create(out.join("track.txt")).unwrap());
                for _ in 0..(num(0) * 60.0) as u32 {
                    let b = &app.play.as_ref().unwrap().m.world.balls;
                    writeln!(o, "{}", b.iter().map(|b| format!("{:?} {:?}", b.x, b.y)).collect::<Vec<_>>().join(" ")).unwrap();
                    run(&mut i, &mut app, &mut c, &mut g, &mut film, &mut mate_keys);
                }
            }
            "rec" => {
                let (x, y) = (num(1) as u32, num(2) as u32);
                g.resize([x, y]);
                let start = |name: String| Command::new("ffmpeg")
                    .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-r", "60", "-s", &format!("{x}x{y}"), "-i", "-"])
                    .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-c:v", "libx264", "-preset", "veryfast", "-crf", "12"])
                    .args(["-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
                    .arg(out.join(name))
                    .stdin(Stdio::piped())
                    .spawn()
                    .unwrap();
                let child = start(format!("{}.mp4", w[0]));
                let mate = std::env::var("ROOM").is_ok().then(|| start(format!("{}_b.mp4", w[0])));
                film = Some(Film { child, mate, n: 0, log: std::fs::File::create(out.join(format!("{}.txt", w[0]))).unwrap() });
            }
            "cut" => {
                let mut f = film.take().unwrap();
                drop(f.child.stdin.take());
                if let Some(m) = &mut f.mate {
                    drop(m.stdin.take());
                    assert!(m.wait().unwrap().success());
                }
                assert!(f.child.wait().unwrap().success());
                println!("clip of {:.1} s", f.n as f32 / 60.0);
            }
            "shot" => {
                g.resize([num(1) as u32, num(2) as u32]);
                g.finish = app.store.me().options.finish();
                g.render(&c);
                g.save(&out.join(format!("{}.png", w[0])));
            }
            _ => panic!("unknown step {s}"),
        }
        println!("{s:20} -> {:?}", app.screen);
    }
}
