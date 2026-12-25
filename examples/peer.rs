//! Network check without a window: peer hub ADDR | peer host CODE | peer join CODE. TRICKSHOT_DHT names the hub.
//! peer look CODE only reads the public DHT: is the room listed, and how do other computers see this router.
//! With PUBLIC=1 the home network is left out, so the two can meet only through the DHT.
//! Host and guest swap 200 messages each way and say how long everything took.
use std::time::{Duration, Instant};
use trickshot::net::{dht::Hub, Config, Event, Net};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "hub" {
        println!("hub {}", Hub::serve(&a[2], Vec::new()).unwrap());
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }
    if a[1] == "look" {
        return look(&a[2]);
    }
    let host = a[1] == "host";
    let limit = Duration::from_secs(a.get(3).map_or(30, |s| s.parse().unwrap()));
    let net = Net::start(host, &a[2], &a[1], Config { router: false, lan: std::env::var("PUBLIC").is_err(), ..Config::new(None) });
    let start = Instant::now();
    let (mut n, mut met) = (0u32, 0.0);
    while start.elapsed() < limit {
        while let Some(e) = net.poll() {
            match e {
                Event::Joined(..) | Event::Entered(..) => {
                    met = start.elapsed().as_secs_f32();
                    for i in 0..200u32 {
                        net.send(None, vec![i as u8; 300]);
                    }
                }
                Event::Got(_, m) => {
                    assert_eq!(m, vec![n as u8; 300]);
                    n += 1;
                }
                e => println!("{}: {e:?}", a[1]),
            }
        }
        if n == 200 {
            println!("{}: met after {met:.1} s, 200 messages in order after {:.1} s", a[1], start.elapsed().as_secs_f32());
            std::thread::sleep(Duration::from_secs(1));
            return;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    println!("{}: no connection, {n} messages", a[1]);
    std::process::exit(1);
}

fn look(code: &str) {
    use std::collections::BTreeSet;
    use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
    use trickshot::net::{cipher::derive, dht::{Dht, ENTRY}};
    let start = Instant::now();
    let s = UdpSocket::bind("0.0.0.0:0").unwrap();
    s.set_read_timeout(Some(Duration::from_millis(8))).unwrap();
    let entry = ENTRY.iter().filter_map(|e| e.to_socket_addrs().ok()).flatten().filter_map(|a| if let SocketAddr::V4(a) = a { Some(a) } else { None }).collect();
    let mut d = Dht::new(derive(code).0, entry, start);
    let (mut seen, mut first, mut b) = (BTreeSet::new(), None, [0; 2048]);
    while start.elapsed() < Duration::from_secs(25) {
        let mut out = Vec::new();
        d.tick(Instant::now(), true, &mut out);
        for (to, p) in out {
            // Reads only.
            if !p.windows(13).any(|w| w == b"announce_peer") {
                let _ = s.send_to(&p, to);
            }
        }
        if let Ok((n, SocketAddr::V4(from))) = s.recv_from(&mut b) {
            d.hear(from, &b[..n]);
            seen.extend(d.seen_as);
        }
        if first.is_none() && !d.found.is_empty() {
            first = Some(start.elapsed().as_secs_f32());
        }
    }
    let own = d.found.iter().filter(|f| seen.iter().any(|s| s.ip() == f.ip())).count();
    let ips: BTreeSet<_> = seen.iter().map(|s| *s.ip()).collect();
    // Counts only: public addresses do not belong in a log.
    println!("look: {} answers, room first seen after {first:?} s, {} addresses listed, {own} of them this router", d.answers, d.found.len());
    println!("look: others see {} address(es) and {} port(s) for one socket", ips.len(), seen.len());
}
