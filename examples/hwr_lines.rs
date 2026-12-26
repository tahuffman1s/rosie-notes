//! Prints how the reader sees one page: its lines, their sizes and what each was read as.
//!
//!     cargo run --release --example hwr_lines -- PAGE.ink

use rosie_notes::hwr::{page::PageInk, structure};
use rosie_notes::ink::Ink;

fn main() {
    let path = std::env::args().nth(1).expect("an ink file");
    let ink = Ink::from_text(&std::fs::read_to_string(path).unwrap()).expect("an ink file");
    for p in &ink.pages {
        let page = PageInk::new(&p.strokes, ink.width as f32, ink.pitch as f32);
        let read = structure::read(&page, &mut |_| {});
        for (l, r) in page.lines.iter().zip(&read) {
            println!(
                "row {}+{} atoms {:2} base {:6.1} slope {:+.3} cap {:5.1} xh {:5.1} x {:5.1}..{:5.1} first {:5.1} marks {} {:?} {:?}",
                l.row,
                l.rows,
                l.atoms.len(),
                l.baseline,
                l.slope,
                l.cap,
                l.xh,
                r.x0,
                r.x1,
                r.first_w,
                l.marks.len(),
                r.kind,
                r.text
            );
        }
        println!("{}", structure::markdown(&read, &page));
    }
}
