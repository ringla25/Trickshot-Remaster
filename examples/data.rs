//! Makes the game's data from the original disc, as the installer does, in steps:
//! cargo run --release --example data minimal DISC DATA | remake DISC DATA WORK | before DISC WORK | after DISC WORK DATA
use std::path::Path;
use trickshot::{disc::Disc, remaster::*};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = Disc::open(a[2].as_ref()).unwrap_or_else(|e| panic!("{e}"));
    let p = |i: usize| Path::new(&a[i]);
    let r = match a[1].as_str() {
        "minimal" => minimal(&d, p(3), &|_| {}),
        "remake" => trickshot::tools::remake(&d, p(4), p(3), &|k, s| { eprintln!("{:.0}% {s}", k * 100.0); true }),
        "before" => before(&d, p(3)),
        _ => after(&d, p(3), p(4), &|_| {}),
    };
    r.unwrap_or_else(|e| panic!("{e}"));
}
