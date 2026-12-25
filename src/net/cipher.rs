//! XChaCha20-Poly1305 (RFC 8439, draft-irtf-cfrg-xchacha), checked against the published vectors below.
use sha2::{Digest, Sha256};

type Words = [u32; 16];

fn rounds(s: &mut Words) {
    let mut q = |a: usize, b: usize, c: usize, d: usize| {
        for (x, y, z, by) in [(a, b, d, 16), (c, d, b, 12), (a, b, d, 8), (c, d, b, 7)] {
            s[x] = s[x].wrapping_add(s[y]);
            s[z] = (s[z] ^ s[x]).rotate_left(by);
        }
    };
    for _ in 0..10 {
        q(0, 4, 8, 12);
        q(1, 5, 9, 13);
        q(2, 6, 10, 14);
        q(3, 7, 11, 15);
        q(0, 5, 10, 15);
        q(1, 6, 11, 12);
        q(2, 7, 8, 13);
        q(3, 4, 9, 14);
    }
}

fn start(key: &[u8; 32], last: [u8; 16]) -> Words {
    let mut s = [0x61707865, 0x3320646e, 0x79622d32, 0x6b206574, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for (w, b) in s[4..].iter_mut().zip(key.chunks_exact(4).chain(last.chunks_exact(4))) {
        *w = u32::from_le_bytes(b.try_into().unwrap());
    }
    s
}

fn block(key: &[u8; 32], count: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut last = [0; 16];
    last[..4].copy_from_slice(&count.to_le_bytes());
    last[4..].copy_from_slice(nonce);
    let first = start(key, last);
    let mut s = first;
    rounds(&mut s);
    let mut out = [0; 64];
    for (o, (a, b)) in out.chunks_exact_mut(4).zip(s.iter().zip(first)) {
        o.copy_from_slice(&a.wrapping_add(b).to_le_bytes());
    }
    out
}

fn hchacha(key: &[u8; 32], nonce: &[u8; 16]) -> [u8; 32] {
    let mut s = start(key, *nonce);
    rounds(&mut s);
    let mut out = [0; 32];
    for (o, w) in out.chunks_exact_mut(4).zip(s[..4].iter().chain(&s[12..])) {
        o.copy_from_slice(&w.to_le_bytes());
    }
    out
}

fn poly1305(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 16] {
    const M: u64 = 0x3ffffff;
    let w = |i: usize| u32::from_le_bytes(key[i..i + 4].try_into().unwrap()) as u64;
    let r = [w(0) & M, w(3) >> 2 & 0x3ffff03, w(6) >> 4 & 0x3ffc0ff, w(9) >> 6 & 0x3f03fff, w(12) >> 8 & 0x00fffff];
    let mut h = [0u64; 5];
    let whole: Vec<u8> = parts.concat();
    for c in whole.chunks(16) {
        let mut b = [0u8; 17];
        b[..c.len()].copy_from_slice(c);
        b[c.len()] = 1;
        let w = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64;
        h[0] += w(0) & M;
        h[1] += w(3) >> 2 & M;
        h[2] += w(6) >> 4 & M;
        h[3] += w(9) >> 6 & M;
        h[4] += w(12) >> 8 | (b[16] as u64) << 24;
        let mut d = [0u64; 5];
        for (i, x) in h.iter().enumerate() {
            for (j, y) in r.iter().enumerate() {
                d[(i + j) % 5] += x * y * if i + j > 4 { 5 } else { 1 };
            }
        }
        let mut carry = 0;
        for k in 0..5 {
            d[k] += carry;
            carry = d[k] >> 26;
            h[k] = d[k] & M;
        }
        h[0] += carry * 5;
        h[1] += h[0] >> 26;
        h[0] &= M;
    }
    for _ in 0..2 {
        let mut carry = 0;
        for x in &mut h {
            *x += carry;
            carry = *x >> 26;
            *x &= M;
        }
        h[0] += carry * 5;
    }
    // Subtract the prime once if h is not below it.
    let mut g = h;
    let mut carry = 5;
    for x in &mut g {
        *x += carry;
        carry = *x >> 26;
        *x &= M;
    }
    if carry > 0 {
        h = g;
    }
    let n = h[0] as u128 | (h[1] as u128) << 26 | (h[2] as u128) << 52 | (h[3] as u128) << 78 | (h[4] as u128) << 104;
    n.wrapping_add(u128::from_le_bytes(key[16..].try_into().unwrap())).to_le_bytes()
}

fn apply(key: &[u8; 32], nonce: &[u8; 12], data: &mut [u8]) {
    for (n, c) in data.chunks_mut(64).enumerate() {
        for (x, k) in c.iter_mut().zip(block(key, n as u32 + 1, nonce)) {
            *x ^= k;
        }
    }
}

fn tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], sealed: &[u8]) -> [u8; 16] {
    let once: [u8; 32] = block(key, 0, nonce)[..32].try_into().unwrap();
    let pad = |n: usize| &[0u8; 16][..(16 - n % 16) % 16];
    poly1305(&once, &[aad, pad(aad.len()), sealed, pad(sealed.len()), &(aad.len() as u64).to_le_bytes(), &(sealed.len() as u64).to_le_bytes()])
}

fn extend(key: &[u8; 32], nonce: &[u8; 24]) -> ([u8; 32], [u8; 12]) {
    let mut n = [0; 12];
    n[4..].copy_from_slice(&nonce[16..]);
    (hchacha(key, nonce[..16].try_into().unwrap()), n)
}

/// Encrypts and signs: nonce, text, tag. A fresh random nonce each time makes the shared key safe to reuse.
pub fn seal(key: &[u8; 32], text: &[u8]) -> Vec<u8> {
    let nonce: [u8; 24] = random();
    let (k, n) = extend(key, &nonce);
    let mut out = nonce.to_vec();
    out.extend(text);
    apply(&k, &n, &mut out[24..]);
    let t = tag(&k, &n, &[], &out[24..]);
    out.extend(t);
    out
}

/// The text, or nothing unless it was sealed with this key.
pub fn open(key: &[u8; 32], packet: &[u8]) -> Option<Vec<u8>> {
    let (nonce, rest) = packet.split_first_chunk::<24>()?;
    let (sealed, sign) = rest.split_last_chunk::<16>()?;
    let (k, n) = extend(key, nonce);
    let wrong = tag(&k, &n, &[], sealed).iter().zip(sign).fold(0, |a, (x, y)| a | (x ^ y));
    (wrong == 0).then(|| {
        let mut text = sealed.to_vec();
        apply(&k, &n, &mut text);
        text
    })
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("the system has no random numbers");
    b
}

/// Turns a room code into the room's address in the DHT and its key. Slow on purpose: the address is public,
/// and each guess at the code behind it has to cost this much.
pub fn derive(code: &str) -> ([u8; 20], [u8; 32]) {
    let mut h: [u8; 32] = Sha256::digest([b"trickshot room 1 ", code.as_bytes()].concat()).into();
    for _ in 0..200_000 {
        h = Sha256::digest(h).into();
    }
    let part = |name: &[u8]| -> [u8; 32] { Sha256::digest([name, &h].concat()).into() };
    (part(b"address")[..20].try_into().unwrap(), part(b"key"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
    }
    fn count<const N: usize>(from: u8) -> [u8; N] {
        std::array::from_fn(|i| from + i as u8)
    }

    #[test]
    fn matches_the_published_vectors() {
        // RFC 8439 2.3.2
        let b = block(&count(0), 1, &hex("000000090000004a00000000").try_into().unwrap());
        assert_eq!(b[..16], hex("10f1e7e4d13b5915500fdd1fa32071c4"));
        assert_eq!(b[48..], hex("b5129cd1de164eb9cbd083e8a2503c4e"));
        // RFC 8439 2.5.2
        let k = hex("85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b").try_into().unwrap();
        assert_eq!(poly1305(&k, &[b"Cryptographic Forum Research Group"])[..], hex("a8061dc1305136c6c22b8baf0c0127a9"));
        // RFC 8439 A.3 vector 7: the sum passes the prime
        let mut k = [0; 32];
        k[0] = 1;
        let m = hex("ffffffffffffffffffffffffffffffff f0ffffffffffffffffffffffffffffff 11000000000000000000000000000000");
        assert_eq!(poly1305(&k, &[&m])[..], hex("05000000000000000000000000000000"));
        // draft-irtf-cfrg-xchacha 2.2.1
        let h = hchacha(&count(0), &hex("000000090000004a0000000031415927").try_into().unwrap());
        assert_eq!(h[..], hex("82413b4227b27bfed30e42508a877d73a0f9e4d58a74a853c12ec41326d3ecdc"));
        // RFC 8439 2.8.2
        let mut t = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.".to_vec();
        let (key, nonce) = (count(0x80), hex("070000004041424344454647").try_into().unwrap());
        apply(&key, &nonce, &mut t);
        assert_eq!(t[..16], hex("d31a8d34648e60db7b86afbc53ef7ec2"));
        assert_eq!(tag(&key, &nonce, &hex("50515253c0c1c2c3c4c5c6c7"), &t)[..], hex("1ae10b594f09e26a7e902ecbd0600691"));
    }

    #[test]
    fn a_changed_packet_does_not_open() {
        let key = random();
        for n in [0, 1, 63, 64, 65, 900] {
            let text = vec![7; n];
            let p = seal(&key, &text);
            assert_eq!(open(&key, &p), Some(text));
            for i in [0, 23, p.len() - 17, p.len() - 1] {
                let mut bad = p.clone();
                bad[i] ^= 1;
                assert_eq!(open(&key, &bad), None);
            }
            assert_eq!(open(&random(), &p), None);
        }
        assert_eq!(open(&key, &[0; 39]), None);
    }
}
