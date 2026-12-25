//! Membership, unlocks and settings, the simulated chat rooms, and tournaments.
use crate::gfx::{blend_colors, Finish, SAME};
use crate::play::{Mode, Setup};
use crate::scene::Look;
use crate::sim::ai::SKILL;
use crate::sim::rules::*;
use crate::sim::Rng;
use crate::texts::{fill, Texts};
use std::path::{Path, PathBuf};

/// Room whose membership you win by beating each room's boss (0x459fe1).
pub const NEXT_ROOM: [usize; 8] = [3, 4, 6, 7, 2, 0, 6, 1];
/// Extra baize for winning each room's tournament, counted from the ninth (0x459fe0).
const PRIZE: [usize; 8] = [3, 0, 2, 5, 4, 7, 1, 6];
/// House cloth and cushion speeds (0x459ff0).
const SPEED: [[usize; 2]; 8] = [[0, 0], [2, 0], [2, 2], [2, 2], [1, 1], [1, 1], [0, 0], [0, 2]];
pub const FIRST_ROOM: usize = 5;
pub const VIP: usize = 6;
/// Tournament index of the Trickshot final.
pub const FINAL: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub difficulty: u8,
    pub count: u8,
    pub baize: [u8; 2],
    pub finish: [u8; 2],
    pub cue: u8,
    pub page: u8,
    pub us_set: u8,
    pub euro_set: u8,
    pub lamp: bool,
    pub shine: bool,
    pub table_disco: bool,
    pub table_smoke: bool,
    pub disco: u8,
    pub strobe: bool,
    pub lasers: bool,
    pub smoke: u8,
    /// The original disc has no music, so none plays; the three music settings only keep their places in the save.
    pub menu_music: bool,
    pub game_music: bool,
    pub volume: u8,
    pub cushion: u8,
    pub cloth: u8,
    pub control: u8,
    pub chalk: bool,
    pub us: EightBall,
    pub euro: EightBall,
    pub killer: [bool; 2],
    /// 0 wide, 1 the original 4:3, 2 the original drawn out to the whole screen.
    pub view: u8,
    pub window: bool,
    /// 0 automatic, 1 Vulkan, 2 OpenGL.
    pub renderer: u8,
    /// Pixels drawn against pixels shown: see `QUALITY`.
    pub quality: u8,
    pub vsync: bool,
    pub fps: bool,
    pub glow: u8,
    pub vignette: u8,
    pub grain: u8,
    pub sharpen: u8,
    pub retro: u8,
    pub filter: u8,
    pub bright: u8,
    pub contrast: u8,
    pub colour: u8,
    pub trails: bool,
    pub dust: bool,
    /// Guide line past the first ball: 0 as the difficulty says, 1 always, 2 never.
    pub help: u8,
    /// The computers' turns: 0 normal, 1 twice as fast, 2 four times.
    pub hurry: u8,
    pub music: u8,
    /// Silent while another window is in front.
    pub hush: bool,
}

pub const QUALITY: [f32; 5] = [0.5, 0.75, 1.0, 1.5, 2.0];

impl Options {
    pub fn finish(&self) -> Finish {
        let steps = |v: u8, k: f32| 1.0 + (v as f32 - 2.0) * k;
        let grey = |s: f32| {
            let l = [0.299 * (1.0 - s), 0.587 * (1.0 - s), 0.114 * (1.0 - s)];
            std::array::from_fn(|i| std::array::from_fn(|j| if j == 3 { 0.0 } else { l[j] + if i == j { s } else { 0.0 } }))
        };
        let gain = |c: [f32; 3], lift: [f32; 3]| std::array::from_fn(|i| std::array::from_fn(|j| if j == i { c[i] } else if j == 3 { lift[i] } else { 0.0 }));
        let mix = |m: [[f32; 3]; 3]| m.map(|r| [r[0], r[1], r[2], 0.0]);
        let filter = match self.filter {
            1 => gain([1.08, 1.0, 0.86], [0.012, 0.0, 0.0]),
            2 => gain([0.88, 1.0, 1.12], [0.0, 0.0, 0.015]),
            3 => blend_colors(grey(1.35), gain([1.04; 3], [-0.015; 3])),
            4 => blend_colors(grey(0.0), gain([1.15; 3], [-0.05; 3])),
            5 => mix([[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]]),
            6 => blend_colors(grey(0.8), gain([1.1, 0.92, 1.18], [0.02, 0.0, 0.05])),
            // Differences lost to red-green and blue-yellow colour blindness, moved to where they can be seen.
            7 => mix([[1.0, 0.0, 0.0], [0.7 * (1.0 - 0.567), 1.0 - 0.7 * 0.433, 0.0], [0.7 * (1.0 - 0.567), -0.7 * 0.433, 1.0]]),
            8 => mix([[1.0 - 0.7 * 0.3, 0.7 * 0.3, 0.0], [0.0, 1.0, 0.0], [-0.7 * 0.7, 0.7 * 0.7, 1.0]]),
            9 => mix([[1.0, 0.7 * -0.475, 0.7 * 0.475], [0.0, 1.0 - 0.7 * 0.475, 0.7 * 0.475], [0.0, 0.0, 1.0]]),
            _ => SAME,
        };
        let (b, c) = (steps(self.bright, 0.12), steps(self.contrast, 0.12));
        let m = blend_colors(blend_colors(filter, grey(steps(self.colour, 0.25))), gain([b * c; 3], [(1.0 - c) * 0.4; 3]));
        Finish {
            scale: QUALITY[self.quality as usize],
            glow: [0.0, 0.45, 0.9][self.glow as usize],
            vignette: [0.0, 0.45, 0.85][self.vignette as usize],
            grain: [0.0, 0.05, 0.11][self.grain as usize],
            sharpen: [0.0, 0.35, 0.8][self.sharpen as usize],
            retro: self.retro,
            colors: m,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            difficulty: 1,
            count: 0,
            baize: [26, 8],
            finish: [5, 5],
            cue: 5,
            page: 0,
            us_set: 5,
            euro_set: 5,
            lamp: true,
            shine: true,
            table_disco: false,
            table_smoke: false,
            disco: 2,
            strobe: true,
            lasers: true,
            smoke: 2,
            menu_music: true,
            game_music: true,
            volume: 3,
            cushion: 1,
            cloth: 1,
            control: 0,
            chalk: true,
            us: US_RULES,
            euro: EURO_RULES,
            killer: [true, false],
            view: 0,
            window: false,
            renderer: 0,
            quality: 2,
            vsync: true,
            fps: false,
            glow: 1,
            vignette: 0,
            grain: 0,
            sharpen: 0,
            retro: 0,
            filter: 0,
            bright: 2,
            contrast: 2,
            colour: 2,
            trails: false,
            dust: true,
            help: 0,
            hurry: 0,
            music: 2,
            hush: true,
        }
    }
}

impl Options {
    fn numbers(&mut self) -> [&mut u8; 16] {
        let [b0, b1] = &mut self.baize;
        let [f0, f1] = &mut self.finish;
        [
            &mut self.difficulty, &mut self.count, b0, b1, f0, f1, &mut self.cue, &mut self.page, &mut self.us_set,
            &mut self.euro_set, &mut self.disco, &mut self.smoke, &mut self.volume, &mut self.cushion, &mut self.cloth, &mut self.control,
        ]
    }
    fn switches(&mut self) -> Vec<&mut bool> {
        let [k0, k1] = &mut self.killer;
        let mut v = vec![
            &mut self.lamp, &mut self.shine, &mut self.table_disco, &mut self.table_smoke, &mut self.strobe, &mut self.lasers,
            &mut self.menu_music, &mut self.game_music, &mut self.chalk, k0, k1,
        ];
        v.extend(self.us.switches());
        v.extend(self.euro.switches());
        v
    }
    /// Settings the original did not have; kept apart so that older saves still read right.
    fn extras(&mut self) -> [&mut u8; 14] {
        [
            &mut self.view, &mut self.renderer, &mut self.quality, &mut self.glow, &mut self.vignette, &mut self.grain, &mut self.sharpen,
            &mut self.retro, &mut self.filter, &mut self.bright, &mut self.contrast, &mut self.colour, &mut self.help, &mut self.hurry,
        ]
    }
    const MOST: [u8; 14] = [2, 2, 4, 2, 2, 2, 2, 2, 9, 4, 4, 4, 2, 2];
    fn extra_switches(&mut self) -> [&mut bool; 6] {
        [&mut self.window, &mut self.vsync, &mut self.fps, &mut self.trails, &mut self.dust, &mut self.hush]
    }
    const LIMITS: [u8; 16] = [2, 2, 87, 87, 7, 7, 7, 2, 7, 7, 3, 3, 3, 2, 2, 3];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Unlocks {
    /// Card for each room: 0 none, 1 standard, 2 silver, 3 gold.
    pub card: [u8; 8],
    /// Tournaments: 0 shut, 1 open, 2 won.
    pub cups: [u8; 9],
    pub cue: [bool; 8],
    pub finish: [bool; 8],
    pub baize: [bool; 24],
    pub us: [bool; 8],
    pub euro1: [bool; 8],
    pub euro2: [bool; 8],
}

impl Default for Unlocks {
    fn default() -> Self {
        let first: [bool; 8] = std::array::from_fn(|i| i == FIRST_ROOM);
        Unlocks {
            card: first.map(|b| b as u8),
            cups: std::array::from_fn(|i| (i == FIRST_ROOM) as u8),
            cue: first,
            finish: first,
            baize: std::array::from_fn(|i| i == FIRST_ROOM || i >= 16),
            us: first,
            euro1: first,
            euro2: [false, false, false, false, true, false, false, true],
        }
    }
}

impl Unlocks {
    /// Beating a room's boss (0x41f230).
    pub fn beat_boss(&mut self, room: usize) {
        self.card[room] = self.card[room].max(2);
        if room == VIP {
            self.cups[FINAL] = self.cups[FINAL].max(1);
            return;
        }
        let r = NEXT_ROOM[room];
        self.card[r] = self.card[r].max(1);
        self.cups[r] = self.cups[r].max(1);
        for list in [&mut self.cue, &mut self.finish, &mut self.us, &mut self.euro1] {
            list[r] = true;
        }
        self.baize[r] = true;
    }
    pub fn win_cup(&mut self, cup: usize) {
        self.cups[cup] = 2;
        if cup == FINAL {
            self.card = [3; 8];
        } else {
            self.baize[8 + PRIZE[cup]] = true;
        }
    }
    /// Speed Ball bonuses at 61, 51, 46 and 41 seconds.
    pub fn speed(&mut self, frames: u32) {
        for (k, limit) in [0xe4c, 0xbf4, 0xac8, 0x99c].into_iter().enumerate() {
            self.euro2[k] |= frames < limit;
        }
    }
    fn lists(&mut self) -> [&mut [bool]; 6] {
        [&mut self.cue, &mut self.finish, &mut self.baize, &mut self.us, &mut self.euro1, &mut self.euro2]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    pub female: bool,
    pub born: String,
    /// Choices on the More Details page.
    pub details: [u8; 10],
    pub options: Options,
    pub unlocks: Unlocks,
    pub stars: [u8; 8],
    pub alias: String,
}

impl Member {
    pub fn new(name: &str) -> Self {
        Member {
            name: name.into(),
            female: false,
            born: "01/01/2000".into(),
            details: [0; 10],
            options: Options::default(),
            unlocks: Unlocks::default(),
            stars: [1; 8],
            alias: name.into(),
        }
    }

    fn write(&self) -> String {
        let mut m = self.clone();
        let join = |v: Vec<String>| v.join(" ");
        let bits = |v: &[bool]| join(v.iter().map(|&b| (b as u8).to_string()).collect());
        let nums = |v: &[u8]| join(v.iter().map(u8::to_string).collect());
        let mut s = format!("name={}\nalias={}\nborn={}\nfemale={}\n", self.name, self.alias, self.born, self.female as u8);
        s += &format!("details={}\nstars={}\ncard={}\ncups={}\n", nums(&self.details), nums(&self.stars), nums(&self.unlocks.card), nums(&self.unlocks.cups));
        s += &format!("numbers={}\n", join(m.options.numbers().iter().map(|n| n.to_string()).collect()));
        s += &format!("switches={}\n", join(m.options.switches().iter().map(|b| (**b as u8).to_string()).collect()));
        s += &format!("extras={} {}\n", join(m.options.extras().iter().map(|n| n.to_string()).collect()), m.options.music);
        s += &format!("extraswitches={}\n", join(m.options.extra_switches().iter().map(|b| (**b as u8).to_string()).collect()));
        for (i, l) in m.unlocks.lists().iter().enumerate() {
            s += &format!("unlock{i}={}\n", bits(l));
        }
        s
    }

    fn read(text: &str) -> Self {
        let mut m = Member::new("Player1");
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let n: Vec<u8> = v.split(' ').filter_map(|w| w.parse().ok()).collect();
            let copy = |to: &mut [u8], max: u8| to.iter_mut().zip(&n).for_each(|(a, b)| *a = (*b).min(max));
            match k {
                "name" => m.name = v.into(),
                "alias" => m.alias = v.into(),
                "born" => m.born = v.into(),
                "female" => m.female = v == "1",
                "details" => copy(&mut m.details, 30),
                "stars" => copy(&mut m.stars, 5),
                "card" => copy(&mut m.unlocks.card, 3),
                "cups" => copy(&mut m.unlocks.cups, 2),
                "numbers" => m.options.numbers().into_iter().zip(&n).zip(Options::LIMITS).for_each(|((a, b), l)| *a = (*b).min(l)),
                "extras" => {
                    m.options.extras().into_iter().zip(&n).zip(Options::MOST).for_each(|((a, b), l)| *a = (*b).min(l));
                    m.options.music = n.get(14).map_or(2, |v| (*v).min(3));
                }
                "extraswitches" => m.options.extra_switches().into_iter().zip(&n).for_each(|(a, b)| *a = *b != 0),
                "switches" => m.options.switches().into_iter().zip(&n).for_each(|(a, b)| *a = *b != 0),
                _ => {
                    if let Some(i) = k.strip_prefix("unlock").and_then(|i| i.parse::<usize>().ok()).filter(|&i| i < 6) {
                        m.unlocks.lists()[i].iter_mut().zip(&n).for_each(|(a, b)| *a = *b != 0);
                    }
                }
            }
        }
        m
    }
}

/// Everything kept between runs.
pub struct Store {
    dir: PathBuf,
    pub members: Vec<Member>,
    pub current: usize,
    /// Name and frames, fastest first.
    pub speed: Vec<(String, u32)>,
    pub breaks: Vec<(String, u32)>,
}

impl Store {
    pub fn open(dir: &Path) -> Self {
        let read = |n: &str| std::fs::read_to_string(dir.join(n)).ok();
        let table = |n: &str| -> Vec<(String, u32)> {
            let t = read(n).unwrap_or_default();
            t.lines().filter_map(|l| l.split_once(' ')).filter_map(|(v, n)| Some((n.into(), v.parse().ok()?))).collect()
        };
        let mut members: Vec<Member> = (0..8).map_while(|i| read(&format!("member{i}.txt"))).map(|t| Member::read(&t)).collect();
        if members.is_empty() {
            members.push(Member::new("Player1"));
        }
        let current = read("current.txt").and_then(|t| t.trim().parse().ok()).filter(|&i: &usize| i < members.len()).unwrap_or(0);
        Store { dir: dir.into(), members, current, speed: table("speedball.txt"), breaks: table("breaks.txt") }
    }
    pub fn me(&mut self) -> &mut Member {
        &mut self.members[self.current]
    }
    pub fn folder(&self) -> &Path {
        &self.dir
    }
    pub fn shot(&self, slot: usize) -> PathBuf {
        self.dir.join("shots").join(format!("shot{slot}.txt"))
    }
    /// Writes to a side file first, so a crash cannot leave half a save.
    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(self.dir.join("shots"))?;
        let put = |n: String, s: String| {
            let tmp = self.dir.join(format!("{n}.new"));
            std::fs::write(&tmp, s)?;
            std::fs::rename(tmp, self.dir.join(n))
        };
        for (i, m) in self.members.iter().enumerate() {
            put(format!("member{i}.txt"), m.write())?;
        }
        put("current.txt".into(), self.current.to_string())?;
        let lines = |t: &[(String, u32)]| t.iter().map(|(n, v)| format!("{v} {n}\n")).collect::<String>();
        put("speedball.txt".into(), lines(&self.speed))?;
        put("breaks.txt".into(), lines(&self.breaks))
    }
    pub fn add_speed(&mut self, name: &str, frames: u32) {
        if frames < 90 * 60 {
            self.speed.push((name.into(), frames));
            self.speed.sort_by_key(|r| r.1);
            self.speed.truncate(10);
        }
    }
    pub fn add_break(&mut self, name: &str, n: u32) {
        if n >= 20 {
            self.breaks.push((name.into(), n));
            self.breaks.sort_by_key(|r| std::cmp::Reverse(r.1));
            self.breaks.truncate(10);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Person {
    pub name: String,
    pub age: u8,
    pub female: bool,
    pub stars: u8,
    pub here: bool,
    pub playing: bool,
    /// Insulted by the player this visit.
    pub cross: u8,
    greeted: bool,
}

/// Members in file order; the first is the boss.
pub fn members(data: &Path, room: usize, rng: &mut Rng) -> Vec<Person> {
    let t = std::fs::read_to_string(data.join(format!("text/members{}.txt", room + 1))).unwrap_or_default();
    t.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.to_string(), w.next()?.parse().ok()?, w.next()? == "F"))
        })
        .enumerate()
        .map(|(i, (name, age, female))| Person {
            name,
            age,
            female,
            stars: if i == 0 { 5 } else { (rng.next() % 6) as u8 },
            here: false,
            playing: false,
            cross: 0,
            greeted: false,
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub from: usize,
    pub game: Game,
    pub best_of: u8,
}

struct Bout {
    a: usize,
    b: usize,
    game: Game,
    left: i32,
}

/// What a delayed line will do when it is spoken.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Nothing,
    AskYou(Offer),
    Agree(Offer),
}

pub struct Room {
    pub no: usize,
    pub people: Vec<Person>,
    pub log: Vec<String>,
    pub offer: Option<Offer>,
    /// Both sides agreed; the contract is on the table.
    pub contract: Option<Offer>,
    bouts: Vec<Bout>,
    soon: Vec<(u32, usize, Option<String>, Then)>,
    rng: Rng,
    clock: u32,
    alias: String,
}

pub fn room_game(room: usize, kind: usize) -> Game {
    match kind {
        1 => Game::NineBall,
        2 => Game::Snooker,
        _ if matches!(room, 0 | 7) => Game::EuroPool,
        _ => Game::UsPool,
    }
}

impl Room {
    pub fn new(data: &Path, no: usize, alias: &str, seed: u32) -> Self {
        let mut rng = Rng(seed);
        let people = members(data, no, &mut rng);
        let mut r = Room { no, people, log: Vec::new(), offer: None, contract: None, bouts: Vec::new(), soon: Vec::new(), rng, clock: 0, alias: alias.into() };
        for _ in 0..7 + r.rng.next() % 6 {
            let i = r.anyone_out();
            r.people[i].here = true;
        }
        r.people[0].here = true;
        r
    }
    fn dice(&mut self, n: i32) -> bool {
        self.rng.next() % n == 0
    }
    fn anyone_out(&mut self) -> usize {
        loop {
            let i = self.rng.next() as usize % self.people.len();
            if !self.people[i].here {
                return i;
            }
        }
    }
    fn anyone_in(&mut self, not: usize) -> Option<usize> {
        let v: Vec<usize> = (0..self.people.len()).filter(|&i| i != not && self.people[i].here && !self.people[i].playing).collect();
        (!v.is_empty()).then(|| v[self.rng.next() as usize % v.len()])
    }
    fn say(&mut self, l: String) {
        self.log.push(l);
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }
    fn act(&mut self, tx: &Texts, verb: usize, who: &str, to: &str, offer: Option<Offer>, words: String) {
        let head = match offer {
            Some(o) => {
                let n = tx.but("chatframes", [1, 2, 3][o.best_of as usize / 2]);
                fill(&tx.verb(self.no, verb), &[who, &n, &tx.rule_name(o.game), to])
            }
            None => fill(&tx.verb(self.no, verb), &[who, to]),
        };
        self.say(head);
        if !words.is_empty() {
            self.say(words.replace('#', to));
        }
    }
    fn later(&mut self, who: usize, verb: Option<String>, then: Then) {
        let t = 90 + self.rng.next() as u32 % 180;
        self.soon.push((t, who, verb, then));
    }
    pub fn enter(&mut self, tx: &Texts) {
        let a = self.alias.clone();
        self.say(fill(&tx.misc("MENU", 9), &[&a]));
        if let Some(i) = self.anyone_in(usize::MAX) {
            let n = self.rng.next() as usize;
            self.later(i, Some(format!("3{}", tx.chat(self.no, 3, n))), Then::Nothing);
        }
    }

    /// One 60 Hz frame of club life.
    pub fn tick(&mut self, tx: &Texts) {
        let alias = self.alias.clone();
        self.soon.iter_mut().for_each(|s| s.0 = s.0.saturating_sub(1));
        while let Some(k) = self.soon.iter().position(|s| s.0 == 0) {
            let (_, who, words, then) = self.soon.remove(k);
            let name = self.people[who].name.clone();
            if !self.people[who].here || self.people[who].playing {
                continue;
            }
            // The first letter of the words is the verb they go with.
            let (verb, words) = words.map_or((4, String::new()), |w| (w.as_bytes()[0] as usize - 48, w[1..].to_string()));
            let offer = match then {
                Then::AskYou(o) if self.offer.is_none() && self.contract.is_none() => {
                    self.offer = Some(o);
                    Some(o)
                }
                Then::AskYou(_) => continue,
                Then::Agree(o) => {
                    self.contract = Some(o);
                    Some(o)
                }
                Then::Nothing => None,
            };
            self.act(tx, verb, &name, &alias, offer, words);
        }
        self.clock += 1;
        if self.clock % 60 != 0 {
            return;
        }
        for b in &mut self.bouts {
            b.left -= 1;
        }
        while let Some(k) = self.bouts.iter().position(|b| b.left <= 0) {
            let b = self.bouts.remove(k);
            let (sa, sb) = (self.people[b.a].stars as i32 * 2 + 1, self.people[b.b].stars as i32 * 2 + 1);
            let (w, l) = if self.rng.next() % (sa + sb) < sa { (b.a, b.b) } else { (b.b, b.a) };
            let (sw, sl) = (self.people[w].stars, self.people[l].stars);
            let (sw, sl) = exchange(sw, sl);
            self.people[w].stars = if w == 0 { 5 } else { sw };
            self.people[l].stars = if l == 0 { 5 } else { sl };
            (self.people[w].playing, self.people[l].playing) = (false, false);
            let s = fill(&tx.misc("MENU", 12), &[&self.people[w].name, &self.people[l].name]);
            self.say(s);
        }
        let here = self.people.iter().filter(|p| p.here).count();
        if self.dice(32) && here < 14 {
            let i = self.anyone_out();
            self.people[i].here = true;
            let s = fill(&tx.misc("MENU", 9), &[&self.people[i].name]);
            self.say(s);
        }
        if self.dice(48) && here > 6 {
            if let Some(i) = self.anyone_in(0) {
                self.people[i].here = false;
                let s = fill(&tx.misc("MENU", 10), &[&self.people[i].name]);
                self.say(s);
                if self.offer.is_some_and(|o| o.from == i) {
                    self.offer = None;
                }
            }
        }
        if self.dice(60) {
            let n = self.rng.next() as usize % 14;
            self.say(format!("#4!{}", tx.game("CHAT ROOM ADVERTS", n)));
        }
        if self.dice(6) {
            let Some(a) = self.anyone_in(usize::MAX) else { return };
            let n = self.rng.next() as usize;
            // Now and then someone turns to the player.
            if self.dice(4) {
                if self.dice(3) && a != 0 {
                    let kind = self.rng.next() as usize % 3;
                    let best_of = [1, 1, 3, 5][self.rng.next() as usize % 4];
                    let o = Offer { from: a, game: room_game(self.no, kind), best_of };
                    self.later(a, Some(format!("0{}", tx.chat(self.no, 0, n))), Then::AskYou(o));
                } else {
                    let what = if self.people[a].cross > 0 { 5 } else if self.people[a].greeted { 4 } else { 3 };
                    self.people[a].greeted = true;
                    self.later(a, Some(format!("{what}{}", tx.chat(self.no, what, n))), Then::Nothing);
                }
                return;
            }
            let Some(b) = self.anyone_in(a) else { return };
            let (na, nb) = (self.people[a].name.clone(), self.people[b].name.clone());
            match self.rng.next() % 5 {
                0 => {
                    let kind = self.rng.next() as usize % 3;
                    let o = Offer { from: a, game: room_game(self.no, kind), best_of: [1, 3, 5][self.rng.next() as usize % 3] };
                    self.act(tx, 0, &na, &nb, Some(o), tx.chat(self.no, 0, n));
                    if self.dice(2) {
                        self.act(tx, 1, &nb, &na, Some(o), tx.chat(self.no, 1, n / 16));
                        self.people[a].playing = true;
                        self.people[b].playing = true;
                        let left = 30 + self.rng.next() % 60;
                        self.bouts.push(Bout { a, b, game: o.game, left });
                        self.say(fill(&tx.misc("MENU", 11), &[&na, &nb]));
                    } else {
                        self.act(tx, 2, &nb, &na, None, tx.chat(self.no, 2, n / 16));
                    }
                }
                1 => self.act(tx, 3, &na, &nb, None, tx.chat(self.no, 3, n)),
                2 => self.act(tx, 5, &na, &nb, None, tx.chat(self.no, 5, n)),
                _ => self.act(tx, 4, &na, &nb, None, tx.chat(self.no, 4, n)),
            }
        }
    }

    pub fn matches(&self) -> Vec<(String, String, Game)> {
        self.bouts.iter().map(|b| (self.people[b.a].name.clone(), self.people[b.b].name.clone(), b.game)).collect()
    }

    /// The player speaks: `verb` 0 request, 3 greet, 4 chat, 5 insult. Unknown listeners get a room-wide line.
    pub fn speak(&mut self, tx: &Texts, verb: usize, to: Option<usize>, words: &str, offer: Offer, stars: u8) {
        let alias = self.alias.clone();
        let n = self.rng.next() as usize;
        let to = to.filter(|&i| self.people[i].here).or_else(|| self.anyone_in(0));
        let Some(i) = to else { return };
        let name = self.people[i].name.clone();
        let words = if words.is_empty() { tx.chat(self.no, verb, n) } else { words.to_string() };
        self.act(tx, verb, &alias, &name, (verb == 0).then_some(offer), words);
        let m = self.rng.next() as usize;
        match verb {
            0 => {
                let p = &self.people[i];
                // The boss plays only five-star members; others mind rank and manners.
                let odds = if i == 0 { if stars >= 5 { 100 } else { 0 } } else { 85 - 12 * (p.stars as i32 - stars as i32).max(0) - 30 * p.cross as i32 };
                if self.contract.is_none() && !p.playing && self.rng.next() % 100 < odds {
                    self.later(i, Some(format!("1{}", tx.chat(self.no, 1, m))), Then::Agree(Offer { from: i, ..offer }));
                } else {
                    self.later(i, Some(format!("2{}", tx.chat(self.no, 2, m))), Then::Nothing);
                }
            }
            5 => {
                self.people[i].cross += 1;
                self.later(i, Some(format!("5{}", tx.chat(self.no, 5, m))), Then::Nothing);
            }
            _ => {
                if verb == 3 {
                    self.people[i].cross = self.people[i].cross.saturating_sub(1);
                }
                self.people[i].greeted = true;
                self.later(i, Some(format!("{verb}{}", tx.chat(self.no, verb, m))), Then::Nothing);
            }
        }
    }
    pub fn answer(&mut self, tx: &Texts, yes: bool) {
        if let Some(o) = self.offer.take() {
            let (alias, n) = (self.alias.clone(), self.rng.next() as usize);
            let name = self.people[o.from].name.clone();
            let verb = if yes { 1 } else { 2 };
            self.act(tx, verb, &alias, &name, yes.then_some(o), tx.chat(self.no, verb, n));
            if yes {
                self.contract = Some(o);
            }
        }
    }
}

/// Stars of winner and loser after a match (0x404d70).
pub fn exchange(winner: u8, loser: u8) -> (u8, u8) {
    if winner <= loser {
        ((winner + 1).min(5), loser.saturating_sub(1))
    } else {
        (winner, loser)
    }
}
/// A silver card keeps three stars, a gold one five.
pub fn floor(card: u8, stars: u8) -> u8 {
    match card {
        3 => 5,
        2 => stars.max(3),
        _ => stars,
    }
}

pub fn house_setup(me: &Member, room: usize, game: Game, best_of: u8, players: Vec<Player>, seed: u32) -> Setup {
    let o = &me.options;
    let theme = if room == FINAL { VIP } else { room };
    let n = players.len();
    let mut s = table_setup(o, game, players, Mode::Match, seed);
    s.rooms = vec![Some(theme); n];
    s.rules = EightBall::from_bits(ROOM_RULES[room]);
    (s.cloth, s.cushion) = (SPEED[theme][0], SPEED[theme][1]);
    s.best_of = best_of;
    s.look = Look {
        baize: 64 + theme as u8,
        finish: theme as u8,
        page: (game == Game::EuroPool) as u8,
        set: theme as u8,
        ..s.look
    };
    if room == FINAL {
        s.look.page = 2;
        s.look.set = 7;
    }
    s
}

pub fn table_setup(o: &Options, game: Game, players: Vec<Player>, mode: Mode, seed: u32) -> Setup {
    let snooker = game.is_snooker() as usize;
    let euro = game == Game::EuroPool;
    let numbered = !euro;
    let look = Look {
        baize: o.baize[snooker],
        finish: o.finish[snooker],
        page: if numbered { 0 } else { o.page.max(1) },
        set: if numbered { o.us_set } else { o.euro_set },
        lamp: o.lamp,
        shine: o.shine,
    };
    Setup {
        mode,
        game,
        rooms: vec![None; players.len()],
        players,
        rules: if euro { o.euro } else { o.us },
        killer: o.killer,
        look,
        best_of: [1, 3, 5][o.count as usize],
        control: o.control,
        auto_chalk: o.chalk,
        cloth: o.cloth as usize,
        cushion: o.cushion as usize,
        disco: o.table_disco,
        smoke: o.table_smoke,
        helper: match o.help {
            1 => true,
            2 => false,
            _ => o.difficulty == 0,
        },
        trails: o.trails,
        dust: o.dust,
        hurry: 1 << o.hurry,
        seed,
    }
}

pub fn opponent(p: &Person, room: usize, boss: bool, rng: &mut Rng) -> Player {
    let mut q = Player::new(&p.name, true);
    q.skill = SKILL[room][p.stars.min(5) as usize];
    q.cue = if boss { room } else { rng.next() as usize % 8 };
    q.force = rng.next() as u8;
    q
}

#[derive(Clone, Debug)]
pub struct Entrant {
    pub person: Person,
    pub room: usize,
    pub you: bool,
    pub boss: bool,
}

pub struct Cup {
    pub room: usize,
    pub game: Game,
    pub entrants: Vec<Entrant>,
    /// rounds[0] is the draw of 16, each next one the winners.
    pub rounds: Vec<Vec<usize>>,
    /// Frames won, by round and match.
    pub scores: Vec<Vec<[u8; 2]>>,
    pub rng: Rng,
}

impl Cup {
    pub fn new(data: &Path, room: usize, game: Game, me: &Member, seed: u32) -> Self {
        let mut rng = Rng(seed);
        let mut entrants = vec![Entrant {
            person: Person { name: me.alias.clone(), age: 0, female: me.female, stars: 3, here: true, playing: false, cross: 0, greeted: false },
            room: room.min(7),
            you: true,
            boss: false,
        }];
        if room == FINAL {
            // The eight bosses and the best of their members.
            for r in 0..8 {
                let list = members(data, r, &mut rng);
                let more = 1 + rng.next() as usize % (list.len() - 1);
                for (i, p) in list.into_iter().enumerate().filter(|(i, _)| *i == 0 || *i == more) {
                    if entrants.len() < 16 {
                        entrants.push(Entrant { person: Person { stars: 5, ..p }, room: r, you: false, boss: i == 0 });
                    }
                }
            }
        } else {
            let mut list = members(data, room, &mut rng);
            entrants.push(Entrant { person: list.remove(0), room, you: false, boss: true });
            while entrants.len() < 16 {
                let p = list.swap_remove(rng.next() as usize % list.len());
                entrants.push(Entrant { person: p, room, you: false, boss: false });
            }
        }
        let mut draw: Vec<usize> = (0..16).collect();
        for i in (1..16).rev() {
            draw.swap(i, rng.next() as usize % (i + 1));
        }
        Cup { room, game, entrants, rounds: vec![draw], scores: vec![Vec::new()], rng }
    }
    pub fn round(&self) -> usize {
        self.rounds.len() - 1
    }
    pub fn best_of(&self) -> u8 {
        [1, 1, 3, 3][self.round().min(3)]
    }
    /// The two in the next match, or none when the cup is won.
    pub fn next(&self) -> Option<[usize; 2]> {
        let r = self.rounds.last().unwrap();
        let k = self.scores.last().unwrap().len();
        (r.len() > 1).then(|| [r[k * 2], r[k * 2 + 1]])
    }
    pub fn champion(&self) -> Option<usize> {
        let r = self.rounds.last().unwrap();
        (r.len() == 1).then(|| r[0])
    }
    pub fn record(&mut self, score: [u8; 2]) {
        let r = self.rounds.len() - 1;
        self.scores[r].push(score);
        if self.scores[r].len() * 2 == self.rounds[r].len() {
            let next = self.scores[r].iter().enumerate().map(|(k, s)| self.rounds[r][k * 2 + (s[1] > s[0]) as usize]).collect();
            self.rounds.push(next);
            self.scores.push(Vec::new());
        }
    }
    pub fn skip(&mut self) {
        let Some(pair) = self.next() else { return };
        let [a, b] = pair.map(|i| self.entrants[i].person.stars as i32 * 2 + 1 + 6 * self.entrants[i].boss as i32);
        let win = self.best_of() / 2 + 1;
        let lost = if win > 1 { (self.rng.next() % win as i32) as u8 } else { 0 };
        let first = self.rng.next() % (a + b) < a;
        self.record(if first { [win, lost] } else { [lost, win] });
    }
    /// The player's best round: 4 champion, 3 finalist.
    pub fn your_round(&self) -> usize {
        self.rounds.iter().rposition(|r| r.contains(&0)).unwrap_or(0)
    }
}
