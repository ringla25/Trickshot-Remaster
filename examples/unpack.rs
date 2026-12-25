//! Copies the original's files out of a disc image: cargo run --release --example unpack DISC FOLDER
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = trickshot::disc::Disc::open(a[1].as_ref()).unwrap_or_else(|e| panic!("{e}"));
    for n in d.names() {
        let to = std::path::Path::new(&a[2]).join(n);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, d.get(n).unwrap()).unwrap();
    }
    println!("{} files", d.names().count());
}
