//! Online play: the room, its host, and the game they start in it.
use super::*;
use crate::net::{self, Event, Net, Refusal, Who};
use crate::play::Shared;
use crate::sim::pack::{put_text, Reader};
use std::collections::VecDeque;

const CUE: u8 = 10;
const CHAT: u8 = 11;
const TABLE: u8 = 12;
const ROSTER: u8 = 13;
const START: u8 = 14;
const END: u8 = 15;
/// Speed Ball is a race against the clock for one.
const GAMES: [Game; 6] = [Game::UsPool, Game::EuroPool, Game::NineBall, Game::Snooker, Game::MiniSnooker, Game::Killer];

#[derive(Clone, Debug)]
struct Guest {
    id: Who,
    name: String,
    cue: usize,
}

/// What the host has chosen; everyone sees it.
#[derive(Clone, Debug, PartialEq)]
struct Plan {
    game: usize,
    count: u8,
    helper: bool,
    seats: [Who; 2],
}

pub struct Online {
    net: Net,
    host: bool,
    /// The host's id; 0 until a guest is in.
    owner: Who,
    pub code: String,
    status: String,
    good: bool,
    began: u32,
    all: Vec<Guest>,
    plan: Plan,
    chat: VecDeque<(String, String, u32)>,
    text: String,
    typing: bool,
    game_no: u8,
    playing: bool,
    leaving: bool,
    copied: u32,
    was_mine: bool,
}

/// Start of a match as the host sends it.
struct Start {
    no: u8,
    game: Game,
    best_of: u8,
    cloth: u8,
    cushion: u8,
    flags: Vec<bool>,
    seed: u32,
    seats: Vec<(Who, String, usize)>,
}
impl Start {
    fn write(&self) -> Vec<u8> {
        let mut o = vec![START, self.no, Game::ALL.iter().position(|g| *g == self.game).unwrap() as u8, self.best_of, self.cloth, self.cushion];
        o.extend(self.flags.iter().map(|f| *f as u8));
        o.extend(self.seed.to_le_bytes());
        o.push(self.seats.len() as u8);
        for (id, name, cue) in &self.seats {
            o.extend(id.to_le_bytes());
            o.push(*cue as u8);
            put_text(&mut o, name);
        }
        o
    }
    fn read(r: &mut Reader) -> Option<Self> {
        let (no, game, best_of) = (r.u8()?, Game::ALL[r.below(7)?], r.u8()?);
        (matches!(best_of, 1 | 3 | 5) && GAMES.contains(&game)).then_some(())?;
        let (cloth, cushion) = (r.below(3)? as u8, r.below(3)? as u8);
        let flags = (0..FLAGS).map(|_| r.flag()).collect::<Option<_>>()?;
        let seed = r.u32()?;
        let n = r.below(net::MOST + 1)?;
        (n == 2 || n > 2 && game == Game::Killer).then_some(())?;
        let seats = (0..n).map(|_| Some((r.u64()?, r.below(8)?, r.text(16)?))).map(|s| s.map(|(i, c, n)| (i, n, c))).collect::<Option<_>>()?;
        Some(Start { no, game, best_of, cloth, cushion, flags, seed, seats })
    }
}
/// House rules, the two killer rules, chalk and the guide line.
const FLAGS: usize = 12 + 2 + 2;

impl Online {
    fn new(host: bool, code: String, name: &str, cue: usize, cfg: net::Config, tick: u32) -> Self {
        let net = Net::start(host, &code, name, cfg);
        let me = net.me;
        Online {
            host,
            owner: if host { me } else { 0 },
            code,
            status: if host { "Opening the room..." } else { "Looking for the room..." }.into(),
            good: false,
            began: tick,
            all: vec![Guest { id: me, name: name.into(), cue }],
            plan: Plan { game: 0, count: 0, helper: true, seats: [me, 0] },
            chat: VecDeque::new(),
            text: String::new(),
            typing: false,
            game_no: 0,
            playing: false,
            leaving: false,
            copied: 0,
            was_mine: false,
            net,
        }
    }
    fn name(&self, id: Who) -> String {
        self.all.iter().find(|g| g.id == id).map_or("?".into(), |g| g.name.clone())
    }
    fn say(&mut self, who: String, text: String, tick: u32) {
        self.chat.push_back((who, text, tick));
        while self.chat.len() > 60 {
            self.chat.pop_front();
        }
    }
    /// Host: tells everyone who is here and what is planned.
    fn publish(&mut self) {
        let here = |id: Who| self.all.iter().any(|g| g.id == id);
        if !here(self.plan.seats[0]) {
            self.plan.seats[0] = 0;
        }
        if !here(self.plan.seats[1]) {
            self.plan.seats[1] = 0;
        }
        for k in 0..2 {
            if self.plan.seats[k] == 0 {
                self.plan.seats[k] = self.all.iter().map(|g| g.id).find(|i| *i != self.plan.seats[1 - k]).unwrap_or(0);
            }
        }
        let mut o = vec![ROSTER, self.plan.game as u8, self.plan.count, self.plan.helper as u8];
        o.extend(self.plan.seats.iter().flat_map(|s| s.to_le_bytes()));
        o.push(self.all.len() as u8);
        for g in &self.all {
            o.extend(g.id.to_le_bytes());
            o.push(g.cue as u8);
            put_text(&mut o, &g.name);
        }
        self.net.send(None, o);
    }
    fn roster(&mut self, r: &mut Reader) -> Option<()> {
        let plan = Plan { game: r.below(GAMES.len())?, count: r.below(3)? as u8, helper: r.flag()?, seats: [r.u64()?, r.u64()?] };
        let n = r.below(net::MOST + 1)?;
        self.all = (0..n).map(|_| Some(Guest { id: r.u64()?, cue: r.below(8)?, name: r.text(16)? })).collect::<Option<_>>()?;
        self.plan = plan;
        Some(())
    }
    fn seated(&self) -> Vec<Who> {
        if GAMES[self.plan.game] == Game::Killer {
            self.all.iter().map(|g| g.id).collect()
        } else {
            self.plan.seats.iter().copied().filter(|s| *s != 0).collect()
        }
    }
    fn send_chat(&mut self, tick: u32) {
        let t = std::mem::take(&mut self.text);
        if t.trim().is_empty() {
            return;
        }
        let me = self.net.me;
        let mut o = vec![CHAT];
        o.extend(me.to_le_bytes());
        put_text(&mut o, t.trim());
        self.net.send(None, o);
        let name = self.name(me);
        self.say(name, t.trim().into(), tick);
    }
}

fn tagged(kind: &[u8], from: Who, b: &[u8]) -> Vec<u8> {
    [kind, &from.to_le_bytes(), b].concat()
}

impl App {
    fn open_room(&mut self, host: bool, code: String) {
        let Some(cfg) = self.net.clone() else {
            self.notice = "Online play is switched off in this copy.".into();
            return;
        };
        let me = self.store.me();
        let (name, cue) = (me.name.trim().to_string(), me.options.cue as usize);
        self.notice.clear();
        self.online = Some(Online::new(host, code, &name, cue, cfg, self.tick));
        self.go(Screen::Lobby);
    }

    /// Back to the first online screen, with a word why.
    fn close_room(&mut self, why: &str) {
        let Some(o) = self.online.take() else { return };
        if o.playing {
            self.play = None;
        }
        self.notice = why.into();
        self.stack = vec![Screen::Main];
        self.screen = Screen::Online;
        self.focus = 0;
    }

    fn end_game(&mut self, why: &str) {
        let Some(o) = &mut self.online else { return };
        if !o.playing {
            return;
        }
        o.playing = false;
        o.typing = false;
        if o.host {
            o.net.lock(false);
        }
        if !why.is_empty() {
            o.say(String::new(), why.into(), self.tick);
        }
        self.play = None;
        self.stack = vec![Screen::Main, Screen::Online];
        self.screen = Screen::Lobby;
    }

    fn launch(&mut self, s: Start) {
        let Some(o) = &mut self.online else { return };
        let players = s.seats.iter().map(|(_, name, cue)| Player { cue: *cue, ..Player::new(name, false) }).collect();
        let mut set = table_setup(&self.store.members[self.store.current].options, s.game, players, Mode::Match, s.seed);
        set.rules.switches().into_iter().zip(&s.flags).for_each(|(a, b)| *a = *b);
        set.killer = [s.flags[12], s.flags[13]];
        (set.auto_chalk, set.helper) = (s.flags[14], s.flags[15]);
        (set.best_of, set.cloth, set.cushion) = (s.best_of, s.cloth as usize, s.cushion as usize);
        (o.playing, o.game_no, o.leaving, o.was_mine) = (true, s.no, false, false);
        let mut p = Play::new(set);
        p.shared = Some(Shared::new(o.net.me, o.owner, s.seats.iter().map(|s| s.0).collect()));
        self.play = Some(p);
        self.stack.clear();
        self.screen = Screen::Table;
    }

    /// Host: starts the planned game for everyone.
    fn begin(&mut self) {
        let seed = self.rng.next() as u32 * 40503 + self.tick;
        let my = self.store.me().options.clone();
        let Some(o) = &mut self.online else { return };
        let game = GAMES[o.plan.game];
        let seats: Vec<_> = o.seated().iter().filter_map(|s| o.all.iter().find(|g| g.id == *s)).map(|g| (g.id, g.name.clone(), g.cue)).collect();
        if seats.len() < 2 {
            return;
        }
        let mut rules = if game == Game::EuroPool { my.euro } else { my.us };
        let mut flags: Vec<bool> = rules.switches().iter().map(|b| **b).collect();
        flags.extend([my.killer[0], my.killer[1], my.chalk, o.plan.helper]);
        let s = Start { no: o.game_no.wrapping_add(1), game, best_of: [1, 3, 5][o.plan.count as usize], cloth: my.cloth, cushion: my.cushion, flags, seed, seats };
        o.net.lock(true);
        o.net.send(None, s.write());
        self.launch(s);
    }

    /// Everything that came in since the last frame, and what this table has to say.
    pub(super) fn pump(&mut self) {
        let tick = self.tick;
        for _ in 0..200 {
            let Some(o) = &mut self.online else { return };
            let Some(e) = o.net.poll() else { break };
            match e {
                Event::Listed(n) => {
                    o.good = n > 0;
                    o.status = if n > 0 { "Open. Anyone with the code can join from anywhere." } else { "Opening the room..." }.into();
                }
                Event::Offline => {
                    if o.host {
                        o.status = "No way out to the internet yet. Players in your home network can join.".into();
                    }
                }
                Event::Joined(id, name) => {
                    // Two of the same name would be confusing at the table.
                    let mut n = name.clone();
                    let mut k = 2;
                    while o.all.iter().any(|g| g.name == n) {
                        n = format!("{} {k}", name.chars().take(14).collect::<String>());
                        k += 1;
                    }
                    o.say(String::new(), format!("{n} joined"), tick);
                    o.all.push(Guest { id, name: n, cue: 5 });
                    o.publish();
                    self.jingle = Some("tick");
                }
                Event::Entered(id, name) => {
                    (o.owner, o.good) = (id, true);
                    o.status = format!("In {name}'s room. The host starts the game.");
                    let cue = o.all[0].cue as u8;
                    o.net.send(None, vec![CUE, cue]);
                }
                Event::Left(id) if o.host => {
                    let name = o.name(id);
                    o.all.retain(|g| g.id != id);
                    o.publish();
                    let line = format!("{name} left");
                    let seated = o.playing && self.play.as_ref().and_then(|p| p.shared.as_ref()).is_some_and(|s| s.seats.contains(&id));
                    if seated {
                        let mut b = vec![END, o.game_no];
                        put_text(&mut b, &line);
                        o.net.send(None, b);
                        self.end_game(&line);
                    } else {
                        o.say(String::new(), line, tick);
                    }
                }
                Event::Left(_) => return self.close_room("The connection to the host was lost, or the host closed the room."),
                Event::NotFound => return self.close_room("No answer from that room. Check the code, or let the other player create the room instead."),
                Event::Refused(r) => {
                    return self.close_room(match r {
                        Refusal::Full => "That room is full.",
                        Refusal::Playing => "They are in the middle of a game. Try again when it is over.",
                        Refusal::Version => "The host has a different version of the game.",
                        Refusal::Banned => "The host removed you from the room.",
                    })
                }
                Event::Failed(e) => return self.close_room(&format!("The network is not available: {e}")),
                Event::Live(who, b) => {
                    let mut r = Reader(&b);
                    let (Some(no), Some(from)) = (r.u8(), r.u64()) else { continue };
                    let from = if o.host { who } else { from };
                    if o.host {
                        o.net.live(Some(who), tagged(&[no], from, r.0));
                    }
                    let Some(s) = self.play.as_mut().and_then(|p| p.shared.as_mut()) else { continue };
                    if no == o.game_no && from != s.me {
                        s.watch = Some(r.0.to_vec());
                    }
                }
                Event::Got(who, b) => {
                    if self.told(who, &b).is_none() {
                        eprintln!("ignored a message that makes no sense");
                    }
                }
            }
        }
        let Some(o) = &mut self.online else { return };
        let Some(s) = self.play.as_mut().and_then(|p| p.shared.as_mut()) else { return };
        for m in s.outbox.drain(..) {
            o.net.send(None, tagged(&[TABLE, o.game_no], o.net.me, &m));
        }
        if let Some(m) = s.show.take() {
            o.net.live(None, tagged(&[o.game_no], o.net.me, &m));
        }
    }

    fn told(&mut self, who: Who, b: &[u8]) -> Option<()> {
        let tick = self.tick;
        let o = self.online.as_mut()?;
        let mut r = Reader(b);
        match (r.u8()?, o.host) {
            (CUE, true) => {
                let cue = r.below(8)?;
                o.all.iter_mut().find(|g| g.id == who)?.cue = cue;
                o.publish();
            }
            (CHAT, host) => {
                let from = r.u64()?;
                let text = r.text(120)?;
                let from = if host { who } else { from };
                if host {
                    let mut m = vec![CHAT];
                    m.extend(from.to_le_bytes());
                    put_text(&mut m, &text);
                    o.net.send_except(who, m);
                }
                let name = o.name(from);
                o.say(name, text, tick);
                self.jingle = Some("tick");
            }
            (TABLE, host) => {
                let (no, from) = (r.u8()?, r.u64()?);
                let from = if host { who } else { from };
                if host {
                    o.net.send_except(who, tagged(&[TABLE, no], from, r.0));
                }
                if no == o.game_no && from != o.net.me {
                    if let Some(s) = self.play.as_mut().and_then(|p| p.shared.as_mut()).filter(|s| s.inbox.len() < 500) {
                        s.inbox.push_back((from, r.0.to_vec()));
                    }
                }
            }
            (ROSTER, false) => o.roster(&mut r)?,
            (START, false) => {
                let s = Start::read(&mut r)?;
                self.launch(s);
            }
            (END, false) => {
                let (no, why) = (r.u8()?, r.text(80)?);
                if no == o.game_no {
                    self.end_game(&why);
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// The table said it is done, or its player wants out.
    pub(super) fn online_left(&mut self, l: Leave) {
        let Some(o) = &mut self.online else { return };
        if l == Leave::Done {
            return self.end_game("");
        }
        if o.host {
            let mut b = vec![END, o.game_no];
            put_text(&mut b, "The host ended the game");
            o.net.send(None, b);
            self.end_game("You ended the game");
        } else {
            self.close_room("You left the room.");
        }
    }

    // ---- screens ----

    pub(super) fn online_menu(&mut self, ui: &mut Ui) {
        let all = |_: usize| true;
        let got = Self::list(ui, &self.tx, "online", &|_| None, &all);
        ui.c.text(Font::Medium, Align::Left, 136.0, 302.0, "Room code", VIOLET);
        let was = self.code.clone();
        ui.entry([420.0, 300.0, 170.0, 22.0], &mut self.code, 14, true);
        if self.code != was {
            // Dashes come by themselves; a full code may also be pasted with other marks in it.
            let tidy = net::spaced(&self.code);
            self.code = if self.code.len() < was.len() && tidy.len() == was.len() { net::spaced(&tidy[..tidy.len() - 1]) } else { tidy };
        }
        if ui.button([598.0, 301.0, 52.0, 20.0], "Paste", false, self.net.is_some()) {
            if let Some(s) = crate::clip::paste() {
                self.code = net::spaced(&s);
            }
        }
        let full = self.code.len() == 14;
        if full && !net::valid(&self.code) {
            ui.small(420.0, 328.0, "There is a typing mistake in this code.", argb(0xffff8080));
        }
        let ready = net::valid(&self.code);
        if ui.button([420.0, 350.0, 110.0, 24.0], "Join", ready, ready) || got == Some(3) && ready || ready && ui.key(Key::Enter) {
            let code = self.code.clone();
            self.open_room(false, code);
        }
        let notes = [
            "Players are connected straight to each other, with no server in between.",
            "Everyone in the room can see your internet address, so share the code only with people you trust.",
        ];
        if !self.notice.is_empty() {
            ui.centre(Font::Small, 400.0, 420.0, &self.notice, argb(0xffffd080));
        }
        for (i, n) in notes.iter().enumerate() {
            ui.centre(Font::Small, 400.0, 485.0 + i as f32 * 17.0, n, GREY);
        }
        match got {
            Some(1) => self.back(),
            Some(2) => self.open_room(true, net::new_code()),
            _ => {}
        }
    }

    pub(super) fn lobby(&mut self, ui: &mut Ui) {
        let tick = self.tick;
        let Some(o) = &mut self.online else {
            self.screen = Screen::Online;
            return;
        };
        Self::title(ui, "Room");
        Self::rules(ui);
        // The code.
        ui.c.text(Font::Medium, Align::Left, 120.0, 190.0, "Room code", VIOLET);
        ui.c.glow(Font::Medium, Align::Left, 225.0, 190.0, &o.code, WHITE, VIOLET);
        let label = if o.copied > 0 { "Copied" } else { "Copy" };
        o.copied = o.copied.saturating_sub(1);
        if ui.button([416.0, 189.0, 60.0, 20.0], label, o.copied > 0, true) && self.net.is_some() && crate::clip::copy(&o.code) {
            o.copied = 90;
        }
        let mut status = o.status.clone();
        if o.owner == 0 {
            status += &format!(" {} s", tick.wrapping_sub(o.began) / 60);
        }
        ui.small(120.0, 214.0, &status, if o.good { argb(0xff90e0a0) } else { argb(0xffffd080) });
        if o.leaving {
            ui.panel([240.0, 290.0, 320.0, 110.0]);
            let (q, y) = if o.host { ("Close the room for everyone?", "Close room") } else { ("Leave the room?", "Leave") };
            ui.centre(Font::Medium, 400.0, 312.0, q, WHITE);
            if ui.button([270.0, 356.0, 120.0, 24.0], y, true, true) {
                let why = if o.host { "You closed the room." } else { "You left the room." };
                return self.close_room(why);
            }
            if ui.button([410.0, 356.0, 120.0, 24.0], "Stay", false, true) || ui.key(Key::Esc) {
                o.leaving = false;
            }
            return;
        }
        if Self::back_button(ui, &self.tx) || ui.key(Key::Esc) {
            if o.owner == 0 {
                return self.close_room("");
            }
            o.leaving = true;
        }
        if o.owner == 0 {
            ui.centre(Font::Medium, 400.0, 330.0, &".".repeat(1 + (tick / 20 % 5) as usize), WHITE);
            ui.centre(Font::Small, 400.0, 360.0, "This can take up to a minute the first time.", GREY);
            return;
        }
        // Who is here.
        ui.panel([110.0, 234.0, 280.0, 170.0]);
        let seated = o.seated();
        let killer = GAMES[o.plan.game] == Game::Killer;
        let (mut kick, mut changed) = (None, false);
        ui.small(122.0, 241.0, &format!("Players {}/{}", o.all.len(), net::MOST), GREY);
        for (i, g) in o.all.iter().enumerate() {
            let y = 258.0 + i as f32 * 17.5;
            let plays = seated.contains(&g.id);
            let hot = o.host && !killer && ui.over([118.0, y - 2.0, 170.0, 16.0]);
            let col = if hot { WHITE } else if plays { argb(0xffc8b8ff) } else { GREY };
            ui.c.disc([127.0, y + 6.0], 4.0, Blend::Over, if plays { VIOLET } else { argb(0xff404048) }, if plays { VIOLET } else { argb(0xff303038) });
            let you = if g.id == o.net.me { " (you)" } else { "" };
            ui.small(138.0, y, &format!("{}{you}", g.name), col);
            if g.id == o.owner {
                ui.small(300.0, y, "host", argb(0xffffd040));
            } else if o.host && ui.button([330.0, y - 1.0, 48.0, 15.0], "Remove", false, true) {
                kick = Some(g.id);
            }
            if hot && ui.clicked([118.0, y - 2.0, 170.0, 16.0]) && !plays {
                // The newly picked player takes the second place; the second moves up.
                o.plan.seats = [o.plan.seats[1], g.id];
                changed = true;
            }
        }
        // What is played.
        ui.panel([402.0, 234.0, 290.0, 170.0]);
        let frames = ["1 frame", "Best of 3", "Best of 5"];
        let rows = [
            ("Game", self.tx.rule_name(GAMES[o.plan.game])),
            ("Frames", if killer { "1 frame".into() } else { frames[o.plan.count as usize].into() }),
            ("Guide line", self.tx.game("OPTION OFF/ON", o.plan.helper as usize)),
            ("Players", if killer { "Everyone".into() } else { seated.iter().map(|s| o.name(*s)).collect::<Vec<_>>().join(" - ") }),
        ];
        for (i, (l, v)) in rows.iter().enumerate() {
            let y = 246.0 + i as f32 * 25.0;
            if o.host && i < 3 {
                if Self::item(ui, 414.0, y, l, false, true) {
                    match i {
                        0 => o.plan.game = (o.plan.game + 1) % GAMES.len(),
                        1 => o.plan.count = (o.plan.count + 1) % 3,
                        _ => o.plan.helper = !o.plan.helper,
                    }
                    changed = true;
                }
            } else {
                ui.c.text(Font::Medium, Align::Left, 430.0, y, l, GREY);
            }
            ui.small(538.0, y + 5.0, v, WHITE);
        }
        let mut start = false;
        if o.host {
            let ready = seated.len() >= 2;
            start = ui.button([414.0, 366.0, 266.0, 28.0], if ready { "Start game" } else { "Waiting for another player" }, ready, ready);
        } else {
            ui.centre(Font::Small, 547.0, 374.0, &format!("Waiting for {} to start", o.name(o.owner)), argb(0xffc0b0ff));
        }
        // Talk.
        ui.panel([110.0, 412.0, 582.0, 116.0]);
        for (i, (who, t, _)) in o.chat.iter().rev().take(5).enumerate() {
            let y = 486.0 - i as f32 * 16.0;
            if who.is_empty() {
                ui.small(122.0, y, t, GREY);
            } else {
                ui.small(122.0, y, &format!("{who}: {t}"), WHITE);
            }
        }
        ui.entry([118.0, 503.0, 500.0, 20.0], &mut o.text, 70, true);
        if ui.button([624.0, 503.0, 60.0, 20.0], "Send", false, !o.text.trim().is_empty()) || ui.key(Key::Enter) {
            o.send_chat(tick);
        }
        if let Some(id) = kick {
            // `Left` follows and tidies up.
            o.net.kick(id);
        }
        if changed {
            o.publish();
        }
        if start {
            self.begin();
        }
    }

    /// Talk at the table: recent lines over the picture, T to write.
    pub(super) fn table_talk(&mut self, ui: &mut Ui) {
        let tick = self.tick;
        let Some(o) = self.online.as_mut().filter(|o| o.playing) else { return };
        let left = crate::scene::place(ui.c.w)[0];
        ui.c.view(left + 240.0, 940.0, 1.5);
        if o.typing {
            ui.entry([0.0, 60.0, 600.0, 22.0], &mut o.text, 70, true);
            if ui.key(Key::Enter) {
                o.send_chat(tick);
                o.typing = false;
            } else if ui.key(Key::Esc) {
                o.typing = false;
            }
        }
        for (i, (who, t, at)) in o.chat.iter().rev().take(4).enumerate() {
            let age = tick.wrapping_sub(*at);
            if age > 600 && !o.typing {
                break;
            }
            let s = if who.is_empty() { t.clone() } else { format!("{who}: {t}") };
            let a = if o.typing { 1.0 } else { ((600 - age) as f32 / 60.0).min(1.0) };
            let (y, w) = (42.0 - i as f32 * 17.0, ui.c.width(Font::Small, &s));
            ui.c.rect([-6.0, y - 2.0, w + 12.0, 16.0], [0.0, 0.0, 0.0, 0.55 * a]);
            ui.small(0.0, y, &s, fade(WHITE, a));
        }
        ui.c.whole();
    }

    pub(super) fn talking(&mut self, input: &Input) -> bool {
        let Some(o) = self.online.as_mut().filter(|o| o.playing && self.screen == Screen::Table) else { return false };
        if !o.typing && input.typed.eq_ignore_ascii_case("t") {
            o.typing = true;
            o.text.clear();
            return true;
        }
        o.typing
    }

    /// A sound when it becomes this player's turn.
    pub(super) fn my_turn(&mut self) {
        let (Some(o), Some(p)) = (&mut self.online, &self.play) else { return };
        let mine = p.resting() && p.mine();
        if mine && !o.was_mine {
            self.jingle = Some("chalkcue");
        }
        if p.resting() {
            o.was_mine = mine;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Config;
    use std::time::{Duration, Instant};

    fn app(name: &str, cfg: &Config) -> App {
        let mut a = App::new(Path::new("data"), Store::open(Path::new("/nonexistent/trickshot-test")), 5);
        a.store.me().name = name.into();
        (a.autosave, a.net) = (false, Some(cfg.clone()));
        a
    }
    /// Runs both until `done`; pictures are drawn but not shown.
    fn run(all: &mut [&mut App], c: &mut Canvas, what: &str, mut done: impl FnMut(&mut [&mut App]) -> bool) {
        let start = Instant::now();
        while !done(all) {
            assert!(start.elapsed() < Duration::from_secs(25), "never happened: {what}");
            for a in all.iter_mut() {
                a.frame(c, &Input::default(), &mut Audio::silent());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_room_from_opening_to_the_end_of_a_game() {
        let hub = crate::net::dht::Hub::serve("127.0.0.1:0", Vec::new()).unwrap();
        let cfg = Config { entry: vec![hub.to_string()], lan: false, router: false, memory: None };
        let mut c = Canvas::new(Path::new("data"));
        let (mut a, mut b, mut w) = (app("Ana", &cfg), app("Ana", &cfg), app("Ceca", &cfg));
        a.open_room(true, net::new_code());
        let code = a.online.as_ref().unwrap().code.clone();
        b.open_room(false, code.clone());
        run(&mut [&mut a, &mut b], &mut c, "both in the room", |x| x.iter().all(|a| a.online.as_ref().unwrap().all.len() == 2));
        w.open_room(false, code);
        run(&mut [&mut a, &mut b, &mut w], &mut c, "all three in the room", |x| x.iter().all(|a| a.online.as_ref().unwrap().all.len() == 3));
        assert_eq!(b.online.as_ref().unwrap().all[1].name, "Ana 2");
        b.online.as_mut().unwrap().text = "Hi # there".into();
        b.online.as_mut().unwrap().send_chat(1);
        run(&mut [&mut a, &mut b, &mut w], &mut c, "talk reaches everyone", |x| x.iter().all(|a| a.online.as_ref().unwrap().chat.iter().any(|l| l.1.starts_with("Hi"))));
        // Set TRICKSHOT_SHOTS to a folder to look at the room; needs a graphics card.
        let shots = std::env::var_os("TRICKSHOT_SHOTS").map(std::path::PathBuf::from);
        let shoot = |a: &mut App, n: &str| {
            if let Some(d) = &shots {
                let (mut g, mut c) = (crate::gfx::Gpu::headless(Path::new("data")), Canvas::new(Path::new("data")));
                (0..30).for_each(|_| a.frame(&mut c, &Input::default(), &mut Audio::silent()));
                g.render(&c);
                g.save(&d.join(n));
            }
        };
        w.store.me().options.view = 1;
        shoot(&mut a, "host.png");
        shoot(&mut w, "guest.png");
        a.begin();
        run(&mut [&mut a, &mut b, &mut w], &mut c, "all at the table", |x| x.iter().all(|a| a.screen == Screen::Table));
        shoot(&mut a, "table.png");
        shoot(&mut w, "watch.png");
        // One player gives up, everyone returns to the room.
        let turn = a.play.as_ref().unwrap().m.turn;
        let who = if turn == 0 { &mut a } else { &mut b };
        let l = who.play.as_mut().unwrap().give_up().unwrap();
        who.pump();
        who.online_left(l);
        let mut all = [&mut a, &mut b, &mut w];
        run(&mut all, &mut c, "back in the room", |x| x.iter().all(|a| a.screen == Screen::Lobby));
        // Again; now a player leaves in the middle.
        a.begin();
        run(&mut [&mut a, &mut b, &mut w], &mut c, "second game", |x| x.iter().all(|a| a.screen == Screen::Table));
        b.online_left(Leave::Out);
        assert_eq!(b.screen, Screen::Online);
        run(&mut [&mut a, &mut b, &mut w], &mut c, "the rest are back", |x| x[0].screen == Screen::Lobby && x[2].screen == Screen::Lobby);
        a.close_room("");
        run(&mut [&mut a, &mut b, &mut w], &mut c, "room closed", |x| x[2].screen == Screen::Online);
    }

    #[test]
    fn a_broken_start_is_refused() {
        let s = Start { no: 1, game: Game::NineBall, best_of: 3, cloth: 1, cushion: 1, flags: vec![true; FLAGS], seed: 7, seats: vec![(1, "A".into(), 0), (2, "B".into(), 7)] };
        let b = s.write();
        assert!(Start::read(&mut Reader(&b[1..])).is_some());
        for n in 1..b.len() {
            assert!(Start::read(&mut Reader(&b[1..n])).is_none());
        }
        for (i, v) in [(2, 9), (2, 6), (3, 2), (4, 3), (6, 2), (26, 3), (26, 1), (35, 8)] {
            let mut bad = b.clone();
            bad[i] = v;
            let _ = Start::read(&mut Reader(&bad[1..]));
        }
    }
}
