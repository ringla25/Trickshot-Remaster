//! Menus and everything between frames. The menu picture keeps the original's 800x600 units, centred.
use crate::audio::Audio;
use crate::club::*;
use crate::gfx::*;
use crate::play::{Leave, Mode, Play, Setup, Shot};
use crate::scene::{self, Look, Skin, Table, IDENTITY};
use crate::sim::rules::*;
use crate::sim::table::Kind as Bed;
use crate::sim::Rng;
use crate::texts::{fill, time, Texts};
use crate::ui::*;
use std::path::{Path, PathBuf};

mod online;
use online::Online;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen {
    Intro(u32),
    Login,
    Details,
    Change,
    Main,
    Online,
    Lobby,
    Games,
    Rules,
    TwoPlayer,
    Killer,
    KillerStart,
    CueRack,
    CupRooms,
    CupGame(usize),
    Fixtures,
    QuitCup,
    Rooms,
    Foyer(usize),
    Chat,
    Contract,
    Profile(usize),
    Reputation,
    Options,
    MatchMenu,
    Tables,
    Balls,
    Effects,
    Sound,
    Dynamics,
    Display,
    Picture,
    RuleMenu,
    RuleList(usize),
    Hall,
    Speed,
    Breaks,
    Trophy(usize),
    Guide,
    Page(usize, usize),
    SaveShot,
    LoadShot,
    Table,
    Ending(u32),
    Quit,
}

/// Why the current table was set up.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Purpose {
    Casual,
    Chat { room: usize, with: usize },
    Cup,
}

pub struct App {
    pub tx: Texts,
    data: PathBuf,
    pub store: Store,
    pub screen: Screen,
    stack: Vec<Screen>,
    pub play: Option<Play>,
    purpose: Purpose,
    pub room: Option<Room>,
    pub cup: Option<Cup>,
    pub rng: Rng,
    tick: u32,
    /// Text box with the caret.
    focus: usize,
    names: Vec<String>,
    cues: Vec<usize>,
    killer: bool,
    solo: Option<Mode>,
    chat: ChatUi,
    door: usize,
    change: Vec<(String, i8, u8)>,
    bed: usize,
    cue_for: usize,
    pages: Vec<Vec<String>>,
    pages_of: usize,
    pub quit: bool,
    pub autosave: bool,
    /// How to reach other players; `None` keeps the game off the network, as in tests.
    pub net: Option<crate::net::Config>,
    online: Option<Online>,
    code: String,
    notice: String,
    jingle: Option<&'static str>,
    /// Graphics driver in use and frames per second, from the window.
    pub driver: String,
    pub fps: u32,
    toast: Option<(String, u32)>,
    /// Menu line picked with the arrow keys; the mouse takes over when it moves.
    pick: Option<([f32; 2], Screen)>,
}

#[derive(Default)]
struct ChatUi {
    text: String,
    to: Option<usize>,
    tab: usize,
    game: usize,
    frames: usize,
    scroll: usize,
}

const FILTERS: [&str; 10] = ["None", "Warm", "Cool", "Vivid", "Black and white", "Sepia", "Neon club", "Colour aid: green", "Colour aid: red", "Colour aid: blue"];

type Values<'a> = &'a dyn Fn(usize) -> Option<String>;

impl App {
    pub fn new(data: &Path, store: Store, seed: u32) -> Self {
        App {
            tx: Texts::load(data),
            data: data.into(),
            store,
            screen: Screen::Intro(0),
            stack: Vec::new(),
            play: None,
            purpose: Purpose::Casual,
            room: None,
            cup: None,
            rng: Rng(seed),
            tick: 0,
            focus: 0,
            names: vec!["Player1".into(), "Player2".into()],
            cues: vec![5; 8],
            killer: false,
            solo: None,
            chat: ChatUi::default(),
            door: 0,
            change: Vec::new(),
            bed: 0,
            cue_for: 0,
            pages: Vec::new(),
            pages_of: 9,
            quit: false,
            autosave: true,
            net: None,
            online: None,
            code: String::new(),
            notice: String::new(),
            jingle: None,
            driver: String::new(),
            fps: 0,
            toast: None,
            pick: None,
        }
    }

    pub fn captures_mouse(&self) -> bool {
        self.screen == Screen::Table && self.play.as_ref().is_some_and(Play::captures_mouse)
    }
    /// A short message over whatever is on the screen.
    pub fn say(&mut self, s: String) {
        self.toast = Some((s, 240));
    }
    pub fn save(&self) {
        if self.autosave {
            if let Err(e) = self.store.save() {
                eprintln!("could not save progress: {e}");
            }
        }
    }
    pub fn go(&mut self, s: Screen) {
        self.stack.push(self.screen);
        self.screen = s;
        self.focus = 0;
    }
    fn back(&mut self) {
        self.save();
        self.screen = self.stack.pop().unwrap_or(Screen::Main);
    }
    fn home(&mut self, s: Screen) {
        self.stack = vec![Screen::Main];
        self.screen = s;
    }
    pub fn start(&mut self, set: Setup) {
        self.play = Some(Play::new(set));
        self.screen = Screen::Table;
    }

    /// Code of the online room this copy is in.
    pub fn room_code(&self) -> Option<&str> {
        self.online.as_ref().map(|o| o.code.as_str())
    }

    /// One 60 Hz frame: reacts to the input, draws, and plays the sounds.
    pub fn frame(&mut self, c: &mut Canvas, input: &Input, audio: &mut Audio) {
        self.tick = self.tick.wrapping_add(1);
        let mut sounds = Vec::new();
        let o = &self.store.me().options;
        (c.w, c.stretch) = (if o.view == 0 { W } else { W43 }, o.view == 2);
        let steered = self.steer(c, input);
        let input = &steered;
        c.clear();
        self.pump();
        // While a line is being written, the table must not take its letters for commands.
        let quiet;
        let table_input = if self.talking(input) {
            quiet = Input { keys: Vec::new(), typed: String::new(), ..input.clone() };
            &quiet
        } else {
            input
        };
        let mut ui = Ui { c, i: input, sounds: &mut sounds };
        if let Some(r) = self.room.as_mut().filter(|_| matches!(self.screen, Screen::Chat | Screen::Profile(_) | Screen::Contract)) {
            r.tick(&self.tx);
        }
        if self.screen == Screen::Table {
            // Behind the others, after a pause: catch up quickly and quietly.
            for _ in 0..10 {
                let late = self.play.as_ref().and_then(|p| p.shared.as_ref()).is_some_and(|s| s.inbox.len() > 3);
                if !late || self.screen != Screen::Table {
                    break;
                }
                self.table(&mut Ui { c: ui.c, i: &Input::default(), sounds: &mut Vec::new() });
                ui.c.clear();
            }
            self.my_turn();
            for _ in 1..self.play.as_ref().map_or(1, Play::hurried) {
                self.table(&mut Ui { c: ui.c, i: &Input { mouse: input.mouse, ..Input::default() }, sounds: ui.sounds });
                ui.c.clear();
            }
            self.table(&mut Ui { c: ui.c, i: table_input, sounds: ui.sounds });
            self.table_talk(&mut ui);
        } else {
            let was = self.screen;
            let plain = matches!(was, Screen::Intro(_) | Screen::Login | Screen::Details | Screen::Change | Screen::Ending(_));
            if !plain {
                self.club(ui.c);
            }
            ui.c.menu();
            self.menu(&mut ui);
            if !matches!(was, Screen::Intro(_)) {
                arrow(&mut ui);
            }
            if ui.key(Key::Esc) && self.screen == was && !plain && was != Screen::Lobby {
                if was == Screen::Main {
                    self.go(Screen::Quit);
                } else {
                    self.leave_screen();
                }
            }
        }
        ui.c.whole();
        let wide = ui.c.w;
        if self.store.me().options.fps {
            ui.c.view(wide - 110.0, 8.0, 1.5);
            ui.c.rect([-6.0, -2.0, 74.0, 17.0], [0.0, 0.0, 0.0, 0.6]);
            ui.small(0.0, 0.0, &format!("{} fps", self.fps), argb(0xff90e0a0));
        }
        if let Some((s, t)) = &mut self.toast {
            *t -= 1;
            let a = (*t as f32 / 30.0).min(1.0);
            ui.c.view(wide / 2.0, 1000.0, 1.8);
            let half = ui.c.width(Font::Small, s) / 2.0 + 14.0;
            ui.c.round([-half, 0.0, half * 2.0, 24.0], 8.0, [0.05, 0.02, 0.12, 0.9 * a], [0.0, 0.0, 0.0, 0.9 * a]);
            ui.centre(Font::Small, 0.0, 6.0, s, fade(WHITE, a));
            if *t == 0 {
                self.toast = None;
            }
        }
        ui.c.whole();
        if let Some(j) = self.jingle.take() {
            sounds.push(Sound { name: j, volume: 0.8 });
        }
        let o = &self.store.me().options;
        let volume = [0.0, 0.3, 0.6, 1.0][o.volume as usize];
        for s in sounds {
            if volume > 0.0 {
                audio.play(Sound { volume: s.volume * volume, ..s });
            }
        }
    }

    /// Arrow keys walk through the lines the last frame drew; Enter clicks.
    fn steer(&mut self, c: &Canvas, input: &Input) -> Input {
        let mut i = input.clone();
        self.pick = self.pick.filter(|p| p.1 == self.screen);
        if self.screen == Screen::Table || i.delta != [0.0; 2] || i.hit != [false; 2] {
            self.pick = None;
            return i;
        }
        let way = i.keys.iter().find_map(|k| match k {
            Key::Up => Some(-1.0),
            Key::Down => Some(1.0),
            _ => None,
        });
        if let Some(way) = way {
            let from = self.pick.map(|p| p.0);
            let far = |s: &[f32; 2]| from.map_or(0.0, |f| (s[1] - f[1]) * way);
            let ahead = c.spots.iter().filter(|s| from.is_none() || far(s) > 1.0).min_by(|a, b| if from.is_none() { a[1].total_cmp(&b[1]) } else { far(a).total_cmp(&far(b)) });
            // Past the end, start again from the other side.
            let wrap = c.spots.iter().min_by(|a, b| (a[1] * way).total_cmp(&(b[1] * way)));
            self.pick = ahead.or(wrap).map(|p| (*p, self.screen));
        }
        if let Some((p, _)) = self.pick {
            i.mouse = p;
            if let Some(k) = i.keys.iter().position(|k| *k == Key::Enter) {
                i.keys.remove(k);
                i.hit[0] = true;
            }
        }
        i
    }

    fn leave_screen(&mut self) {
        match self.screen {
            Screen::Fixtures => self.go(Screen::QuitCup),
            Screen::Chat => {
                self.room = None;
                self.back();
            }
            Screen::Contract => {
                if let Some(r) = &mut self.room {
                    r.contract = None;
                }
                self.back();
            }
            _ => self.back(),
        }
    }

    // ---- table ----

    fn table(&mut self, ui: &mut Ui) {
        let Some(p) = &mut self.play else {
            self.screen = Screen::Main;
            return;
        };
        match p.frame(ui, &self.tx) {
            None => {}
            // The last words of the table still have to go out.
            Some(l) if p.shared.is_some() => {
                self.pump();
                self.online_left(l);
            }
            Some(Leave::Pause) => {
                self.stack.clear();
                self.screen = Screen::Main;
            }
            Some(Leave::SaveShot) => self.go(Screen::SaveShot),
            Some(Leave::LoadShot) => self.go(Screen::LoadShot),
            Some(Leave::Done) => self.finished(),
            Some(Leave::Out) => {}
        }
    }

    fn finished(&mut self) {
        let Some(p) = self.play.take() else { return };
        let m = &p.m;
        let won = m.winner == Some(0);
        self.home(Screen::Main);
        match self.purpose {
            Purpose::Casual => {
                if m.game == Game::SpeedBall {
                    self.store.add_speed(&m.players[0].name, m.clock);
                    self.store.me().unlocks.speed(m.clock);
                    self.home(Screen::Hall);
                    self.go(Screen::Speed);
                } else if m.game == Game::Killer {
                    let rivals = m.players.iter().filter(|q| q.computer).count();
                    if rivals == 7 && m.winner.is_some_and(|w| !m.players[w].computer) {
                        self.store.me().unlocks.euro2[6] = true;
                    }
                }
            }
            Purpose::Chat { room, with } => {
                let me = self.store.me();
                let card = me.unlocks.card[room];
                let theirs = self.room.as_ref().map_or(3, |r| r.people[with].stars);
                let mine = me.stars[room];
                let (a, b) = if won {
                    exchange(mine, theirs)
                } else {
                    let (w, l) = exchange(theirs, mine);
                    (l, w)
                };
                if won && with == 0 {
                    me.unlocks.beat_boss(room);
                }
                let a = floor(me.unlocks.card[room].max(card), a);
                let b = if with == 0 { 5 } else { b };
                me.stars[room] = a;
                let alias = me.alias.clone();
                self.home(Screen::Rooms);
                if let Some(r) = &mut self.room {
                    r.people[with].stars = b;
                    r.people[with].playing = false;
                    r.contract = None;
                    let name = r.people[with].name.clone();
                    self.change = vec![(alias, a as i8 - mine as i8, a), (name, b as i8 - theirs as i8, b)];
                    self.stack = vec![Screen::Main, Screen::Rooms, Screen::Chat];
                    self.screen = Screen::Reputation;
                }
            }
            Purpose::Cup => {
                if let Some(c) = &mut self.cup {
                    c.record([m.players[0].frames, m.players[1].frames]);
                }
                self.home(Screen::Fixtures);
                self.cup_done();
            }
        }
        for (q, b) in p.m.players.iter().zip(&p.best_break) {
            if p.m.game.is_snooker() && !q.computer {
                self.store.add_break(&q.name, *b as u32);
                if *b >= 50 {
                    self.store.me().unlocks.euro2[5] = true;
                }
            }
        }
        self.save();
    }

    /// Pays out once the player's part in the tournament is decided.
    fn cup_done(&mut self) {
        let Some(c) = &self.cup else { return };
        let Some(w) = c.champion() else { return };
        let (room, round) = (c.room, c.your_round());
        let me = self.store.me();
        if room != FINAL {
            let bonus = if w == 0 { 3 } else if round == 3 { 1 } else { 0 };
            me.stars[room] = floor(me.unlocks.card[room], (me.stars[room] + bonus).min(5));
        }
        if w == 0 {
            me.unlocks.win_cup(room);
            self.cup = None;
            self.stack = vec![Screen::Main, Screen::Hall];
            self.screen = if room == FINAL { Screen::Ending(0) } else { Screen::Trophy(room) };
        }
        self.save();
    }

    fn quick(&mut self, game: Game) {
        let seed = self.rng.next() as u32 * 40503 + self.tick;
        let me = self.store.me().clone();
        let mut one = Player::new(&me.name, false);
        one.cue = me.options.cue as usize;
        self.purpose = Purpose::Casual;
        let set = match self.solo {
            Some(mode) => table_setup(&me.options, game, vec![one], mode, seed),
            None if game == Game::SpeedBall => table_setup(&me.options, game, vec![one], Mode::Match, seed),
            None => {
                let open: Vec<usize> = (0..8).filter(|&r| me.unlocks.card[r] > 0).collect();
                let room = open[self.rng.next() as usize % open.len()];
                let list = members(&self.data, room, &mut self.rng);
                let who = 1 + self.rng.next() as usize % (list.len() - 1);
                let mut two = opponent(&list[who], room, false, &mut self.rng);
                two.skill = me.options.difficulty * 2 + (self.rng.next() & 1) as u8;
                let mut s = table_setup(&me.options, game, vec![one, two], Mode::Match, seed);
                s.rooms[1] = Some(room);
                s
            }
        };
        self.start(set);
    }

    fn friends(&mut self, game: Game) {
        let o = self.store.me().options.clone();
        let players: Vec<Player> = self
            .names
            .iter()
            .zip(&self.cues)
            .filter(|(n, _)| !n.trim().is_empty())
            .enumerate()
            .map(|(i, (n, &cue))| {
                let robot = self.killer && n.trim() == "?";
                let name = if robot { format!("CPU {}", i + 1) } else { n.trim().to_string() };
                let mut p = Player::new(&name, robot);
                p.cue = if robot { i } else { cue };
                p.skill = o.difficulty * 2 + 1;
                p
            })
            .collect();
        if players.len() < 2 {
            return;
        }
        self.purpose = Purpose::Casual;
        let seed = self.rng.next() as u32 * 40503 + self.tick;
        let set = table_setup(&o, game, players, Mode::Match, seed);
        self.start(set);
    }

    // ---- drawing helpers ----

    /// The stage: the original's light rigs moved out to the edges of the wide picture.
    fn club(&mut self, c: &mut Canvas) {
        let o = self.store.me().options.clone();
        c.whole();
        let t = c.tex("menu");
        let k = 1.8;
        let w = c.w;
        let shift = (w - W43) / 2.0;
        let put = |c: &mut Canvas, x0: f32, x1: f32, at: f32, w: f32| c.image(t, Blend::Over, [at, 0.0, w, H], [x0 / 800.0, 0.0, x1 / 800.0, 1.0], WHITE);
        put(c, 259.0, 260.0, 0.0, w);
        put(c, 0.0, 256.0, 0.0, 256.0 * k);
        put(c, 262.0, 538.0, 262.0 * k + shift, 276.0 * k);
        put(c, 544.0, 800.0, w - 256.0 * k, 256.0 * k);
        let time = self.tick as f32 / 60.0;
        smoke(c, self.tick, o.smoke, [0.9, 0.45, 0.8 + 0.2 * (time * 0.2).sin(), 1.0]);
        let left = |x: f32| x * k;
        let right = |x: f32| w - (800.0 - x) * k;
        if o.disco > 0 {
            let lamps = [
                (left(123.0), 88.0, 0xff3060ffu32), (left(151.0), 87.0, 0xff20ff50), (left(179.0), 86.0, 0xffffe020), (left(206.0), 85.0, 0xffff3020),
                (right(594.0), 85.0, 0xff3060ff), (right(621.0), 86.0, 0xff20ff50), (right(649.0), 87.0, 0xffffe020), (right(677.0), 88.0, 0xffff3020),
            ];
            let beat = (self.tick / 24) as usize;
            for (i, (x, y, col)) in lamps.into_iter().enumerate() {
                let on = match beat / 16 % 3 {
                    0 => (beat + i) % 4 == 0 || (beat + 7 - i) % 4 == 0,
                    1 => (beat / 2 + i / 4) % 2 == 0,
                    _ => (beat * 7 + i * 5) % 3 != 0,
                };
                if on {
                    let col = argb(col);
                    let a = [0.0, 0.35, 0.65, 1.0][o.disco as usize];
                    beam(c, [x, y * k], 64.0 * k, col, a * 0.75);
                    beam(c, [x, y * k], 20.0 * k, WHITE, a * 0.6);
                }
            }
        }
        if o.strobe && self.tick / 240 % 4 == 3 && self.tick / 4 % 5 == 0 {
            for (i, (x, y)) in [(left(34.0), 14.0), (left(161.0), 22.0), (left(246.0), 22.0), (right(554.0), 22.0), (right(639.0), 22.0), (right(766.0), 14.0)].into_iter().enumerate() {
                if (self.tick as usize / 4 + i) % 3 != 0 {
                    beam(c, [x, y * k], 40.0 * k, WHITE, 1.0);
                }
            }
        }
        if o.lasers && self.tick / 400 % 3 != 2 {
            let s = c.tex("smoke");
            for side in [0.0f32, 1.0] {
                let from = [side * (w + 180.0) - 90.0, 90.0];
                let a = 0.75 + 0.42 * (time * 0.7 + side * 2.1).sin();
                let dir = [if side == 0.0 { a.cos() } else { -a.cos() }, a.sin()];
                let to = |off: f32| [from[0] + dir[0] * 2600.0 - dir[1] * off, from[1] + dir[1] * 2600.0 + dir[0] * off];
                let g = [0.1, 0.85, 0.25, 1.0];
                let u = time * 0.05;
                c.fan(s, Blend::Add, &[(from, [u, u], g), (to(-7.0), [u + 2.0, u], g), (to(7.0), [u + 2.0, u + 0.03], g)]);
            }
        }
        c.view(shift, 0.0, k);
    }

    fn title(ui: &mut Ui, s: &str) {
        ui.c.glow(Font::Large, Align::Center, 400.0, 130.0, s, WHITE, VIOLET);
    }
    fn rules(ui: &mut Ui) {
        let (a, b) = (fade(WHITE, 0.0), fade(WHITE, 0.85));
        for y in [180.0, 535.0] {
            ui.c.across(Blend::Over, [120.0, y, 280.0, 1.0], a, b);
            ui.c.across(Blend::Over, [400.0, y, 280.0, 1.0], b, a);
        }
    }
    fn item(ui: &mut Ui, x: f32, y: f32, s: &str, link: bool, live: bool) -> bool {
        let w = ui.c.width(Font::Medium, s) + 18.0;
        let hot = live && ui.over([x - 4.0, y, w + 8.0, 22.0]);
        let col = if !live { fade(VIOLET, 0.35) } else if hot { WHITE } else { VIOLET };
        let (ax, ay) = (x, y + 6.0);
        if live {
            let (o, k) = (ui.c.origin, ui.c.zoom);
            ui.c.spots.push([o[0] + (x + w) * k, o[1] + (y + 13.0) * k]);
        }
        let t = ui.c.tex("");
        if link {
            ui.c.fan(t, Blend::Over, &[[ax, ay], [ax + 4.0, ay], [ax + 10.0, ay + 5.5], [ax + 4.0, ay + 11.0], [ax, ay + 11.0]].map(|p| (p, [0.5; 2], col)));
        } else {
            ui.c.disc([ax + 5.0, ay + 5.5], 4.5, Blend::Over, col, col);
        }
        if hot {
            ui.c.glow(Font::Medium, Align::Left, x + 16.0, y, s, col, VIOLET);
        } else {
            ui.c.text(Font::Medium, Align::Left, x + 16.0, y, s, col);
        }
        live && ui.clicked([x - 4.0, y, w + 8.0, 22.0])
    }
    fn back_button(ui: &mut Ui, tx: &Texts) -> bool {
        Self::item(ui, 120.0, 555.0, &tx.menu("players", 1), true, true)
    }

    /// A menu straight from the text file. Returns the line clicked, 1 being Back.
    fn list(ui: &mut Ui, tx: &Texts, menu: &str, val: Values, live: &dyn Fn(usize) -> bool) -> Option<usize> {
        Self::title(ui, &tx.menu(menu, 0));
        Self::rules(ui);
        let back = tx.menu(menu, 1) == tx.menu("players", 1);
        let mut got = (back && Self::back_button(ui, tx)).then_some(1);
        for i in 2..tx.menu_len(menu) {
            let (label, y) = (tx.menu(menu, i), 177.0 + i as f32 * 25.0);
            let v = val(i).unwrap_or_else(|| tx.menu_value(menu, i));
            if label.is_empty() {
                ui.small(120.0, y + 4.0, &v, WHITE);
                continue;
            }
            let kind = tx.menu_kind(menu, i);
            // The right button steps a setting backwards.
            let old = kind != '&' && live(i) && ui.i.hit[1] && ui.over([116.0, y, ui.c.width(Font::Medium, &label) + 26.0, 22.0]);
            if old {
                ui.sound("click", 0.7);
            }
            if Self::item(ui, 120.0, y, &label, kind == '&', live(i)) || old {
                got = Some(i);
            }
            ui.small(420.0, y + 5.0, &v, if live(i) { WHITE } else { GREY });
        }
        got
    }

    fn menu(&mut self, ui: &mut Ui) {
        let none = |_: usize| None;
        let all = |_: usize| true;
        match self.screen {
            Screen::Table => {}
            Screen::Intro(t) => self.intro(ui, t),
            Screen::Login | Screen::Details | Screen::Change => self.login(ui),
            Screen::Main => {
                let playing = self.play.is_some();
                match Self::list(ui, &self.tx, "main", &none, &all) {
                    Some(2) => self.go(Screen::Games),
                    Some(3) => {
                        self.notice.clear();
                        self.go(Screen::Online);
                    }
                    Some(4) => self.go(Screen::Options),
                    Some(5) => self.go(Screen::Hall),
                    Some(6) => self.go(Screen::Guide),
                    Some(7) => self.go(Screen::Login),
                    Some(8) => self.go(Screen::Quit),
                    _ => {}
                }
                if playing && Self::item(ui, 120.0, 202.0, &self.tx.menu("main", 1), true, true) {
                    self.screen = Screen::Table;
                }
            }
            Screen::Online => self.online_menu(ui),
            Screen::Lobby => self.lobby(ui),
            Screen::Games => match Self::list(ui, &self.tx, "players", &none, &all) {
                Some(1) => self.back(),
                Some(2) => {
                    self.solo = None;
                    self.killer = false;
                    self.names.clear();
                    self.go(Screen::Rules);
                }
                Some(3) => {
                    self.names = vec![self.store.me().name.clone(), "Player2".into()];
                    self.killer = false;
                    self.go(Screen::TwoPlayer);
                }
                Some(4) => self.go(Screen::Rooms),
                Some(5) if self.cup.is_some() => self.go(Screen::Fixtures),
                Some(5) => self.go(Screen::CupRooms),
                Some(i @ (6 | 7)) => {
                    self.solo = Some(if i == 6 { Mode::Practice } else { Mode::Slam });
                    self.names.clear();
                    self.go(Screen::Rules);
                }
                _ => {}
            },
            Screen::Rules => {
                let two = !self.names.is_empty();
                let menu = if two || self.solo.is_some() { "gamerules2" } else { "gamerules1" };
                match Self::list(ui, &self.tx, menu, &none, &all) {
                    Some(1) => self.back(),
                    Some(i @ 2..=8) => match Game::ALL[i - 2] {
                        g if two => self.friends(g),
                        Game::Killer => {
                            self.names = vec![String::new(); 8];
                            self.names[0] = self.store.me().name.clone();
                            self.names[1] = "?".into();
                            self.killer = true;
                            self.go(Screen::Killer);
                        }
                        g => self.quick(g),
                    },
                    _ => {}
                }
            }
            Screen::TwoPlayer => {
                let got = Self::list(ui, &self.tx, "2player", &none, &all);
                for i in 0..2 {
                    let focus = self.focus == i;
                    if ui.entry([420.0, 227.0 + i as f32 * 25.0, 150.0, 20.0], &mut self.names[i], 16, focus) {
                        self.focus = i;
                    }
                }
                match got {
                    Some(1) => self.back(),
                    Some(i @ (2 | 3)) => self.focus = i - 2,
                    Some(5) => {
                        self.cue_for = 0;
                        self.go(Screen::CueRack);
                    }
                    Some(6) if self.names.iter().all(|n| !n.trim().is_empty()) => self.go(Screen::Rules),
                    _ => {}
                }
            }
            Screen::Killer => {
                let got = Self::list(ui, &self.tx, "killer", &none, &all);
                for i in 0..8 {
                    let focus = self.focus == i;
                    if ui.entry([420.0, 277.0 + i as f32 * 25.0, 150.0, 20.0], &mut self.names[i], 16, focus) {
                        self.focus = i;
                    }
                }
                let ready = self.names.iter().filter(|n| !n.trim().is_empty()).count() >= 2;
                match got {
                    Some(1) => {
                        self.names.clear();
                        self.back();
                    }
                    Some(i @ 4..=11) => self.focus = i - 4,
                    Some(13) if ready => self.go(Screen::KillerStart),
                    _ => {}
                }
            }
            Screen::KillerStart => match Self::list(ui, &self.tx, "killerstart", &none, &all) {
                Some(1) => self.back(),
                Some(2) => {
                    self.cue_for = 0;
                    self.go(Screen::CueRack);
                }
                Some(4) => self.friends(Game::Killer),
                _ => {}
            },
            Screen::CueRack => self.cue_rack(ui),
            Screen::CupRooms => {
                let cups = self.store.me().unlocks.cups;
                let index = |i: usize| if i == 11 { FINAL } else { i - 2 };
                let names = |i: usize| (i != 10).then(|| ["", "", "\u{b7} \u{b7} \u{b7}"][cups[index(i)] as usize].into());
                match Self::list(ui, &self.tx, "tournamentrooms", &names, &|i| i == 1 || cups[index(i)] > 0) {
                    Some(1) => self.back(),
                    Some(i) if i != 10 => self.go(Screen::CupGame(index(i))),
                    _ => {}
                }
            }
            Screen::CupGame(room) => match Self::list(ui, &self.tx, "gamerules3", &none, &all) {
                Some(1) => self.back(),
                Some(i) => {
                    let game = room_game(room, i - 2);
                    let seed = self.rng.next() as u32 * 40503 + self.tick;
                    let me = self.store.me().clone();
                    self.cup = Some(Cup::new(&self.data, room, game, &me, seed));
                    self.home(Screen::Games);
                    self.go(Screen::Fixtures);
                }
                None => {}
            },
            Screen::Fixtures => self.fixtures(ui),
            Screen::QuitCup => match Self::list(ui, &self.tx, "quittournament", &none, &all) {
                Some(2) => {
                    self.cup = None;
                    self.home(Screen::Games);
                }
                Some(_) => self.back(),
                None => {}
            },
            Screen::Rooms => {
                let card = self.store.me().unlocks.card;
                let joined = |i: usize| {
                    (2..10).contains(&i).then(|| if card[i - 2] == 0 { self.tx.menu_value("room", i) } else { ["", "Standard", "Silver", "Gold"][card[i - 2] as usize].into() })
                };
                match Self::list(ui, &self.tx, "room", &joined, &all) {
                    Some(1) => self.back(),
                    Some(i) => {
                        self.room = None;
                        self.door = 9;
                        self.go(Screen::Foyer(i - 2));
                    }
                    None => {}
                }
            }
            Screen::Foyer(r) => self.foyer(ui, r),
            Screen::Chat => self.chat_room(ui),
            Screen::Contract => self.contract(ui),
            Screen::Profile(i) => self.profile(ui, i),
            Screen::Reputation => self.reputation(ui),
            Screen::Options => match Self::list(ui, &self.tx, "options", &none, &all) {
                Some(1) => self.back(),
                Some(2) => self.go(Screen::MatchMenu),
                Some(3) => self.go(Screen::Tables),
                Some(4) => {
                    self.names.clear();
                    self.go(Screen::CueRack);
                }
                Some(5) => self.go(Screen::Balls),
                Some(6) => self.go(Screen::Effects),
                Some(7) => self.go(Screen::Sound),
                Some(8) => self.go(Screen::Dynamics),
                Some(9) => self.go(Screen::RuleMenu),
                Some(10) => self.go(Screen::Display),
                Some(11) => self.go(Screen::Picture),
                Some(13) => self.store.me().options = Options::default(),
                _ => {}
            },
            Screen::MatchMenu | Screen::Effects | Screen::Sound | Screen::Dynamics | Screen::Display | Screen::Picture => self.settings(ui),
            Screen::RuleMenu => match Self::list(ui, &self.tx, "rules", &none, &all) {
                Some(1) => self.back(),
                Some(i) => self.go(Screen::RuleList(i - 2)),
                None => {}
            },
            Screen::RuleList(k) => {
                let menu = ["rules_us8ball", "rules_uk8ball", "rules_killer"][k];
                if Self::list(ui, &self.tx, menu, &|_| Some(String::new()), &all) == Some(1) {
                    self.back();
                    return;
                }
                let o = &mut self.store.members[self.store.current].options;
                let [k0, k1] = &mut o.killer;
                let flags: Vec<&mut bool> = match k {
                    0 => o.us.switches().into(),
                    1 => o.euro.switches().into(),
                    _ => vec![k0, k1],
                };
                for (n, on) in flags.into_iter().enumerate() {
                    let y = 205.0 + n as f32 * 26.0;
                    let from = if *on { [190.0, 99.0, 16.0, 16.0] } else { [190.0, 82.0, 16.0, 16.0] };
                    ui.c.sprite("main", Blend::Over, [120.0, y, 16.0, 16.0], from, WHITE);
                    let hot = ui.over([115.0, y - 4.0, 570.0, 25.0]);
                    ui.small(148.0, y + 1.0, &self.tx.menu_value(menu, n + 2), if hot { WHITE } else { argb(0xffc0b0ff) });
                    if ui.clicked([115.0, y - 4.0, 570.0, 25.0]) {
                        *on = !*on;
                    }
                }
            }
            Screen::Tables => self.tables(ui),
            Screen::Balls => self.balls(ui),
            Screen::Hall => match Self::list(ui, &self.tx, "halloffame", &none, &all) {
                Some(1) => self.back(),
                Some(2) => self.go(Screen::Speed),
                Some(3) => self.go(Screen::Breaks),
                Some(4) => self.go(Screen::Trophy(0)),
                _ => {}
            },
            Screen::Speed | Screen::Breaks => {
                let speed = self.screen == Screen::Speed;
                let menu = if speed { "speedrecords" } else { "highestbreak" };
                if Self::list(ui, &self.tx, menu, &none, &all) == Some(1) {
                    self.back();
                }
                ui.centre(Font::Medium, 400.0, 190.0, &self.tx.misc("MENU", if speed { 28 } else { 30 }), WHITE);
                let list = if speed { &self.store.speed } else { &self.store.breaks };
                for (i, (n, v)) in list.iter().enumerate() {
                    let y = 230.0 + i as f32 * 28.0;
                    let c = if i == 0 { argb(0xffffd040) } else { VIOLET };
                    ui.c.text(Font::Medium, Align::Right, 210.0, y, &format!("{}.", i + 1), c);
                    ui.c.text(Font::Medium, Align::Left, 230.0, y, n, WHITE);
                    let v = if speed { time(*v) } else { v.to_string() };
                    ui.c.text(Font::Medium, Align::Right, 620.0, y, &v, c);
                }
            }
            Screen::Trophy(n) => self.trophy(ui, n),
            Screen::Guide => self.guide(ui),
            Screen::Page(part, page) => self.page(ui, part, page),
            Screen::SaveShot | Screen::LoadShot => self.shots(ui),
            Screen::Quit => match Self::list(ui, &self.tx, "quit", &none, &all) {
                Some(2) => {
                    self.save();
                    self.quit = true;
                }
                Some(_) => self.back(),
                None => {}
            },
            Screen::Ending(t) => self.ending(ui, t),
        }
    }

    // ---- start and end ----

    fn full(ui: &mut Ui, name: &str, a: f32) {
        ui.c.rect([-140.0, 0.0, 1080.0, 600.0], [0.0, 0.0, 0.0, 1.0]);
        let t = ui.c.tex(name);
        ui.c.image(t, Blend::Over, [0.0, 0.0, 800.0, 600.0], [0.005, 0.005, 0.995, 0.995], [a, a, a, 1.0]);
        Self::wings(ui, t, a);
    }

    /// Carries a 4:3 picture out to the edges of the wide screen: its last columns drawn out into the dark.
    fn wings(ui: &mut Ui, t: Tex, a: f32) {
        for (edge, dir, u) in [(0.5, -1.0, 0.005f32), (799.5, 1.0, 0.995)] {
            for k in 0..4 {
                let step = |k: i32| {
                    let f = k as f32 / 4.0;
                    let l = a * (1.0 - f) * (1.0 - f);
                    (edge + dir * f * 134.0, (u - 0.02 * f).abs(), [l, l, l, 1.0])
                };
                let ((x0, u0, c0), (x1, u1, c1)) = (step(k), step(k + 1));
                ui.c.fan(t, Blend::Over, &[([x0, 0.0], [u0, 0.0], c0), ([x1, 0.0], [u1, 0.0], c1), ([x1, 600.0], [u1, 1.0], c1), ([x0, 600.0], [u0, 1.0], c0)]);
            }
        }
    }

    fn intro(&mut self, ui: &mut Ui, t: u32) {
        const PART: u32 = 170;
        let k = t % PART;
        let a = (k as f32 / 30.0).min((PART - k) as f32 / 30.0).clamp(0.0, 1.0);
        match t / PART {
            0 => {
                ui.c.rect([-140.0, 0.0, 1080.0, 600.0], [a, a, a, 1.0]);
                let p = ui.c.tex("phoenix");
                ui.c.image(p, Blend::Over, [0.0, 0.0, 800.0, 600.0], [0.0, 0.0, 1.0, 1.0], [a, a, a, 1.0]);
            }
            1 => Self::full(ui, "bulldog", a),
            _ => {
                Self::full(ui, "splash", 0.35 * a);
                ui.c.glow(Font::Large, Align::Center, 400.0, 250.0, &self.tx.misc("INTRO", 0), fade(WHITE, a), fade(VIOLET, a));
                for i in 0..2 {
                    ui.centre(Font::Medium, 400.0, 300.0 + i as f32 * 26.0, &self.tx.misc("INTRO", 1 + i), fade(WHITE, a));
                }
            }
        }
        let skip = ui.i.hit[0] || ui.i.hit[1] || !ui.i.keys.is_empty();
        self.screen = match if skip { (t / PART + 1) * PART } else { t + 1 } {
            n if n >= PART * 3 => Screen::Login,
            n => Screen::Intro(n),
        };
    }

    fn detail(&self, item: usize, v: u8) -> String {
        let t = &self.tx;
        let female = self.store.members[self.store.current].female;
        let pick = |s: usize, n: usize| t.profile(s).get(n % t.profile(s).len().max(1)).cloned().unwrap_or_default();
        let v = v as usize;
        match item {
            0 => pick(1, v),
            1 => format!("{} cm", 150 + v * 2),
            2 => pick(if female { 3 } else { 2 }, v),
            3 => pick(4, v),
            4 => pick(7, v),
            5 => pick(8, v),
            6 => pick(9, v),
            7 | 8 => pick(10, v),
            _ => self.tx.rule_name(Game::ALL[v % 7]),
        }
    }

    fn login(&mut self, ui: &mut Ui) {
        Self::full(ui, "splash", 1.0);
        ui.c.round([75.0, 195.0, 620.0, 345.0], 8.0, [0.0, 0.0, 0.0, 0.72], [0.0, 0.0, 0.0, 0.8]);
        ui.c.frame([75.0, 195.0, 620.0, 345.0], 8.0, 3.0, WHITE, GREY);
        let menu = match self.screen {
            Screen::Login => "login",
            Screen::Details => "details",
            _ => "changemember",
        };
        let top = 205.0;
        let mut got = None;
        for i in 2..self.tx.menu_len(menu) {
            let y = top + (i - 2) as f32 * 25.0;
            let label = self.tx.menu(menu, i);
            if label.is_empty() {
                ui.c.text(Font::Medium, Align::Left, 100.0, y, &self.tx.menu_value(menu, i), WHITE);
            } else if menu != "changemember" && Self::item(ui, 110.0, y, &label, self.tx.menu_kind(menu, i) == '&', true) {
                got = Some(i);
            }
        }
        match self.screen {
            Screen::Login => {
                let focus = self.focus;
                let mut m = self.store.me().clone();
                if ui.entry([330.0, top + 51.0, 190.0, 20.0], &mut m.name, 16, focus == 0) {
                    self.focus = 0;
                }
                let sex = self.tx.game("GENDER", m.female as usize);
                if ui.button([330.0, top + 76.0, 100.0, 19.0], &sex, false, true) || got == Some(5) {
                    m.female = !m.female;
                }
                if ui.entry([330.0, top + 101.0, 110.0, 20.0], &mut m.born, 10, focus == 1) {
                    self.focus = 1;
                }
                if m.name != self.store.me().name && m.alias == self.store.me().name {
                    m.alias = m.name.clone();
                }
                *self.store.me() = m;
                match got {
                    Some(4) => self.focus = 0,
                    Some(6) => self.focus = 1,
                    Some(7) => self.screen = Screen::Details,
                    Some(8) => self.screen = Screen::Change,
                    Some(11) => self.quit = true,
                    _ => {}
                }
                let ready = !self.store.me().name.trim().is_empty();
                if ready && (got == Some(10) || ui.key(Key::Enter)) {
                    self.save();
                    self.stack.clear();
                    self.screen = Screen::Main;
                }
            }
            Screen::Details => {
                for i in 0..10 {
                    let v = self.store.me().details[i];
                    ui.small(330.0, top + 55.0 + i as f32 * 25.0, &self.detail(i, v), WHITE);
                    if got == Some(i + 4) {
                        let n = [2, 26, 6, 6, 8, 5, 12, 20, 20, 7][i];
                        self.store.me().details[i] = (v + 1) % n;
                    }
                }
                if ui.key(Key::Esc) || Self::item(ui, 500.0, 210.0, &self.tx.menu("details", 1), true, true) {
                    self.screen = Screen::Login;
                }
            }
            _ => {
                for i in 0..8 {
                    let known = self.store.members.get(i).map(|m| m.name.clone());
                    let next = i == self.store.members.len();
                    let label = known.clone().unwrap_or_else(|| "...".into());
                    let hot = i == self.store.current;
                    if Self::item(ui, 110.0, top + 75.0 + i as f32 * 25.0, &label, !hot, known.is_some() || next) {
                        if next {
                            self.store.members.push(Member::new(&format!("Player{}", i + 1)));
                        }
                        self.store.current = i;
                        self.play = None;
                        self.cup = None;
                        self.room = None;
                        self.screen = Screen::Login;
                    }
                }
                if ui.key(Key::Esc) || Self::item(ui, 500.0, 210.0, &self.tx.menu("details", 1), true, true) {
                    self.screen = Screen::Login;
                }
            }
        }
    }

    fn ending(&mut self, ui: &mut Ui, t: u32) {
        self.screen = Screen::Ending(t + 1);
        ui.c.gradient(Blend::Over, [-140.0, 0.0, 1080.0, 600.0], argb(0xff05000e), argb(0xff280048));
        if t % 45 == 0 {
            ui.sound(if t % 90 == 0 { "firework" } else { "explo" }, 0.7);
        }
        for f in 0..6u32 {
            let age = (t + f * 30) % 180;
            let n = (t + f * 30) / 180 * 7 + f;
            let x = (n * 2654435761u32 >> 8) % 900;
            let (cx, cy) = (x as f32 - 50.0, 80.0 + ((n * 40503) % 220) as f32);
            let col = argb([0xffff5040, 0xff50ff70, 0xff6080ff, 0xffffe050, 0xffff60ff, 0xff50f0ff][n as usize % 6]);
            let (k, r) = (1.0 - age as f32 / 180.0, 150.0 * (1.0 - (-(age as f32) / 40.0).exp()));
            for s in 0..36 {
                let (sn, cs) = (s as f32 * std::f32::consts::TAU / 36.0).sin_cos();
                let d = r * (0.6 + 0.4 * ((s * 7 % 5) as f32 / 4.0));
                beam(ui.c, [cx + cs * d, cy + sn * d + age as f32 * age as f32 * 0.002], 5.0, col, k);
            }
        }
        // The club at night: three pictures side by side.
        for (i, n) in ["end1", "end2", "end3"].into_iter().enumerate() {
            let e = ui.c.tex(n);
            ui.c.image(e, Blend::Over, [-134.0 + i as f32 * 356.0, 244.0, 356.0, 356.0], [0.001, 0.001, 0.999, 0.999], WHITE);
        }
        let name = self.store.me().name.clone();
        let l = fill(&self.tx.info("CONGRATULATIONS", 1), &[&self.tx.menu("tournamentrooms", 11)]);
        ui.c.glow(Font::Large, Align::Center, 400.0, 30.0, &self.tx.info("CONGRATULATIONS", 0), WHITE, VIOLET);
        ui.centre(Font::Medium, 400.0, 75.0, &format!("{name}: {l}"), WHITE);
        for (i, l) in self.tx.credits().iter().enumerate() {
            let y = 600.0 + i as f32 * 24.0 - t as f32 * 0.5;
            if y > 100.0 && y < 600.0 && l != "#" {
                ui.centre(Font::Medium, 400.0, y, l, argb(0xffe0d8ff));
            }
        }
        if t > 120 && (ui.i.hit[0] || ui.key(Key::Esc)) {
            self.screen = Screen::Trophy(FINAL);
        }
    }

    // ---- options ----

    fn settings(&mut self, ui: &mut Ui) {
        let menu = match self.screen {
            Screen::MatchMenu => "match",
            Screen::Effects => "specialfx",
            Screen::Sound => "audio",
            Screen::Display => "display",
            Screen::Picture => "picture",
            _ => "dynamics",
        };
        let o = self.store.me().options.clone();
        let t = &self.tx;
        let on = |b: bool| t.game("OPTION OFF/ON", b as usize);
        let show = |i: usize| -> Option<String> {
            Some(match (menu, i) {
                ("match", 2) => t.game("GAME DIFFICULTY", o.difficulty as usize),
                ("match", 3) => t.game("NUMBER OF GAMES", o.count as usize),
                ("match", 4) => ["By difficulty", "Always", "Never"][o.help as usize].into(),
                ("match", 5) => ["Normal", "Fast", "Very fast"][o.hurry as usize].into(),
                ("audio", 3) => on(o.hush),
                ("display", 2) => ["Widescreen", "Original 4:3", "Original, stretched"][o.view as usize].into(),
                ("display", 3) => format!("{} (F11)", if o.window { "Window" } else { "Full screen" }),
                ("display", 4) => format!("{} - now {}", ["Automatic", "Vulkan", "OpenGL"][o.renderer as usize], self.driver),
                ("display", 5) => ["50% (fastest)", "75%", "100%", "150%", "200% (finest)"][o.quality as usize].into(),
                ("display", 6) => on(o.vsync),
                ("display", 7) => on(o.fps),
                ("picture", 2) => ["Off", "Soft", "Strong"][o.glow as usize].into(),
                ("picture", 3 | 4 | 5) => ["Off", "Light", "Strong"][[o.vignette, o.grain, o.sharpen][i - 3] as usize].into(),
                ("picture", 6) => ["Off", "Tube monitor", "Big pixels"][o.retro as usize].into(),
                ("picture", 7) => FILTERS[o.filter as usize].into(),
                ("picture", 8 | 9 | 10) => ["Lowest", "Low", "Normal", "High", "Highest"][[o.bright, o.contrast, o.colour][i - 8] as usize].into(),
                ("picture", 11) => on(o.trails),
                ("picture", 12) => on(o.dust),
                ("specialfx", 3) => on(o.lamp),
                ("specialfx", 4) => on(o.shine),
                // Balls are always drawn at full quality now.
                ("specialfx", 5) => on(true),
                ("specialfx", 6) => on(o.table_disco),
                ("specialfx", 7) => on(o.table_smoke),
                ("specialfx", 9) => t.game("LIGHTING", o.disco as usize),
                ("specialfx", 10) => on(o.strobe),
                ("specialfx", 11) => on(o.lasers),
                ("specialfx", 12) => t.game("SMOKE", o.smoke as usize),
                ("audio", 2) => t.game("SOUND VOLUME", o.volume as usize),
                ("dynamics", 2) => t.game("TABLE SPEED", o.cushion as usize),
                ("dynamics", 3) => t.game("TABLE SPEED", o.cloth as usize),
                ("dynamics", 5) => t.game("CUE CONTROL", o.control as usize),
                ("dynamics", 6) => t.game("CHALK CUE", o.chalk as usize),
                _ => return None,
            })
        };
        let got = Self::list(ui, t, menu, &show, &|_| true);
        if matches!(menu, "display" | "picture" | "audio") {
            ui.centre(Font::Small, 400.0, 540.0, "Left button: next    Right button: previous", GREY);
        } else {
            ui.centre(Font::Small, 400.0, 540.0, &t.game("SEE CHANGES", 0), WHITE);
        }
        let o = &mut self.store.me().options;
        let step = if ui.i.hit[1] { -1 } else { 1 };
        let next = |v: &mut u8, n: u8| *v = (*v as i32 + step).rem_euclid(n as i32) as u8;
        match (menu, got) {
            (_, Some(1)) => self.back(),
            ("match", Some(2)) => next(&mut o.difficulty, 3),
            ("match", Some(3)) => next(&mut o.count, 3),
            ("match", Some(4)) => next(&mut o.help, 3),
            ("match", Some(5)) => next(&mut o.hurry, 3),
            ("audio", Some(3)) => o.hush = !o.hush,
            ("display", Some(2)) => next(&mut o.view, 3),
            ("display", Some(3)) => o.window = !o.window,
            ("display", Some(4)) => next(&mut o.renderer, 3),
            ("display", Some(5)) => next(&mut o.quality, 5),
            ("display", Some(6)) => o.vsync = !o.vsync,
            ("display", Some(7)) => o.fps = !o.fps,
            ("picture", Some(2)) => next(&mut o.glow, 3),
            ("picture", Some(3)) => next(&mut o.vignette, 3),
            ("picture", Some(4)) => next(&mut o.grain, 3),
            ("picture", Some(5)) => next(&mut o.sharpen, 3),
            ("picture", Some(6)) => next(&mut o.retro, 3),
            ("picture", Some(7)) => next(&mut o.filter, FILTERS.len() as u8),
            ("picture", Some(8)) => next(&mut o.bright, 5),
            ("picture", Some(9)) => next(&mut o.contrast, 5),
            ("picture", Some(10)) => next(&mut o.colour, 5),
            ("picture", Some(11)) => o.trails = !o.trails,
            ("picture", Some(12)) => o.dust = !o.dust,
            ("picture", Some(13)) => {
                let d = Options::default();
                (o.glow, o.vignette, o.grain, o.sharpen, o.retro, o.filter) = (d.glow, d.vignette, d.grain, d.sharpen, d.retro, d.filter);
                (o.bright, o.contrast, o.colour, o.trails, o.dust) = (d.bright, d.contrast, d.colour, d.trails, d.dust);
            }
            ("specialfx", Some(3)) => o.lamp = !o.lamp,
            ("specialfx", Some(4)) => o.shine = !o.shine,
            ("specialfx", Some(6)) => o.table_disco = !o.table_disco,
            ("specialfx", Some(7)) => o.table_smoke = !o.table_smoke,
            ("specialfx", Some(9)) => next(&mut o.disco, 4),
            ("specialfx", Some(10)) => o.strobe = !o.strobe,
            ("specialfx", Some(11)) => o.lasers = !o.lasers,
            ("specialfx", Some(12)) => next(&mut o.smoke, 4),
            ("audio", Some(2)) => next(&mut o.volume, 4),
            ("dynamics", Some(2)) => next(&mut o.cushion, 3),
            ("dynamics", Some(3)) => next(&mut o.cloth, 3),
            ("dynamics", Some(5)) => next(&mut o.control, 4),
            ("dynamics", Some(6)) => o.chalk = !o.chalk,
            _ => {}
        }
        // A click changes the table that is waiting, where that is safe.
        let o = self.store.me().options.clone();
        if let Some(p) = &mut self.play {
            (p.set.control, p.set.auto_chalk) = (o.control, o.chalk);
            (p.set.look.lamp, p.set.look.shine) = (o.lamp, o.shine);
            (p.set.disco, p.set.smoke) = (o.table_disco, o.table_smoke);
            (p.set.trails, p.set.dust, p.set.hurry) = (o.trails, o.dust, 1 << o.hurry);
        }
    }

    fn cue_rack(&mut self, ui: &mut Ui) {
        Self::title(ui, &self.tx.menu("cuedesign", 0));
        if Self::back_button(ui, &self.tx) {
            self.back();
        }
        ui.marble([100.0, 190.0, 600.0, 336.0]);
        let people: Vec<usize> = (0..self.names.len()).filter(|&i| !self.names[i].trim().is_empty() && self.names[i].trim() != "?").collect();
        let solo = people.is_empty();
        let tabs = if solo { vec![self.store.me().name.clone()] } else { people.iter().map(|&i| self.names[i].clone()).collect() };
        for (k, n) in tabs.iter().enumerate() {
            if ui.button([106.0 + k as f32 * 73.0, 196.0, 72.0, 16.0], n, k == self.cue_for, true) {
                self.cue_for = k;
            }
        }
        self.cue_for = self.cue_for.min(tabs.len() - 1);
        let who = if solo { None } else { Some(people[self.cue_for]) };
        let open = self.store.me().unlocks.cue;
        let now = who.map_or(self.store.me().options.cue as usize, |w| self.cues[w]);
        let sheet = ui.c.tex("cues");
        for i in 0..8 {
            let y = 222.0 + i as f32 * 37.0;
            if ui.button([112.0, y, 140.0, 28.0], &self.tx.but("cue", i), i == now, open[i]) {
                match who {
                    Some(w) => self.cues[w] = i,
                    None => self.store.me().options.cue = i as u8,
                }
            }
            if open[i] {
                let u = (3.7 + 20.0 * i as f32) / 256.0;
                let uv = [u, 0.004, u + 14.0 / 256.0, 0.996];
                ui.c.turned(sheet, Blend::Over, [470.0 - 7.0, y + 18.0 - 210.0, 14.0, 420.0], uv, WHITE, -std::f32::consts::FRAC_PI_2);
                let d = fill(&self.tx.misc("MENU", 22), &[&self.tx.game("CUE DESC", i), ["150", "145", "140", "148", "140", "145", "148", "140"][i], ["11", "10", "9", "11", "9", "10", "11", "9"][i]]);
                ui.small(266.0, y - 3.0, &d, if i == now { WHITE } else { GREY });
            }
        }
    }

    fn tables(&mut self, ui: &mut Ui) {
        Self::title(ui, &self.tx.menu("tabledesign", 0));
        Self::rules(ui);
        if Self::back_button(ui, &self.tx) {
            self.back();
        }
        ui.centre(Font::Small, 400.0, 540.0, &self.tx.game("SEE CHANGES", 0), WHITE);
        ui.panel([100.0, 190.0, 290.0, 338.0]);
        ui.panel([402.0, 190.0, 300.0, 338.0]);
        ui.c.text(Font::Medium, Align::Left, 120.0, 200.0, &self.tx.misc("MENU", 19), WHITE);
        ui.c.text(Font::Medium, Align::Left, 120.0, 404.0, &self.tx.misc("MENU", 20), WHITE);
        ui.c.text(Font::Medium, Align::Left, 420.0, 200.0, &self.tx.misc("MENU", 21), WHITE);
        let me = self.store.me().clone();
        let bed = self.bed;
        let (mut baize, mut finish) = (me.options.baize[bed], me.options.finish[bed]);
        for n in 0..64u8 {
            let at = [120.0 + (n % 16) as f32 * 15.6, 226.0 + (n / 16) as f32 * 13.0, 14.0, 11.5];
            ui.c.rect(at, scene::plain(n));
            if n == baize {
                ui.c.frame(at, 2.0, 1.5, WHITE, WHITE);
            }
            if ui.clicked(at) {
                baize = n;
            }
        }
        for n in 0..24u8 {
            let at = [120.0 + (n % 6) as f32 * 41.6, 282.0 + (n / 6) as f32 * 29.0, 39.0, 26.0];
            let there = n < 20 || self.data.join(format!("custom{}.png", n - 19)).exists();
            if me.unlocks.baize[n as usize] && there {
                let t = ui.c.tex(&scene::baize_picture(64 + n).unwrap());
                ui.c.image(t, Blend::Over, at, [0.0, 0.0, 1.0, 1.0], WHITE);
                if ui.clicked(at) {
                    baize = 64 + n;
                }
            } else {
                ui.c.rect(at, [0.35, 0.28, 0.5, 0.25]);
            }
            if baize == 64 + n {
                ui.c.frame(at, 2.0, 1.5, WHITE, WHITE);
            }
        }
        let wood = ui.c.tex("edges");
        for n in 0..8u8 {
            let at = [120.0 + (n % 4) as f32 * 62.5, 430.0 + (n / 4) as f32 * 44.0, 59.0, 40.0];
            if me.unlocks.finish[n as usize] {
                let v = n as f32 / 8.0;
                ui.c.image(wood, Blend::Over, at, [0.0, v + 0.002, 0.18, v + 0.12], WHITE);
                if ui.clicked(at) {
                    finish = n;
                }
            } else {
                ui.c.rect(at, [0.35, 0.28, 0.5, 0.25]);
            }
            if finish == n {
                ui.c.frame(at, 2.0, 1.5, WHITE, WHITE);
            }
        }
        for b in 0..2 {
            if ui.button([420.0 + b as f32 * 132.0, 496.0, 128.0, 18.0], &self.tx.but("table", b), b == bed, true) {
                self.bed = b;
            }
        }
        let o = &mut self.store.me().options;
        (o.baize[bed], o.finish[bed]) = (baize, finish);
        let look = Look { baize, finish, lamp: o.lamp, ..Look::default() };
        // The whole table, small.
        let shift = (ui.c.w - W43) / 2.0;
        ui.c.view(shift + 1.8 * 418.0, 1.8 * 262.0 - 80.0 * 0.603, 0.603);
        let t = Table::new(if bed == 0 { Bed::Pool } else { Bed::Snooker });
        t.draw(ui.c, &look);
        t.covers(ui.c, &look);
        ui.c.menu();
    }

    fn balls(&mut self, ui: &mut Ui) {
        Self::title(ui, &self.tx.menu("ballsetdesign", 0));
        if Self::back_button(ui, &self.tx) {
            self.back();
        }
        ui.centre(Font::Small, 400.0, 540.0, &self.tx.game("SEE CHANGES", 0), WHITE);
        let me = self.store.me().clone();
        let mut o = me.options.clone();
        ui.marble([82.0, 188.0, 636.0, 342.0]);
        for p in 0..3u8 {
            if ui.button([90.0 + p as f32 * 208.0, 194.0, 204.0, 18.0], &self.tx.but("ballsetpage", p as usize), self.door == p as usize, true) {
                self.door = p as usize;
            }
        }
        let page = self.door.min(2);
        self.door = page;
        let open = [me.unlocks.us, me.unlocks.euro1, me.unlocks.euro2][page];
        for s in 0..8usize {
            let (x, y) = (90.0 + (s % 4) as f32 * 156.0, 218.0 + (s / 4) as f32 * 156.0);
            let on = if page == 0 { o.us_set as usize == s } else { o.page as usize == page && o.euro_set as usize == s };
            let name = self.tx.but("ballset", page * 8 + s);
            if ui.button([x, y, 150.0, 17.0], &name, on, open[s]) || open[s] && ui.clicked([x, y, 150.0, 148.0]) {
                if page == 0 {
                    o.us_set = s as u8;
                } else {
                    (o.page, o.euro_set) = (page as u8, s as u8);
                }
            }
            if !open[s] {
                continue;
            }
            let look = Look { page: page as u8, set: s as u8, ..Look::default() };
            let game = if page == 0 { Game::UsPool } else { Game::EuroPool };
            const KINDS: [Kind; 16] = [0, 2, 2, 3, 3, 1, 2, 2, 3, 2, 3, 3, 3, 2, 3, 2];
            for (i, &k) in KINDS.iter().enumerate() {
                let at = [x + 24.0 + (i % 4) as f32 * 34.0, y + 34.0 + (i / 4) as f32 * 32.0];
                scene::ball(ui.c, &Skin::of(game, &look, i, k), at, 14.0, IDENTITY, [0.0, -0.4], 1.05, 1.0, o.shine);
            }
        }
        self.store.me().options = o;
    }

    // ---- club life ----

    fn room_name(&self, r: usize) -> String {
        self.tx.menu("tournamentrooms", if r == FINAL { 11 } else { r + 2 })
    }

    fn foyer(&mut self, ui: &mut Ui, r: usize) {
        if self.room.is_none() {
            let alias = self.store.me().alias.clone();
            let seed = self.rng.next() as u32 * 40503 + self.tick;
            self.room = Some(Room::new(&self.data, r, &alias, seed));
        }
        let name = self.room_name(r);
        Self::title(ui, &fill(&self.tx.misc("MENU", 0), &[&name]));
        let people = &self.room.as_ref().unwrap().people;
        ui.centre(Font::Medium, 400.0, 170.0, &fill(&self.tx.misc("MENU", 1), &[&people[0].name]), WHITE);
        let (women, men) = (people.iter().filter(|p| p.here && p.female).count(), people.iter().filter(|p| p.here && !p.female).count());
        let t = ui.c.tex(&format!("char{}", r + 1));
        ui.c.image(t, Blend::Over, [440.0, 200.0, 320.0, 400.0], [0.0, 0.0, 1.0, 1.0], WHITE);
        ui.c.gradient(Blend::Over, [85.0, 200.0, 360.0, 210.0], [0.0, 0.0, 0.0, 0.45], [0.0, 0.0, 0.0, 0.75]);
        ui.c.gradient(Blend::Over, [85.0, 420.0, 360.0, 95.0], [0.0, 0.0, 0.0, 0.75], [0.0, 0.0, 0.0, 0.55]);
        let me = self.store.me().clone();
        let card = me.unlocks.card[r] as usize;
        if card == 0 {
            ui.c.text(Font::Medium, Align::Left, 105.0, 240.0, &self.tx.misc("MENU", 2), VIOLET);
        } else {
            // First line of each kind of card in the text.
            let rows = [0usize, 4, 8];
            let c = [argb(0xffc08050), argb(0xffd8d8e8), argb(0xffffd040)][card - 1];
            ui.c.round([98.0, 212.0, 334.0, 186.0], 10.0, shade(c, 0.35), shade(c, 0.12));
            ui.c.frame([98.0, 212.0, 334.0, 186.0], 10.0, 2.0, c, shade(c, 0.5));
            ui.c.text(Font::Medium, Align::Left, 112.0, 220.0, &self.tx.game("MEMBERSHIP", rows[card - 1]), c);
            let sex = self.tx.misc("MENU", 15 + me.female as usize);
            for (i, v) in [(3, &me.name), (4, &sex), (5, &me.born)].into_iter().enumerate() {
                ui.small(112.0, 250.0 + i as f32 * 16.0, &fill(&self.tx.misc("MENU", v.0), &[v.1]), WHITE);
            }
            ui.small(112.0, 306.0, &self.tx.misc("MENU", 6), c);
            for i in 0..3 {
                let l = self.tx.game("MEMBERSHIP", rows[card - 1] + 1 + i);
                ui.small(112.0, 322.0 + i as f32 * 15.0, l.trim(), WHITE);
            }
            ui.stars(112.0, 372.0, me.stars[r], 18.0);
        }
        ui.small(105.0, 428.0, &self.tx.misc("MENU", 7), WHITE);
        let mut alias = me.alias.clone();
        ui.entry([102.0, 446.0, 170.0, 20.0], &mut alias, 16, true);
        self.store.me().alias = alias.clone();
        for (i, n) in [women, men].into_iter().enumerate() {
            let y = 443.0 + i as f32 * 34.0;
            ui.c.ring([375.0, y], 12.0, 14.0, 0.0, 6.2832, Blend::Over, WHITE, WHITE);
            ui.centre(Font::Small, 375.0, y - 6.0, ["F", "M"][i], WHITE);
            ui.c.text(Font::Medium, Align::Left, 396.0, y - 10.0, &n.to_string(), WHITE);
        }
        if self.door < 9 {
            let words = self.tx.door(r, self.door);
            let lines: Vec<&str> = words.split('#').collect();
            let h = 24.0 + lines.len() as f32 * 20.0;
            ui.c.round([455.0, 205.0, 170.0, h], 12.0, argb(0xf0ffffff), argb(0xf0e8e0ff));
            for (i, l) in lines.iter().enumerate() {
                ui.centre(Font::Small, 540.0, 215.0 + i as f32 * 20.0, l, argb(0xff201040));
            }
        }
        let press = ui.button([102.0, 480.0, 200.0, 20.0], &self.tx.but("enterchatroom", 0), false, card > 0) || card > 0 && ui.key(Key::Enter);
        if Self::back_button(ui, &self.tx) {
            self.room = None;
            self.back();
            return;
        }
        if press {
            let room = self.room.as_mut().unwrap();
            let full = room.people.iter().filter(|p| p.here).count() >= 13;
            // A standard card has no privileges: the door may be shut to men, or to everyone.
            self.door = if alias.trim().is_empty() {
                3
            } else if room.people.iter().any(|p| p.name.eq_ignore_ascii_case(alias.trim())) {
                4
            } else if card == 1 && !me.female && men > women + 5 {
                2
            } else if card < 3 && full {
                1
            } else {
                0
            };
            if self.door == 0 {
                let seed = self.rng.next() as u32 * 40503 + self.tick;
                let mut room = Room::new(&self.data, r, alias.trim(), seed);
                room.enter(&self.tx);
                self.room = Some(room);
                self.chat = ChatUi::default();
                self.go(Screen::Chat);
            } else {
                // Come back in a moment and other people will be in.
                let seed = self.rng.next() as u32 * 40503 + self.tick;
                self.room = Some(Room::new(&self.data, r, &alias, seed));
            }
        }
    }

    fn chat_room(&mut self, ui: &mut Ui) {
        let Some(room) = &mut self.room else {
            self.screen = Screen::Rooms;
            return;
        };
        let tx = &self.tx;
        let r = room.no;
        let me = self.store.members[self.store.current].clone();
        Self::title(ui, &tx.menu("tournamentrooms", r + 2));
        ui.centre(Font::Medium, 400.0, 168.0, &tx.misc("MENU", 8), WHITE);
        let offered = room.offer.is_some();
        let mut verb = None;
        for i in 0..6 {
            let ready = match i {
                1 | 2 => offered,
                _ => true,
            };
            if ui.button([50.0 + i as f32 * 82.5, 192.0, 81.0, 17.0], &tx.but("chat", i), offered && (i == 1 || i == 2) && self.tick / 20 % 2 == 0, ready) {
                verb = Some(i);
            }
        }
        ui.entry([50.0, 212.0, 494.0, 22.0], &mut self.chat.text, 60, true);
        if ui.key(Key::Enter) && !self.chat.text.trim().is_empty() {
            verb = Some(4);
        }
        // Log, newest at the bottom.
        let area = [50.0, 240.0, 494.0, 292.0];
        ui.c.gradient(Blend::Over, area, [0.0, 0.0, 0.0, 0.55], [0.0, 0.0, 0.0, 0.75]);
        let mut lines: Vec<(String, bool, bool)> = Vec::new();
        for l in &room.log {
            let advert = l.starts_with("#4!");
            let head = l.starts_with('#');
            for (k, w) in ui.c.wrap(Font::Small, &l.replace("#4!", "#4"), 476.0).into_iter().enumerate() {
                lines.push((w, head && k == 0, advert));
            }
        }
        let rows = 19usize;
        let most = lines.len().saturating_sub(rows);
        if ui.over(area) && ui.i.wheel != 0.0 {
            self.chat.scroll = (self.chat.scroll as f32 + ui.i.wheel * 3.0).clamp(0.0, most as f32) as usize;
        }
        let from = most - self.chat.scroll.min(most);
        for (k, (l, head, advert)) in lines[from..(from + rows).min(lines.len())].iter().enumerate() {
            let y = 244.0 + k as f32 * 15.0;
            if *head {
                ui.c.rect([54.0, y - 0.5, 486.0, 0.6], fade(WHITE, 0.35));
            }
            if *advert {
                ui.centre(Font::Small, 297.0, y, l, argb(0xffff3030));
            } else {
                ui.small(58.0, y, l, WHITE);
            }
        }
        // Right side.
        for t in 0..3 {
            if ui.button([554.0 + t as f32 * 66.0, 192.0, 65.0, 17.0], &tx.but("chattab", t), t == self.chat.tab, true) {
                self.chat.tab = t;
            }
        }
        ui.c.gradient(Blend::Over, [554.0, 212.0, 197.0, 210.0], [0.4, 0.35, 0.6, 0.35], [0.25, 0.2, 0.4, 0.5]);
        let mut show = None;
        match self.chat.tab {
            0 => {
                ui.stars(558.0, 216.0, me.stars[r], 11.0);
                ui.small(620.0, 215.0, &me.alias, WHITE);
                for (k, (i, p)) in room.people.iter().enumerate().filter(|(_, p)| p.here).take(13).enumerate() {
                    let y = 230.0 + k as f32 * 14.6;
                    let at = [554.0, y - 1.0, 197.0, 14.6];
                    let on = self.chat.to == Some(i);
                    if on {
                        ui.c.rect(at, fade(VIOLET, 0.55));
                    }
                    ui.stars(558.0, y + 1.0, p.stars, 11.0);
                    let c = if on || ui.over(at) { WHITE } else if p.playing { GREY } else { argb(0xffc0b0ff) };
                    ui.small(620.0, y, &p.name, c);
                    ui.c.text(Font::Small, Align::Right, 748.0, y, &if i == 0 { tx.misc("MENU", 17) } else { format!("{} {}", ["M", "F"][p.female as usize], p.age) }, c);
                    if ui.clicked(at) {
                        // A second click opens the member's profile.
                        if on {
                            show = Some(i);
                        }
                        self.chat.to = Some(i);
                    }
                }
            }
            1 => {
                for (k, (a, b, g)) in room.matches().iter().take(6).enumerate() {
                    let y = 216.0 + k as f32 * 34.0;
                    ui.small(560.0, y, &format!("{a} {} {b}", tx.misc("MENU", 18)), WHITE);
                    ui.small(560.0, y + 14.0, &tx.rule_name(*g), VIOLET);
                }
            }
            _ => {
                for k in 0..8 {
                    let y = 216.0 + k as f32 * 20.0;
                    let c = if k == r { WHITE } else if me.unlocks.card[k] > 0 { VIOLET } else { GREY };
                    ui.small(560.0, y, &tx.menu("tournamentrooms", k + 2), c);
                    ui.stars(680.0, y + 1.0, if me.unlocks.card[k] > 0 { me.stars[k] } else { 0 }, 11.0);
                }
            }
        }
        ui.centre(Font::Small, 652.0, 428.0, &tx.misc("MENU", 13), WHITE);
        ui.centre(Font::Small, 652.0, 484.0, &tx.misc("MENU", 14), WHITE);
        for i in 0..4 {
            let (x, y) = (554.0 + (i % 2) as f32 * 99.0, (i / 2) as f32 * 18.0);
            if ui.button([x, 443.0 + y, 98.0, 17.0], &tx.but("chatgame", i), self.chat.game == i, true) {
                self.chat.game = i;
            }
            if ui.button([x, 499.0 + y, 98.0, 17.0], &tx.but("chatframes", i), self.chat.frames == i, true) {
                self.chat.frames = i;
            }
        }
        if let Some(v) = verb {
            // A name typed at the start picks the listener.
            let words = std::mem::take(&mut self.chat.text);
            let named = room.people.iter().position(|p| p.here && words.to_lowercase().contains(&p.name.to_lowercase()));
            let to = named.or(self.chat.to);
            let kind = if self.chat.game == 0 { self.rng.next() as usize % 3 } else { self.chat.game - 1 };
            let best_of = if self.chat.frames == 0 { [1, 3][self.rng.next() as usize % 2] } else { [1, 3, 5][self.chat.frames - 1] };
            let offer = Offer { from: 0, game: room_game(r, kind), best_of };
            match v {
                1 | 2 => room.answer(tx, v == 1),
                _ => room.speak(tx, v, to, words.trim(), offer, me.stars[r]),
            }
            self.chat.scroll = 0;
        }
        let ready = room.contract.is_some();
        if Self::back_button(ui, tx) {
            self.leave_screen();
        } else if ready {
            self.go(Screen::Contract);
        } else if let Some(i) = show {
            self.go(Screen::Profile(i));
        }
    }

    fn contract(&mut self, ui: &mut Ui) {
        let Some((o, r, other)) = self.room.as_ref().and_then(|r| r.contract.map(|o| (o, r.no, r.people[o.from].clone()))) else {
            self.back();
            return;
        };
        let me = self.store.me().clone();
        let t = &self.tx;
        ui.panel([110.0, 135.0, 580.0, 400.0]);
        ui.c.glow(Font::Medium, Align::Center, 400.0, 148.0, &t.info("MATCHSTAKES", 0), WHITE, VIOLET);
        ui.centre(Font::Small, 400.0, 178.0, &fill(&t.info("MATCHSTAKES", 1), &[&o.best_of.to_string(), &t.rule_name(o.game)]), WHITE);
        ui.stars(230.0, 200.0, me.stars[r], 14.0);
        ui.c.text(Font::Medium, Align::Left, 320.0, 196.0, &me.alias, VIOLET);
        ui.stars(230.0, 224.0, other.stars, 14.0);
        ui.c.text(Font::Medium, Align::Left, 320.0, 220.0, &other.name, VIOLET);
        for i in 0..9 {
            ui.small(135.0, 254.0 + i as f32 * 15.0, &t.game("MATCH CONTRACT", i), argb(0xffd8d0f0));
        }
        let mut rules = EightBall::from_bits(ROOM_RULES[r]);
        if o.game.is_8ball() {
            ui.small(135.0, 392.0, &fill(&t.info("HOUSERULES", 1), &[&t.menu("tournamentrooms", r + 2), &t.rule_name(o.game)]), VIOLET);
            for (k, i) in (0..12).filter(|&i| *rules.switches()[i]).enumerate().take(6) {
                ui.small(145.0, 407.0 + k as f32 * 13.0, &format!("* {}", t.menu_value("rules_us8ball", i + 2)), WHITE);
            }
        }
        ui.centre(Font::Small, 400.0, 488.0, &t.info("MATCHSTAKES", 3), WHITE);
        if ui.button([270.0, 505.0, 125.0, 20.0], &t.but("chataccept", 0), false, true) {
            self.back();
            let mut one = Player::new(&me.alias, false);
            one.cue = me.options.cue as usize;
            let two = opponent(&other, r, o.from == 0, &mut self.rng);
            let seed = self.rng.next() as u32 * 40503 + self.tick;
            self.purpose = Purpose::Chat { room: r, with: o.from };
            if let Some(room) = &mut self.room {
                room.people[o.from].playing = true;
            }
            self.start(house_setup(&me, r, o.game, o.best_of, vec![one, two], seed));
        } else if ui.button([405.0, 505.0, 125.0, 20.0], &t.but("chataccept", 1), false, true) {
            self.leave_screen();
        }
    }

    fn profile(&mut self, ui: &mut Ui, i: usize) {
        let Some((r, p)) = self.room.as_ref().and_then(|r| r.people.get(i).map(|p| (r.no, p.clone()))) else {
            self.back();
            return;
        };
        let t = &self.tx;
        let pic = if i == 0 { r + 1 } else if p.female { 10 } else { 9 };
        ui.c.rect([-140.0, 0.0, 1080.0, 600.0], argb(0xff202024));
        let tex = ui.c.tex(&format!("profile{pic}"));
        ui.c.image(tex, Blend::Over, [0.0, 0.0, 800.0, 600.0], [0.005, 0.005, 0.995, 0.995], WHITE);
        Self::wings(ui, tex, 1.0);
        ui.c.across(Blend::Over, [0.0, 165.0, 400.0, 375.0], [0.0, 0.0, 0.0, 0.6], [0.0; 4]);
        ui.c.glow(Font::Large, Align::Left, 60.0, 30.0, &p.name, WHITE, argb(0xff000000));
        ui.stars(62.0, 70.0, p.stars, 20.0);
        // The rest is made up from the name, so it never changes.
        let mut h = Rng(p.name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)));
        let mut pick = |s: usize| {
            let l = t.profile(s);
            l.get(h.next() as usize % l.len().max(1)).cloned().unwrap_or_default()
        };
        let tall = if p.age < 12 { 60 + p.age as u32 * 8 } else { 158 + p.name.len() as u32 * 3 };
        let values = [
            t.misc("MENU", 15 + p.female as usize),
            p.age.to_string(),
            pick(1),
            format!("{tall} cm"),
            pick(if p.female { 3 } else { 2 }),
            format!("{}, {}, {}", pick(4), pick(5), pick(6)),
            pick(7),
            pick(8),
            pick(9),
            pick(10),
            pick(10),
            t.rule_name(Game::ALL[p.name.len() % 5]),
        ];
        for (k, v) in values.iter().enumerate() {
            let y = 178.0 + k as f32 * 30.3;
            ui.small(112.0, y, t.profile(0).get(k).map_or("", |s| s), argb(0xffc8c8d0));
            ui.small(220.0, y, v, WHITE);
        }
        if Self::back_button(ui, t) {
            self.back();
        }
    }

    fn reputation(&mut self, ui: &mut Ui) {
        let t = &self.tx;
        ui.panel([160.0, 200.0, 480.0, 240.0]);
        ui.c.glow(Font::Medium, Align::Center, 400.0, 215.0, &t.info("REPUTATION", 0), WHITE, VIOLET);
        for (i, x) in [200.0, 360.0, 470.0].into_iter().enumerate() {
            ui.small(x, 256.0, &t.info("REPUTATION", i + 1), VIOLET);
        }
        for (k, (n, d, s)) in self.change.iter().enumerate() {
            let y = 285.0 + k as f32 * 36.0;
            ui.c.text(Font::Medium, Align::Left, 200.0, y, n, WHITE);
            let word = if *d == 0 { t.game("REPUTATION CHANGE", 1) } else { format!("{d:+}") };
            let c = if *d > 0 { argb(0xff60ff80) } else if *d < 0 { argb(0xffff5050) } else { WHITE };
            ui.c.text(Font::Medium, Align::Left, 370.0, y, &word, c);
            ui.stars(470.0, y + 2.0, *s, 18.0);
        }
        if ui.button([320.0, 400.0, 160.0, 22.0], &t.but("badbreak", 0), false, true) || ui.key(Key::Enter) {
            self.back();
        }
    }

    fn fixtures(&mut self, ui: &mut Ui) {
        let Some(c) = &mut self.cup else {
            self.home(Screen::Games);
            return;
        };
        let name = self.tx.menu("tournamentrooms", if c.room == FINAL { 11 } else { c.room + 2 });
        Self::title(ui, &name);
        let title = match c.champion() {
            Some(w) => fill(&self.tx.info("GAMEOVER", 1), &[&c.entrants[w].person.name]),
            None => self.tx.game("TOURNAMENT ROUND", c.round()),
        };
        ui.centre(Font::Medium, 400.0, 168.0, &title, WHITE);
        ui.marble([20.0, 192.0, 760.0, 318.0]);
        let next = c.next();
        for (r, list) in c.rounds.iter().enumerate() {
            let x = 30.0 + r as f32 * 150.0;
            let step = 312.0 / 16.0 * (1 << r) as f32;
            for (k, &e) in list.iter().enumerate() {
                let y = 195.0 + step * (k as f32 + 0.5) - 8.0;
                let who = &c.entrants[e];
                let now = r == c.round() && next.is_some_and(|n| n.contains(&e));
                let score = c.scores[r].get(k / 2).map(|s| s[k % 2]);
                let lost = c.scores[r].get(k / 2).is_some_and(|s| s[k % 2] < s[1 - k % 2]);
                let col = if who.you { argb(0xffffd040) } else if now { WHITE } else if lost { GREY } else { argb(0xffc0b0ff) };
                if now {
                    ui.c.rect([x - 3.0, y - 1.0, 142.0, 17.0], fade(VIOLET, 0.55));
                }
                ui.small(x, y, &who.person.name, col);
                if let Some(s) = score {
                    ui.c.text(Font::Small, Align::Right, x + 134.0, y, &s.to_string(), col);
                }
                if list.len() > 1 {
                    ui.c.rect([x - 2.0, y + 15.0, 140.0, 0.6], fade(WHITE, 0.25));
                }
            }
        }
        let yours = next.is_some_and(|n| n.contains(&0));
        let going = next.is_some();
        let skip = ui.button([150.0, 516.0, 120.0, 20.0], &self.tx.but("tournament", 0), false, going && !yours);
        let watch = ui.button([275.0, 516.0, 120.0, 20.0], &self.tx.but("tournament", 1), false, going && !yours);
        let play = ui.button([400.0, 516.0, 120.0, 20.0], &self.tx.but("tournament", 2), yours && self.tick / 20 % 2 == 0, yours);
        let quit = ui.button([525.0, 516.0, 120.0, 20.0], &self.tx.but("tournament", 4), false, true);
        if skip {
            c.skip();
            self.cup_done();
            return;
        }
        if watch || play {
            let me = self.store.members[self.store.current].clone();
            let pair = next.unwrap();
            let players = pair.map(|i| {
                let e = &c.entrants[i];
                if e.you {
                    let mut p = Player::new(&me.alias, false);
                    p.cue = me.options.cue as usize;
                    p
                } else {
                    opponent(&e.person, e.room, e.boss, &mut c.rng)
                }
            });
            let seed = c.rng.next() as u32 * 40503 + self.tick;
            let rooms = pair.map(|i| Some(c.entrants[i].room)).to_vec();
            let mut set = house_setup(&me, c.room, c.game, c.best_of(), players.to_vec(), seed);
            set.rooms = rooms;
            self.purpose = Purpose::Cup;
            self.start(set);
            return;
        }
        if quit {
            if going {
                self.go(Screen::QuitCup);
            } else {
                self.cup = None;
                self.home(Screen::Games);
            }
        }
    }

    // ---- reading and looking ----

    fn trophy(&mut self, ui: &mut Ui, n: usize) {
        Self::title(ui, &self.tx.misc("MENU", 32));
        Self::rules(ui);
        let have = self.store.me().unlocks.cups;
        ui.centre(Font::Medium, 400.0, 190.0, &self.room_name(n), if have[n] == 2 { argb(0xffffd040) } else { GREY });
        let sway = 1.0 + 0.012 * (self.tick as f32 * 0.03).sin();
        let t = ui.c.tex(&format!("trophy{}", n + 1));
        let k = if have[n] == 2 { WHITE } else { [0.0, 0.0, 0.0, 0.7] };
        if have[n] == 2 {
            beam(ui.c, [400.0, 370.0], 190.0, VIOLET, 0.45);
        }
        ui.c.image(t, Blend::Over, [400.0 - 155.0 * sway, 215.0, 310.0 * sway, 310.0], [0.0, 0.0, 1.0, 1.0], k);
        for i in 0..9 {
            let at = [235.0 + i as f32 * 50.0, 550.0, 46.0, 17.0];
            if ui.button(at, &(i + 1).to_string(), i == n, true) {
                self.screen = Screen::Trophy(i);
            }
        }
        if Self::back_button(ui, &self.tx) {
            self.back();
        }
    }

    fn guide(&mut self, ui: &mut Ui) {
        Self::title(ui, &self.tx.misc("MENU", 23));
        for part in 0..4 {
            let x = 50.0 + part as f32 * 177.0;
            ui.panel([x, 185.0, 168.0, 340.0]);
            let line = |i: usize| self.tx.game("MANUAL CONTENTS", part * 12 + i);
            ui.c.text(Font::Medium, Align::Left, x + 14.0, 196.0, &line(0), WHITE);
            ui.small(x + 14.0, 222.0, line(1).trim_start_matches("> "), WHITE);
            for i in 0..10 {
                let l = line(2 + i);
                if l.trim().is_empty() {
                    continue;
                }
                let at = [x + 10.0, 256.0 + i as f32 * 22.0, 150.0, 20.0];
                let hot = ui.over(at);
                ui.small(x + 14.0, at[1] + 3.0, &l, if hot { WHITE } else { VIOLET });
                if ui.clicked(at) {
                    self.paginate(ui.c, part);
                    let first = self.tx.starts[part].get(i).copied().unwrap_or(0);
                    let page = self.pages.iter().position(|p| p[0] == format!("@{first}")).unwrap_or(0);
                    self.go(Screen::Page(part, page));
                    return;
                }
            }
        }
        if Self::back_button(ui, &self.tx) {
            self.back();
        }
    }

    /// Breaks one part into screens; each starts with a marker of its page in the text file.
    fn paginate(&mut self, c: &Canvas, part: usize) {
        self.pages.clear();
        self.pages_of = part;
        for (n, page) in self.tx.manual[part].iter().enumerate() {
            let mut out = vec![format!("@{n}")];
            let wide = if part == 2 && self.diagram(n).is_some() { 370.0 } else { 660.0 };
            for l in page {
                for w in c.wrap(Font::Small, l, wide) {
                    if out.len() > 23 {
                        self.pages.push(std::mem::replace(&mut out, vec![format!("@{n}+")]));
                    }
                    if !(out.len() == 1 && w.trim().is_empty()) {
                        out.push(w);
                    }
                }
            }
            if out.len() > 1 {
                self.pages.push(out);
            }
        }
    }
    /// Technique sections 2 to 9 each have a boss and a diagram.
    fn diagram(&self, page: usize) -> Option<usize> {
        let s = self.tx.starts[2].iter().rposition(|&p| p <= page)?;
        (1..=8).contains(&s).then(|| s - 1)
    }

    fn page(&mut self, ui: &mut Ui, part: usize, n: usize) {
        if self.pages_of != part || self.pages.is_empty() {
            self.paginate(ui.c, part);
        }
        let n = n.min(self.pages.len() - 1);
        Self::title(ui, self.tx.game("MANUAL CONTENTS", part * 12 + 1).trim_start_matches("> "));
        Self::rules(ui);
        let page = self.pages[n].clone();
        for (i, l) in page[1..].iter().enumerate() {
            ui.small(70.0, 188.0 + i as f32 * 15.0, l, if l.starts_with("#b") { argb(0xffa890ff) } else { argb(0xffe8e4f4) });
        }
        let source = page[0].trim_matches(['@', '+']).parse().unwrap_or(0);
        if let Some(d) = (part == 2).then(|| self.diagram(source)).flatten() {
            let t = ui.c.tex(&format!("diag{}", d + 1));
            ui.c.image(t, Blend::Over, [455.0, 188.0, 280.0, 328.0], [0.0, 0.0, 1.0, 1.0], WHITE);
            let boss = members(&self.data, d, &mut Rng(1))[0].name.clone();
            ui.centre(Font::Small, 595.0, 519.0, &fill(&self.tx.misc("MENU", 27), &[&boss]), WHITE);
        }
        ui.centre(Font::Small, 400.0, 543.0, &fill(&self.tx.misc("MENU", 26), &[&(n + 1).to_string()]), WHITE);
        let last = self.pages.len() - 1;
        if n > 0 && (Self::item(ui, 460.0, 555.0, &self.tx.misc("MENU", 24), true, true) || ui.key(Key::Left) || ui.key(Key::PageUp) || ui.i.wheel > 0.0) {
            self.screen = Screen::Page(part, n - 1);
        }
        if n < last && (Self::item(ui, 600.0, 555.0, &self.tx.misc("MENU", 25), true, true) || ui.key(Key::Right) || ui.key(Key::PageDown) || ui.i.wheel < 0.0) {
            self.screen = Screen::Page(part, n + 1);
        }
        if Self::back_button(ui, &self.tx) {
            self.back();
        }
    }

    fn shots(&mut self, ui: &mut Ui) {
        let saving = self.screen == Screen::SaveShot;
        let menu = if saving { "saveshot" } else { "loadshot" };
        Self::title(ui, &self.tx.menu(menu, 0));
        Self::rules(ui);
        for i in 0..10 {
            let path = self.store.shot(i + 1);
            let shot = Shot::load(&path);
            let label = shot.as_ref().map_or(self.tx.menu(menu, 2), |s| self.tx.rule_name(s.game));
            if !Self::item(ui, 120.0, 227.0 + i as f32 * 25.0, &format!("{}. {label}", i + 1), true, saving || shot.is_some()) {
                continue;
            }
            let Some(p) = &mut self.play else { continue };
            if saving {
                if let Some(s) = &p.last {
                    let made = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| s.save(&path));
                    if let Err(e) = made {
                        eprintln!("could not save the shot: {e}");
                    }
                }
            } else if let Some(s) = shot {
                p.start_replay(s, 1);
            }
            self.stack.pop();
            self.screen = Screen::Table;
            return;
        }
        if Self::back_button(ui, &self.tx) {
            self.back();
        }
    }
}

fn arrow(ui: &mut Ui) {
    crate::play::arrow(ui);
}


#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut a = App::new(Path::new("data"), Store::open(Path::new("/nonexistent/trickshot-test")), 5);
        a.autosave = false;
        a
    }
    fn won(a: &mut App, purpose: Purpose, slot: usize) {
        let me = a.store.me().clone();
        let two = vec![Player::new("Me", false), Player::new("Other", true)];
        a.start(house_setup(&me, FIRST_ROOM, Game::NineBall, 1, two, 3));
        let m = &mut a.play.as_mut().unwrap().m;
        (m.over, m.winner, m.players[slot].frames) = (true, Some(slot), 1);
        a.purpose = purpose;
        a.finished();
    }
    fn draw(a: &mut App) {
        let mut c = Canvas::new(Path::new("data"));
        a.frame(&mut c, &Input::default(), &mut Audio::silent());
    }

    #[test]
    fn beating_the_boss_opens_the_next_room() {
        let mut a = app();
        let next = NEXT_ROOM[FIRST_ROOM];
        assert_eq!(a.store.me().unlocks.card[next], 0);
        a.room = Some(Room::new(Path::new("data"), FIRST_ROOM, "Me", 1));
        won(&mut a, Purpose::Chat { room: FIRST_ROOM, with: 0 }, 0);
        assert_eq!(a.screen, Screen::Reputation);
        draw(&mut a);
        let u = &a.store.me().unlocks;
        assert!(u.card[FIRST_ROOM] >= 2 && u.card[next] == 1 && u.cups[FIRST_ROOM] > 0);
    }

    #[test]
    fn winning_every_round_brings_the_trophy_and_the_final_ends_the_game() {
        for room in [FIRST_ROOM, FINAL] {
            let mut a = app();
            let me = a.store.me().clone();
            a.cup = Some(Cup::new(Path::new("data"), room, Game::NineBall, &me, 9));
            for _ in 0..15 {
                let c = a.cup.as_mut().expect("the cup ended early");
                match c.next().unwrap().iter().position(|&i| i == 0) {
                    None => c.skip(),
                    Some(slot) => {
                        won(&mut a, Purpose::Cup, slot);
                        draw(&mut a);
                    }
                }
            }
            assert_eq!(a.store.me().unlocks.cups[room], 2);
            assert!(matches!((room, a.screen), (FIRST_ROOM, Screen::Trophy(_)) | (FINAL, Screen::Ending(_))), "{:?}", a.screen);
        }
    }
}
