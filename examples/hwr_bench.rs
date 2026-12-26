//! How long the parts of the reader take: the classifier alone, and a page.
//!
//!     cargo run --release --example hwr_bench -- PAGE.ink

use rosie_notes::hwr::{self, net::Net, raster};
use rosie_notes::ink::Ink;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("an ink file");
    let ink = Ink::from_text(&std::fs::read_to_string(path).unwrap()).expect("an ink file");
    let t = Instant::now();
    let net = Net::get();
    println!(
        "model unpacked in {:.1} ms",
        t.elapsed().as_secs_f32() * 1e3
    );
    let t = Instant::now();
    hwr::lexicon::Lexicon::get();
    println!(
        "word list unpacked in {:.1} ms",
        t.elapsed().as_secs_f32() * 1e3
    );
    let glyph = raster::render(&[&[(0.0, 0.0), (10.0, 20.0), (20.0, 0.0)]]);
    let t = Instant::now();
    let n = 2000;
    let mut sum = 0.0;
    for _ in 0..n {
        sum += net.classify(&glyph)[0];
    }
    println!(
        "classifier: {:.3} ms a picture ({sum:.0})",
        t.elapsed().as_secs_f32() * 1e3 / n as f32
    );
    let t = Instant::now();
    let mut lines = 0;
    let md = hwr::recognize(&ink, &mut |_, of| lines = of);
    let ms = t.elapsed().as_secs_f32() * 1e3;
    println!(
        "page: {ms:.0} ms, {lines} lines, {} characters",
        md.chars().count()
    );
}
