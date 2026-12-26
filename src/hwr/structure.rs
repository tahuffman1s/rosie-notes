//! What the lines of a page are, and the page as Markdown.
//!
//! How something is written says what it is, the way it does on paper:
//!
//! | Written | Read as |
//! |---|---|
//! | `#`, `##`, `###` before a line | a heading of that level |
//! | a line twice as big as the rest | a heading (`#`) |
//! | a line underlined from end to end | a heading (`##`; underlined twice `#`) |
//! | a dash, a dot or a star before a line | a list item |
//! | `1.` or `1)` before a line | a numbered item |
//! | a box before a line; with a tick or a cross in it | a task; done |
//! | `>` before a line | a quotation |
//! | a line begun further right | an item one level deeper |
//! | a ruled row left empty | the end of a paragraph |
//! | a long stroke across the page | a rule (`---`) |
//! | words underlined | **bold** |
//! | words crossed out | ~~struck through~~ |

use super::decode::{self, Params, Word};
use super::net::{Net, BOX, TICKED};
use super::page::{Atom, LineInk, Mark, PageInk};
use super::raster;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Heading(u8),
    Bullet,
    Number(String),
    Task(bool),
    Quote,
    Rule,
}

/// A line as it was read.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadLine {
    pub kind: Kind,
    /// The words, with Markdown for bold and struck through already in them.
    pub text: String,
    /// Where the line starts (its marker, if it has one) and ends, in dots.
    pub x0: f32,
    pub x1: f32,
    /// Where its text starts, after the marker.
    pub text_x0: f32,
    /// How wide its first word is.
    pub first_w: f32,
    pub row: usize,
    pub rows: usize,
}

/// The classifier's best answer for one atom, and ln of how sure it is.
fn top_class(page: &PageInk, a: &Atom) -> (char, f32) {
    let strokes: Vec<&[(f32, f32)]> = a
        .strokes
        .iter()
        .map(|&s| page.paths[s].pts.as_slice())
        .collect();
    let net = Net::get();
    let lp = net.classify(&raster::render(&strokes));
    let best = (0..lp.len())
        .max_by(|a, b| lp[*a].total_cmp(&lp[*b]))
        .unwrap_or(0);
    (net.classes[best], lp[best])
}

/// A box drawn at the start of the line: `Some(ticked)`. The classifier knows boxes,
/// empty and ticked, from ones drawn for it (`synth_box` in `tools/hwr/hw.py`).
fn task_box(page: &PageInk, line: &LineInk) -> Option<bool> {
    let a = line.atoms.first()?;
    let side = a.w().max(a.h());
    // About as big as a letter, and about square (a tick may fly out of it).
    if side < 0.4 * line.cap || side > 2.0 * line.cap || a.w() < 0.5 * a.h() || a.h() < 0.4 * a.w()
    {
        return None;
    }
    let (c, lp) = top_class(page, a);
    if lp < (0.6f32).ln() {
        return None;
    }
    match c {
        BOX => Some(false),
        TICKED => Some(true),
        _ => None,
    }
}

/// What stands before the line's text, and how many atoms it takes.
fn marker(page: &PageInk, line: &LineInk) -> (Kind, usize) {
    let atoms = &line.atoms;
    let (cap, xh) = (line.cap.max(1.0), line.xh.max(1.0));
    let Some(a) = atoms.first() else {
        return (Kind::Text, 0);
    };
    let gap_after = |i: usize| atoms.get(i + 1).map(|n| n.x0 - atoms[i].x1);
    if let Some(done) = task_box(page, line) {
        // A tick may be an atom of its own that ends up beside the box.
        return (Kind::Task(done), 1);
    }
    let up = (line.base_at(a.x0) - (a.y0 + a.y1) / 2.0) / cap;
    let wide_gap = gap_after(0).is_some_and(|g| g >= 0.45 * xh);
    // A dash or a dot, in the middle of the line's height, with room after it.
    let dash = a.w() > 1.8 * a.h() && a.w() > 0.15 * cap && a.w() < 1.3 * cap;
    let dot = a.w().max(a.h()) < 0.36 * cap;
    if wide_gap && (dash || dot) && (0.12..0.85).contains(&up) {
        return (Kind::Bullet, 1);
    }
    if a.w().max(a.h()) < 0.3 * cap {
        return (Kind::Text, 0);
    }
    let (c, lp) = top_class(page, a);
    let sure = lp > (0.45f32).ln();
    match c {
        // A # is drawn with several strokes and has room after it; one stroke that
        // looks like it is a letter.
        '#' if lp > (0.7f32).ln() && a.strokes.len() >= 2 && atoms.len() > 1 => {
            let mut n = 1;
            while n < 4 && n + 1 < atoms.len() && gap_after(n - 1).is_some_and(|g| g < 0.8 * cap) {
                let (c, lp) = top_class(page, &atoms[n]);
                if c != '#' || lp < (0.7f32).ln() || atoms[n].strokes.len() < 2 {
                    break;
                }
                n += 1;
            }
            (Kind::Heading(n as u8), n)
        }
        '*' | '+' if sure && wide_gap && a.h() < 0.85 * cap => (Kind::Bullet, 1),
        '>' if sure && gap_after(0).is_some_and(|g| g >= 0.3 * xh) => (Kind::Quote, 1),
        _ => (Kind::Text, 0),
    }
}

/// Markdown has a meaning for these inside a word; written by hand they are themselves.
fn escape(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        if matches!(c, '*' | '_' | '`' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The words as text. `covered` says of a word whether it is (bold, struck through).
fn with_marks(words: &[Word], covered: &dyn Fn(&Word) -> (bool, bool)) -> String {
    let mut out = String::new();
    let mut state = (false, false);
    for (i, w) in words.iter().enumerate() {
        let now = covered(w);
        // Bold is the outer of the two: a crossing-out cannot run across where bold
        // starts or ends, so it is closed there and opened again.
        let edge = state.0 != now.0;
        if state.1 && (!now.1 || edge) {
            out.push_str("~~");
        }
        if state.0 && !now.0 {
            out.push_str("**");
        }
        if i > 0 {
            out.push(' ');
        }
        if now.0 && !state.0 {
            out.push_str("**");
        }
        if now.1 && (!state.1 || edge) {
            out.push_str("~~");
        }
        out.push_str(&escape(&w.text));
        state = now;
    }
    if state.1 {
        out.push_str("~~");
    }
    if state.0 {
        out.push_str("**");
    }
    out
}

/// Read every line of the page. `on_line(i)` is called as the lines are got through,
/// with the number of the last one done so far.
pub fn read(page: &PageInk, on_line: &mut dyn FnMut(usize)) -> Vec<ReadLine> {
    read_with(page, &Params::default(), on_line)
}

pub fn read_with(page: &PageInk, p: &Params, on_line: &mut dyn FnMut(usize)) -> Vec<ReadLine> {
    let mut caps: Vec<f32> = page
        .lines
        .iter()
        .filter(|l| !l.rule && l.rows == 1 && l.atoms.len() >= 4)
        .map(|l| l.cap)
        .collect();
    caps.sort_by(|a, b| a.total_cmp(b));
    let typical = caps
        .get(caps.len() / 2)
        .copied()
        .unwrap_or(0.6 * page.pitch);
    // Looking at the lines takes the time (the classifier): they are looked at side by
    // side, on as many threads as there are processors, this one among them. Reading
    // them then goes line by line, since a line's sentence may go on from the one before.
    let jobs = std::sync::atomic::AtomicUsize::new(0);
    let looked: Vec<std::sync::OnceLock<(Kind, usize, decode::Prepared)>> = page
        .lines
        .iter()
        .map(|_| std::sync::OnceLock::new())
        .collect();
    let look = |report: &mut dyn FnMut(usize)| loop {
        let i = jobs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(line) = page.lines.get(i) else { break };
        let (kind, taken) = if line.rule {
            (Kind::Rule, 0)
        } else {
            marker(page, line)
        };
        let _ = looked[i].set((kind, taken, decode::prepare(page, line, taken, p)));
        report(i);
    };
    let helpers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4)
        .min(page.lines.len().max(1))
        - 1;
    std::thread::scope(|s| {
        for _ in 0..helpers {
            s.spawn(|| look(&mut |_| {}));
        }
        // This thread tells how far all of them have come.
        look(&mut |_| {
            let done = jobs
                .load(std::sync::atomic::Ordering::Relaxed)
                .min(page.lines.len());
            on_line(done.saturating_sub(1));
        });
    });
    let mut out: Vec<ReadLine> = Vec::new();
    for (i, line) in page.lines.iter().enumerate() {
        if line.rule {
            out.push(ReadLine {
                kind: Kind::Rule,
                text: String::new(),
                x0: 0.0,
                x1: page.width,
                text_x0: 0.0,
                first_w: 0.0,
                row: line.row,
                rows: 1,
            });
            continue;
        }
        let Some((kind, _, pre)) = looked[i].get() else {
            continue;
        };
        let mut kind = kind.clone();
        // A sentence starts where a block does, and after a full stop.
        let after_gap = out.last().is_none_or(|l| line.row > l.row + l.rows);
        let fresh = kind != Kind::Text
            || after_gap
            || out
                .last()
                .is_none_or(|l| l.kind != Kind::Text || l.text.ends_with(['.', '!', '?', ':']));
        // A line that follows another without a row left empty may go on with its sentence.
        let before = out
            .last()
            .filter(|l| !after_gap && !fresh && l.kind == Kind::Text)
            .and_then(|l| l.text.rsplit(' ').next())
            .filter(|w| w.chars().all(|c| c.is_ascii_alphabetic() || c == '\''));
        let mut words = decode::decode(line, pre, fresh, before, p);
        // "1." or "2)" before more words is the number of an item. No sentence starts
        // with "i." or "l.": that is a 1.
        if kind == Kind::Text && words.len() > 1 {
            if let [c @ ('i' | 'I' | 'l' | '|'), end @ ('.' | ')')] =
                words[0].text.chars().collect::<Vec<_>>()[..]
            {
                let _ = c;
                words[0].text = format!("1{end}");
            }
            let first = &words[0].text;
            let digits = first.trim_end_matches(['.', ')']);
            if digits.len() < first.len()
                && !digits.is_empty()
                && digits.len() <= 3
                && digits.chars().all(|c| c.is_ascii_digit())
            {
                kind = Kind::Number(digits.to_string());
                words.remove(0);
            }
        }
        // A heading whose # was read as text.
        if kind == Kind::Text && words.len() > 1 {
            let first = &words[0].text;
            if first.len() <= 4 && first.chars().all(|c| c == '#') {
                kind = Kind::Heading(first.len() as u8);
                words.remove(0);
            }
        }
        // A box written as brackets.
        if kind == Kind::Text && !words.is_empty() {
            let done = match words[0].text.as_str() {
                "[]" => Some(false),
                "[x]" | "[X]" | "[v]" | "[V]" => Some(true),
                _ => None,
            };
            if let Some(d) = done {
                kind = Kind::Task(d);
                words.remove(0);
            }
        }
        let width = (line.x1() - line.x0()).max(1.0);
        let unders: Vec<(f32, f32)> = line
            .marks
            .iter()
            .filter_map(|m| {
                if let Mark::Under(a, b) = m {
                    Some((*a, *b))
                } else {
                    None
                }
            })
            .collect();
        let whole =
            |m: &(f32, f32)| m.0 <= line.x0() + 0.12 * width && m.1 >= line.x1() - 0.12 * width;
        let whole_unders = unders.iter().filter(|m| whole(m)).count();
        let mut bold_marks = unders.clone();
        if kind == Kind::Text {
            if line.rows > 1 || (line.cap >= 1.45 * typical && line.atoms.len() >= 2) {
                kind = Kind::Heading(1);
            } else if whole_unders > 0 && words.len() <= 8 {
                kind = Kind::Heading(if whole_unders > 1 { 1 } else { 2 });
            }
        }
        if matches!(kind, Kind::Heading(_)) {
            // The underline made it a heading; it is not bold as well.
            bold_marks.retain(|m| !whole(m));
        }
        let over = |w: &Word, m: &(f32, f32)| {
            let both = w.x1.min(m.1) - w.x0.max(m.0);
            both >= 0.6 * (w.x1 - w.x0).max(1.0)
        };
        let covered = |w: &Word| {
            let bold = bold_marks.iter().any(|m| over(w, m));
            let struck = line
                .marks
                .iter()
                .any(|m| matches!(m, Mark::Through(a, b) if over(w, &(*a, *b))));
            (bold, struck)
        };
        out.push(ReadLine {
            kind,
            text: with_marks(&words, &covered),
            x0: line.x0(),
            x1: line.x1(),
            text_x0: words.first().map_or(line.x0(), |w| w.x0),
            first_w: words.first().map_or(0.0, |w| w.x1 - w.x0),
            row: line.row,
            rows: line.rows,
        });
    }
    on_line(page.lines.len().saturating_sub(1));
    out
}

/// The page as Markdown.
pub fn markdown(lines: &[ReadLine], page: &PageInk) -> String {
    let margin = lines
        .iter()
        .filter(|l| l.kind != Kind::Rule)
        .map(|l| l.x0)
        .fold(f32::MAX, f32::min);
    // One level deeper for every three quarters of a ruled row further right.
    let step = 0.75 * page.pitch;
    let level = |x: f32| (((x - margin) / step).round().max(0.0) as usize).min(4);
    // A line was broken by the edge of the page, not by its writer, when the first word
    // of the next would not have fitted after it.
    let edge = page.width - page.pitch;
    let no_room = |x1: f32, next: &ReadLine| x1 + 0.3 * page.pitch + next.first_w > edge;

    // Blocks: (text of the block, whether it is a list item).
    let mut blocks: Vec<(String, bool)> = Vec::new();
    /// The block being written: what it is, where its text starts, and the reach and
    /// rows of its last line.
    struct Prev {
        kind: Kind,
        text_x0: f32,
        x1: f32,
        row: usize,
        rows: usize,
    }
    let mut prev: Option<Prev> = None;
    let mut list_base: Option<usize> = None;
    for l in lines {
        let goes_on = match &prev {
            Some(p) if l.row <= p.row + p.rows && l.kind == Kind::Text && no_room(p.x1, l) => {
                match p.kind {
                    Kind::Text | Kind::Quote => true,
                    // under an item's text, not under its marker
                    Kind::Bullet | Kind::Number(_) | Kind::Task(_) => {
                        l.x0 >= p.text_x0 - 0.3 * page.pitch
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if let (true, Some(p), Some((text, _))) = (goes_on, prev.as_mut(), blocks.last_mut()) {
            if !l.text.is_empty() {
                // A word broken at the end of the line is one word again.
                let broken = text.ends_with('-')
                    && text.chars().rev().nth(1).is_some_and(char::is_alphabetic);
                if broken && l.text.starts_with(char::is_lowercase) {
                    text.pop();
                } else {
                    text.push(' ');
                }
                text.push_str(&l.text);
            }
            (p.x1, p.row, p.rows) = (l.x1, l.row, l.rows);
            continue;
        }
        let item = matches!(l.kind, Kind::Bullet | Kind::Number(_) | Kind::Task(_));
        if item {
            // Levels count from the list's own least indent, so a list that is
            // indented as a whole still starts at the margin.
            let lv = level(l.x0);
            let base = list_base.map_or(lv, |b| b.min(lv));
            list_base = Some(base);
            let pad = "    ".repeat(lv - base);
            let mark = match &l.kind {
                Kind::Number(n) => format!("{n}. "),
                Kind::Task(true) => "- [x] ".into(),
                Kind::Task(false) => "- [ ] ".into(),
                _ => "- ".into(),
            };
            blocks.push((
                format!("{pad}{mark}{}", l.text).trim_end().to_string(),
                true,
            ));
        } else {
            list_base = None;
            let text = match &l.kind {
                Kind::Heading(n) => format!("{} {}", "#".repeat(*n as usize), l.text),
                Kind::Quote => format!("> {}", l.text),
                Kind::Rule => "---".into(),
                _ => l.text.clone(),
            };
            if text.trim().is_empty() {
                continue;
            }
            blocks.push((text.trim_end().to_string(), false));
        }
        prev = Some(Prev {
            kind: l.kind.clone(),
            text_x0: l.text_x0,
            x1: l.x1,
            row: l.row,
            rows: l.rows,
        });
    }
    let mut out = String::new();
    let mut was_item = false;
    for (i, (text, item)) in blocks.iter().enumerate() {
        if i > 0 {
            // Items of a list follow one another; everything else stands apart.
            out.push_str(if *item && was_item { "\n" } else { "\n\n" });
        }
        out.push_str(text);
        was_item = *item;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: Kind, text: &str, x0: f32, x1: f32, row: usize) -> ReadLine {
        let marked = !matches!(kind, Kind::Text | Kind::Heading(_));
        ReadLine {
            kind,
            text: text.into(),
            x0,
            x1,
            text_x0: if marked { x0 + 50.0 } else { x0 },
            first_w: 110.0,
            row,
            rows: 1,
        }
    }

    fn page() -> PageInk {
        PageInk {
            paths: Vec::new(),
            lines: Vec::new(),
            width: 825.0,
            pitch: 84.0,
        }
    }

    #[test]
    fn blocks_lists_and_paragraphs() {
        let lines = vec![
            line(Kind::Heading(1), "Shopping", 40.0, 400.0, 0),
            line(Kind::Bullet, "milk", 40.0, 200.0, 1),
            line(Kind::Bullet, "oat or soy", 105.0, 380.0, 2),
            line(Kind::Task(true), "eggs", 40.0, 200.0, 3),
            line(Kind::Number("1".into()), "first", 42.0, 200.0, 4),
            // a row left empty, then a paragraph of two full lines and a short one
            line(
                Kind::Text,
                "This goes on to the edge of the",
                40.0,
                760.0,
                6,
            ),
            line(Kind::Text, "page and on, a hyphen-", 40.0, 700.0, 7),
            line(Kind::Text, "ated word. End.", 40.0, 300.0, 8),
            line(Kind::Text, "A new one.", 40.0, 250.0, 9),
            line(Kind::Rule, "", 0.0, 825.0, 10),
            line(Kind::Quote, "said so", 40.0, 250.0, 11),
        ];
        assert_eq!(
            markdown(&lines, &page()),
            "# Shopping\n\n- milk\n    - oat or soy\n- [x] eggs\n1. first\n\nThis goes on to the edge of the page and on, a hyphenated word. End.\n\nA new one.\n\n---\n\n> said so"
        );
    }

    #[test]
    fn an_item_goes_on_under_its_text_only() {
        let lines = vec![
            line(
                Kind::Bullet,
                "a long item that reaches the edge",
                40.0,
                780.0,
                0,
            ),
            line(Kind::Text, "and goes on", 92.0, 300.0, 1),
            line(
                Kind::Bullet,
                "another that reaches the edge too",
                40.0,
                780.0,
                2,
            ),
            line(Kind::Text, "Not part of it", 40.0, 300.0, 3),
        ];
        assert_eq!(
            markdown(&lines, &page()),
            "- a long item that reaches the edge and goes on\n- another that reaches the edge too\n\nNot part of it"
        );
    }

    #[test]
    fn marks_wrap_runs_of_words() {
        let w = |t: &str, x: f32| Word {
            text: t.into(),
            x0: x,
            x1: x + 40.0,
        };
        let words = [w("a", 0.0), w("b", 50.0), w("c*d", 100.0), w("e", 150.0)];
        let covered = |w: &Word| ((50.0..150.0).contains(&w.x0), w.x0 >= 100.0);
        assert_eq!(with_marks(&words, &covered), "a **b ~~c\\*d~~** ~~e~~");
        let none = |_: &Word| (false, false);
        assert_eq!(with_marks(&words[..2], &none), "a b");
    }
}
