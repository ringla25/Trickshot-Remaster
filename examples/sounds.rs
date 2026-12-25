//! Plays every effect the game uses, for checking the mixer (point ALSA at a file to stay silent).
use trickshot::{audio::Audio, ui::Sound};
fn main() {
    let a = Audio::open(std::path::Path::new("data"));
    for name in std::env::args().skip(1) {
        a.play(Sound { name: Box::leak(name.into_boxed_str()), volume: 0.8 });
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}
