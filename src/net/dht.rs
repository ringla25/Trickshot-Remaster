//! A small client of the BitTorrent DHT (BEP 5): how two computers find each other with no server between them.
//! It only asks and announces (BEP 43 read-only node), over the socket the game itself uses, so that the
//! address other nodes see is the one the router has opened for the game.
use super::cipher::random;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

pub type Id = [u8; 20];

/// Any of these lets a newcomer in; after the first time, remembered nodes do.
pub const ENTRY: [&str; 4] = ["router.bittorrent.com:6881", "dht.transmissionbt.com:6881", "router.utorrent.com:6881", "dht.libtorrent.org:25401"];

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Int(i64),
    Str(Vec<u8>),
    List(Vec<Val>),
    Dict(BTreeMap<Vec<u8>, Val>),
}

impl Val {
    pub fn str(b: impl AsRef<[u8]>) -> Val {
        Val::Str(b.as_ref().to_vec())
    }
    pub fn dict<const N: usize>(items: [(&str, Val); N]) -> Val {
        Val::Dict(items.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect())
    }
    pub fn get(&self, k: &str) -> Option<&Val> {
        match self {
            Val::Dict(d) => d.get(k.as_bytes()),
            _ => None,
        }
    }
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Val::Int(i) => out.extend(format!("i{i}e").bytes()),
            Val::Str(s) => {
                out.extend(format!("{}:", s.len()).bytes());
                out.extend(s);
            }
            Val::List(l) => {
                out.push(b'l');
                l.iter().for_each(|v| v.encode(out));
                out.push(b'e');
            }
            Val::Dict(d) => {
                out.push(b'd');
                for (k, v) in d {
                    Val::str(k).encode(out);
                    v.encode(out);
                }
                out.push(b'e');
            }
        }
    }
    pub fn decode(b: &[u8]) -> Option<Val> {
        Self::part(b, &mut 0, 0)
    }
    fn part(b: &[u8], at: &mut usize, depth: u8) -> Option<Val> {
        if depth > 8 {
            return None;
        }
        let until = |at: &mut usize, end: u8| -> Option<i64> {
            let n = b.get(*at..)?.iter().take(20).position(|&c| c == end)?;
            let v = std::str::from_utf8(&b[*at..*at + n]).ok()?.parse().ok();
            *at += n + 1;
            v
        };
        match *b.get(*at)? {
            b'i' => {
                *at += 1;
                until(at, b'e').map(Val::Int)
            }
            b'l' => {
                *at += 1;
                let mut l = Vec::new();
                while *b.get(*at)? != b'e' {
                    l.push(Self::part(b, at, depth + 1)?);
                }
                *at += 1;
                Some(Val::List(l))
            }
            b'd' => {
                *at += 1;
                let mut d = BTreeMap::new();
                while *b.get(*at)? != b'e' {
                    let Val::Str(k) = Self::part(b, at, depth + 1)? else { return None };
                    d.insert(k, Self::part(b, at, depth + 1)?);
                }
                *at += 1;
                Some(Val::Dict(d))
            }
            _ => {
                let n = usize::try_from(until(at, b':')?).ok()?;
                let s = b.get(*at..at.checked_add(n)?)?;
                *at += n;
                Some(Val::str(s))
            }
        }
    }
}

pub fn address(b: &[u8]) -> Option<SocketAddrV4> {
    let b: &[u8; 6] = b.try_into().ok()?;
    let port = u16::from_be_bytes([b[4], b[5]]);
    (port > 0).then(|| SocketAddrV4::new(Ipv4Addr::new(b[0], b[1], b[2], b[3]), port))
}
pub fn compact(a: SocketAddrV4) -> [u8; 6] {
    let (i, p) = (a.ip().octets(), a.port().to_be_bytes());
    [i[0], i[1], i[2], i[3], p[0], p[1]]
}

struct Node {
    addr: SocketAddrV4,
    asked: bool,
    token: Option<Vec<u8>>,
}

const WAIT: Duration = Duration::from_millis(1800);
/// After this long the search goes on without a node; its answer still counts until WAIT.
const LATE: Duration = Duration::from_millis(600);
/// Closest nodes that hold an announcement.
const HOLD: usize = 8;
const AT_ONCE: usize = 10;
/// The public DHT has some ten million nodes, so the closest one shares about 24 bits with any address. Nodes that
/// claim far more make their ids up for each question: they take announcements, forget them and name addresses that
/// do not exist.
const TOO_CLOSE: u32 = 36;

/// Leading bits two ids share, from their distance.
fn shared(far: &Id) -> u32 {
    far.iter().position(|b| *b != 0).map_or(160, |i| i as u32 * 8 + far[i].leading_zeros())
}

/// Keeps announcing one address key and collecting who else announced it.
pub struct Dht {
    me: Id,
    want: Id,
    /// Candidates of the running lookup, by distance to `want`.
    near: BTreeMap<Id, Node>,
    /// Entry nodes, whose ids are not known yet.
    entry: Vec<SocketAddrV4>,
    asked: HashMap<[u8; 4], (SocketAddrV4, Instant, bool)>,
    next: Instant,
    running: bool,
    rounds: u32,
    /// Did not answer lately; without this they would crowd out the living.
    dead: HashSet<SocketAddrV4>,
    /// Nodes that answered, for the next lookup and the next start.
    pub known: Vec<SocketAddrV4>,
    pub found: HashSet<SocketAddrV4>,
    /// Port opened on the router, if one was.
    pub port: Option<u16>,
    /// This computer as other nodes see it.
    pub seen_as: Option<SocketAddrV4>,
    pub accepted: u32,
    pub answers: u32,
}

impl Dht {
    pub fn new(want: Id, entry: Vec<SocketAddrV4>, now: Instant) -> Self {
        Dht {
            me: random(),
            want,
            near: BTreeMap::new(),
            entry,
            asked: HashMap::new(),
            next: now,
            running: false,
            rounds: 0,
            dead: HashSet::new(),
            known: Vec::new(),
            found: HashSet::new(),
            port: None,
            seen_as: None,
            accepted: 0,
            answers: 0,
        }
    }
    pub fn add_entry(&mut self, a: SocketAddrV4) {
        self.entry.push(a);
    }

    fn query(&mut self, to: SocketAddrV4, what: &str, more: Vec<(&str, Val)>, now: Instant, out: &mut Vec<(SocketAddrV4, Vec<u8>)>) {
        let t: [u8; 4] = random();
        let mut a = BTreeMap::from([(b"id".to_vec(), Val::str(self.me)), (b"info_hash".to_vec(), Val::str(self.want))]);
        a.extend(more.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)));
        let q = Val::dict([("a", Val::Dict(a)), ("q", Val::str(what)), ("ro", Val::Int(1)), ("t", Val::str(t)), ("y", Val::str("q"))]);
        let mut b = Vec::new();
        q.encode(&mut b);
        self.asked.insert(t, (to, now, what == "announce_peer"));
        out.push((to, b));
    }

    /// Sends what is due. `eager` repeats the lookup soon, while someone is expected.
    pub fn tick(&mut self, now: Instant, eager: bool, out: &mut Vec<(SocketAddrV4, Vec<u8>)>) {
        let dead = &mut self.dead;
        self.asked.retain(|_, (a, at, announced)| {
            let age = now.duration_since(*at);
            if age >= LATE && !*announced {
                dead.insert(*a);
            }
            age < WAIT
        });
        let busy = self.asked.values().filter(|(_, at, _)| now.duration_since(*at) < LATE).count();
        if !self.running {
            if now < self.next {
                return;
            }
            self.running = true;
            self.rounds += 1;
            if self.rounds % 8 == 0 || self.near.is_empty() {
                self.dead.clear();
            }
            // The nodes that hold the announcement stay; the rest are found afresh.
            for n in self.near.values_mut() {
                (n.asked, n.token) = (false, None);
            }
            let from: Vec<_> = if self.near.is_empty() { self.entry.iter().chain(&self.known).copied().collect() } else { Vec::new() };
            for a in from.into_iter().take(40) {
                self.query(a, "get_peers", Vec::new(), now, out);
            }
        }
        let free = AT_ONCE.saturating_sub(busy);
        let ask: Vec<SocketAddrV4> = self
            .near
            .values_mut()
            .filter(|n| !self.dead.contains(&n.addr))
            .take(HOLD * 2)
            .filter(|n| !n.asked)
            .take(free)
            .map(|n| {
                n.asked = true;
                n.addr
            })
            .collect();
        for a in &ask {
            self.query(*a, "get_peers", Vec::new(), now, out);
        }
        if ask.is_empty() && busy == 0 {
            // Nothing left to ask: tell the closest nodes that answered.
            self.running = false;
            self.near.retain(|_, n| n.token.is_some());
            let hold: Vec<_> = self.near.values().take(HOLD).map(|n| (n.addr, n.token.clone().unwrap())).collect();
            let wait = if hold.is_empty() { 2 } else if eager { 4 } else { 25 };
            self.next = now + Duration::from_secs(wait);
            let own = self.port.filter(|_| self.rounds % 2 == 0);
            for (a, token) in hold {
                let port = own.unwrap_or(1) as i64;
                let more = vec![("implied_port", Val::Int(own.is_none() as i64)), ("port", Val::Int(port)), ("token", Val::Str(token))];
                self.query(a, "announce_peer", more, now, out);
            }
        }
    }

    /// Reads an answer. Anything not asked for is ignored.
    pub fn hear(&mut self, from: SocketAddrV4, packet: &[u8]) {
        let Some(v) = Val::decode(packet) else { return };
        let Some(t) = v.get("t").and_then(Val::bytes).and_then(|t| <[u8; 4]>::try_from(t).ok()) else { return };
        if self.asked.get(&t).is_none_or(|(a, ..)| *a != from) {
            return;
        }
        let (_, _, announced) = self.asked.remove(&t).unwrap();
        let Some(r) = v.get("r") else { return };
        let Some(id) = r.get("id").and_then(Val::bytes).and_then(|b| Id::try_from(b).ok()) else { return };
        let far = self.far(&id);
        self.dead.remove(&from);
        if shared(&far) >= TOO_CLOSE {
            return;
        }
        self.answers += 1;
        self.accepted += announced as u32;
        if let Some(a) = v.get("ip").and_then(Val::bytes).and_then(address) {
            self.seen_as = Some(a);
        }
        if !self.known.contains(&from) {
            self.known.insert(0, from);
            self.known.truncate(60);
        }
        if announced {
            return;
        }
        let token = r.get("token").and_then(Val::bytes).filter(|t| t.len() <= 64).map(<[u8]>::to_vec);
        self.near.insert(far, Node { addr: from, asked: true, token });
        if let Some(Val::List(l)) = r.get("values") {
            for a in l.iter().take(50).filter_map(|v| address(v.bytes()?)) {
                if self.found.len() < 200 {
                    self.found.insert(a);
                }
            }
        }
        let nodes = r.get("nodes").and_then(Val::bytes).unwrap_or_default();
        for n in nodes.chunks_exact(26).take(16) {
            let far = self.far(&n[..20].try_into().unwrap());
            if let (Some(addr), true) = (address(&n[20..]), shared(&far) < TOO_CLOSE) {
                self.near.entry(far).or_insert(Node { addr, asked: false, token: None });
            }
            if self.near.len() > 400 {
                self.near.pop_last();
            }
        }
    }

    fn far(&self, id: &Id) -> Id {
        std::array::from_fn(|i| id[i] ^ self.want[i])
    }
}

/// A node for tests: keeps announcements and knows a fixed list of other nodes.
pub struct Hub {
    pub id: Id,
    pub others: Vec<(Id, SocketAddrV4)>,
    held: HashMap<Vec<u8>, Vec<SocketAddrV4>>,
}
impl Hub {
    pub fn new(id: Id) -> Self {
        Hub { id, others: Vec::new(), held: HashMap::new() }
    }
    /// Runs one on its own thread; `others` are the nodes it tells about.
    pub fn serve(at: &str, others: Vec<(Id, SocketAddrV4)>) -> std::io::Result<std::net::SocketAddr> {
        let s = std::net::UdpSocket::bind(at)?;
        let at = s.local_addr()?;
        std::thread::spawn(move || {
            let mut hub = Hub { others, ..Hub::new(random()) };
            let mut b = [0; 2048];
            loop {
                if let Ok((n, std::net::SocketAddr::V4(from))) = s.recv_from(&mut b) {
                    if let Some(r) = hub.answer(from, &b[..n]) {
                        let _ = s.send_to(&r, from);
                    }
                }
            }
        });
        Ok(at)
    }
    pub fn answer(&mut self, from: SocketAddrV4, packet: &[u8]) -> Option<Vec<u8>> {
        let v = Val::decode(packet)?;
        let a = v.get("a")?;
        let hash = a.get("info_hash")?.bytes()?.to_vec();
        let mut r = vec![("id", Val::str(self.id))];
        match v.get("q")?.bytes()? {
            b"get_peers" => {
                r.push(("token", Val::str(compact(from))));
                let nodes: Vec<u8> = self.others.iter().flat_map(|(i, a)| i.iter().copied().chain(compact(*a))).collect();
                r.push(("nodes", Val::Str(nodes)));
                if let Some(l) = self.held.get(&hash) {
                    r.push(("values", Val::List(l.iter().map(|a| Val::str(compact(*a))).collect())));
                }
            }
            b"announce_peer" => {
                (a.get("token")?.bytes()? == compact(from)).then_some(())?;
                let own = match (a.get("implied_port"), a.get("port")) {
                    (Some(Val::Int(1)), _) => from,
                    (_, Some(Val::Int(p))) => SocketAddrV4::new(*from.ip(), *p as u16),
                    _ => return None,
                };
                let l = self.held.entry(hash).or_default();
                if !l.contains(&own) {
                    l.push(own);
                }
            }
            _ => return None,
        }
        let r = Val::Dict(r.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect());
        let mut out = Vec::new();
        Val::dict([("ip", Val::str(compact(from))), ("r", r), ("t", v.get("t")?.clone()), ("y", Val::str("r"))]).encode(&mut out);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bencode_round_trip_and_garbage() {
        // The get_peers example of BEP 5.
        let q = b"d1:ad2:id20:abcdefghij01234567899:info_hash20:mnopqrstuvwxyz123456e1:q9:get_peers1:t2:aa1:y1:qe";
        let v = Val::decode(q).unwrap();
        assert_eq!(v.get("a").unwrap().get("info_hash").unwrap().bytes().unwrap(), b"mnopqrstuvwxyz123456");
        let mut out = Vec::new();
        v.encode(&mut out);
        assert_eq!(out, q);
        for bad in [&b"d"[..], b"l", b"i12", b"99999999999999999999:a", b"5:abc", b"-1:a", b"d1:a", b"lllllllllllllllleeeeeeeeeeeeeeee", b"di1e1:ae", b""] {
            assert_eq!(Val::decode(bad), None, "{bad:?}");
        }
    }

    /// 60 nodes that each know a few others: both sides still end up at the same closest ones.
    #[test]
    fn two_strangers_meet_in_a_crowd() {
        let at = |i: usize| SocketAddrV4::new(Ipv4Addr::new(10, 0, 1, i as u8), 6881);
        let ids: Vec<Id> = (0..60).map(|_| random()).collect();
        let mut hubs: Vec<Hub> = ids.iter().map(|i| Hub::new(*i)).collect();
        for (i, h) in hubs.iter_mut().enumerate() {
            // Like real routing tables: the closest to itself, and some far away.
            let mut o: Vec<usize> = (0..60).filter(|&j| j != i).collect();
            o.sort_by_key(|&j| -> Id { std::array::from_fn(|b| ids[i][b] ^ ids[j][b]) });
            h.others = o.iter().take(8).chain(o.iter().step_by(9)).map(|&j| (ids[j], at(j))).collect();
        }
        let mut now = Instant::now();
        let want = random();
        let mut us = [0, 1].map(|k| (SocketAddrV4::new(Ipv4Addr::new(1, 1, 1, k + 1), 5000), Dht::new(want, vec![at(k as usize * 30)], now)));
        for _ in 0..200 {
            for (me, d) in &mut us {
                let mut out = Vec::new();
                d.tick(now, true, &mut out);
                for (to, p) in out {
                    if let Some(r) = hubs[to.ip().octets()[3] as usize].answer(*me, &p) {
                        d.hear(to, &r);
                    }
                }
            }
            now += Duration::from_millis(50);
        }
        let [(a, da), (b, db)] = us;
        assert!(da.found.contains(&b) && db.found.contains(&a));
        assert!(da.accepted >= 8 && da.seen_as == Some(a));
    }

    /// As in the public network: the nodes also name dead ones, and liars that claim to be next to any address.
    #[test]
    fn two_strangers_meet_among_dead_nodes_and_liars() {
        let at = |net: u8, i: usize| SocketAddrV4::new(Ipv4Addr::new(10, 0, net, i as u8), 6881);
        let want: Id = random();
        // `bits` leading bits as in `want`.
        let near = |bits: usize| -> Id {
            let r: Id = random();
            std::array::from_fn(|b| if b < bits / 8 { want[b] } else if b == bits / 8 { want[b] ^ 0x80 >> (bits % 8) } else { r[b] })
        };
        let mut hubs: Vec<Hub> = (0..40).map(|i| Hub::new(near(i % 14))).collect();
        let living: Vec<_> = hubs.iter().enumerate().map(|(i, h)| (h.id, at(1, i))).collect();
        let dead: Vec<_> = (0..24).map(|i| (near(16 + i % 8), at(2, i))).collect();
        let liars: Vec<_> = (0..10).map(|i| (near(48 + i * 8), at(3, i))).collect();
        for (i, h) in hubs.iter_mut().enumerate() {
            h.others = living.iter().skip(i / 2 % 4).step_by(4).chain(dead.iter().skip(i % 3).step_by(3)).chain(&liars[i % 10..][..1]).copied().collect();
        }
        let mut now = Instant::now();
        let mut us = [0, 1].map(|k| (SocketAddrV4::new(Ipv4Addr::new(1, 1, 1, k + 1), 5000), Dht::new(want, vec![at(1, k as usize * 30)], now)));
        for _ in 0..600 {
            for (me, d) in &mut us {
                let mut out = Vec::new();
                d.tick(now, true, &mut out);
                for (to, p) in out {
                    let [_, _, net, i] = to.ip().octets();
                    match net {
                        1 => d.hear(to, &hubs[i as usize].answer(*me, &p).unwrap()),
                        3 => {
                            // Forgets everything between questions.
                            let mut liar = Hub { others: liars.clone(), ..Hub::new(near(120)) };
                            if let Some(r) = liar.answer(*me, &p) {
                                d.hear(to, &r);
                            }
                        }
                        _ => {}
                    }
                }
            }
            now += Duration::from_millis(50);
        }
        let [(a, da), (b, db)] = us;
        assert!(da.found.contains(&b) && db.found.contains(&a));
        assert!(da.accepted >= 8);
    }
}
