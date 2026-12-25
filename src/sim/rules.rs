//! Referee: 8-ball (0x41fbb0), 9-ball (0x41f4a0), snooker (0x420980), Killer (0x41f9b0).
use super::physics::World;
use super::trig::{angle, cos, len, sin};
use super::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    UsPool,
    EuroPool,
    NineBall,
    Snooker,
    MiniSnooker,
    Killer,
    SpeedBall,
}

impl Game {
    pub const ALL: [Game; 7] = [
        Game::UsPool,
        Game::EuroPool,
        Game::NineBall,
        Game::Snooker,
        Game::MiniSnooker,
        Game::Killer,
        Game::SpeedBall,
    ];
    pub fn is_8ball(self) -> bool {
        matches!(self, Game::UsPool | Game::EuroPool)
    }
    pub fn is_snooker(self) -> bool {
        matches!(self, Game::Snooker | Game::MiniSnooker)
    }
}

/// What a ball is, and what a player must pot. Same codes for both, as in the original.
pub type Kind = u8;
pub const CUE: Kind = 0;
/// The 8-ball, or black in snooker. (In 9-ball the 9 itself is a `GROUP_B` ball.)
pub const BLACK: Kind = 1;
pub const GROUP_A: Kind = 2;
pub const GROUP_B: Kind = 3;
pub const YELLOW: Kind = 2;
pub const RED: Kind = 3;
pub const GREEN: Kind = 5;
pub const BLUE: Kind = 6;
pub const PINK: Kind = 7;
pub const BROWN: Kind = 8;
/// Any colour after a red, or a group still to be named after the break.
pub const ANY: Kind = 9;
/// 8-ball table still open.
pub const OPEN: Kind = 10;

/// Snooker points of ball `i`.
pub const POINTS: [u8; 22] = [0, 2, 3, 4, 5, 6, 7, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
/// 9-ball number of ball `i`.
pub const NUMBER: [u8; 16] = [0, 1, 6, 7, 5, 9, 4, 2, 3, 8, 10, 11, 12, 13, 14, 15];

/// The twelve switches of the Rule Variations menu, in menu order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EightBall {
    pub four_to_rail: bool,
    pub restart_on_8: bool,
    pub open_after_break: bool,
    pub hit_8_when_open: bool,
    pub nominate_group: bool,
    pub opponent_ball_foul: bool,
    pub must_reach_rail: bool,
    pub cue_in_d: bool,
    pub ball_in_hand: bool,
    pub free_shot: bool,
    pub free_shot_on_8: bool,
    pub nominate_pocket: bool,
}

impl EightBall {
    pub const fn from_bits(b: [u8; 12]) -> Self {
        EightBall {
            four_to_rail: b[0] != 0,
            restart_on_8: b[1] != 0,
            open_after_break: b[2] != 0,
            hit_8_when_open: b[3] != 0,
            nominate_group: b[4] != 0,
            opponent_ball_foul: b[5] != 0,
            must_reach_rail: b[6] != 0,
            cue_in_d: b[7] != 0,
            ball_in_hand: b[8] != 0,
            free_shot: b[9] != 0,
            free_shot_on_8: b[10] != 0,
            nominate_pocket: b[11] != 0,
        }
    }
    pub fn switches(&mut self) -> [&mut bool; 12] {
        [
            &mut self.four_to_rail,
            &mut self.restart_on_8,
            &mut self.open_after_break,
            &mut self.hit_8_when_open,
            &mut self.nominate_group,
            &mut self.opponent_ball_foul,
            &mut self.must_reach_rail,
            &mut self.cue_in_d,
            &mut self.ball_in_hand,
            &mut self.free_shot,
            &mut self.free_shot_on_8,
            &mut self.nominate_pocket,
        ]
    }
}

/// Default US and European rules, from the original's settings block at 0x458fb8.
pub const US_RULES: EightBall = EightBall::from_bits([1, 1, 1, 1, 0, 0, 0, 0, 1, 0, 0, 1]);
pub const EURO_RULES: EightBall = EightBall::from_bits([0, 0, 0, 0, 1, 1, 0, 1, 0, 1, 0, 1]);
/// House rules of the eight chat rooms and the Trickshot final.
pub const ROOM_RULES: [[u8; 12]; 9] = [
    [0, 0, 0, 0, 1, 1, 0, 1, 0, 1, 0, 0],
    [1, 1, 1, 1, 0, 0, 0, 0, 1, 0, 0, 1],
    [1, 0, 1, 0, 0, 1, 1, 0, 1, 0, 0, 1],
    [0, 1, 0, 1, 0, 0, 0, 0, 1, 1, 1, 1],
    [1, 1, 0, 1, 1, 0, 1, 0, 1, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1],
    [1, 1, 0, 0, 0, 1, 1, 0, 1, 0, 0, 1],
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 1],
    [1, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1],
];

/// The referee's fouls, in the order of the original's text file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Foul {
    WeakBreak,
    NoRail,
    HitNothing,
    CuePotted,
    WrongGroupFirst,
    BlackFirst,
    PottedOpponent,
    IllegalBlack,
    WrongPocket,
    IllegalFirst,
    IllegalPot,
    NotLowest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// Nothing to announce; see `Match::turn` for who plays.
    Play,
    Foul(Foul),
    /// 8-ball went down on the break and the house rule restarts the rack.
    Restart,
    /// Level scores after the final black: it is respotted.
    BlackAgain,
    /// Killer: this player just lost the last life.
    Out(u8),
    /// The frame is over, with the reason when a foul decided it.
    Won(Option<Foul>),
}

#[derive(Clone, Debug)]
pub struct Player {
    pub name: String,
    pub computer: bool,
    /// What this player must pot now.
    pub target: Kind,
    pub free_ball: bool,
    pub free_shot: bool,
    pub ball_in_hand: bool,
    pub lives: u8,
    pub score: u8,
    pub run: u8,
    pub best_run: u8,
    pub frames: u8,
    pub cue: usize,
    /// Computer skill 0..=5.
    pub skill: u8,
    /// Computer's taste for hard shots, 0..=255.
    pub force: u8,
}

impl Player {
    pub fn new(name: &str, computer: bool) -> Self {
        Player {
            name: name.into(),
            computer,
            target: OPEN,
            free_ball: false,
            free_shot: false,
            ball_in_hand: false,
            lives: 0,
            score: 0,
            run: 0,
            best_run: 0,
            frames: 0,
            cue: 1,
            skill: 2,
            force: 0,
        }
    }
}

/// Placement the next player gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    None,
    Pending,
}

#[derive(Clone, Debug)]
pub struct Match {
    pub game: Game,
    pub world: World,
    /// Type of each ball, parallel to `world.balls`.
    pub kinds: Vec<Kind>,
    /// Snooker colours that must return to the table.
    pub respot: Vec<bool>,
    pub players: Vec<Player>,
    pub turn: usize,
    pub is_break: bool,
    pub placement: Placement,
    pub over: bool,
    pub winner: Option<usize>,
    pub rules: EightBall,
    pub killer: [bool; 2],
    pub nominated: Option<u8>,
    pub must_nominate: bool,
    /// Lowest 9-ball number on the table.
    pub lowest: u8,
    pub reds_gone: bool,
    pub clearance: bool,
    pub red_potted: bool,
    /// Points still on the table in snooker.
    pub left: u8,
    pub foul_value: u8,
    /// 60 Hz frames spent, for Speed Ball.
    pub clock: u32,
    pub rng: Rng,
}

impl Match {
    pub fn next_player(&self) -> usize {
        (self.turn + 1) % self.players.len()
    }

    pub fn me(&self) -> &Player {
        &self.players[self.turn]
    }

    pub fn potted_count(&self) -> u8 {
        self.world.balls[1..].iter().filter(|b| b.potted).count() as u8
    }

    /// May the player to move hit ball `i` first?
    pub fn legal(&self, i: usize) -> bool {
        let (me, kind) = (self.me(), self.kinds[i]);
        match self.game {
            Game::UsPool | Game::EuroPool if me.target == OPEN || me.target == ANY => kind != BLACK,
            Game::UsPool | Game::EuroPool => kind == me.target,
            Game::NineBall => NUMBER[i] == self.lowest,
            Game::Snooker | Game::MiniSnooker if me.free_ball => true,
            Game::Snooker | Game::MiniSnooker if me.target == ANY => kind != RED,
            Game::Snooker | Game::MiniSnooker => kind == me.target,
            _ => true,
        }
    }

    /// Judges the shot that just ended and hands the table to the next player.
    pub fn judge(&mut self) -> Call {
        let call = match self.game {
            Game::UsPool | Game::EuroPool => self.judge_8ball(),
            Game::NineBall => self.judge_9ball(),
            Game::Snooker | Game::MiniSnooker => self.judge_snooker(),
            Game::Killer => self.judge_killer(),
            Game::SpeedBall => self.judge_speed(),
        };
        if self.over && self.players.len() == 2 && !matches!(self.game, Game::Killer | Game::SpeedBall) {
            if let Some(w) = self.winner {
                self.players[w].frames += 1;
            }
        }
        call
    }

    /// Clears the shot record so the next shot starts clean.
    pub fn end_shot(&mut self) {
        for b in &mut self.world.balls {
            b.potted = false;
            b.cushioned = false;
        }
        if self.world.first_hit.take().is_some() {
            self.is_break = false;
        }
        self.nominated = None;
    }

    fn win(&mut self, who: usize, why: Option<Foul>) -> Call {
        self.over = true;
        self.winner = Some(who);
        Call::Won(why)
    }

    fn on_table(&self, kind: Kind) -> bool {
        (1..self.kinds.len()).any(|i| self.world.balls[i].on_table && self.kinds[i] == kind)
    }

    /// Foul in 8-ball: the other player gets whatever the house rules award.
    fn concede(&mut self, foul: Foul) -> Call {
        let was_break = self.is_break;
        if foul != Foul::WeakBreak {
            self.players[self.turn].free_shot = false;
        }
        self.turn = 1 - self.turn;
        let next = &mut self.players[self.turn];
        next.free_shot = if foul != Foul::WeakBreak && next.target == BLACK {
            self.rules.free_shot_on_8
        } else {
            self.rules.free_shot
        };
        if self.rules.ball_in_hand && !(foul == Foul::CuePotted && was_break) {
            next.ball_in_hand = true;
        }
        if foul == Foul::CuePotted {
            self.placement = Placement::Pending;
        }
        Call::Foul(foul)
    }

    fn judge_8ball(&mut self) -> Call {
        let me = self.me().clone();
        let r = self.rules;
        let first = self.world.first_hit.map(|i| (i as usize, self.kinds[i as usize]));
        let rails = self.world.balls[1..].iter().filter(|b| b.cushioned).count();
        let (mut own, mut theirs, mut black_ok, mut black_bad, mut wrong_pocket) = (false, false, false, false, false);
        let cue_down = self.world.balls[0].potted;
        for (i, b) in self.world.balls.iter().enumerate().skip(1).filter(|(_, b)| b.potted) {
            match self.kinds[i] {
                BLACK if cue_down => black_bad = true,
                BLACK if self.is_break => black_ok = true,
                BLACK if first.is_some_and(|f| f.0 == i) && self.potted_count() < 2 && me.target == BLACK => {
                    if !r.nominate_pocket || Some(b.pocket) == self.nominated {
                        black_ok = true
                    } else {
                        wrong_pocket = true
                    }
                }
                BLACK => black_bad = true,
                k if me.free_shot || me.target == OPEN || k == me.target => own = true,
                _ => theirs = true,
            }
        }
        let (mut hit_own, mut hit_theirs, mut hit_black) = (false, false, false);
        match first {
            Some((_, BLACK)) => {
                hit_own = me.target == BLACK || r.hit_8_when_open && me.target == OPEN;
                hit_black = !hit_own;
            }
            Some((_, k)) => {
                hit_own = me.target == OPEN || k == me.target || me.free_shot;
                hit_theirs = !hit_own;
            }
            None => {}
        }
        let turn = self.turn;
        self.players[turn].ball_in_hand = false;
        let call = if black_bad {
            self.turn = 1 - turn;
            self.win(self.turn, Some(Foul::IllegalBlack))
        } else if wrong_pocket {
            self.turn = 1 - turn;
            self.win(self.turn, Some(Foul::WrongPocket))
        } else if cue_down {
            self.concede(Foul::CuePotted)
        } else if hit_theirs {
            self.concede(Foul::WrongGroupFirst)
        } else if hit_black {
            self.concede(Foul::BlackFirst)
        } else if theirs && (r.opponent_ball_foul || !own) {
            self.concede(Foul::PottedOpponent)
        } else if r.four_to_rail && self.is_break && !own && rails <= 3 {
            self.concede(Foul::WeakBreak)
        } else if first.is_none() {
            self.concede(Foul::HitNothing)
        } else if r.must_reach_rail && !self.world.balls[0].cushioned && rails == 0 && !own && !black_ok {
            self.concede(Foul::NoRail)
        } else if black_ok {
            if self.is_break && r.restart_on_8 {
                Call::Restart
            } else {
                self.win(turn, None)
            }
        } else if !own {
            if hit_own {
                if !me.free_shot {
                    self.turn = 1 - turn;
                }
                self.players[self.turn].free_shot = false;
            }
            Call::Play
        } else {
            if !(self.is_break && r.open_after_break) && me.target == OPEN {
                let down = |k| (1..self.kinds.len()).any(|i| self.world.balls[i].potted && self.kinds[i] == k);
                match (down(GROUP_A), down(GROUP_B)) {
                    (true, false) => self.assign(turn, GROUP_A),
                    (false, true) => self.assign(turn, GROUP_B),
                    _ => {}
                }
            }
            Call::Play
        };
        self.promote_to_black();
        if self.players[self.turn].ball_in_hand {
            self.placement = Placement::Pending;
        }
        if self.is_break && r.nominate_group && first.is_some() && self.me().target == OPEN {
            self.players.iter_mut().for_each(|p| p.target = ANY);
        }
        self.must_nominate = !self.over && self.me().target == BLACK && r.nominate_pocket;
        call
    }

    /// Gives `who` a group and the opponent the other one.
    pub fn assign(&mut self, who: usize, kind: Kind) {
        self.players[who].target = kind;
        self.players[1 - who].target = GROUP_A + GROUP_B - kind;
    }

    fn promote_to_black(&mut self) {
        if self.players[0].target == OPEN {
            let other = match (self.on_table(GROUP_A), self.on_table(GROUP_B)) {
                (true, true) => return,
                (true, false) => GROUP_A,
                (false, true) => GROUP_B,
                (false, false) => BLACK,
            };
            let t = self.turn;
            self.players[t].target = BLACK;
            self.players[1 - t].target = other;
        }
        for i in 0..2 {
            if !self.on_table(self.players[i].target) {
                self.players[i].target = BLACK;
                if !self.rules.free_shot_on_8 {
                    self.players[i].free_shot = false;
                }
            }
        }
    }

    fn judge_9ball(&mut self) -> Call {
        let first = self.world.first_hit.map_or(0, |i| i as usize);
        let wrong = self.lowest < NUMBER[first];
        let rails = self.world.balls[1..].iter().filter(|b| b.cushioned).count();
        let down = |k: &dyn Fn(Kind) -> bool| (1..self.kinds.len()).any(|i| self.world.balls[i].potted && k(self.kinds[i]));
        let (own, nine) = (down(&|k| k == BLACK || k == GROUP_A), down(&|k| k == GROUP_B));
        let (turn, was_break) = (self.turn, self.is_break);
        self.players[turn].ball_in_hand = false;
        let foul = if self.world.balls[0].potted {
            Some(Foul::CuePotted)
        } else if was_break && !own && rails <= 3 {
            Some(Foul::WeakBreak)
        } else if first == 0 {
            Some(Foul::HitNothing)
        } else if wrong {
            Some(Foul::NotLowest)
        } else {
            None
        };
        let call = match foul {
            Some(f) => {
                if matches!(f, Foul::CuePotted | Foul::NotLowest) && !self.world.balls[5].on_table {
                    self.respot_nine();
                }
                self.turn = 1 - turn;
                if !(f == Foul::CuePotted && was_break) {
                    self.players[1 - turn].ball_in_hand = true;
                }
                if f != Foul::WeakBreak {
                    self.placement = Placement::Pending;
                }
                Call::Foul(f)
            }
            None if nine => self.win(turn, None),
            None => {
                if !own {
                    self.turn = 1 - turn;
                }
                Call::Play
            }
        };
        self.find_lowest();
        call
    }

    pub fn find_lowest(&mut self) {
        self.lowest = (1..self.kinds.len()).filter(|&i| self.world.balls[i].on_table).map(|i| NUMBER[i]).min().unwrap_or(9).min(9);
    }

    fn judge_killer(&mut self) -> Call {
        let [cue_costs, bonus] = self.killer;
        let (n, me, down) = (self.potted_count(), self.turn, !self.world.balls[0].on_table);
        if !down && bonus && n > 1 {
            self.players[me].lives += n - 1;
        }
        let mut call = Call::Play;
        // The break is free unless the cue ball goes down.
        if cue_costs && down || !self.is_break && n == 0 && !down {
            self.players[me].lives = self.players[me].lives.saturating_sub(1);
            if self.players[me].lives == 0 {
                call = Call::Out(me as u8);
            }
        }
        if !(self.is_break && n == 0 && !down) {
            while self.players.iter().any(|p| p.lives > 0) {
                self.turn = self.next_player();
                if self.players[self.turn].lives > 0 {
                    break;
                }
            }
        }
        let alive: Vec<usize> = (0..self.players.len()).filter(|&i| self.players[i].lives > 0).collect();
        if let [last] = alive[..] {
            self.turn = last;
            return self.win(last, None);
        }
        call
    }

    fn judge_speed(&mut self) -> Call {
        if self.is_break || self.world.balls[1..].iter().any(|b| b.on_table) {
            return Call::Play;
        }
        self.win(0, None)
    }

    fn pass_table(&mut self) {
        let p = &mut self.players[self.turn];
        p.best_run = p.best_run.max(p.run);
        p.run = 0;
        self.turn = 1 - self.turn;
    }

    fn judge_snooker(&mut self) -> Call {
        self.reds_gone |= !self.on_table(RED);
        let me = self.me().clone();
        let (mut fine, mut score, mut free) = (4u8, 0u8, 0u8);
        let (mut hit_own, mut hit_wrong, mut own, mut wrong, mut final_black) = (false, false, false, false, false);
        for i in 1..self.kinds.len() {
            let (kind, pts, potted) = (self.kinds[i], POINTS[i], self.world.balls[i].potted);
            if kind == me.target {
                fine = fine.max(pts);
            }
            if self.world.first_hit == Some(i as u8) {
                if kind == me.target || me.free_ball {
                    hit_own = true;
                } else {
                    hit_wrong = true;
                    fine = fine.max(pts);
                }
            }
            if potted {
                if me.free_ball {
                    own = true;
                    free = value_of(me.target);
                } else if kind == me.target {
                    own = true;
                    score += pts;
                } else {
                    wrong = true;
                    fine = fine.max(pts);
                }
                final_black |= kind == BLACK && me.target == BLACK && self.clearance;
            }
        }
        self.foul_value = fine;
        let foul = if wrong {
            Some(Foul::IllegalPot)
        } else if hit_wrong {
            Some(Foul::IllegalFirst)
        } else if self.world.balls[0].potted {
            Some(Foul::CuePotted)
        } else if self.world.first_hit.is_none() {
            Some(Foul::HitNothing)
        } else {
            None
        };
        let turn = self.turn;
        let mut call = Call::Play;
        if let Some(f) = foul {
            if !self.reds_gone {
                self.players[turn].target = RED;
            }
            self.pass_table();
            self.players[1 - turn].score = self.players[1 - turn].score.wrapping_add(fine);
            call = Call::Foul(f);
        } else if own {
            let gained = if free == 0 || score != 0 { score } else { free };
            let p = &mut self.players[turn];
            p.score = p.score.wrapping_add(gained);
            p.run = p.run.wrapping_add(gained);
            if p.target == RED {
                self.red_potted = true;
                p.target = ANY;
            } else if !self.clearance {
                p.target = RED;
            } else if let Some(i) = (1..self.kinds.len()).find(|&i| self.kinds[i] == me.target) {
                self.respot[i] = false;
                if !self.world.balls[i].on_table {
                    let next = match me.target {
                        BLACK | PINK => BLACK,
                        YELLOW => GREEN,
                        GREEN => BROWN,
                        BROWN => BLUE,
                        BLUE => PINK,
                        _ => score,
                    };
                    self.players.iter_mut().for_each(|p| p.target = next);
                }
            }
        } else if hit_own {
            if !self.reds_gone {
                self.players[turn].target = RED;
            }
            self.pass_table();
        }
        if final_black {
            if self.players[0].score == self.players[1].score {
                self.pass_table();
                self.turn = (self.rng.next() & 1) as usize;
                self.respot[6] = true;
                self.placement = Placement::Pending;
                call = Call::BlackAgain;
            } else {
                let who = (self.players[0].score <= self.players[1].score) as usize;
                self.pass_table();
                call = self.win(who, None);
            }
        }
        self.left = 0;
        if !self.reds_gone || self.red_potted || self.players.iter().all(|p| p.target != RED) {
            if !self.clearance && self.me().target != RED || self.red_potted {
                self.left = 7;
            }
        } else {
            self.players.iter_mut().for_each(|p| p.target = YELLOW);
            self.clearance = true;
        }
        self.red_potted = false;
        for i in 1..self.kinds.len() {
            if self.world.balls[i].on_table || self.respot[i] {
                self.left += POINTS[i] + if self.kinds[i] == RED { 7 } else { 0 };
            }
        }
        self.players.iter_mut().for_each(|p| p.free_ball = false);
        if foul.is_some() && self.world.balls[0].on_table && self.snookered() {
            let t = self.turn;
            self.players[t].free_ball = true;
        }
        call
    }

    /// Foul strokes `who` needs: how many 7-point fouls short of a possible win.
    pub fn snookers_needed(&self, who: usize) -> u8 {
        let gap = self.players[1 - who].score as i32 - self.players[who].score as i32;
        let short = gap - self.left as i32 + 1;
        if gap > self.left as i32 { ((short + 6) / 7) as u8 } else { 0 }
    }

    /// True when no legal ball can be hit on both of its edges in a straight line (0x420680).
    pub fn snookered(&self) -> bool {
        let w = &self.world;
        let (cue, d, r) = (&w.balls[0], w.table.ball, w.table.radius());
        !(1..w.balls.len()).any(|i| {
            w.balls[i].on_table
                && self.legal(i)
                && (0..8u32).all(|k| {
                    let a = (k * 0x2000) as u16;
                    let dx = d * sin(a) + w.balls[i].x - cue.x;
                    let dy = d * cos(a) + w.balls[i].y - cue.y;
                    let h = angle(dx, dy);
                    let (sx, sy) = (r * sin(h) * 0.2, r * cos(h) * 0.2);
                    let (mut x, mut y, mut left) = (cue.x, cue.y, len(dx, dy));
                    while left > 0.0 {
                        x += sx;
                        y += sy;
                        let hit = (1..w.balls.len()).any(|j| {
                            let b = &w.balls[j];
                            b.on_table && j != i && !self.legal(j) && {
                                let (ex, ey) = (b.x - x, b.y - y);
                                ex * ex + ey * ey < d * d
                            }
                        });
                        if hit {
                            return false;
                        }
                        left -= r * 0.2;
                    }
                    true
                })
        })
    }
}

fn value_of(target: Kind) -> u8 {
    match target {
        BLACK => 7,
        YELLOW => 2,
        RED => 1,
        GREEN => 3,
        BLUE => 5,
        PINK => 6,
        BROWN => 4,
        _ => 0,
    }
}
