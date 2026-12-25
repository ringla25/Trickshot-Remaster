//! One session at the table: aiming, strokes, referee, computer players, replays.
use crate::gfx::*;
use crate::scene::{self, *};
use crate::sim::ai::{Hope, Plan};
use crate::sim::pack::{put_cue, read_cue, Reader};
use crate::sim::physics::{Ball as Body, Event, World};
use crate::sim::rules::*;
use crate::sim::shot::*;
use crate::sim::table::Kind as Bed;
use crate::sim::trig::{angle, cos, diff, len, sin};
use crate::texts::{fill, Texts};
use crate::ui::*;
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Match,
    Practice,
    Slam,
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub mode: Mode,
    pub game: Game,
    pub players: Vec<Player>,
    /// Chat room whose slang each player uses.
    pub rooms: Vec<Option<usize>>,
    pub rules: EightBall,
    pub killer: [bool; 2],
    pub look: Look,
    /// Best of 1, 3 or 5.
    pub best_of: u8,
    /// 0 natural, 1 instant, 2 catapult, 3 virtual.
    pub control: u8,
    pub auto_chalk: bool,
    pub cloth: usize,
    pub cushion: usize,
    pub disco: bool,
    pub smoke: bool,
    /// Shows where the object ball will go.
    pub helper: bool,
    /// Fading tracks behind fast balls; chalk and cloth dust.
    pub trails: bool,
    pub dust: bool,
    /// Frames of a computer's turn played for each one shown.
    pub hurry: u8,
    pub seed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leave {
    /// To the main menu; the game can be picked up again.
    Pause,
    /// The series is over; the match holds the score.
    Done,
    SaveShot,
    LoadShot,
    /// Leaves an online game.
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Aim,
    Think { t: u32, plan: Option<Plan> },
    /// Cue swinging: `lead` frames of practice strokes, then the hit.
    Stroke { t: u32, lead: u32 },
    /// Mouse holds the cue: how far back, and whether it has been drawn.
    Pull { back: f32, drawn: bool },
    Roll,
    Settle(u32),
}

/// Everything needed to play a shot again.
#[derive(Clone, Debug)]
pub struct Shot {
    pub game: Game,
    pub kinds: Vec<Kind>,
    pub world: World,
    pub cue: Cue,
    pub forgiving: bool,
}

struct Replay {
    shot: Shot,
    world: World,
    slow: u32,
    n: u32,
    before: Vec<[f32; 2]>,
    lead: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Close,
    Restart,
    PlayAgain,
    Group(Kind),
    NextFrame,
    Finish,
    Concede,
    /// Out of an online game.
    Leave,
}
/// A grain of dust, in the original's screen units.
struct Speck {
    at: [f32; 2],
    v: [f32; 2],
    t: f32,
    life: f32,
    col: Color,
}
/// Rail units to where a control sits in the original's layout: offset and size.
const BAR: [(usize, [f32; 3]); 2] = [(SPIN, [4.5, -78.0, 0.7]), (POWER, [417.0, -211.0, 1.0])];
const DRAWER: [(usize, [f32; 3]); 3] = [(PLAYERS, [277.0, 82.0, 1.0]), (BUTT, [345.0, -35.0, 1.0]), (BANK, [507.0, -331.0, 1.6])];
const PLAYERS: usize = 0;
const SPIN: usize = 1;
const BUTT: usize = 2;
const POWER: usize = 3;
const BANK: usize = 4;

struct Dialog {
    /// Only on this screen: the game's own state does not wait for it.
    own: bool,
    title: String,
    lines: Vec<String>,
    buttons: Vec<(String, Act)>,
    t: u32,
}

struct Sinking {
    ball: usize,
    from: [f32; 2],
    to: [f32; 2],
    t: u32,
}

/// The table shared with other computers. The player whose turn it is decides; everyone else gets the
/// state of the table and the stroke, and works out the same shot.
pub struct Shared {
    pub me: u64,
    /// Who sits in each player's place.
    pub seats: Vec<u64>,
    /// The room's owner, who also starts the next frame.
    pub host: u64,
    pub inbox: VecDeque<(u64, Vec<u8>)>,
    pub outbox: Vec<Vec<u8>>,
    /// Where the other player's cue is right now.
    pub watch: Option<Vec<u8>>,
    pub show: Option<Vec<u8>>,
    /// Shots so far, to tell old cue positions from new ones.
    shots: u16,
    /// This shot was someone else's; their result comes next.
    awaiting: bool,
    sent: u32,
    /// Times this computer's table differed and was corrected.
    pub repairs: u32,
}
impl Shared {
    pub fn new(me: u64, host: u64, seats: Vec<u64>) -> Self {
        Shared { me, seats, host, inbox: VecDeque::new(), outbox: Vec::new(), watch: None, show: None, shots: 0, awaiting: false, sent: 0, repairs: 0 }
    }
}
const SHOT: u8 = 1;
const RESULT: u8 = 2;
const ACT: u8 = 3;
/// Strike in the same frame, without a swing.
const NOW: u8 = 255;

pub struct Play {
    pub set: Setup,
    pub shared: Option<Shared>,
    pub m: Match,
    table: Table,
    pub cue: Cue,
    state: State,
    /// The cue ball may still be moved by hand.
    placing: bool,
    dragging: Option<usize>,
    chalk: u8,
    tick: u32,
    idle: u32,
    nudge: i32,
    sinking: Vec<Sinking>,
    pub last: Option<Shot>,
    replay: Option<Replay>,
    dialog: Option<Dialog>,
    say: Option<(usize, String, u32)>,
    frame_no: usize,
    hint: String,
    pub best_break: Vec<u8>,
    /// The other player's stroke came in this very frame.
    fresh: bool,
    /// The original layout's drawer of controls is pulled down.
    drawer: bool,
    tracks: VecDeque<Vec<Option<[f32; 2]>>>,
    dust: Vec<Speck>,
    /// How far back the other player holds the cue.
    far_back: f32,
}

const PULL: f32 = 110.0;
/// Frames a computer player takes to line up.
const GLIDE: f32 = 58.0;
/// Gap between tip and ball at rest.
const REST: f32 = 6.0;
const RAIL: f32 = 1.5;

fn heading_to(from: &Body, to: [f32; 2]) -> u16 {
    angle(to[0] - from.x, to[1] - from.y)
}

impl Play {
    pub fn new(set: Setup) -> Self {
        let mut m = Match::new(set.game, set.players.clone(), set.rules, set.seed);
        m.killer = set.killer;
        (m.world.cloth, m.world.cushion) = (set.cloth, set.cushion);
        let n = m.players.len();
        let mut p = Play {
            table: Table::new(m.world.table.kind),
            m,
            cue: Cue::default(),
            state: State::Aim,
            placing: true,
            dragging: None,
            chalk: 3,
            tick: 0,
            idle: 0,
            nudge: 0,
            sinking: Vec::new(),
            last: None,
            replay: None,
            dialog: None,
            say: None,
            frame_no: 0,
            hint: String::new(),
            best_break: vec![0; n],
            shared: None,
            fresh: false,
            drawer: false,
            tracks: VecDeque::new(),
            dust: Vec::new(),
            far_back: REST,
            set,
        };
        if p.set.mode == Mode::Match {
            p.m.turn = p.m.rng.next() as usize % n;
        }
        p.begin_turn();
        p
    }

    fn human(&self) -> bool {
        self.set.mode != Mode::Match || !self.m.me().computer
    }
    /// The player at the table sits at this computer.
    pub fn mine(&self) -> bool {
        self.human() && self.shared.as_ref().is_none_or(|s| s.seats.get(self.m.turn) == Some(&s.me) && !s.awaiting)
    }
    /// Who answers the message on the table: the next player, or the host between frames.
    fn decider(&self) -> Option<u64> {
        let s = self.shared.as_ref()?;
        if self.m.over { Some(s.host) } else { s.seats.get(self.m.turn).copied() }
    }
    fn all_computers(&self) -> bool {
        self.m.players.iter().all(|p| p.computer)
    }
    /// The pointer should be captured: the mouse is the cue.
    pub fn captures_mouse(&self) -> bool {
        matches!(self.state, State::Pull { .. })
    }
    pub fn needs_to_win(&self) -> u8 {
        self.set.best_of / 2 + 1
    }
    pub fn series_winner(&self) -> Option<usize> {
        (0..self.m.players.len()).find(|&i| self.m.players[i].frames >= self.needs_to_win())
    }
    pub fn resting(&self) -> bool {
        matches!(self.state, State::Aim)
    }

    fn open(&mut self, title: String, lines: Vec<String>, buttons: Vec<(String, Act)>) {
        self.dialog = Some(Dialog { own: false, title, lines, buttons, t: 0 });
    }

    fn begin_turn(&mut self) {
        (self.idle, self.nudge) = (0, 0);
        self.cue.want = [0.0; 2];
        self.cue.elevation = 0x4000;
        self.cue.kind = self.m.me().cue;
        self.placing = false;
        self.state = State::Aim;
        if self.set.mode == Mode::Slam {
            return;
        }
        let human = self.human();
        if self.m.placement == Placement::Pending || !self.m.world.balls[0].on_table {
            self.m.placement = Placement::None;
            if human {
                if !self.m.world.balls[0].on_table || self.m.game.is_snooker() {
                    self.m.cue_to_d(true);
                }
                self.placing = true;
            } else if self.m.is_break || self.m.game.is_snooker() {
                self.m.cue_to_d(!self.m.game.is_snooker());
            } else if !self.m.world.balls[0].on_table {
                for _ in 0..200 {
                    self.m.cue_anywhere();
                    let b = &self.m.world.balls[0];
                    if self.m.may_place(b.x, b.y) {
                        break;
                    }
                }
            }
        }
        if !human {
            if self.m.game.is_8ball() && self.m.me().target == ANY {
                let k = if self.m.rng.next() & 1 == 0 { GROUP_A } else { GROUP_B };
                let t = self.m.turn;
                self.m.assign(t, k);
            }
            let level = self.m.me().skill;
            let plan = self.m.plan(level, self.m.world.cloth);
            self.state = State::Think { t: 0, plan };
        }
    }

    /// First ball on the cue ball's path, with the cue ball's place at contact.
    fn first_contact(&self) -> (Vec<[f32; 2]>, Option<(usize, [f32; 2])>) {
        let w = &self.m.world;
        let (d, t) = (w.table.ball, &w.table);
        let edge = [t.half_w - t.radius(), t.half_h - t.radius()];
        let mut out: Vec<[f32; 2]> = Vec::new();
        let mut path = self.cue.preview(w);
        // At low power the path ends early; look on in a straight line.
        if let Some(&p) = path.last() {
            let from = path[path.len() - 2];
            let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
            let l = len(dx, dy).max(1e-6);
            path.extend((1..70).map(|k| [p[0] + dx / l * k as f32 * 0.5, p[1] + dy / l * k as f32 * 0.5]));
        }
        for p in path {
            if let Some(&q) = out.last() {
                let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
                let l2 = dx * dx + dy * dy;
                if l2 < 1e-9 {
                    continue;
                }
                let mut best: Option<(usize, f32)> = None;
                for (i, b) in w.balls.iter().enumerate().skip(1).filter(|(_, b)| b.on_table) {
                    let (ex, ey) = (q[0] - b.x, q[1] - b.y);
                    let (bb, cc) = (ex * dx + ey * dy, ex * ex + ey * ey - d * d);
                    let disc = bb * bb - l2 * cc;
                    if disc > 0.0 && bb < 0.0 {
                        let s = ((-bb - disc.sqrt()) / l2).max(0.0);
                        if s <= 1.0 && best.is_none_or(|b| s < b.1) {
                            best = Some((i, s));
                        }
                    }
                }
                if let Some((i, s)) = best {
                    let g = [q[0] + dx * s, q[1] + dy * s];
                    out.push(g);
                    return (out, Some((i, g)));
                }
                if p[0].abs() > edge[0] || p[1].abs() > edge[1] {
                    out.push([p[0].clamp(-edge[0], edge[0]), p[1].clamp(-edge[1], edge[1])]);
                    return (out, None);
                }
            }
            out.push(p);
        }
        (out, None)
    }

    fn strike(&mut self, ui: &mut Ui) {
        if self.human() && self.m.game.is_snooker() && self.m.me().target == ANY && !self.m.me().free_ball {
            // The nominated colour is the one the player aims at.
            if let (_, Some((i, _))) = self.first_contact() {
                if self.m.kinds[i] != RED {
                    let t = self.m.turn;
                    self.m.players[t].target = self.m.kinds[i];
                }
            }
        }
        let forgiving = self.set.auto_chalk || self.chalk > 0 || !self.human();
        self.chalk = self.chalk.saturating_sub(1);
        self.m.world.plain_cushions = !self.human();
        if self.human() {
            self.m.world.contact_override = None;
        }
        self.m.world.events.clear();
        self.last = Some(Shot {
            game: self.m.game,
            kinds: self.m.kinds.clone(),
            world: self.m.world.clone(),
            cue: self.cue,
            forgiving,
        });
        let slip = self.cue.strike(&mut self.m.world, forgiving);
        ui.sound(if slip { "miscue" } else { "strikeball" }, 0.35 + 0.65 * (self.cue.power / MAX_POWER).sqrt());
        self.placing = false;
        self.state = State::Roll;
        self.tracks.clear();
        let b = &self.m.world.balls[0];
        let (at, h) = (px(b.x, b.y), self.cue.heading);
        let back = [-crate::sim::trig::sin(h), -crate::sim::trig::cos(h)];
        let force = (self.cue.power / MAX_POWER).sqrt();
        self.puff([at[0] + back[0] * 12.0, at[1] + back[1] * 12.0], back, (6.0 + 22.0 * force) as usize, 0.6 + 2.6 * force, argb(0xff9cc4ff));
    }

    /// Starts the player's own stroke.
    fn swing(&mut self, lead: u8) {
        self.commit(lead);
        self.state = State::Stroke { t: 0, lead: lead as u32 };
    }

    /// Tells the other computers about the stroke. This one takes the packed state too, so all start alike.
    fn commit(&mut self, lead: u8) {
        let Some(s) = &mut self.shared else { return };
        for _ in 0..90 {
            self.cue.settle(&self.m.world);
        }
        let state = self.m.pack();
        self.m.unpack(&mut Reader(&state));
        s.shots = s.shots.wrapping_add(1);
        let mut o = vec![SHOT, lead, self.chalk];
        put_cue(&mut o, &self.cue);
        o.extend(state);
        s.outbox.push(o);
    }

    /// Takes the next step of the other computers, once this one has caught up. True if it did.
    fn receive(&mut self, ui: &mut Ui, tx: &Texts) -> Option<Leave> {
        if !matches!(self.state, State::Aim) || !self.sinking.is_empty() || self.dialog.as_ref().is_some_and(|d| d.own) {
            return None;
        }
        let (from, b) = self.shared.as_mut()?.inbox.pop_front()?;
        let mut r = Reader(&b);
        let mine = self.shared.as_ref()?.me == from;
        match r.u8()? {
            SHOT if !self.m.over && !mine && self.shared.as_ref()?.seats.get(self.m.turn) == Some(&from) => {
                let (lead, chalk) = (r.u8()?, r.below(4)?);
                let cue = read_cue(&mut r)?;
                self.m.unpack(&mut r)?;
                (self.cue, self.chalk, self.dialog, self.dragging) = (cue, chalk as u8, None, None);
                let s = self.shared.as_mut()?;
                (s.shots, s.awaiting, s.watch) = (s.shots.wrapping_add(1), true, None);
                if lead == NOW {
                    self.strike(ui);
                    // The frame that struck also settles the cue; the rest of this frame does that here.
                } else {
                    self.state = State::Stroke { t: 0, lead: lead as u32 };
                }
                self.fresh = true;
            }
            RESULT if self.shared.as_ref()?.awaiting => {
                self.shared.as_mut()?.awaiting = false;
                if self.m.pack() != r.0 {
                    self.shared.as_mut()?.repairs += 1;
                    self.m.unpack(&mut r)?;
                    self.dialog = None;
                    if self.m.over {
                        self.game_over(tx, None, ui);
                    } else {
                        let placing = self.placing;
                        self.begin_turn();
                        self.placing |= placing;
                    }
                }
            }
            ACT if self.decider() == Some(from) || self.m.over => {
                let a = match (r.u8()?, r.u8()?) {
                    (0, _) => Act::Close,
                    (1, _) => Act::Restart,
                    (2, _) => Act::PlayAgain,
                    (3, k @ (GROUP_A | GROUP_B)) => Act::Group(k),
                    (4, _) => Act::NextFrame,
                    (5, _) => Act::Finish,
                    (6, _) => Act::Concede,
                    _ => return None,
                };
                return self.act(a);
            }
            _ => {}
        }
        None
    }

    /// The player's answer to a message, passed on when the others have to follow it.
    fn choose(&mut self, a: Act) -> Option<Leave> {
        let own = self.dialog.as_ref().is_some_and(|d| d.own) && a != Act::Concede;
        if let Some(s) = self.shared.as_mut().filter(|_| !own) {
            let (k, v) = match a {
                Act::Close => (0, 0),
                Act::Restart => (1, 0),
                Act::PlayAgain => (2, 0),
                Act::Group(g) => (3, g),
                Act::NextFrame => (4, 0),
                Act::Finish => (5, 0),
                Act::Concede => (6, 0),
                Act::Leave => (0, 0),
            };
            s.outbox.push(vec![ACT, k, v]);
        }
        self.act(a)
    }

    /// Sends this player's cue about 20 times a second, or eases toward the other player's.
    fn mirror(&mut self) {
        let mine = self.mine();
        let back = self.cue_back().unwrap_or(REST);
        let Some(s) = &mut self.shared else { return };
        let ball = [self.m.world.balls[0].x, self.m.world.balls[0].y];
        s.sent += 1;
        if mine {
            if s.sent % 3 == 0 && matches!(self.state, State::Aim | State::Pull { .. }) {
                let mut o = s.shots.to_le_bytes().to_vec();
                o.extend(back.to_le_bytes());
                o.extend(ball.map(f32::to_le_bytes).concat());
                put_cue(&mut o, &self.cue);
                s.show = Some(o);
            }
            return;
        }
        if !matches!(self.state, State::Aim) || s.awaiting {
            return;
        }
        let Some(b) = &s.watch else { return };
        let mut r = Reader(b);
        let mut read = || Some((r.u16()?, r.f32(200.0)?, r.f32(20.0)?, r.f32(20.0)?, read_cue(&mut r)?));
        let Some((shots, back, x, y, cue)) = read() else { return };
        if shots != s.shots {
            return;
        }
        self.cue.heading = self.cue.heading.wrapping_add((diff(self.cue.heading, cue.heading) as f32 * 0.3).round() as i32 as u16);
        self.cue.elevation = cue.elevation;
        self.cue.kind = cue.kind;
        self.cue.want = cue.want;
        self.cue.power += (cue.power - self.cue.power) * 0.3;
        self.far_back += (back - self.far_back) * 0.3;
        let b = &mut self.m.world.balls[0];
        (b.x, b.y) = (b.x + (x - b.x) * 0.4, b.y + (y - b.y) * 0.4);
    }

    fn hear(events: &[Event], snooker: bool, ui: &mut Ui) {
        for e in events {
            match *e {
                Event::Click { speed, .. } => ui.sound("ball2ball", (speed * 9.0).sqrt().clamp(0.05, 1.0)),
                Event::Cushion { speed, .. } => ui.sound("cush", (speed * 5.0).sqrt().clamp(0.04, 0.9)),
                Event::Pocket { speed, .. } => ui.sound(
                    match (snooker, speed > 0.12) {
                        (true, true) => "snookwhack",
                        (true, false) => "snookpot",
                        (false, true) => "poolwhack",
                        (false, false) => "poolpot",
                    },
                    0.9,
                ),
            }
        }
    }

    fn roll(&mut self, ui: &mut Ui) {
        let before: Vec<[f32; 2]> = self.m.world.balls.iter().map(|b| [b.x, b.y]).collect();
        self.m.world.frame();
        let events = std::mem::take(&mut self.m.world.events);
        for e in &events {
            if let Event::Pocket { ball, pocket, .. } = *e {
                let to = self.m.world.table.pockets[pocket as usize];
                self.sinking.push(Sinking { ball: ball as usize, from: before[ball as usize], to, t: 0 });
            }
        }
        Self::hear(&events, self.m.game.is_snooker(), ui);
        for e in &events {
            if let Event::Pocket { pocket, .. } = *e {
                let p = self.m.world.table.pockets[pocket as usize];
                let l = len(p[0], p[1]).max(0.1);
                self.puff(px(p[0], p[1]), [-p[0] / l, -p[1] / l], 10, 1.4, argb(0xffd8d0c0));
            }
        }
        if !self.m.world.moving && self.sinking.is_empty() {
            self.state = State::Settle(0);
        }
    }

    fn settled(&mut self, tx: &Texts, ui: &mut Ui) {
        self.m.world.contact_override = None;
        if self.set.mode != Mode::Match {
            if !self.m.world.balls[0].on_table {
                self.m.cue_to_d(true);
            }
            self.m.end_shot();
            self.state = State::Aim;
            self.placing = true;
            return;
        }
        let who = self.m.turn;
        let potted = self.m.potted_count();
        let was_break = self.m.is_break;
        let call = self.m.judge();
        self.m.respot_colours();
        self.m.end_shot();
        for (b, p) in self.best_break.iter_mut().zip(&self.m.players) {
            *b = (*b).max(p.run).max(p.best_run);
        }
        let names: Vec<String> = self.m.players.iter().map(|p| p.name.clone()).collect();
        let name = |i: usize| names[i].clone();
        let go = tx.but("badbreak", 0);
        match call {
            Call::Play => self.chatter(tx, who, if potted > 0 { 0 } else { 2 }, 5),
            Call::Foul(f) => {
                ui.sound("tick", 0.8);
                let mut lines = vec![format!("{} {}", name(who), tx.game("FOUL", f as usize))];
                let next = self.m.turn;
                let mut buttons = vec![(go, Act::Close)];
                if self.m.game.is_snooker() {
                    let mut s = fill(&tx.info("FOUL", 2), &[&name(next), &self.m.foul_value.to_string()]);
                    if self.m.players[next].free_ball {
                        s += &tx.info("FOUL", 3);
                    }
                    lines.push(s);
                    if !self.m.players[next].computer {
                        lines.push(fill(&tx.info("FOUL", 4), &[&name(next), &name(who)]));
                        buttons.push((tx.but("snookerfoul", 1), Act::PlayAgain));
                    }
                } else {
                    let p = &self.m.players[next];
                    if p.ball_in_hand {
                        lines.push(format!("{}: {}", p.name, tx.misc("TABLE", 1)));
                    } else if p.free_shot {
                        lines.push(format!("{}: {}", p.name, tx.misc("TABLE", 2)));
                    }
                    if f == Foul::WeakBreak && was_break && !p.computer {
                        lines.push(fill(&tx.info("FOUL", 0), &[&name(next)]));
                        buttons.push((tx.but("badbreak", 1), Act::Restart));
                    }
                }
                self.open(tx.info("FOUL", 1), lines, buttons);
                self.chatter(tx, who, 2, 2);
            }
            Call::Restart => {
                let lines = vec![tx.info("RERACKBALLS", 1)];
                self.open(tx.info("RERACKBALLS", 0), lines, vec![(go, Act::Restart)]);
            }
            Call::BlackAgain => {
                let l = [1, 2].map(|i| tx.info("SNOOKERDRAW", i));
                let coin = fill(&tx.info("SNOOKERDRAW", 3), &[&name(self.m.turn)]);
                self.open(tx.info("SNOOKERDRAW", 0), vec![l[0].clone(), l[1].clone(), coin], vec![(go, Act::Close)]);
            }
            Call::Out(i) => {
                let lines = vec![fill(&tx.info("KILLEROUT", 1), &[&name(i as usize)])];
                self.open(tx.info("KILLEROUT", 0), lines, vec![(go, Act::Close)]);
            }
            Call::Won(why) => self.game_over(tx, why, ui),
        }
        if !self.m.over {
            if self.dialog.is_none() && self.m.game.is_8ball() && self.m.me().target == ANY && self.human() {
                let sets = tx.set_names(&self.set.look, self.m.game);
                let buttons = vec![(sets[1].clone(), Act::Group(GROUP_A)), (sets[2].clone(), Act::Group(GROUP_B))];
                self.open(tx.misc("PANEL", 2), vec![name(self.m.turn)], buttons);
            }
            self.begin_turn();
        }
    }

    fn game_over(&mut self, tx: &Texts, why: Option<Foul>, ui: &mut Ui) {
        self.state = State::Aim;
        let w = self.m.winner.unwrap_or(0);
        let mut lines = Vec::new();
        if let (Some(f), 2) = (why, self.m.players.len()) {
            lines.push(format!("{} {}", self.m.players[1 - w].name, tx.game("FOUL", f as usize)));
        }
        if self.m.game == Game::SpeedBall {
            let s = self.m.clock as f32 / 60.0;
            lines.push(crate::texts::time(self.m.clock));
            let rank = [90.0, 75.0, 60.0, 50.0, 45.0, 40.0].iter().filter(|&&k| s < k).count();
            lines.push(tx.info("SPEEDGAMEOVER", rank));
        } else {
            lines.push(fill(&tx.info("GAMEOVER", 1), &[&self.m.players[w].name]));
        }
        if self.m.game.is_snooker() {
            for (p, b) in self.m.players.iter().zip(&self.best_break) {
                lines.push(fill(&tx.info("GAMEOVER", 2), &[&p.name, &p.score.to_string(), &b.to_string()]));
            }
        }
        let two = self.m.players.len() == 2 && !matches!(self.m.game, Game::Killer | Game::SpeedBall);
        let more = two && self.series_winner().is_none();
        if two && self.set.best_of > 1 {
            let f = |i: usize| self.m.players[i].frames;
            let (a, b) = if f(0) >= f(1) { (0, 1) } else { (1, 0) };
            let line = if f(a) == f(b) { 4 } else if more { 5 } else { 3 };
            let args = [self.m.players[a].name.clone(), f(a).to_string(), f(b).to_string()];
            let args: Vec<&str> = if line == 4 { vec![&args[1]] } else { args.iter().map(|s| &s[..]).collect() };
            lines.push(fill(&tx.info("MATCHSTATS", line), &args));
        }
        ui.sound("dropballs", 0.8);
        let act = if more { Act::NextFrame } else { Act::Finish };
        self.open(tx.info("GAMEOVER", 0), lines, vec![(tx.but("badbreak", 0), act)]);
    }

    /// Sometimes lets a computer player comment on a shot. `what`: 0 good, 2 bad.
    fn chatter(&mut self, tx: &Texts, who: usize, what: usize, odds: i32) {
        if self.m.rng.next() % odds != 0 || self.m.players.len() != 2 {
            return;
        }
        let talker = if self.m.players[who].computer { who } else { 1 - who };
        let what = what + (talker == who) as usize;
        self.speak(tx, talker, what);
    }
    fn speak(&mut self, tx: &Texts, talker: usize, what: usize) {
        if let (true, Some(room)) = (self.m.players[talker].computer, self.set.rooms.get(talker).copied().flatten()) {
            let n = self.m.rng.next() as usize % 16;
            let other = &self.m.players[(talker + 1) % self.m.players.len()].name;
            let line = tx.table_talk(room, what, n).replace('#', other);
            self.say = Some((talker, line, 240));
        }
    }

    fn act(&mut self, a: Act) -> Option<Leave> {
        self.dialog = None;
        match a {
            Act::Close => {}
            Act::Restart | Act::NextFrame => {
                if a == Act::NextFrame {
                    self.frame_no += 1;
                    self.m.turn = (self.m.turn + 1) % self.m.players.len();
                }
                self.rack();
            }
            Act::PlayAgain => {
                self.m.me_mut().free_ball = false;
                self.m.turn = self.m.next_player();
                self.begin_turn();
            }
            Act::Group(k) => {
                let t = self.m.turn;
                self.m.assign(t, k);
            }
            Act::Finish => return Some(Leave::Done),
            Act::Leave => return Some(Leave::Out),
            Act::Concede => {
                let w = self.m.next_player();
                self.m.over = true;
                self.m.winner = Some(w);
                self.m.players[w].frames += 1;
                self.state = State::Aim;
                return if self.series_winner().is_some() || self.m.players.len() != 2 {
                    Some(Leave::Done)
                } else {
                    self.act(Act::NextFrame)
                };
            }
        }
        None
    }

    fn rack(&mut self) {
        self.m.rack();
        self.sinking.clear();
        self.begin_turn();
    }

    pub fn start_replay(&mut self, shot: Shot, slow: u32) {
        let before = shot.world.balls.iter().map(|b| [b.x, b.y]).collect();
        self.replay = Some(Replay { world: shot.world.clone(), shot, slow, n: 0, before, lead: 45 });
    }

    /// Advances one 60 Hz frame and draws it.
    pub fn frame(&mut self, ui: &mut Ui, tx: &Texts) -> Option<Leave> {
        self.tick += 1;
        self.hint.clear();
        self.sinking.iter_mut().for_each(|s| s.t += 1);
        self.sinking.retain(|s| s.t < 16);
        if self.replay.is_some() {
            self.run_replay(ui, tx);
            return None;
        }
        let mut leave = self.receive(ui, tx);
        let fresh = std::mem::take(&mut self.fresh);
        self.mirror();
        let free = self.dialog.is_none();
        let on_table = free && self.on_table(ui);
        if free && !fresh {
            match self.state {
                State::Settle(t) if t > 12 => {
                    let mine = self.shared.is_some() && self.mine();
                    self.settled(tx, ui);
                    if let (true, Some(s)) = (mine, &mut self.shared) {
                        let mut o = vec![RESULT];
                        o.extend(self.m.pack());
                        s.outbox.push(o);
                    }
                }
                State::Settle(t) => self.state = State::Settle(t + 1),
                State::Roll => self.roll(ui),
                State::Stroke { t, lead } => {
                    self.state = State::Stroke { t: t + 1, lead };
                    if t >= lead {
                        self.strike(ui);
                    }
                }
                State::Think { t, plan } => self.think(t, plan, tx),
                State::Pull { back, drawn } => self.pull(back, drawn, ui),
                State::Aim if !self.m.over && self.mine() => self.aim(ui, on_table, tx),
                State::Aim => {}
            }
        }
        if self.m.game == Game::SpeedBall && !self.m.over && !self.m.is_break_pending() {
            self.m.clock += 1;
        }
        // The tip is final once a shared stroke has been sent.
        if self.shared.is_none() || matches!(self.state, State::Aim | State::Pull { .. }) {
            self.cue.settle(&self.m.world);
        }
        self.draw_table(ui);
        leave = leave.or(self.rail(ui, tx, free));
        leave = leave.or(self.draw_dialog(ui));
        self.pointer(ui, on_table);
        leave
    }

    fn think(&mut self, t: u32, plan: Option<Plan>, tx: &Texts) {
        let Some(p) = plan else {
            // Nothing can be hit at all: tap the ball.
            self.cue.power = MIN_POWER * 4.0;
            self.state = State::Stroke { t: 0, lead: 60 };
            return;
        };
        let want = heading_to(&self.m.world.balls[0], p.ghost);
        // The original glides a pretend mouse pointer to the target; so does this, the short way round.
        let done = |t: u32| (t as f32 / GLIDE).min(1.0).powi(2) * (3.0 - 2.0 * (t as f32 / GLIDE).min(1.0));
        let k = if done(t) < 1.0 { (done(t + 1) - done(t)) / (1.0 - done(t)) } else { 1.0 };
        let turn = diff(self.cue.heading, want) as f32 * k;
        self.cue.heading = self.cue.heading.wrapping_add(turn.round() as i32 as u16);
        self.cue.power += (p.power - self.cue.power) * k;
        self.cue.want = p.tip;
        if t == 20 && p.hope <= Hope::Direct && self.m.rng.next() % 6 == 0 {
            self.speak(tx, self.m.turn, 5);
        }
        self.state = State::Think { t: t + 1, plan };
        if t > 70 {
            self.cue.power = p.power;
            self.m.world.contact_override = p.exact;
            self.m.nominated = Some(p.pocket);
            if self.m.game.is_snooker() && self.m.me().target == ANY {
                let turn = self.m.turn;
                self.m.players[turn].target = self.m.kinds[p.ball];
            }
            self.state = State::Stroke { t: 0, lead: 105 };
        }
    }

    fn pull(&mut self, back: f32, drawn: bool, ui: &mut Ui) {
        let (dx, dy) = (sin(self.cue.heading), cos(self.cue.heading));
        let push = (ui.i.delta[0] * dx + ui.i.delta[1] * dy) / SCALE;
        let next = (back - push).clamp(0.0, PULL);
        if ui.i.hit[1] || ui.key(Key::Esc) {
            self.state = State::Aim;
            return;
        }
        if self.set.control == 2 {
            self.cue.power = MIN_POWER + (next / PULL).powi(2) * (MAX_POWER - MIN_POWER);
            self.state = State::Pull { back: next, drawn: next > 4.0 };
            if !ui.i.down[0] {
                self.state = State::Aim;
                if next > 4.0 {
                    self.swing(0);
                }
            }
        } else if drawn && next <= 0.0 && push > 0.0 {
            self.cue.power = (push / 60.0).min(1.0).powf(1.3) * (MAX_POWER - MIN_POWER) + MIN_POWER;
            self.commit(NOW);
            self.strike(ui);
        } else {
            self.state = State::Pull { back: next, drawn: drawn || next > 6.0 };
        }
    }

    fn aim(&mut self, ui: &mut Ui, on_table: bool, tx: &Texts) {
        self.idle += 1;
        if self.idle % 1500 == 0 && self.set.mode == Mode::Match && self.m.players.len() == 2 {
            self.speak(tx, 1 - self.m.turn, 4);
        }
        let p = from_screen(ui.i.mouse, ui.c.w);
        let r = self.m.world.table.radius();
        let near = |m: &Match, only_cue: bool| {
            (0..m.world.balls.len())
                .filter(|&i| m.world.balls[i].on_table && (i == 0 || !only_cue))
                .find(|&i| len(m.world.balls[i].x - p[0], m.world.balls[i].y - p[1]) < r)
        };
        let free_hand = self.set.mode != Mode::Match;
        if let Some(i) = self.dragging {
            if self.set.mode == Mode::Slam {
                let b = &mut self.m.world.balls[i];
                let (vx, vy) = ((p[0] - b.x) * 0.02, (p[1] - b.y) * 0.02);
                let k = (0.16 / len(vx, vy).max(1e-6)).min(1.0);
                (b.vx, b.vy, b.moving) = (vx * k, vy * k, true);
                if !ui.i.down[0] {
                    self.dragging = None;
                }
            } else {
                let from = [self.m.world.balls[i].x, self.m.world.balls[i].y];
                let t = &self.m.world.table;
                let ok = if free_hand { p[0].abs() < t.half_w - r && p[1].abs() < t.half_h - r } else { self.m.may_place(p[0], p[1]) };
                if ok {
                    self.m.try_place(i, from, p, false);
                }
                if !ui.i.down[0] {
                    self.dragging = None;
                    ui.sound("stopcue", 0.4);
                }
                return;
            }
        }
        if self.set.mode == Mode::Slam {
            if on_table && ui.i.hit[0] {
                self.dragging = near(&self.m, false);
            }
            let w = &mut self.m.world;
            w.first_hit = None;
            let before: Vec<[f32; 2]> = w.balls.iter().map(|b| [b.x, b.y]).collect();
            w.frame();
            let events = std::mem::take(&mut w.events);
            for e in &events {
                if let Event::Pocket { ball, pocket, .. } = *e {
                    let to = w.table.pockets[pocket as usize];
                    self.sinking.push(Sinking { ball: ball as usize, from: before[ball as usize], to, t: 0 });
                }
            }
            Self::hear(&events, self.m.game.is_snooker(), ui);
            return;
        }
        if on_table && free_hand && ui.i.hit[1] {
            if let Some(i) = near(&self.m, false).filter(|&i| i != 0) {
                self.m.world.balls[i].on_table = false;
                ui.sound("dropball1", 0.6);
            }
        }
        if on_table && ui.i.hit[0] {
            if let Some(i) = near(&self.m, !free_hand).filter(|_| self.placing || free_hand) {
                self.dragging = Some(i);
                return;
            }
        }
        if self.m.must_nominate && self.m.nominated.is_none() {
            if on_table && ui.i.hit[0] {
                let (k, d) = self.m.world.table.nearest_pocket(p[0], p[1]);
                if d.abs() < 6.25 {
                    self.m.nominated = Some(k as u8);
                    ui.sound("click", 0.8);
                }
            }
            return;
        }
        let step = [(Key::Left, -4), (Key::Right, 4)].iter().filter(|k| ui.key(k.0)).map(|k| k.1).sum::<i32>();
        self.nudge += step;
        if len(ui.i.delta[0], ui.i.delta[1]) > 1.5 {
            self.nudge = 0;
        }
        if on_table {
            self.cue.heading = heading_to(&self.m.world.balls[0], p).wrapping_add(self.nudge as u16);
        }
        let lift = [(Key::Down, -1.0), (Key::Up, 1.0)].iter().filter(|k| ui.key(k.0)).map(|k| k.1).sum::<f32>();
        self.add_power(ui.i.wheel * 0.03 + lift * 0.01);
        if on_table && ui.i.hit[0] {
            match self.set.control {
                0 => self.swing(105),
                1 => self.swing(14),
                _ => self.state = State::Pull { back: 0.0, drawn: false },
            }
        }
    }

    fn add_power(&mut self, by: f32) {
        let k = (self.gauge() + by).clamp(0.0, 1.0);
        self.cue.power = MIN_POWER + k * k * (MAX_POWER - MIN_POWER);
    }
    /// Power on the 0..1 gauge: squared, so soft shots get more travel.
    fn gauge(&self) -> f32 {
        ((self.cue.power - MIN_POWER) / (MAX_POWER - MIN_POWER)).max(0.0).sqrt()
    }

    fn run_replay(&mut self, ui: &mut Ui, tx: &Texts) {
        let Some(r) = &mut self.replay else { return };
        let snooker = r.shot.game.is_snooker();
        if r.lead > 0 {
            r.lead -= 1;
            if r.lead == 0 {
                r.shot.cue.strike(&mut r.world, r.shot.forgiving);
                ui.sound("strikeball", 0.8);
            }
        } else {
            if r.n % r.slow == 0 {
                r.before = r.world.balls.iter().map(|b| [b.x, b.y]).collect();
                r.world.frame();
                let events = std::mem::take(&mut r.world.events);
                Self::hear(&events, snooker, ui);
            }
            r.n += 1;
        }
        let k = (r.n % r.slow) as f32 / r.slow as f32;
        let k = if k == 0.0 { 1.0 } else { k };
        let mut balls = r.world.balls.clone();
        for (b, p) in balls.iter_mut().zip(&r.before) {
            if r.lead == 0 {
                (b.x, b.y) = (p[0] + (b.x - p[0]) * k, p[1] + (b.y - p[1]) * k);
            }
        }
        table_view(ui.c);
        let same = self.m.game.is_snooker() == snooker;
        let own = Table::new(r.world.table.kind);
        let table = if same { &self.table } else { &own };
        table.draw(ui.c, &self.set.look);
        draw_balls(ui.c, r.shot.game, &r.shot.kinds, &balls, &self.set.look);
        table.covers(ui.c, &self.set.look);
        if r.lead > 0 {
            draw_cue(ui.c, &r.shot.cue, &r.world, (r.lead as f32 / 45.0).min(0.6) * 60.0);
        }
        if self.tick / 30 % 2 == 0 {
            ui.c.glow(Font::Large, Align::Center, 400.0, 150.0, &tx.misc("TABLE", 0), WHITE, VIOLET);
        }
        let done = r.lead == 0 && !r.world.moving && r.n % r.slow == 0;
        self.rail(ui, tx, false);
        if done || ui.i.hit[1] || ui.key(Key::Esc) {
            self.replay = None;
        }
    }

    fn cue_back(&self) -> Option<f32> {
        let amp = 8.0 + self.gauge() * 70.0;
        match self.state {
            State::Aim if self.shared.is_some() && !self.m.over && !self.mine() => Some(self.far_back),
            State::Aim if self.set.mode != Mode::Slam && !self.m.over => Some(REST),
            State::Think { .. } => Some(REST),
            State::Pull { back, .. } => Some(back + 2.0),
            State::Stroke { t, lead } => {
                let left = lead.saturating_sub(t) as f32;
                let t = t as f32;
                Some(if left <= 5.0 {
                    amp * left / 5.0
                } else if lead > 60 && t < 80.0 {
                    REST + amp * 0.6 * (0.5 - 0.5 * (t / 40.0 * TAU).cos())
                } else {
                    let from = if lead > 60 { 80.0 } else { 0.0 };
                    let k = ((t - from) / (lead as f32 - 5.0 - from)).clamp(0.0, 1.0);
                    REST + (amp - REST) * k * k * (3.0 - 2.0 * k)
                })
            }
            _ => None,
        }
    }

    fn draw_table(&mut self, ui: &mut Ui) {
        let look = self.set.look;
        table_view(ui.c);
        self.table.draw(ui.c, &look);
        let aiming = matches!(self.state, State::Aim) && self.set.mode != Mode::Slam && !self.m.over && self.dialog.is_none();
        let waiting = self.m.must_nominate && self.m.nominated.is_none();
        if aiming && self.dragging.is_none() && !waiting && self.mine() {
            self.guide(ui.c);
        }
        for s in &self.sinking {
            let k = s.t as f32 / 16.0;
            let p = [s.from[0] + (s.to[0] - s.from[0]) * k, s.from[1] + (s.to[1] - s.from[1]) * k];
            let skin = Skin::of(self.m.game, &look, s.ball, self.m.kinds[s.ball]);
            let r = scene::radius(self.m.world.table.kind) * (1.0 - 0.25 * k);
            let orient = self.m.world.balls[s.ball].orient;
            scene::ball(ui.c, &skin, px(p[0], p[1]), r, orient, [0.0; 2], 1.0 - 0.95 * k, 1.0, false);
        }
        self.draw_tracks(ui.c, &look);
        draw_balls(ui.c, self.m.game, &self.m.kinds, &self.m.world.balls, &look);
        self.draw_dust(ui.c);
        self.table.covers(ui.c, &look);
        if let (true, Some(n)) = (self.m.must_nominate, self.m.nominated) {
            let p = self.m.world.table.pockets[n as usize];
            let bob = (self.tick as f32 * 0.12).sin() * 3.0;
            let q = px(p[0], p[1]);
            ui.c.ring(q, 13.0 + bob, 16.0 + bob, 0.0, TAU, Blend::Over, VIOLET, WHITE);
        }
        if self.dragging.is_none() {
            if let Some(back) = self.cue_back() {
                draw_cue(ui.c, &self.cue, &self.m.world, back);
            }
        }
        if self.set.disco {
            for (k, col) in [0xffff3030u32, 0xff3060ff, 0xff30ff50, 0xffffd020].into_iter().enumerate() {
                let t = self.tick as f32 * 0.008 + k as f32 * 1.6;
                let p = [400.0 + (t * 1.3).sin() * 330.0, 340.0 + (t * 1.7 + k as f32).cos() * 190.0];
                beam(ui.c, p, 130.0, argb(col), 0.28);
            }
        }
        ui.c.whole();
        if self.set.smoke {
            smoke(ui.c, self.tick, 1, WHITE);
        }
        if let Some((_, text, t)) = &mut self.say {
            table_view(ui.c);
            let lines = ui.c.wrap(Font::Small, text, 170.0);
            let h = lines.len() as f32 * 14.0 + 14.0;
            let a = (*t as f32 / 20.0).min(1.0);
            let at = [26.0, 108.0, 190.0, h];
            let paper = fade(argb(0xfff4f0ff), 0.94 * a);
            ui.c.round(at, 10.0, paper, paper);
            let v = [[30.0, 108.0 + h - 12.0], [30.0, 108.0 + h - 2.0], [10.0, 108.0 + h + 6.0]].map(|p| (p, [0.5; 2], paper));
            let tex = ui.c.tex("");
            ui.c.fan(tex, Blend::Over, &v);
            for (i, l) in lines.iter().enumerate() {
                ui.small(36.0, 115.0 + i as f32 * 14.0, l, fade(argb(0xff201040), a));
            }
            ui.c.whole();
            *t -= 1;
            if *t == 0 {
                self.say = None;
            }
        }
    }

    /// Chevrons along the cue ball's path up to the first ball, and a ring where it will be.
    fn draw_tracks(&mut self, c: &mut Canvas, look: &Look) {
        let moving = self.set.trails && matches!(self.state, State::Roll);
        if moving {
            self.tracks.push_front(self.m.world.balls.iter().map(|b| b.on_table.then(|| px(b.x, b.y))).collect());
        }
        self.tracks.truncate(if moving { 14 } else { self.tracks.len().saturating_sub(1) });
        let r = scene::radius(self.m.world.table.kind);
        for i in 0..self.m.kinds.len() {
            let col = Skin::of(self.m.game, look, i, self.m.kinds[i]).main();
            for (n, w) in self.tracks.iter().zip(self.tracks.iter().skip(1)).enumerate() {
                let (Some(a), Some(b)) = (w.0.get(i).copied().flatten(), w.1.get(i).copied().flatten()) else { break };
                if len(a[0] - b[0], a[1] - b[1]) < 1.2 {
                    continue;
                }
                let k = |n: usize| 1.0 - n as f32 / 14.0;
                c.line(a, b, r * 1.5 * k(n), Blend::Over, fade(col, 0.4 * k(n)), fade(col, 0.4 * k(n + 1)));
            }
        }
    }
    /// Dust thrown up at a point; `n` grains flying at up to `speed` around `dir`.
    fn puff(&mut self, at: [f32; 2], dir: [f32; 2], n: usize, speed: f32, col: Color) {
        if !self.set.dust {
            return;
        }
        for k in 0..n {
            // Looks random, but leaves the game's own dice alone.
            let h = |s: f32| ((self.tick as f32 * 0.731 + k as f32 * 12.9898 + s).sin() * 43758.547).rem_euclid(1.0);
            let (a, v) = ((h(1.0) - 0.5) * 2.4, speed * (0.25 + 0.75 * h(2.0)));
            let (s, c) = a.sin_cos();
            let v = [(dir[0] * c - dir[1] * s) * v, (dir[0] * s + dir[1] * c) * v];
            self.dust.push(Speck { at, v, t: 0.0, life: 18.0 + 26.0 * h(3.0), col });
        }
        let over = self.dust.len().saturating_sub(400);
        self.dust.drain(..over);
    }
    fn draw_dust(&mut self, c: &mut Canvas) {
        self.dust.retain_mut(|d| {
            d.t += 1.0;
            d.at = [d.at[0] + d.v[0], d.at[1] + d.v[1]];
            d.v = d.v.map(|v| v * 0.9);
            d.t < d.life
        });
        for d in &self.dust {
            let k = d.t / d.life;
            c.disc(d.at, 1.0 + 2.6 * k, Blend::Over, fade(d.col, 0.5 * (1.0 - k)), fade(d.col, 0.0));
        }
    }

    /// The computer is busy and the player would rather not wait.
    pub fn hurried(&self) -> u8 {
        let busy = !matches!(self.state, State::Aim) && self.dialog.is_none() && self.replay.is_none() && self.shared.is_none();
        if busy && !self.human() && !self.all_computers() { self.set.hurry.max(1) } else { 1 }
    }

    fn guide(&self, c: &mut Canvas) {
        let (path, contact) = self.first_contact();
        let r = scene::radius(self.m.world.table.kind);
        let tex = c.tex("");
        let mut walked = -(self.tick as f32 * 0.35 % 9.0) + r;
        let mut gone = 0.0;
        for w in path.windows(2) {
            let (a, b) = (px(w[0][0], w[0][1]), px(w[1][0], w[1][1]));
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = len(dx, dy);
            if l < 1e-4 {
                continue;
            }
            let (ux, uy) = (dx / l, dy / l);
            while walked < gone + l {
                let k = walked - gone;
                walked += 9.0;
                if walked < r + 12.0 {
                    continue;
                }
                let p = [a[0] + ux * k, a[1] + uy * k];
                let fadeout = 0.34 * (1.0 - walked / 1100.0).clamp(0.25, 1.0);
                let col = [fadeout * 0.8, fadeout, fadeout * 0.8, 1.0];
                for side in [-1.0f32, 1.0] {
                    let h = r * 0.72 * side;
                    let q = |f: f32, s: f32| ([p[0] + ux * f - uy * h * s, p[1] + uy * f + ux * h * s], [0.5; 2], col);
                    c.fan(tex, Blend::Add, &[q(5.0, 0.0), q(8.5, 0.0), q(1.5, 1.0), q(-2.0, 1.0)]);
                }
            }
            gone += l;
        }
        if let Some(&end) = path.last() {
            c.ring(px(end[0], end[1]), r - 1.6, r, 0.0, TAU, Blend::Over, WHITE, fade(WHITE, 0.8));
            if let (Some((i, g)), true) = (contact, self.set.helper) {
                let b = &self.m.world.balls[i];
                let (dx, dy) = (b.x - g[0], b.y - g[1]);
                let l = len(dx, dy).max(1e-4);
                let far = 3.0;
                let to = px(b.x + dx / l * far, b.y + dy / l * far);
                c.line(px(b.x, b.y), to, 1.6, Blend::Over, fade(WHITE, 0.75), fade(WHITE, 0.0));
            }
        }
    }

    fn pointer(&mut self, ui: &mut Ui, on_table: bool) {
        let m = ui.i.mouse;
        ui.c.whole();
        let busy = !matches!(self.state, State::Aim) || self.m.over;
        if on_table && self.mine() && !busy {
            let p = from_screen(m, ui.c.w);
            if self.dragging.is_some() {
                let ok = self.set.mode != Mode::Match || self.m.may_place(p[0], p[1]);
                let from = if ok { [76.0, 221.0, 34.0, 34.0] } else { [190.0, 116.0, 31.0, 31.0] };
                ui.c.sprite("main", Blend::Over, [m[0] - 28.0, m[1] - 28.0, 56.0, 56.0], from, WHITE);
                return;
            }
            let b = &self.m.world.balls[0];
            let r = self.m.world.table.radius();
            let grab = self.placing && len(b.x - p[0], b.y - p[1]) < r || self.set.mode == Mode::Slam;
            let pick = self.m.must_nominate && self.m.nominated.is_none();
            if grab {
                ui.c.sprite("main", Blend::Over, [m[0] - 24.0, m[1] - 10.0, 48.0, 57.0], [47.5, 223.0, 27.0, 32.0], WHITE);
                return;
            }
            if !pick {
                ui.c.sprite("main", Blend::Over, [m[0] - 15.0, m[1] - 15.0, 30.0, 30.0], [225.0, 38.0, 25.0, 25.0], fade(WHITE, 0.8));
                return;
            }
        }
        if !self.captures_mouse() {
            arrow(ui);
        }
    }

    fn draw_dialog(&mut self, ui: &mut Ui) -> Option<Leave> {
        let auto = self.all_computers();
        // Someone else's decision: show it, without buttons.
        let wait = match (&self.shared, &self.dialog) {
            (Some(s), Some(d)) if !d.own && (s.awaiting || self.decider() != Some(s.me)) => {
                let who = self.decider().and_then(|w| s.seats.iter().position(|x| *x == w)).map_or("the host", |i| &self.m.players[i].name);
                Some(format!("Waiting for {who}"))
            }
            _ => None,
        };
        let d = self.dialog.as_mut()?;
        d.t += 1;
        let [x, _, k] = scene::place(ui.c.w);
        ui.c.view(x, 0.0, 1.8);
        let mid = 400.0 * k / 1.8;
        let lines: Vec<String> = d.lines.iter().flat_map(|l| ui.c.wrap(Font::Small, l, 330.0)).collect();
        let h = 92.0 + lines.len() as f32 * 16.0;
        let y = 300.0 - h / 2.0;
        ui.panel([mid - 190.0, y, 380.0, h]);
        ui.c.glow(Font::Medium, Align::Center, mid, y + 14.0, &d.title, WHITE, VIOLET);
        for (i, l) in lines.iter().enumerate() {
            ui.centre(Font::Small, mid, y + 44.0 + i as f32 * 16.0, l, argb(0xffe0d8ff));
        }
        if let Some(w) = wait {
            ui.centre(Font::Small, mid, y + h - 30.0, &w, VIOLET);
            ui.c.whole();
            return None;
        }
        let n = d.buttons.len() as f32;
        let mut act = None;
        for (i, (label, a)) in d.buttons.iter().enumerate() {
            let x = mid + (i as f32 - n / 2.0) * 130.0 + 5.0;
            if ui.button([x, y + h - 34.0, 120.0, 20.0], label, false, true) {
                act = Some(*a);
            }
        }
        let first = d.buttons.first().map(|b| b.1);
        if auto && d.t > 150 || ui.key(Key::Enter) && !matches!(first, Some(Act::Leave)) {
            act = act.or(first);
        }
        if ui.key(Key::Esc) && matches!(first, Some(Act::Concede | Act::Leave)) && d.t > 1 {
            act = Some(Act::Close);
        }
        ui.c.whole();
        act.and_then(|a| self.choose(a))
    }

    /// The control panel, on the side the wide screen adds.
    fn rail(&mut self, ui: &mut Ui, tx: &Texts, free: bool) -> Option<Leave> {
        let mut leave = None;
        let look = self.set.look;
        self.backdrop(ui);
        let layout = |p: usize, drawer: bool| -> [f32; 3] {
            let all = if drawer { &DRAWER[..] } else { &[] };
            BAR.iter().chain(all).find(|e| e.0 == p).map_or([0.0, -9000.0, 1.0], |e| e.1)
        };
        // Controls out of sight still answer their keys.
        let (classic, drawer) = (ui.c.classic(), self.drawer);
        let part = move |c: &mut Canvas, p: usize| {
            let [x, y, k] = if classic { layout(p, drawer) } else { [0.0; 3] };
            if classic { c.view(x * 1.8, y * 1.8, k * 1.8) } else { c.view(0.0, 0.0, RAIL) }
        };
        part(ui.c, PLAYERS);
        let w = 168.0;

        // Players.
        let n = self.m.players.len();
        let ours = self.set.mode == Mode::Match;
        ui.panel([5.0, 5.0, w - 6.0, 108.0]);
        if !ours {
            let title = tx.menu("players", if self.set.mode == Mode::Practice { 6 } else { 7 });
            ui.c.glow(Font::Medium, Align::Center, 85.0, 48.0, &title, WHITE, VIOLET);
        } else if n > 2 {
            for (i, p) in self.m.players.iter().enumerate() {
                let c = if i == self.m.turn { WHITE } else if p.lives == 0 { fade(GREY, 0.6) } else { VIOLET };
                ui.small(14.0, 10.0 + i as f32 * 12.2, &p.name, c);
                for l in 0..p.lives.min(5) {
                    ui.c.disc([154.0 - l as f32 * 9.0, 16.0 + i as f32 * 12.2], 3.5, Blend::Over, argb(0xffff4040), argb(0xffa00000));
                }
            }
        } else {
            for (i, p) in self.m.players.iter().enumerate() {
                let y = 12.0 + i as f32 * 50.0;
                let on = i == self.m.turn && !self.m.over;
                if on {
                    ui.c.round([9.0, y - 3.0, w - 14.0, 46.0], 5.0, [0.5, 0.38, 1.0, 0.35], [0.5, 0.38, 1.0, 0.12]);
                }
                ui.small(15.0, y, &p.name, if on { WHITE } else { VIOLET });
                let s = match self.m.game {
                    Game::SpeedBall => crate::texts::time(self.m.clock),
                    g if g.is_snooker() => p.score.to_string(),
                    _ => p.frames.to_string(),
                };
                ui.c.text(Font::Medium, Align::Right, 158.0, y - 3.0, &s, WHITE);
                if self.m.game == Game::SpeedBall {
                    break;
                }
                if self.set.best_of > 1 && self.m.game.is_snooker() {
                    ui.c.text(Font::Small, Align::Right, 158.0, y + 25.0, &format!("({})", p.frames), GREY);
                }
                self.target_balls(ui.c, i, [22.0, y + 27.0]);
            }
        }

        // Spin.
        part(ui.c, SPIN);
        let steer = free && self.mine() && matches!(self.state, State::Aim) && self.set.mode != Mode::Slam && !self.m.over;
        let (bx, by, br) = (52.0, 166.0, 40.0);
        ui.panel([5.0, 118.0, 94.0, 96.0]);
        let skin = Skin::of(self.m.game, &look, 0, CUE);
        scene::ball(ui.c, &skin, [bx, by], br, IDENTITY, [0.0, -0.8], 1.05, 1.0, false);
        let k = br / 16.0;
        let tip = [bx + self.cue.tip[0] * k, by + self.cue.tip[1] * k];
        ui.c.disc(tip, 6.0, Blend::Over, argb(0xff70a8ff), argb(0xff2040c0));
        let want = [bx + self.cue.want[0] * k, by + self.cue.want[1] * k];
        for d in [[1.0, 0.0], [0.0, 1.0]] {
            let e = |s: f32| [want[0] + d[0] * s, want[1] + d[1] * s];
            ui.c.line(e(-7.0), e(7.0), 1.2, Blend::Over, argb(0xffc00000), argb(0xffc00000));
        }
        if steer && ui.over([5.0, 118.0, 94.0, 96.0]) {
            if ui.i.down[0] {
                let m = ui.mouse();
                let (x, y) = ((m[0] - bx) / k, (m[1] - by) / k);
                let l = len(x, y);
                let s = (TIP_LIMIT * 0.95 / l.max(1e-3)).min(1.0);
                self.cue.want = if l < 1.2 { [0.0; 2] } else { [x * s, y * s] };
            }
            if ui.i.hit[1] {
                self.cue.want = [0.0; 2];
            }
        }

        // Butt elevation, 0 to 75 degrees.
        part(ui.c, BUTT);
        let at = [103.0, 118.0, 62.0, 96.0];
        ui.panel(at);
        let pivot = [152.0, 196.0];
        let deg = (0x4000 - self.cue.elevation as i32) as f32 * 90.0 / 16384.0;
        ui.c.ring(pivot, 38.0, 41.0, 2.0 * Q, 2.0 * Q + 75f32.to_radians(), Blend::Over, GREY, WHITE);
        let a = deg.to_radians();
        ui.c.line([pivot[0] - a.cos() * 7.0, pivot[1] - a.sin() * 7.0], [pivot[0] - a.cos() * 40.0, pivot[1] - a.sin() * 40.0], 3.0, Blend::Over, argb(0xffffe0a0), argb(0xffa05020));
        ui.c.disc(pivot, 6.0, Blend::Over, WHITE, argb(0xffd0c0a0));
        ui.centre(Font::Small, 122.0, 123.0, &format!("{:.0}\u{b0}", deg), WHITE);
        if steer && ui.i.down[0] && ui.over(at) {
            let m = ui.mouse();
            let a = (pivot[1] - m[1]).atan2(pivot[0] - m[0]).to_degrees().clamp(0.0, 75.0);
            self.cue.elevation = 0x4000 - (a * 16384.0 / 90.0) as u16;
        }

        // Power.
        part(ui.c, POWER);
        let bar = [16.0, 226.0, 138.0, 16.0];
        ui.panel([5.0, 219.0, w - 6.0, 38.0]);
        let g = self.gauge();
        let hot = |k: f32| [0.25 + 0.75 * k, 0.9 - 0.8 * k, 0.15, 1.0];
        for s in 0..40 {
            let k = s as f32 / 40.0;
            let c = if k < g { hot(k) } else { [0.12, 0.12, 0.14, 1.0] };
            ui.c.rect([bar[0] + k * bar[2], bar[1], bar[2] / 40.0 - 0.8, bar[3]], c);
        }
        for t in 0..6 {
            let x = bar[0] + t as f32 * bar[2] / 5.0;
            ui.centre(Font::Small, x, 243.0, &(t * 20).to_string(), argb(0xffb0b0b8));
        }
        if steer && ui.i.down[0] && ui.over([8.0, 219.0, w - 12.0, 38.0]) {
            let k = ((ui.mouse()[0] - bar[0]) / bar[2]).clamp(0.0, 1.0);
            self.cue.power = MIN_POWER + k * k * (MAX_POWER - MIN_POWER);
        }

        // Button bank.
        part(ui.c, BANK);
        let rest = free && self.resting() && self.dragging.is_none();
        let own = self.mine() || self.all_computers();
        let has = self.last.is_some() && rest;
        let practice = self.set.mode != Mode::Match;
        let list: [(&str, usize, bool, Option<u8>); 12] = [
            ("Menu", 0, true, None),
            ("Rack", 1, practice && free, None),
            ("Clear", 2, practice && free, None),
            ("Chalk", 3, !self.set.auto_chalk && rest && own, None),
            ("1/1", 8, has, Some(1)),
            ("1/2", 9, has, Some(2)),
            ("1/4", 10, has, Some(3)),
            ("1/8", 11, has, Some(4)),
            ("Save", 12, has && self.shared.is_none(), Some(5)),
            ("Load", 13, rest && self.shared.is_none(), Some(6)),
            ("Info", 4, free && !practice, None),
            ("Give up", 6, rest && own && !practice && n == 2 && !self.m.over, None),
        ];
        for (k, &(label, text, ready, f)) in list.iter().enumerate() {
            let at = [6.0 + (k % 4) as f32 * 40.0, 262.0 + (k / 4) as f32 * 24.0, 38.0, 21.0];
            if ui.over(at) {
                self.hint = tx.game("BUTTON DESC", text).replace("Malls", "Balls");
            }
            let pressed = ui.button(at, label, false, ready) || ready && f.is_some_and(|f| ui.key(Key::F(f)));
            if !pressed {
                continue;
            }
            match k {
                0 if self.shared.is_some() => self.ask_out(),
                0 => leave = Some(Leave::Pause),
                1 => {
                    ui.sound("dropballs", 0.9);
                    self.rack();
                }
                2 => self.m.world.balls[1..].iter_mut().for_each(|b| b.on_table = false),
                3 => {
                    self.chalk = 3;
                    ui.sound("chalkcue", 0.8);
                }
                4..=7 => {
                    let shot = self.last.clone().unwrap();
                    self.start_replay(shot, 1 << (k - 4));
                }
                8 => leave = Some(Leave::SaveShot),
                9 => leave = Some(Leave::LoadShot),
                10 => self.info(tx),
                _ => {
                    let q = fill(&tx.info("CONCEDE", 1), &[&self.m.players[self.m.next_player()].name]);
                    let b = vec![(tx.but("concede", 0), Act::Concede), (tx.but("concede", 1), Act::Close)];
                    self.open(tx.info("CONCEDE", 0), vec![q], b);
                    self.own_dialog();
                }
            }
        }
        if free && ui.key(Key::Esc) && leave.is_none() && !self.captures_mouse() {
            if self.shared.is_some() {
                self.ask_out();
            } else {
                leave = Some(Leave::Pause);
            }
        }

        // One line of help or the table's state.
        let status = if !self.hint.is_empty() { self.hint.clone() } else { self.status(tx) };
        if classic {
            self.bar(ui, &status, free);
            ui.c.whole();
            return leave;
        }
        for (i, l) in ui.c.wrap(Font::Small, &status, 156.0).iter().take(2).enumerate() {
            ui.centre(Font::Small, 85.0, 337.0 + i as f32 * 14.0, l, WHITE);
        }
        self.tray(ui, free);
        if !self.set.auto_chalk {
            let c = if self.chalk > 0 { argb(0xff60a0ff) } else { argb(0xff404048) };
            ui.c.round([146.0, 690.0, 16.0, 16.0], 3.0, c, shade(c, 0.6));
        }
        ui.c.whole();
        leave
    }

    /// The pointer is over the table, not over the controls.
    fn on_table(&self, ui: &Ui) -> bool {
        let m = ui.i.mouse;
        if !ui.c.classic() {
            return m[0] > LEFT;
        }
        m[1] > 80.0 * 1.8 && !(self.drawer && m[1] < 204.0 * 1.8 && m[0] > 276.0 * 1.8)
    }

    /// Wood behind the controls.
    fn backdrop(&self, ui: &mut Ui) {
        ui.c.whole();
        let wood = ui.c.tex("edges");
        let v = self.set.look.finish as f32 / 8.0;
        if ui.c.classic() {
            ui.c.view(0.0, 0.0, 1.8);
            let mut plank = |at: [f32; 4], dark: f32| {
                ui.c.image(wood, Blend::Over, at, [0.02, v + 0.002, 0.02 + at[2] / 850.0, v + 0.117], [dark, dark, dark, 1.0]);
                let [x, y, w, h] = at;
                ui.c.rect([x, y + h - 2.0, w, 2.0], argb(0xff101010));
                ui.c.rect([x, y, w, 1.0], [1.0, 1.0, 1.0, 0.25]);
            };
            if self.drawer {
                plank([276.0, 78.0, 524.0, 126.0], 0.45);
            }
            plank([0.0, 0.0, 800.0, 80.0], 0.8);
            return;
        }
        for k in 0..3 {
            let y = k as f32 * 360.0;
            ui.c.image(wood, Blend::Over, [0.0, y, LEFT, 360.0], [0.02 + k as f32 * 0.3, v + 0.002, 0.3 + k as f32 * 0.3, v + 0.117], [0.42, 0.42, 0.42, 1.0]);
        }
        ui.c.across(Blend::Dim, [0.0, 0.0, LEFT, H], [0.45, 0.45, 0.45, 1.0], [0.0, 0.0, 0.0, 1.0]);
        ui.c.rect([LEFT - 5.0, 0.0, 5.0, H], argb(0xff101010));
    }

    /// The original's bar along the top: potted balls, the score, and the handle of the drawer.
    fn bar(&mut self, ui: &mut Ui, status: &str, free: bool) {
        ui.c.view(0.0, 0.0, 1.8);
        ui.panel([84.0, 8.0, 330.0, 38.0]);
        self.tray(ui, free);
        ui.panel([84.0, 50.0, 495.0, 22.0]);
        let line = ui.c.wrap(Font::Small, status, 480.0);
        ui.centre(Font::Small, 331.0, 55.0, &line[0], WHITE);
        ui.panel([587.0, 8.0, 174.0, 64.0]);
        let m = &self.m;
        if self.set.mode != Mode::Match {
            ui.centre(Font::Medium, 674.0, 30.0, if self.set.mode == Mode::Practice { "Practice" } else { "SLAM!" }, WHITE);
        } else {
            // With many players: the one at the table and the next.
            let two = if m.players.len() > 2 { [m.turn, m.next_player()] } else { [0, m.players.len() - 1] };
            for (i, p) in two.into_iter().enumerate().take(m.players.len()) {
                let (q, y) = (&m.players[p], 17.0 + i as f32 * 26.0);
                let on = p == m.turn && !m.over;
                if on {
                    ui.c.round([592.0, y - 4.0, 164.0, 23.0], 5.0, [0.5, 0.38, 1.0, 0.35], [0.5, 0.38, 1.0, 0.12]);
                }
                ui.small(598.0, y + 1.0, &q.name, if on { WHITE } else { VIOLET });
                let s = match m.game {
                    Game::SpeedBall => crate::texts::time(m.clock),
                    Game::Killer => q.lives.to_string(),
                    g if g.is_snooker() => q.score.to_string(),
                    _ => q.frames.to_string(),
                };
                ui.c.text(Font::Medium, Align::Right, 752.0, y - 2.0, &s, WHITE);
            }
        }
        if ui.button([768.0, 8.0, 25.0, 64.0], "", self.drawer, true) {
            self.drawer = !self.drawer;
        }
        let t = ui.c.tex("");
        for (y, d) in [(34.0, -9.0), (46.0, 9.0)] {
            let c = if self.drawer { WHITE } else { argb(0xff101018) };
            ui.c.fan(t, Blend::Over, &[([774.0, y], [0.5; 2], c), ([787.0, y], [0.5; 2], c), ([780.5, y + d], [0.5; 2], c)]);
        }
        if !self.set.auto_chalk {
            let c = if self.chalk > 0 { argb(0xff60a0ff) } else { argb(0xff404048) };
            ui.c.round([566.0, 55.0, 11.0, 11.0], 2.0, c, shade(c, 0.6));
        }
    }


    #[cfg(test)]
    pub fn give_up(&mut self) -> Option<Leave> {
        self.shared.as_mut().unwrap().outbox.push(vec![ACT, 6, 0]);
        self.act(Act::Concede)
    }

    fn ask_out(&mut self) {
        let host = self.shared.as_ref().is_some_and(|s| s.host == s.me);
        let (q, yes) = if host { ("End this game for everyone and go back to the room?", "End game") } else { ("Leave this game and the room?", "Leave") };
        self.open("Online Game".into(), vec![q.into()], vec![(yes.into(), Act::Leave), ("Stay".into(), Act::Close)]);
        self.own_dialog();
    }

    fn status(&self, tx: &Texts) -> String {
        let me = self.m.me();
        if self.m.over || self.set.mode != Mode::Match {
            return String::new();
        }
        if self.shared.is_some() && !self.mine() && matches!(self.state, State::Aim) {
            return format!("{} is playing", me.name);
        }
        if self.m.must_nominate && self.m.nominated.is_none() && self.human() {
            return tx.menu_value("rules_us8ball", 13);
        }
        if me.free_ball {
            return tx.misc("TABLE", 4);
        }
        if me.ball_in_hand || self.placing && !self.m.is_break {
            return tx.misc("TABLE", 1);
        }
        if me.free_shot {
            return tx.misc("TABLE", 2);
        }
        if self.m.game.is_snooker() {
            if me.run > 0 {
                return fill(&tx.misc("TABLE", 3), &[&me.run.to_string()]);
            }
        } else if self.m.game.is_8ball() && me.target == OPEN {
            return tx.misc("PANEL", 3);
        } else if self.m.game == Game::NineBall {
            return fill(&tx.misc("PANEL", 1), &[&self.m.lowest.to_string()]);
        }
        String::new()
    }

    fn info(&mut self, tx: &Texts) {
        let mut l = Vec::new();
        let (a, b) = (&self.m.players[0], &self.m.players[self.m.players.len() - 1]);
        if self.m.game.is_snooker() {
            l.push(fill(&tx.info("SNOOKERINFO", 1), &[&self.m.left.to_string()]));
            for i in 0..2 {
                let k = self.m.snookers_needed(i);
                if k > 0 {
                    l.push(fill(&tx.info("SNOOKERINFO", 2), &[&self.m.players[i].name, &k.to_string()]));
                }
                l.push(fill(&tx.info("SNOOKERINFO", 5), &[&self.m.players[i].name, &self.best_break[i].to_string()]));
            }
        } else if self.m.game.is_8ball() {
            let mut r = self.m.rules;
            for (i, on) in r.switches().into_iter().enumerate() {
                if *on {
                    l.push(tx.menu_value("rules_us8ball", i + 2));
                }
            }
        }
        if self.m.players.len() == 2 && self.set.best_of > 1 {
            l.push(format!("{} {} : {} {}", a.name, a.frames, b.frames, b.name));
        }
        if l.is_empty() {
            l.push(tx.game("GAME RULES", 0).replace("8-Ball", &tx.rule_name(self.m.game)));
        }
        self.open(tx.info("SNOOKERINFO", 0), l, vec![(tx.but("badbreak", 0), Act::Close)]);
        self.own_dialog();
    }
    fn own_dialog(&mut self) {
        if let Some(d) = &mut self.dialog {
            d.own = true;
        }
    }

    /// Small balls showing what player `i` is on.
    fn target_balls(&self, c: &mut Canvas, i: usize, at: [f32; 2]) {
        let p = &self.m.players[i];
        let look = &self.set.look;
        let m = &self.m;
        let slots: Vec<usize> = match m.game {
            Game::NineBall => (1..10).filter(|&k| m.world.balls[k].on_table && NUMBER[k] == m.lowest).collect(),
            g if g.is_snooker() && p.target == ANY => (1..7).collect(),
            g if g.is_snooker() => (1..m.kinds.len()).filter(|&k| m.kinds[k] == p.target).take(1).collect(),
            _ if p.target == OPEN || p.target == ANY => return,
            _ => (1..16).filter(|&k| m.kinds[k] == p.target && m.world.balls[k].on_table).collect(),
        };
        for (n, k) in slots.into_iter().enumerate() {
            let skin = Skin::of(m.game, look, k, m.kinds[k]);
            scene::ball(c, &skin, [at[0] + n as f32 * 16.0, at[1]], 7.0, IDENTITY, [0.0, -0.6], 1.1, 1.0, false);
        }
    }

    /// Potted balls; in practice a click brings one back.
    fn tray(&mut self, ui: &mut Ui, free: bool) {
        let classic = ui.c.classic();
        if !classic {
            ui.panel([5.0, 372.0, 162.0, 342.0]);
        }
        let down: Vec<usize> = (1..self.m.kinds.len())
            .filter(|&i| !self.m.world.balls[i].on_table && !self.sinking.iter().any(|s| s.ball == i))
            .collect();
        let look = self.set.look;
        for (n, &i) in down.iter().enumerate() {
            let step = (296.0 / down.len().max(2) as f32).min(29.0);
            let (p, r) = if classic { ([103.0 + n as f32 * step, 27.0], 12.0) } else { ([27.0 + (n % 4) as f32 * 39.0, 394.0 + (n / 4) as f32 * 40.0], 15.0) };
            ui.c.disc([p[0] + 2.0, p[1] + 3.0], r * 1.2, Blend::Over, [0.0, 0.0, 0.0, 0.7], [0.0, 0.0, 0.0, 0.0]);
            let skin = Skin::of(self.m.game, &look, i, self.m.kinds[i]);
            scene::ball(ui.c, &skin, p, r, IDENTITY, [0.3, -0.6], 1.05, 1.0, true);
            let hand = self.set.mode != Mode::Match && free;
            if hand && ui.clicked([p[0] - r, p[1] - r, r * 2.0, r * 2.0]) {
                let half = self.m.world.table.half_h - 0.5;
                for k in 0..200 {
                    let q = [(k % 20) as f32 * 0.55 * if k % 2 == 0 { 1.0 } else { -1.0 }, (k / 20) as f32 - half / 2.0];
                    let b = &mut self.m.world.balls[i];
                    b.stop();
                    if self.m.try_place(i, q, q, false) {
                        break;
                    }
                }
                ui.sound("dropball2", 0.6);
            }
        }
    }
}

const Q: f32 = std::f32::consts::FRAC_PI_2;

pub fn arrow(ui: &mut Ui) {
    let m = ui.i.mouse;
    ui.c.whole();
    ui.c.sprite("main", Blend::Over, [m[0], m[1], 31.0, 53.0], [36.5, 56.0, 16.5, 28.7], WHITE);
}

/// `back` is the gap between tip and ball in original pixels.
fn draw_cue(c: &mut Canvas, cue: &Cue, w: &World, back: f32) {
    let (dx, dy) = (sin(cue.heading), cos(cue.heading));
    let flat = sin(cue.elevation);
    let b = &w.balls[0];
    let r = scene::radius(w.table.kind);
    let p = px(b.x, b.y);
    // Side spin shows as the cue sliding across the ball.
    let side = cue.tip[0] * r / 16.0;
    let gap = r * (1.0 - (cue.tip[0] / 16.0).powi(2)).max(0.0).sqrt() * flat + back * flat;
    let l = 780.0 * flat.max(0.2);
    let tip = [p[0] - dx * gap - dy * side, p[1] - dy * gap + dx * side];
    let mid = [tip[0] - dx * l / 2.0, tip[1] - dy * l / 2.0];
    let turn = dx.atan2(-dy);
    let u = (3.7 + 20.0 * cue.kind as f32) / 256.0;
    let uv = [u, 0.004, u + 14.0 / 256.0, 0.996];
    let t = c.tex("cues");
    let lift = 5.0 + (1.0 - flat) * 40.0;
    c.turned(t, Blend::Over, [mid[0] - 7.0 + lift * 0.6, mid[1] - l / 2.0 + lift, 14.0, l], uv, [0.0, 0.0, 0.0, 0.35], turn);
    c.turned(t, Blend::Over, [mid[0] - 7.0, mid[1] - l / 2.0, 14.0, l], uv, WHITE, turn);
}

impl Match {
    fn me_mut(&mut self) -> &mut Player {
        let t = self.turn;
        &mut self.players[t]
    }
    /// The first stroke has not touched a ball yet, so the Speed Ball clock waits.
    fn is_break_pending(&self) -> bool {
        self.is_break && self.world.first_hit.is_none()
    }
}

impl Shot {
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let g = Game::ALL.iter().position(|&g| g == self.game).unwrap();
        let (c, w) = (&self.cue, &self.world);
        let mut s = format!("trickshot 1\nworld {g} {} {} {} {}\n", w.cloth, w.cushion, w.plain_cushions as u8, w.contact_override.map_or(-1, |a| a as i32));
        s += &format!("cue {} {} {} {} {} {} {} {} {}\n", c.heading, c.elevation, c.power, c.kind, c.want[0], c.want[1], c.tip[0], c.tip[1], self.forgiving as u8);
        for (b, k) in w.balls.iter().zip(&self.kinds) {
            s += &format!("ball {} {} {} {}\n", k, b.x, b.y, b.on_table as u8);
        }
        std::fs::write(path, s)
    }

    pub fn load(path: &Path) -> Option<Shot> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut it = text.lines();
        (it.next()? == "trickshot 1").then_some(())?;
        let nums = |l: &str| -> Option<Vec<f64>> { l.split(' ').skip(1).map(|v| v.parse().ok()).collect() };
        let (a, c) = (nums(it.next()?)?, nums(it.next()?)?);
        (a.len() == 5 && c.len() == 9).then_some(())?;
        let game = *Game::ALL.get(a[0] as usize)?;
        let mut world = World::new(if game.is_snooker() { Bed::Snooker } else { Bed::Pool });
        (world.cloth, world.cushion) = ((a[1] as usize).min(2), (a[2] as usize).min(2));
        world.plain_cushions = a[3] != 0.0;
        world.contact_override = (a[4] >= 0.0).then_some(a[4] as u16);
        world.balls.clear();
        let mut kinds = Vec::new();
        for l in it {
            let v = nums(l)?;
            (v.len() == 4 && v[1].abs() < 20.0 && v[2].abs() < 20.0).then_some(())?;
            kinds.push(v[0] as Kind);
            let mut b = Body::at(v[1] as f32, v[2] as f32);
            b.on_table = v[3] != 0.0;
            world.balls.push(b);
        }
        let want = match game {
            Game::Snooker => 22,
            Game::MiniSnooker => 17,
            Game::NineBall | Game::SpeedBall => 10,
            _ => 16,
        };
        (kinds.len() == want).then_some(())?;
        let cue = Cue {
            heading: c[0] as u16,
            elevation: (c[1] as u16).min(0x4000),
            power: (c[2] as f32).clamp(MIN_POWER, MAX_POWER),
            kind: (c[3] as usize).min(7),
            want: [c[4] as f32, c[5] as f32],
            tip: [c[6] as f32, c[7] as f32],
        };
        Some(Shot { game, kinds, world, cue, forgiving: c[8] != 0.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The computer's cue turns the short way to its target, without ever swinging back.
    #[test]
    fn the_computers_cue_does_not_shake() {
        let d = Path::new("data");
        let (tx, mut c, i) = (Texts::load(d), Canvas::new(d), Input::default());
        let me = crate::club::Store::open(Path::new("/nonexistent/x")).me().clone();
        let two = vec![Player::new("A", true), Player::new("B", true)];
        let mut p = Play::new(crate::club::house_setup(&me, 3, Game::UsPool, 1, two, 7));
        let mut seen = 0;
        for _ in 0..6000 {
            let before = (p.state, p.cue.heading);
            let ball = p.m.world.balls[0];
            c.clear();
            p.frame(&mut Ui { c: &mut c, i: &i, sounds: &mut Vec::new() }, &tx);
            if let State::Think { plan: Some(plan), .. } = before.0 {
                let left = |h: u16| diff(h, heading_to(&ball, plan.ghost)).abs();
                assert!(left(p.cue.heading) <= left(before.1), "the cue turned away from its target");
                assert!(diff(before.1, p.cue.heading).abs() < 1500, "the cue jumped");
                seen += 1;
            }
        }
        assert!(seen > 300);
    }

    /// Two players and somebody watching, on three computers with uneven delays: whatever happens at the
    /// table, all three end up with the same one, and nobody needs correcting.
    fn together(game: Game, count: usize, seed: u32) {
        let d = Path::new("data");
        let (tx, i) = (Texts::load(d), Input::default());
        let mut c = Canvas::new(d);
        let me = crate::club::Store::open(Path::new("/nonexistent/x")).me().clone();
        let mut rng = crate::sim::Rng(seed);
        let seats: Vec<u64> = (0..count as u64).map(|k| k + 1).collect();
        let mut all: Vec<Play> = (0..=count as u64)
            .map(|k| {
                let who = (0..count).map(|n| Player::new(&format!("P{n}"), false)).collect();
                let mut p = Play::new(crate::club::house_setup(&me, 3, game, 3, who, seed));
                p.shared = Some(Shared::new(k + 1, 1, seats.clone()));
                p
            })
            .collect();
        let mut wire: Vec<VecDeque<(u32, u64, Vec<u8>)>> = vec![VecDeque::new(); count + 1];
        let (mut shots, mut ends) = (0, 0);
        for now in 0..400_000u32 {
            for k in 0..all.len() {
                while wire[k].front().is_some_and(|m| m.0 <= now) {
                    let (_, from, b) = wire[k].pop_front().unwrap();
                    all[k].shared.as_mut().unwrap().inbox.push_back((from, b));
                }
                let p = &mut all[k];
                let mut ui = Ui { c: &mut c, i: &i, sounds: &mut Vec::new() };
                ui.c.clear();
                let quiet = matches!(p.state, State::Aim) && p.sinking.is_empty();
                let decides = p.decider() == Some(k as u64 + 1) && !p.shared.as_ref().unwrap().awaiting;
                if let (true, true, Some(d)) = (quiet, decides, &p.dialog) {
                    let a = d.buttons[rng.next() as usize % d.buttons.len()].1;
                    if a == Act::Finish {
                        ends += 1;
                    }
                    p.choose(a);
                } else if quiet && p.dialog.is_none() && !p.m.over && p.mine() && p.shared.as_ref().unwrap().inbox.is_empty() {
                    let plan = p.m.clone().plan(5, 1);
                    let ball = p.m.world.balls[0];
                    p.cue.heading = plan.as_ref().map_or(rng.next() as u16, |q| heading_to(&ball, q.ghost)).wrapping_add((rng.next() % 200) as u16);
                    p.cue.power = plan.map_or(3.0, |q| q.power).clamp(MIN_POWER, MAX_POWER);
                    p.cue.want = [(rng.next() % 9) as f32 - 4.0, (rng.next() % 9) as f32 - 4.0];
                    if rng.next() % 4 == 0 {
                        p.commit(NOW);
                        p.strike(&mut ui);
                    } else {
                        p.swing(14);
                    }
                    shots += 1;
                }
                p.frame(&mut ui, &tx);
                for b in std::mem::take(&mut p.shared.as_mut().unwrap().outbox) {
                    // The host passes everything on, so everyone sees the same order.
                    let at = now + 2 + rng.next() as u32 % 30;
                    for (n, w) in wire.iter_mut().enumerate().filter(|(n, _)| *n != k) {
                        let after = w.back().map_or(0, |m| m.0);
                        w.push_back(((at + n as u32 * 7).max(after), k as u64 + 1, b.clone()));
                    }
                }
            }
            let settled = wire.iter().all(VecDeque::is_empty) && all.iter().all(|p| matches!(p.state, State::Aim) && p.shared.as_ref().unwrap().inbox.is_empty() && !p.shared.as_ref().unwrap().awaiting);
            if settled {
                assert!(all.iter().all(|p| p.m.pack() == all[0].m.pack()), "{game:?}: the tables differ after {shots} shots");
                if ends > 0 {
                    break;
                }
            }
        }
        assert!(ends > 0, "{game:?}: no end after {shots} shots");
        assert!(all.iter().all(|p| p.shared.as_ref().unwrap().repairs == 0), "{game:?}: corrections were needed");
    }

    #[test]
    fn shared_eight_ball() {
        together(Game::UsPool, 2, 3);
        together(Game::EuroPool, 2, 4);
    }
    #[test]
    fn shared_nine_ball_and_killer() {
        together(Game::NineBall, 2, 5);
        together(Game::Killer, 4, 6);
    }
    #[test]
    fn shared_snooker() {
        together(Game::MiniSnooker, 2, 7);
    }
}
