//! Direct play between computers. The room code gives the address under which both sides look for each other
//! (see `dht`) and the key every packet is sealed with (see `cipher`). Guests talk to the host only.
//! Everything runs on one thread with one UDP socket; the game talks to it through channels.
pub mod cipher;
pub mod dht;
mod router;

use cipher::{derive, open, random, seal};
use dht::Dht;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

/// Both sides must run the same rules and physics.
pub const VERSION: u16 = 1;
pub const MOST: usize = 8;
/// Longest reliable message.
pub const LIMIT: usize = 1000;
const LAN: std::ops::Range<u16> = 47521..47525;
const MAGIC: &[u8; 4] = b"TRK1";
const SYMBOLS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const SILENCE: Duration = Duration::from_secs(20);
const SEARCH: Duration = Duration::from_secs(75);

pub type Who = u64;

/// Odd weights: any single wrong symbol, and most swapped neighbours, change the result.
fn check(code: &[u8]) -> u8 {
    let v = |c: &u8| SYMBOLS.iter().position(|s| s == c).unwrap_or(0);
    SYMBOLS[code.iter().enumerate().map(|(i, c)| v(c) * (i * 2 + 1)).sum::<usize>() % 32]
}

/// Eleven random symbols (55 bits) and one that catches typing mistakes.
pub fn new_code() -> String {
    let mut c: Vec<u8> = random::<11>().iter().map(|b| SYMBOLS[*b as usize % 32]).collect();
    c.push(check(&c));
    spaced(std::str::from_utf8(&c).unwrap())
}
/// Upper case, look-alikes replaced, dashes after every four.
pub fn spaced(s: &str) -> String {
    let c: Vec<char> = s
        .chars()
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .filter(|c| c.is_ascii() && SYMBOLS.contains(&(*c as u8)))
        .take(12)
        .collect();
    c.chunks(4).map(|p| p.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}
pub fn valid(code: &str) -> bool {
    let c: Vec<u8> = spaced(code).bytes().filter(|b| *b != b'-').collect();
    c.len() == 12 && check(&c[..11]) == c[11]
}

#[derive(Clone, Debug)]
pub struct Config {
    pub entry: Vec<String>,
    /// Also look for each other in the home network.
    pub lan: bool,
    /// Ask the router to open the port.
    pub router: bool,
    /// Where to remember DHT nodes.
    pub memory: Option<PathBuf>,
}
impl Config {
    pub fn new(memory: Option<PathBuf>) -> Self {
        let entry = match std::env::var("TRICKSHOT_DHT") {
            Ok(v) => v.split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
            Err(_) => dht::ENTRY.map(String::from).into(),
        };
        Config { entry, lan: true, router: true, memory }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Full,
    Playing,
    Version,
    Banned,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Host: how many DHT nodes hold the room; the room can be found from anywhere once this is not 0.
    Listed(u32),
    /// The internet part is not working; the home network may still be.
    Offline,
    Joined(Who, String),
    /// Guest: in the room of this host.
    Entered(Who, String),
    Left(Who),
    Refused(Refusal),
    NotFound,
    Got(Who, Vec<u8>),
    /// Latest wins; may be lost.
    Live(Who, Vec<u8>),
    Failed(String),
}

enum Cmd {
    Send(Option<Who>, Option<Who>, Vec<u8>),
    Live(Option<Who>, Vec<u8>),
    Kick(Who),
    Lock(bool),
}

pub struct Net {
    pub me: Who,
    tx: Sender<Cmd>,
    rx: Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Net {
    pub fn start(host: bool, code: &str, name: &str, cfg: Config) -> Self {
        let (tx, cmds) = channel();
        let (events, rx) = channel();
        let me = u64::from_le_bytes(random()) | 1;
        let (code, name) = (spaced(code), name.to_string());
        let thread = std::thread::spawn(move || match Link::new(host, &code, name, me, cfg, events.clone()) {
            Ok(l) => l.run(cmds),
            Err(e) => drop(events.send(Event::Failed(e.to_string()))),
        });
        Net { me, tx, rx, thread: Some(thread) }
    }
    pub fn poll(&self) -> Option<Event> {
        self.rx.try_recv().ok()
    }
    /// To one, or to everyone connected.
    pub fn send(&self, to: Option<Who>, msg: Vec<u8>) {
        debug_assert!(msg.len() <= LIMIT);
        let _ = self.tx.send(Cmd::Send(to, None, msg));
    }
    pub fn send_except(&self, not: Who, msg: Vec<u8>) {
        let _ = self.tx.send(Cmd::Send(None, Some(not), msg));
    }
    pub fn live(&self, not: Option<Who>, msg: Vec<u8>) {
        let _ = self.tx.send(Cmd::Live(not, msg));
    }
    pub fn kick(&self, who: Who) {
        let _ = self.tx.send(Cmd::Kick(who));
    }
    /// Turns newcomers away while a match is on.
    pub fn lock(&self, on: bool) {
        let _ = self.tx.send(Cmd::Lock(on));
    }
}
impl Drop for Net {
    /// Says goodbye and closes the router's port in the background.
    fn drop(&mut self) {
        let (tx, _) = channel();
        self.tx = tx;
        drop(self.thread.take());
    }
}

const PUNCH: u8 = 0;
const HELLO: u8 = 1;
const WELCOME: u8 = 2;
const REFUSE: u8 = 3;
const DATA: u8 = 4;
const LIVE: u8 = 5;
const BYE: u8 = 6;

struct Peer {
    addr: SocketAddr,
    /// Sent but not confirmed yet.
    out: VecDeque<(u32, Vec<u8>)>,
    next_out: u32,
    next_in: u32,
    early: BTreeMap<u32, Vec<u8>>,
    heard: Instant,
    sent: Instant,
    /// Highest packet number seen, against replays.
    top: u32,
    owe: bool,
}
impl Peer {
    fn new(addr: SocketAddr, now: Instant) -> Self {
        Peer { addr, out: VecDeque::new(), next_out: 0, next_in: 0, early: BTreeMap::new(), heard: now, sent: now, top: 0, owe: true }
    }
}

struct Link {
    host: bool,
    me: Who,
    name: String,
    key: [u8; 32],
    socket: UdpSocket,
    peers: BTreeMap<Who, Peer>,
    /// Addresses the other side may be at.
    maybe: HashSet<SocketAddr>,
    banned: HashSet<Who>,
    locked: bool,
    dht: Dht,
    lan: bool,
    memory: Option<PathBuf>,
    ports: Receiver<router::Opening>,
    opening: Option<router::Opening>,
    names: Receiver<SocketAddrV4>,
    events: Sender<Event>,
    count: u32,
    began: Instant,
    knock: Instant,
    listed: u32,
    offline: bool,
    over: bool,
}

fn clean(name: &str) -> String {
    let s: String = name.chars().filter(|c| *c != '#' && ((' '..='~').contains(c) || ('\u{a0}'..='\u{ff}').contains(c))).take(16).collect();
    if s.trim().is_empty() { "Player".into() } else { s.trim().into() }
}

impl Link {
    fn new(host: bool, code: &str, name: String, me: Who, cfg: Config, events: Sender<Event>) -> std::io::Result<Self> {
        let (address, key) = derive(code);
        let any = Ipv4Addr::UNSPECIFIED;
        let socket = match LAN.filter(|_| host && cfg.lan).find_map(|p| UdpSocket::bind((any, p)).ok()) {
            Some(s) => s,
            None => UdpSocket::bind((any, 0))?,
        };
        let _ = socket.set_broadcast(true);
        socket.set_read_timeout(Some(Duration::from_millis(8)))?;
        let port = socket.local_addr()?.port();
        let now = Instant::now();
        let mut dht = Dht::new(address, Vec::new(), now);
        if let Some(t) = cfg.memory.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            dht.known = t.lines().take(60).filter_map(|l| l.parse().ok()).collect();
        }
        // Looking up names and talking to the router can block, so each gets a thread.
        let (found, names) = channel();
        for e in cfg.entry {
            let found = found.clone();
            std::thread::spawn(move || {
                for a in e.to_socket_addrs().into_iter().flatten() {
                    if let SocketAddr::V4(a) = a {
                        let _ = found.send(a);
                    }
                }
            });
        }
        let (opened, ports) = channel();
        if host && cfg.router {
            std::thread::spawn(move || {
                if let Some(o) = router::Opening::new(port) {
                    let _ = opened.send(o);
                }
            });
        }
        Ok(Link {
            host, me, name: clean(&name), key, socket, dht, lan: cfg.lan, memory: cfg.memory, ports, names, events,
            peers: BTreeMap::new(), maybe: HashSet::new(), banned: HashSet::new(), locked: false, opening: None,
            count: 0, began: now, knock: now, listed: 0, offline: false, over: false,
        })
    }

    fn tell(&self, e: Event) {
        let _ = self.events.send(e);
    }

    fn put(&mut self, at: SocketAddr, kind: u8, to: Who, body: &[u8]) {
        self.count += 1;
        let mut p = vec![kind];
        p.extend(self.me.to_le_bytes());
        p.extend(to.to_le_bytes());
        p.extend(self.count.to_le_bytes());
        p.extend(body);
        let mut b = MAGIC.to_vec();
        b.extend(seal(&self.key, &p));
        let _ = self.socket.send_to(&b, at);
    }

    fn run(mut self, cmds: Receiver<Cmd>) {
        let mut buf = [0; 2048];
        while !self.over {
            loop {
                match cmds.try_recv() {
                    Ok(c) => self.command(c),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.over = true;
                        break;
                    }
                }
            }
            self.tick();
            // Windows reports a closed port at the other end as an error here; the next read is fine.
            for _ in 0..64 {
                match self.socket.recv_from(&mut buf) {
                    Ok((n, from)) => self.hear(from, &buf[..n]),
                    Err(_) => break,
                }
            }
        }
        for (who, at) in self.peers.iter().map(|(w, p)| (*w, p.addr)).collect::<Vec<_>>() {
            for _ in 0..3 {
                self.put(at, BYE, who, &[]);
            }
        }
        self.remember();
    }

    fn remember(&self) {
        if let (Some(p), false) = (&self.memory, self.dht.known.is_empty()) {
            let t: String = self.dht.known.iter().map(|a| format!("{a}\n")).collect();
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, t);
        }
    }

    fn command(&mut self, c: Cmd) {
        match c {
            Cmd::Send(to, not, msg) => {
                for (_, p) in self.peers.iter_mut().filter(|(w, _)| to.is_none_or(|t| t == **w) && not != Some(**w)) {
                    p.out.push_back((p.next_out, msg.clone()));
                    p.next_out += 1;
                    p.owe = true;
                }
            }
            Cmd::Live(not, msg) => {
                for (w, at) in self.peers.iter().filter(|(w, _)| not != Some(**w)).map(|(w, p)| (*w, p.addr)).collect::<Vec<_>>() {
                    self.put(at, LIVE, w, &msg);
                }
            }
            Cmd::Kick(w) => {
                if let Some(p) = self.peers.remove(&w) {
                    self.banned.insert(w);
                    self.put(p.addr, REFUSE, w, &[Refusal::Banned as u8]);
                    self.tell(Event::Left(w));
                }
            }
            Cmd::Lock(on) => self.locked = on,
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        while let Ok(a) = self.names.try_recv() {
            self.dht.add_entry(a);
        }
        if let Ok(o) = self.ports.try_recv() {
            self.dht.port = Some(o.port);
            self.opening = Some(o);
        }
        let inside = !self.host && !self.peers.is_empty();
        if !inside {
            let mut out = Vec::new();
            let eager = !self.host || now - self.began < Duration::from_secs(120) || self.peers.is_empty();
            self.dht.tick(now, eager, &mut out);
            for (to, p) in out {
                let _ = self.socket.send_to(&p, to);
            }
            self.maybe.extend(self.dht.found.drain().filter(|a| a.ip().is_loopback() == self.dht.seen_as.is_some_and(|s| s.ip().is_loopback())).map(SocketAddr::from));
        }
        if self.host && self.dht.accepted.min(8) != self.listed {
            self.listed = self.dht.accepted.min(8);
            self.tell(Event::Listed(self.listed));
        }
        if !self.offline && self.dht.answers == 0 && now - self.began > Duration::from_secs(8) {
            self.offline = true;
            self.tell(Event::Offline);
        }
        if now >= self.knock {
            self.knock = now + Duration::from_millis(if self.host { 700 } else { 300 });
            if !inside {
                self.search();
            }
        }
        if !self.host && !inside && now - self.began > SEARCH {
            self.tell(Event::NotFound);
            self.over = true;
        }
        let gone: Vec<Who> = self.peers.iter().filter(|(_, p)| now - p.heard > SILENCE).map(|(w, _)| *w).collect();
        for w in gone {
            self.peers.remove(&w);
            self.tell(Event::Left(w));
            self.over |= !self.host;
        }
        // What is owed now, what was not confirmed after a while, and a sign of life every second.
        let mut send = Vec::new();
        for (w, p) in &mut self.peers {
            let quiet = now - p.sent;
            if p.owe || !p.out.is_empty() && quiet > Duration::from_millis(120) || quiet > Duration::from_secs(1) {
                let mut b = p.next_in.to_le_bytes().to_vec();
                for (n, m) in &p.out {
                    if b.len() > 4 && b.len() + m.len() > LIMIT + 100 {
                        break;
                    }
                    b.extend(n.to_le_bytes());
                    b.extend((m.len() as u16).to_le_bytes());
                    b.extend(m);
                }
                (p.owe, p.sent) = (false, now);
                send.push((*w, p.addr, b));
            }
        }
        for (w, at, b) in send {
            self.put(at, DATA, w, &b);
        }
    }

    /// Host: opens its router toward guests seen in the DHT. Guest: asks to be let in, everywhere it could be.
    fn search(&mut self) {
        let mut to: Vec<SocketAddr> = self.maybe.iter().copied().collect();
        if self.host {
            for a in to {
                self.put(a, PUNCH, 0, &[]);
            }
            return;
        }
        if self.lan {
            for p in LAN {
                to.push((Ipv4Addr::BROADCAST, p).into());
                to.push((Ipv4Addr::LOCALHOST, p).into());
            }
        }
        let mut b = VERSION.to_le_bytes().to_vec();
        b.extend(self.name.bytes());
        for a in to {
            self.put(a, HELLO, 0, &b);
        }
    }

    fn hear(&mut self, from: SocketAddr, packet: &[u8]) {
        let Some(sealed) = packet.strip_prefix(MAGIC) else {
            if let (SocketAddr::V4(a), Some(b'd')) = (from, packet.first()) {
                self.dht.hear(a, packet);
            }
            return;
        };
        let Some(text) = open(&self.key, sealed) else { return };
        let Some((head, body)) = text.split_first_chunk::<21>() else { return };
        let word = |i: usize| u64::from_le_bytes(head[i..i + 8].try_into().unwrap());
        let (kind, who, to) = (head[0], word(1), word(9));
        let count = u32::from_le_bytes(head[17..].try_into().unwrap());
        if who == self.me || to != 0 && to != self.me {
            return;
        }
        let now = Instant::now();
        match kind {
            HELLO if self.host && body.len() >= 2 => {
                let version = u16::from_le_bytes([body[0], body[1]]);
                let no = if self.peers.contains_key(&who) {
                    None
                } else if self.banned.contains(&who) {
                    Some(Refusal::Banned)
                } else if version != VERSION {
                    Some(Refusal::Version)
                } else if self.locked {
                    Some(Refusal::Playing)
                } else if self.peers.len() + 1 >= MOST {
                    Some(Refusal::Full)
                } else {
                    None
                };
                if let Some(r) = no {
                    self.put(from, REFUSE, who, &[r as u8]);
                    return;
                }
                if !self.peers.contains_key(&who) {
                    let name = clean(&String::from_utf8_lossy(&body[2..]));
                    self.peers.insert(who, Peer::new(from, now));
                    self.tell(Event::Joined(who, name));
                }
                let name = self.name.clone();
                self.put(from, WELCOME, who, name.as_bytes());
            }
            // The host's packets may come from a port the DHT did not know.
            PUNCH if !self.host && self.peers.is_empty() && self.maybe.len() < 200 => {
                self.maybe.insert(from);
            }
            WELCOME if !self.host && to == self.me && self.peers.is_empty() => {
                let name = clean(&String::from_utf8_lossy(body));
                self.peers.insert(who, Peer::new(from, now));
                self.tell(Event::Entered(who, name));
                self.remember();
            }
            REFUSE if !self.host && to == self.me && self.peers.keys().all(|w| *w == who) => {
                let r = match body.first() {
                    Some(0) => Refusal::Full,
                    Some(1) => Refusal::Playing,
                    Some(2) => Refusal::Version,
                    _ => Refusal::Banned,
                };
                self.tell(Event::Refused(r));
                self.peers.clear();
                self.over = true;
            }
            DATA | LIVE | BYE if to == self.me => {
                let Some(p) = self.peers.get_mut(&who) else { return };
                if count > p.top {
                    // A new packet from another place: the peer's router moved it.
                    (p.top, p.addr) = (count, from);
                } else if kind != DATA {
                    return;
                }
                p.heard = now;
                match kind {
                    LIVE => {
                        let _ = self.events.send(Event::Live(who, body.to_vec()));
                    }
                    BYE => {
                        self.peers.remove(&who);
                        self.tell(Event::Left(who));
                        self.over |= !self.host;
                    }
                    _ => self.data(who, body),
                }
            }
            _ => {}
        }
    }

    fn data(&mut self, who: Who, mut b: &[u8]) {
        let p = self.peers.get_mut(&who).unwrap();
        let Some((ack, rest)) = b.split_first_chunk::<4>() else { return };
        let ack = u32::from_le_bytes(*ack);
        while p.out.front().is_some_and(|m| m.0 < ack) {
            p.out.pop_front();
            // Room for more: do not wait for the timer.
            p.owe = true;
        }
        b = rest;
        while let Some((head, rest)) = b.split_first_chunk::<6>() {
            let n = u32::from_le_bytes(head[..4].try_into().unwrap());
            let len = u16::from_le_bytes([head[4], head[5]]) as usize;
            let Some((m, rest)) = rest.split_at_checked(len) else { return };
            if n >= p.next_in && n < p.next_in + 256 {
                p.early.insert(n, m.to_vec());
            }
            p.owe = true;
            b = rest;
        }
        while let Some(m) = p.early.remove(&p.next_in) {
            p.next_in += 1;
            let _ = self.events.send(Event::Got(who, m));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dht::Hub;

    #[test]
    fn codes_survive_careless_typing() {
        for _ in 0..200 {
            let c = new_code();
            assert_eq!(c.len(), 14);
            assert!(valid(&c));
            assert_eq!(spaced(&c.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l")), c);
            let mut wrong = c.clone().into_bytes();
            wrong[2] = if wrong[2] == b'7' { b'8' } else { b'7' };
            assert!(!valid(std::str::from_utf8(&wrong).unwrap()));
        }
        assert!(!valid(""));
    }

    /// A DHT of one node.
    fn world() -> Config {
        let at = Hub::serve("127.0.0.1:0", Vec::new()).unwrap().to_string();
        Config { entry: vec![at], lan: false, router: false, memory: None }
    }

    fn wait(n: &Net, what: &str, mut f: impl FnMut(Event) -> bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            while let Some(e) = n.poll() {
                if f(e) {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never happened: {what}");
    }

    #[test]
    fn strangers_meet_by_code_and_messages_arrive_in_order() {
        let (cfg, code) = (world(), new_code());
        let host = Net::start(true, &code, "Ana", cfg.clone());
        wait(&host, "listed", |e| matches!(e, Event::Listed(1..)));
        let guest = Net::start(false, &code.to_lowercase(), "Bo#ris", cfg.clone());
        wait(&guest, "entered", |e| e == Event::Entered(host.me, "Ana".into()));
        wait(&host, "joined", |e| e == Event::Joined(guest.me, "Boris".into()));
        for i in 0..300u32 {
            guest.send(None, vec![i as u8; 1 + i as usize * 3]);
            host.send(Some(guest.me), i.to_le_bytes().to_vec());
        }
        let mut n = 0;
        wait(&host, "all messages", |e| {
            if let Event::Got(w, m) = e {
                assert_eq!((w, m), (guest.me, vec![n as u8; 1 + n as usize * 3]));
                n += 1;
            }
            n == 300
        });
        let mut n = 0u32;
        wait(&guest, "all answers", |e| {
            if let Event::Got(_, m) = e {
                assert_eq!(m, n.to_le_bytes());
                n += 1;
            }
            n == 300
        });
        host.lock(true);
        std::thread::sleep(Duration::from_millis(50));
        let late = Net::start(false, &code, "Late", cfg);
        wait(&late, "refused", |e| e == Event::Refused(Refusal::Playing));
        host.kick(guest.me);
        wait(&guest, "kicked", |e| e == Event::Refused(Refusal::Banned));
        wait(&host, "left", |e| e == Event::Left(guest.me));
    }

    #[test]
    fn leaving_is_noticed_at_once() {
        let (cfg, code) = (world(), new_code());
        let host = Net::start(true, &code, "A", cfg.clone());
        let guest = Net::start(false, &code, "B", cfg);
        wait(&guest, "entered", |e| matches!(e, Event::Entered(..)));
        wait(&host, "joined", |e| matches!(e, Event::Joined(..)));
        let start = Instant::now();
        drop(host);
        wait(&guest, "host left", |e| matches!(e, Event::Left(_)));
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}
