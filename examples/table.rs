//! Renders sample tables: cargo run --release --example table OUT_PREFIX
use trickshot::{gfx::*, scene::*, sim::rules::*};
fn main() {
    let out = std::env::args().nth(1).expect("output prefix");
    let data = std::path::Path::new("data");
    let (mut g, mut c) = (Gpu::headless(data), Canvas::new(data));
    for (n, (game, look)) in [
        (Game::UsPool, Look { baize: 26, finish: 5, ..Default::default() }),
        (Game::Snooker, Look { baize: 4, finish: 5, ..Default::default() }),
        (Game::UsPool, Look { baize: 71, finish: 7, set: 1, ..Default::default() }),
        (Game::EuroPool, Look { baize: 68, finish: 6, page: 2, set: 5, ..Default::default() }),
    ]
    .into_iter()
    .enumerate()
    {
        let mut m = Match::new(game, vec![Player::new("a", false), Player::new("b", true)], US_RULES, 7);
        c.clear();
        table_view(&mut c);
        let t = Table::new(m.world.table.kind);
        t.draw(&mut c, &look);
        if !game.is_snooker() {
            // Spread the balls and turn some numbers to the viewer.
            for i in 1..16 {
                (m.world.balls[i].x, m.world.balls[i].y) = ((i % 5) as f32 * 3.0 - 6.0, (i / 5) as f32 * 3.0 - 4.0);
                if i % 2 == 0 {
                    m.world.balls[i].orient = IDENTITY;
                }
            }
        }
        draw_balls(&mut c, game, &m.kinds, &m.world.balls, &look);
        t.covers(&mut c, &look);
        g.render(&c);
        g.save(std::path::Path::new(&format!("{out}{n}.png")));
    }
}
