//! Table geometry, copied from the original's data section.

/// A cushion face. `a` is the rotation that turns it into a horizontal wall at `y`;
/// `bounce` scales the normal rebound.
#[derive(Clone, Copy, Debug)]
pub struct Rail {
    pub p: [f32; 2],
    pub q: [f32; 2],
    pub bounce: f32,
    pub angle: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// American pool table (8-ball, 9-ball, Killer, Speed Ball).
    Pool,
    /// Snooker table: longer, tighter pockets, smaller balls.
    Snooker,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub kind: Kind,
    pub half_w: f32,
    pub half_h: f32,
    /// Ball diameter.
    pub ball: f32,
    pub pockets: [[f32; 2]; 6],
    /// 18 faces followed by 12 corner points.
    pub rails: [Rail; 30],
    /// The same rails in rail space: x range and wall height.
    pub local: [Rail; 30],
}

pub const FACES: usize = 18;

impl Table {
    pub fn new(kind: Kind) -> Self {
        // x of the corner jaw, y of the corner jaw, middle jaw, mouth, table size
        let (w, h, cy, cx, mx, mt, oy, ball, pockets) = match kind {
            Kind::Pool => (11.0, 6.65, 5.525, 9.875, 1.125, 0.625, 6.525, 1.0, [[11.0, 6.65], [0.0, 6.9825]]),
            Kind::Snooker => {
                (11.5, 7.15, 6.24375, 10.59375, 0.90625, 0.40625, 7.24375, 0.8125, [[11.5, 7.15], [0.0, 7.3645]])
            }
        };
        let r = |p: [f32; 2], q: [f32; 2], bounce, angle| Rail { p, q, bounce, angle };
        let (ow, oh, ox) = (w + 1.0, h + 1.0, cx + 1.0);
        let rails = [
            r([-ow, -oy], [-w, -cy], 1.0, 57344),
            r([-cx, -h], [-ox, -oh], 1.0, 24576),
            r([-mx, -h], [-cx, -h], 1.0, 32768),
            r([-mt, -oh], [-mx, -h], 0.5, 44317),
            r([mx, -h], [mt, -oh], 0.5, 21219),
            r([cx, -h], [mx, -h], 1.0, 32768),
            r([ox, -oh], [cx, -h], 1.0, 40960),
            r([w, -cy], [ow, -oy], 1.0, 8192),
            r([-w, cy], [-ow, oy], 1.0, 40960),
            r([-ox, oh], [-cx, h], 1.0, 8192),
            r([-cx, h], [-mx, h], 1.0, 0),
            r([-mx, h], [-mt, oh], 0.5, 53987),
            r([mt, oh], [mx, h], 0.5, 11549),
            r([mx, h], [cx, h], 1.0, 0),
            r([cx, h], [ox, oh], 1.0, 57344),
            r([ow, oy], [w, cy], 1.0, 24576),
            r([-w, -cy], [-w, cy], 1.0, 49152),
            r([w, cy], [w, -cy], 1.0, 16384),
            r([-w, -cy], [0.0; 2], 1.0, 53248),
            r([-cx, -h], [0.0; 2], 1.0, 28672),
            r([-mx, -h], [0.0; 2], 1.0, 38543),
            r([mx, -h], [0.0; 2], 1.0, 26993),
            r([cx, -h], [0.0; 2], 1.0, 36864),
            r([w, -cy], [0.0; 2], 1.0, 12288),
            r([w, cy], [0.0; 2], 1.0, 20480),
            r([cx, h], [0.0; 2], 1.0, 61440),
            r([mx, h], [0.0; 2], 1.0, 5774),
            r([-mx, h], [0.0; 2], 1.0, 59762),
            r([-cx, h], [0.0; 2], 1.0, 4096),
            r([-w, cy], [0.0; 2], 1.0, 45056),
        ];
        let [[px, py], [_, my]] = pockets;
        Table {
            kind,
            half_w: w,
            half_h: h,
            ball,
            pockets: [[-px, -py], [0.0, -my], [px, -py], [-px, py], [0.0, my], [px, py]],
            rails,
            local: rails.map(to_local),
        }
    }

    pub fn radius(&self) -> f32 {
        self.ball * 0.5
    }

    /// Nearest pocket and the squared distance to it.
    pub fn nearest_pocket(&self, x: f32, y: f32) -> (usize, f32) {
        let mut best = (0, 1e9);
        for (i, p) in self.pockets.iter().enumerate() {
            let d = (x - p[0]) * (x - p[0]) + (y - p[1]) * (y - p[1]);
            if d < best.1 {
                best = (i, d);
            }
        }
        best
    }
}

fn to_local(r: Rail) -> Rail {
    let (x0, y0) = super::trig::rotate(r.p[0], r.p[1], r.angle);
    let (x1, y1) = super::trig::rotate(r.q[0], r.q[1], r.angle);
    Rail { p: [x0, y0], q: [x1, y1], ..r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_are_flat_walls_in_rail_space() {
        for kind in [Kind::Pool, Kind::Snooker] {
            for (i, r) in Table::new(kind).local[..FACES].iter().enumerate() {
                assert!((r.p[1] - r.q[1]).abs() < 0.002, "{kind:?} rail {i}: {r:?}");
                assert!(r.p[0] < r.q[0], "{kind:?} rail {i} is reversed: {r:?}");
            }
        }
    }
}
