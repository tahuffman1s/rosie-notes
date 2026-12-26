//! Measures the handwriting reader on pages whose text is known.
//!
//!     cargo run --release --example hwr_eval -- DIR [--show] [--png]
//!
//! DIR holds NAME.ink and NAME.md pairs (`tools/hwr/make_pages.py` makes them). Prints the
//! share of characters and of words read wrong, and with --show every page that differs.
//! --png writes NAME.png, the page as it was written. `name=value` sets one of the reader's
//! weights (`hwr::decode::Params`), to try values out.

use rosie_notes::hwr;
use rosie_notes::ink::Ink;
use std::time::Instant;

/// The least number of single-item changes that turn `a` into `b`.
fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut diag = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let up = row[j];
            row[j] = if a[i - 1] == b[j - 1] {
                diag
            } else {
                1 + diag.min(up).min(row[j - 1])
            };
            diag = up;
        }
    }
    row[b.len()]
}

fn write_png(ink: &Ink, path: &std::path::Path) {
    let (w, h) = (ink.width as usize, ink.height as usize);
    let mut c = tusche::Canvas::new(w, h);
    c.fill(tusche::Ink::White);
    let mut y = ink.pitch as i32;
    while y < h as i32 {
        c.rect(tusche::Rect::new(0, y, w as u32, 1), tusche::Ink::Grey(170));
        y += ink.pitch as i32;
    }
    for s in &ink.pages[0].strokes {
        let at = |p: (i16, i16)| (p.0 as i32, p.1 as i32);
        if s.pts.len() == 1 {
            c.disc(s.pts[0].0 as i32, s.pts[0].1 as i32, 2, tusche::Ink::Black);
        }
        for p in s.pts.windows(2) {
            c.line(at(p[0]), at(p[1]), 3, tusche::Ink::Black);
        }
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut enc = png::Encoder::new(file, w as u32, h as u32);
    enc.set_color(png::ColorType::Grayscale);
    enc.write_header()
        .unwrap()
        .write_image_data(c.pixels())
        .unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().expect("a directory of NAME.ink and NAME.md");
    let (show, png) = (
        args.iter().any(|a| a == "--show"),
        args.iter().any(|a| a == "--png"),
    );
    let mut params = hwr::decode::Params::default();
    for a in &args[1..] {
        if let Some((k, v)) = a.split_once('=') {
            assert!(
                params.set(k, v.parse().expect("a number")),
                "no weight called {k}"
            );
        }
    }
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "ink"))
        .collect();
    names.sort();
    let (mut chars, mut char_errs, mut words, mut word_errs, mut exact, mut lines) =
        (0, 0, 0, 0, 0, 0usize);
    let started = Instant::now();
    for path in &names {
        let ink = Ink::from_text(&std::fs::read_to_string(path).unwrap()).expect("an ink file");
        let want = std::fs::read_to_string(path.with_extension("md")).unwrap();
        let want = want.trim_end();
        if png {
            write_png(&ink, &path.with_extension("png"));
        }
        let got = hwr::recognize_with(&ink, &params, &mut |_, _| {});
        let (a, b): (Vec<char>, Vec<char>) = (want.chars().collect(), got.chars().collect());
        chars += a.len();
        char_errs += distance(&a, &b);
        let (a, b): (Vec<&str>, Vec<&str>) = (
            want.split_whitespace().collect(),
            got.split_whitespace().collect(),
        );
        words += a.len();
        word_errs += distance(&a, &b);
        let (a, b): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
        lines += a.len();
        exact += a.iter().filter(|l| b.contains(l)).count();
        if show && want != got {
            println!("--- {}\n{want}\n+++\n{got}\n", path.display());
        }
    }
    let pct = |n: usize, of: usize| 100.0 * n as f32 / of.max(1) as f32;
    println!(
        "{} pages, {chars} characters: {:.2}% wrong; {words} words: {:.2}% wrong; lines read exactly: {:.1}%; {:.0} ms a page",
        names.len(),
        pct(char_errs, chars),
        pct(word_errs, words),
        pct(exact, lines),
        started.elapsed().as_millis() as f32 / names.len().max(1) as f32
    );
}
