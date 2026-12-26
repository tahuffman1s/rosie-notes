//! Handwriting to Markdown, on the device.
//!
//! A page of strokes is read in four steps:
//!
//! 1. [`page`]: the strokes are sorted into the lines they were written on (the ruled
//!    lines say where), long flat strokes are taken out as underlines, crossings-out
//!    and rules, and what is left of a line is gathered into *atoms*: strokes that lie
//!    over one another and so belong to one character.
//! 2. [`decode`]: a line is read. One, two, three or four atoms next to each other may
//!    be a character; each such group is drawn small ([`raster`]) and shown to the
//!    classifier ([`net`]). The reading of the whole line is the one that scores best,
//!    counting what the classifier saw, where each character stands between baseline
//!    and capital height, the gaps, and the words: a reading that makes English words
//!    ([`lexicon`]) beats one that does not. That is where spelling is put right.
//! 3. [`structure`]: what a line is. A `#`, a dash or a dot before it, a number, a
//!    box, how far it is indented, how big it is written and whether it is underlined
//!    make it a heading, a list item, a task, a quotation or text.
//! 4. [`structure::markdown`]: the lines as Markdown, lines of one paragraph joined.
//!
//! Nothing here needs the network or leaves the device.

pub mod decode;
pub mod lexicon;
pub mod net;
pub mod page;
pub mod raster;
pub mod structure;

use crate::ink::Ink;

pub use structure::{Kind, ReadLine};

/// Read `ink` and write it as Markdown. `progress(done, of)` is called as lines are read.
pub fn recognize(ink: &Ink, progress: &mut dyn FnMut(usize, usize)) -> String {
    recognize_with(ink, &decode::Params::default(), progress)
}

/// [`recognize`] with other weights than the usual.
pub fn recognize_with(
    ink: &Ink,
    params: &decode::Params,
    progress: &mut dyn FnMut(usize, usize),
) -> String {
    let pages: Vec<page::PageInk> = ink
        .pages
        .iter()
        .map(|p| page::PageInk::new(&p.strokes, ink.width as f32, ink.pitch as f32))
        .collect();
    let total: usize = pages.iter().map(|p| p.lines.len()).sum();
    let mut before = 0;
    let mut out = String::new();
    for p in &pages {
        let lines =
            structure::read_with(p, params, &mut |i| progress(before + i + 1, total.max(1)));
        before += p.lines.len();
        let md = structure::markdown(&lines, p);
        if md.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&md);
    }
    out
}
