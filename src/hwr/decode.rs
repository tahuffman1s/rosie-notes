//! Reading a line: which characters its atoms are, and where its words end.
//!
//! Every run of one to four neighbouring atoms that could be one character is shown to
//! the classifier. A reading of the line is a way to cut it into such runs with a
//! character for each and a space or none after it; its score is the sum of what the
//! classifier said, how well each character's place between baseline and capital height
//! fits it, how wide the gaps are, and how good the text is: words of the word list by
//! how common they are, anything else at a price a letter. The best reading is found by
//! a beam search from left to right, in which readings that have come to the same place
//! with the same unfinished word are one.

use super::lexicon::{At, Lexicon};
use super::net::{Net, BOX, JUNK, TICKED};
use super::page::{LineInk, PageInk};
use super::raster;
use std::collections::HashMap;

/// The weights of the score. The defaults were set by reading lines whose text is known
/// (`examples/hwr_eval.rs`).
#[derive(Clone, Debug)]
pub struct Params {
    /// Readings kept at each place.
    pub beam: usize,
    /// Characters the classifier may offer for one run of atoms.
    pub top: usize,
    /// How much a character's place counts.
    pub w_geom: f32,
    /// Each atom more than one that a character is made of. A reading with fewer
    /// characters has fewer of the classifier's doubts to add up; this evens that out.
    pub joined: f32,
    /// How much a word's commonness counts (times the ln of its share of all text).
    pub w_lex: f32,
    /// How much of a word's likelihood is taken from the word before it (the rest from
    /// how common the word is anywhere).
    pub pair: f32,
    /// Letters that make no word: a price for the run, and for each letter.
    pub oov_base: f32,
    pub oov_letter: f32,
    /// A number: its first digit, and each one after.
    pub number: f32,
    pub digit: f32,
    /// A digit after a letter, a letter after a digit.
    pub letter_digit: f32,
    pub digit_letter: f32,
    /// A capital at the start of a word, of a word that starts a sentence, and inside one.
    pub cap_start: f32,
    pub cap_fresh: f32,
    pub cap_inside: f32,
    /// Full stop, comma and their kind after a word; other signs; any sign in the
    /// middle of a word.
    pub punct_common: f32,
    pub punct_rare: f32,
    pub punct_inside: f32,
    /// The gap, in small-letter heights, at which a space is as likely as none, and how
    /// sharp that edge is.
    pub space_at: f32,
    pub space_soft: f32,
    /// The full stop or bracket after the number that starts a line ("1." before an item).
    pub list_number: f32,
    /// Put right, after the search, a run of letters that is one slip from a common word.
    pub fix_spelling: bool,
}

impl Default for Params {
    fn default() -> Params {
        Params {
            beam: 64,
            top: 24,
            w_geom: 1.8,
            joined: -1.0,
            w_lex: 0.55,
            pair: 0.85,
            oov_base: -5.0,
            oov_letter: -1.6,
            number: -4.0,
            digit: -1.0,
            letter_digit: -4.0,
            digit_letter: -2.5,
            cap_start: -1.2,
            cap_fresh: 0.0,
            cap_inside: -8.0,
            punct_common: -1.5,
            punct_rare: -4.0,
            punct_inside: -2.5,
            space_at: 0.55,
            space_soft: 0.12,
            list_number: 1.0,
            fix_spelling: true,
        }
    }
}

impl Params {
    /// Set a weight by its name, for trying values out (`examples/hwr_eval.rs`).
    pub fn set(&mut self, name: &str, value: f32) -> bool {
        let f = match name {
            "beam" => {
                self.beam = value as usize;
                return true;
            }
            "top" => {
                self.top = value as usize;
                return true;
            }
            "fix_spelling" => {
                self.fix_spelling = value != 0.0;
                return true;
            }
            "w_geom" => &mut self.w_geom,
            "joined" => &mut self.joined,
            "w_lex" => &mut self.w_lex,
            "pair" => &mut self.pair,
            "oov_base" => &mut self.oov_base,
            "oov_letter" => &mut self.oov_letter,
            "number" => &mut self.number,
            "digit" => &mut self.digit,
            "letter_digit" => &mut self.letter_digit,
            "digit_letter" => &mut self.digit_letter,
            "cap_start" => &mut self.cap_start,
            "cap_fresh" => &mut self.cap_fresh,
            "cap_inside" => &mut self.cap_inside,
            "punct_common" => &mut self.punct_common,
            "punct_rare" => &mut self.punct_rare,
            "punct_inside" => &mut self.punct_inside,
            "space_at" => &mut self.space_at,
            "space_soft" => &mut self.space_soft,
            "list_number" => &mut self.list_number,
            _ => return false,
        };
        *f = value;
        true
    }
}

/// A word as it was read, and the columns it takes on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub x0: f32,
    pub x1: f32,
}

/// The classifier's answers for one run of atoms: characters with ln of how likely.
type Offers = Vec<(char, f32)>;

/// Letters whose capital is the small letter written bigger: the classifier cannot
/// tell them apart, the place on the line can.
const SAME_SHAPE: &str = "cokpsuvwxz";

/// Where a character reaches from and to, in capital heights above the baseline.
fn place_of(c: char, xr: f32) -> Option<(f32, f32)> {
    Some(match c {
        'g' | 'p' | 'q' | 'y' => (xr, -0.5 * xr),
        'j' => (0.95, -0.5 * xr),
        'a' | 'c' | 'e' | 'm' | 'n' | 'o' | 'r' | 's' | 'u' | 'v' | 'w' | 'x' | 'z' => (xr, 0.0),
        't' => (0.9, 0.0),
        'i' => (0.95, 0.0),
        c if c.is_ascii_alphanumeric() => (1.0, 0.0),
        '!' | '?' | '/' | '\\' | '#' | '$' | '%' | '&' | '@' | '|' => (1.0, 0.0),
        '(' | ')' | '[' | ']' | '{' | '}' => (1.05, -0.12),
        ':' => (xr, 0.0),
        ';' => (xr, -0.25),
        '"' => (1.0, 0.65),
        '^' => (1.0, 0.6),
        '*' => (0.95, 0.45),
        '=' => (0.65, 0.25),
        '+' => (0.8, 0.1),
        '<' | '>' => (0.8, 0.05),
        // '-', '~': anywhere in the middle; judged by the rules for small marks
        _ => return None,
    })
}

/// What a mark too small to be a letter can be, by its shape and where it stands.
fn small_mark(w: f32, h: f32, up: f32) -> Offers {
    let tall = h > 1.5 * w;
    let flat = w > 1.8 * h;
    if flat {
        if up < 0.12 {
            vec![('_', -1.0), ('.', -1.2), ('-', -1.6)]
        } else if up > 0.78 {
            vec![('-', -1.5), ('\'', -1.5)]
        } else {
            vec![('-', -0.2)]
        }
    } else if tall {
        if up < 0.22 {
            vec![(',', -0.2), ('.', -2.0)]
        } else if up > 0.5 {
            vec![('\'', -0.2)]
        } else {
            vec![(',', -0.9), ('\'', -0.9)]
        }
    } else if up < 0.28 {
        vec![('.', -0.1), (',', -2.5)]
    } else if up > 0.6 {
        vec![('\'', -0.4), ('.', -3.0)]
    } else {
        vec![('.', -1.0), ('-', -1.2), ('\'', -2.0)]
    }
}

/// What atoms `i .. i + k` of the line may be together.
fn offers(page: &PageInk, line: &LineInk, i: usize, k: usize, p: &Params) -> Offers {
    let atoms = &line.atoms[i..i + k];
    let x0 = atoms.iter().map(|a| a.x0).fold(f32::MAX, f32::min);
    let x1 = atoms.iter().map(|a| a.x1).fold(f32::MIN, f32::max);
    let y0 = atoms.iter().map(|a| a.y0).fold(f32::MAX, f32::min);
    let y1 = atoms.iter().map(|a| a.y1).fold(f32::MIN, f32::max);
    let (w, h, cap) = (x1 - x0, y1 - y0, line.cap.max(1.0));
    let base = line.base_at((x0 + x1) / 2.0);
    let top = (base - y0) / cap;
    let bottom = (base - y1) / cap;
    let up = (top + bottom) / 2.0;
    if w.max(h) < 0.3 * cap {
        return small_mark(w, h, up);
    }
    // A stroke that stays low and thin is a comma however long; one that stays high, an
    // apostrophe.
    if w < 0.3 * cap && h < 0.6 * cap {
        if top < 0.32 {
            return vec![(',', -0.3)];
        }
        if bottom > 0.55 && k == 1 && atoms[0].strokes.len() == 1 {
            return vec![('\'', -0.3)];
        }
    }
    let strokes: Vec<&[(f32, f32)]> = atoms
        .iter()
        .flat_map(|a| a.strokes.iter())
        .map(|&s| page.paths[s].pts.as_slice())
        .collect();
    let net = Net::get();
    let mut lp = net.classify(&raster::render(&strokes));
    // Capital and small letter of the same shape share what the classifier gave them.
    for c in SAME_SHAPE.chars() {
        let (lo, up) = (class_of(net, c), class_of(net, c.to_ascii_uppercase()));
        if let (Some(lo), Some(up)) = (lo, up) {
            let both = (lp[lo].exp() + lp[up].exp()).ln();
            lp[lo] = both;
            lp[up] = both;
        }
    }
    let xr = (line.xh / cap).clamp(0.5, 0.8);
    let mut out: Offers = Vec::new();
    for (ci, &c) in net.classes.iter().enumerate() {
        if matches!(c, JUNK | BOX | TICKED) || lp[ci] < -9.0 {
            continue;
        }
        let fit = match place_of(c, xr) {
            Some((t, b)) => -((top - t).powi(2) + (bottom - b).powi(2)) / (2.0 * 0.22 * 0.22),
            None if c == '-' && h > 0.35 * w => -6.0,
            None => -0.4,
        };
        let c = if c == '-' && up < 0.1 { '_' } else { c };
        out.push((c, lp[ci] + p.w_geom * fit.max(-8.0)));
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.truncate(p.top);
    out
}

fn class_of(net: &Net, c: char) -> Option<usize> {
    net.classes.iter().position(|x| *x == c)
}

/// What the letters since the last break are to the word list.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Run {
    /// No letters.
    None,
    /// The start of at least one word.
    In(At),
    /// Of no word.
    Out,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Last {
    /// Nothing of this token yet.
    Start,
    Lower,
    /// One capital at the start of a run of letters.
    Capital,
    /// Two or more capitals.
    Capitals,
    Digit,
    Sign,
}

#[derive(Clone, Debug)]
struct State {
    score: f32,
    text: String,
    /// Where the current token starts in `text`.
    token: usize,
    run: Run,
    run_len: usize,
    /// What the run was counted as so far; replaced when it ends.
    held: f32,
    last: Last,
    /// The token has letters or digits before a sign.
    had_word: bool,
    /// The next word starts a sentence.
    fresh: bool,
    /// Tokens: where each starts in `text` and at which atom.
    starts: Vec<(usize, usize)>,
    /// The number of the word before this one in its sentence, if it was a word.
    before: Option<u32>,
}

fn oov(p: &Params, len: usize) -> f32 {
    p.oov_base + p.oov_letter * len as f32
}

impl State {
    fn end_run(&mut self, lex: &Lexicon, p: &Params) {
        let word = match self.run {
            Run::None => return,
            Run::In(at) => lex.ln_p(at).zip(lex.word(at)),
            Run::Out => None,
        };
        let fin = match word {
            // A word is as likely as it is anywhere and, where the word before is
            // known, as it is after that word, the two mixed.
            Some((anywhere, n)) => {
                let ln = match self.before {
                    Some(b) => {
                        let after = lex.ln_p_after(b, n).map_or(0.0, f32::exp);
                        (p.pair * after + (1.0 - p.pair) * anywhere.exp()).ln()
                    }
                    None => anywhere,
                };
                self.before = Some(n);
                p.w_lex * ln
            }
            None => {
                self.before = None;
                oov(p, self.run_len)
            }
        };
        self.score += fin - self.held;
        self.held = 0.0;
        self.run = Run::None;
        self.run_len = 0;
    }

    fn push(&mut self, c: char, lp: f32, atom: usize, lex: &Lexicon, p: &Params) {
        if self.last == Last::Start {
            self.starts.push((self.text.len(), atom));
        }
        self.score += lp;
        let apostrophe_in_word = c == '\''
            && matches!(self.run, Run::In(at) if lex.step(at, b'\'').is_some())
            && matches!(self.last, Last::Lower | Last::Capital | Last::Capitals);
        if c.is_ascii_alphabetic() || apostrophe_in_word {
            let lower = c.to_ascii_lowercase() as u8;
            let run = match self.run {
                Run::None => lex.step(lex.root(), lower).map_or(Run::Out, Run::In),
                Run::In(at) => lex.step(at, lower).map_or(Run::Out, Run::In),
                Run::Out => Run::Out,
            };
            self.run_len += 1;
            let held = match run {
                Run::In(at) => p.w_lex * lex.ln_p_best(at),
                _ => oov(p, self.run_len),
            };
            self.score += held - self.held;
            self.held = held;
            self.run = run;
            if c != '\'' {
                let up = c.is_ascii_uppercase();
                let (cost, next) = match (self.last, up) {
                    (Last::Digit, _) => {
                        (p.digit_letter, if up { Last::Capital } else { Last::Lower })
                    }
                    (Last::Start | Last::Sign, true) if self.run_len == 1 => (
                        if self.fresh { p.cap_fresh } else { p.cap_start },
                        Last::Capital,
                    ),
                    (Last::Start | Last::Sign, false) => (0.0, Last::Lower),
                    // a capital among small letters: the next one costs as much again
                    (Last::Lower, true) => (p.cap_inside, Last::Lower),
                    (Last::Capitals, false) => (p.cap_inside, Last::Lower),
                    (Last::Capital, true) | (Last::Capitals, true) => (0.0, Last::Capitals),
                    (_, true) => (p.cap_inside, Last::Capitals),
                    (_, false) => (0.0, Last::Lower),
                };
                // A sign in the middle of a word: letters, a sign, letters again.
                let inside = self.last == Last::Sign
                    && self.had_word
                    && !self.text.ends_with(['-', '/', '(', '"', '\'']);
                self.score += cost + if inside { p.punct_inside } else { 0.0 };
                self.last = next;
            }
            self.had_word = true;
            self.fresh = false;
        } else if c.is_ascii_digit() {
            self.end_run(lex, p);
            let after_letter = matches!(self.last, Last::Lower | Last::Capital | Last::Capitals);
            let first = self.last != Last::Digit;
            self.score += if first { p.number } else { p.digit }
                + if after_letter { p.letter_digit } else { 0.0 };
            self.last = Last::Digit;
            self.before = None;
            self.had_word = true;
            self.fresh = false;
        } else {
            self.end_run(lex, p);
            let closing = matches!(c, '.' | ',' | '!' | '?' | ':' | ';' | ')' | '\'' | '"');
            let opening = matches!(c, '(' | '"' | '\'' | '-');
            let joining = matches!(c, '-' | '/' | '\'' | '.' | ':' | ',');
            self.score += if (self.had_word && (closing || joining)) || (!self.had_word && opening)
            {
                p.punct_common
            } else {
                p.punct_rare
            };
            let token = &self.text[self.token..];
            if matches!(c, '.' | ')')
                && self.starts.len() == 1
                && !token.is_empty()
                && token.bytes().all(|b| b.is_ascii_digit())
            {
                self.score += p.list_number;
            }
            if matches!(c, '.' | '!' | '?' | ':' | ';' | '(' | ')') {
                self.before = None;
            }
            if matches!(c, '.' | '!' | '?') {
                self.fresh = true;
            }
            self.last = Last::Sign;
        }
        self.text.push(c);
    }

    fn space(&mut self, lex: &Lexicon, p: &Params) {
        self.end_run(lex, p);
        self.text.push(' ');
        self.token = self.text.len();
        self.last = Last::Start;
        self.had_word = false;
    }
}

/// ln of how likely a gap of `gap` dots is a space, and is none.
fn space_odds(gap: f32, xh: f32, at: f32, p: &Params) -> (f32, f32) {
    let z = (gap / xh.max(1.0) - at) / p.space_soft;
    let ps = (1.0 / (1.0 + (-z).exp())).clamp(1e-4, 1.0 - 1e-4);
    (ps.ln(), (1.0 - ps).ln())
}

/// Where this line's gaps divide into those inside words and those between them: the
/// usual place, moved to the middle of the two kinds where the line shows them clearly.
fn space_at(line: &LineInk, from: usize, p: &Params) -> f32 {
    let xh = line.xh.max(1.0);
    let mut z: Vec<f32> = line.atoms[from..]
        .windows(2)
        .map(|w| ((w[1].x0 - w[0].x1) / xh).clamp(-0.3, 2.0))
        .collect();
    if z.len() < 6 {
        return p.space_at;
    }
    z.sort_by(|a, b| a.total_cmp(b));
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let mut best = (0.0, p.space_at);
    for cut in 2..z.len() - 1 {
        let (lo, hi) = (mean(&z[..cut]), mean(&z[cut..]));
        // the weighted distance between the two kinds: largest at the natural cut
        let score = (cut * (z.len() - cut)) as f32 * (hi - lo).powi(2);
        if hi - lo > 0.45 && score > best.0 {
            best = (score, (z[cut - 1] + z[cut]) / 2.0);
        }
    }
    best.1.clamp(0.3, 0.95)
}

/// What the classifier makes of a line, before any reading of it: for every atom, the
/// runs of atoms that start there and may be one character. This is where the time
/// goes, and it needs nothing from the lines around, so lines can be prepared side by
/// side.
pub struct Prepared {
    from: usize,
    /// The gap at which a space is as likely as none, for this line.
    at: f32,
    /// For each atom from `from`: (atoms in the run, what its inner gaps cost, offers).
    runs: Vec<Vec<(usize, f32, Offers)>>,
}

/// Look at the line's atoms from `from` on.
pub fn prepare(page: &PageInk, line: &LineInk, from: usize, p: &Params) -> Prepared {
    let n = line.atoms.len();
    let cap = line.cap.max(1.0);
    let at = space_at(line, from.min(n), p);
    let gap = |i: usize| line.atoms[i + 1].x0 - line.atoms[i].x1;
    let mut runs = Vec::new();
    for i in from..n {
        // Runs of atoms that start here: parts of one character stand close together.
        let mut here = Vec::new();
        let mut inner = 0.0;
        for k in 1..=4.min(n - i) {
            if k > 1 {
                let g = gap(i + k - 2);
                let x0 = line.atoms[i].x0;
                let x1 = line.atoms[i..i + k]
                    .iter()
                    .map(|a| a.x1)
                    .fold(f32::MIN, f32::max);
                if g > 0.28 * cap || x1 - x0 > 1.9 * cap {
                    break;
                }
                // A small mark that stands apart and low is a sign of its own (a full
                // stop, a comma, a colon), never a part of the letter beside it; only
                // what stands high (the dot of an i gone astray) may be.
                let apart = |a: &super::page::Atom, of: &[super::page::Atom]| {
                    let small = a
                        .strokes
                        .iter()
                        .all(|&s| page.paths[s].w().max(page.paths[s].h()) < 0.42 * cap);
                    let low = (line.base_at(a.x0) - a.y1) / cap < 0.5;
                    small && low && of.iter().all(|o| o.x1 < a.x0 || o.x0 > a.x1)
                };
                let group = &line.atoms[i..i + k];
                if apart(&group[k - 1], &group[..k - 1]) || apart(&group[0], &group[1..]) {
                    break;
                }
                inner += space_odds(g, line.xh, at, p).1 + p.joined;
            }
            here.push((k, inner, offers(page, line, i, k, p)));
        }
        runs.push(here);
    }
    Prepared { from, at, runs }
}

/// Read a line that was prepared. `fresh`: the line starts a sentence. `before`: the
/// word the line goes on from, when it goes on from the line above.
pub fn decode(
    line: &LineInk,
    pre: &Prepared,
    fresh: bool,
    before: Option<&str>,
    p: &Params,
) -> Vec<Word> {
    let (n, from, at) = (line.atoms.len(), pre.from, pre.at);
    if from >= n {
        return Vec::new();
    }
    let lex = Lexicon::get();
    let gap = |i: usize| line.atoms[i + 1].x0 - line.atoms[i].x1;
    let start = State {
        score: 0.0,
        text: String::new(),
        token: 0,
        run: Run::None,
        run_len: 0,
        held: 0.0,
        last: Last::Start,
        had_word: false,
        fresh,
        starts: Vec::new(),
        before: before.and_then(|w| lex.number(&w.to_ascii_lowercase())),
    };
    let mut front: Vec<HashMap<String, State>> = (0..=n).map(|_| HashMap::new()).collect();
    front[from].insert(String::new(), start);
    for i in from..n {
        let mut here: Vec<State> = std::mem::take(&mut front[i]).into_values().collect();
        here.sort_by(|a, b| b.score.total_cmp(&a.score));
        here.truncate(p.beam);
        if here.is_empty() {
            continue;
        }
        for (k, inner, offers) in &pre.runs[i - from] {
            let end = i + k;
            for s in &here {
                for &(c, lp) in offers {
                    let mut t = s.clone();
                    t.push(c, lp + inner, i, lex, p);
                    let put = |t: State, front: &mut Vec<HashMap<String, State>>| {
                        // Readings are one when what is still open of them is the same:
                        // the unfinished word, and the word it follows.
                        let key = format!(
                            "{}\u{1}{}",
                            &t.text[t.token..],
                            t.before.map_or(0, |b| b + 1)
                        );
                        match front[end].get_mut(&key) {
                            Some(o) if o.score >= t.score => {}
                            Some(o) => *o = t,
                            None => {
                                front[end].insert(key, t);
                            }
                        }
                    };
                    if end == n {
                        t.end_run(lex, p);
                        put(t, &mut front);
                        continue;
                    }
                    let (yes, no) = space_odds(gap(end - 1), line.xh, at, p);
                    if yes > -7.0 {
                        let mut u = t.clone();
                        u.score += yes;
                        u.space(lex, p);
                        put(u, &mut front);
                    }
                    if no > -7.0 {
                        t.score += no;
                        put(t, &mut front);
                    }
                }
            }
        }
    }
    let Some(best) = front[n].values().max_by(|a, b| a.score.total_cmp(&b.score)) else {
        return Vec::new();
    };
    let mut words = Vec::new();
    for (k, &(at_text, at_atom)) in best.starts.iter().enumerate() {
        let (end_text, end_atom) = best.starts.get(k + 1).map_or((best.text.len(), n), |s| *s);
        let atoms = &line.atoms[at_atom..end_atom.max(at_atom + 1)];
        words.push(Word {
            text: tidy(best.text[at_text..end_text].trim_end(), p),
            x0: atoms.iter().map(|a| a.x0).fold(f32::MAX, f32::min),
            x1: atoms.iter().map(|a| a.x1).fold(f32::MIN, f32::max),
        });
    }
    words
}

/// A word after the search: "i" alone is "I", and a run of letters that is no word
/// but one slip from a common one is that word.
fn tidy(word: &str, p: &Params) -> String {
    if word == "i" {
        return "I".into();
    }
    // Names the word list has in small letters and that are never written so.
    const NAMES: [&str; 17] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "january",
        "february",
        "april",
        "june",
        "july",
        "september",
        "october",
        "november",
        "december",
        "english",
    ];
    let bare = word.trim_matches(|c: char| !c.is_ascii_alphabetic());
    if NAMES.contains(&bare) {
        return word.replacen(bare, &crate::spell::like_case("A", bare), 1);
    }
    if !p.fix_spelling {
        return word.to_string();
    }
    let core = word.trim_matches(|c: char| !c.is_ascii_alphabetic());
    let letters = core.len() >= 4 && core.chars().all(|c| c.is_ascii_alphabetic());
    let lower = core.to_ascii_lowercase();
    if letters && !Lexicon::get().contains(&lower) {
        if let Some(fix) = crate::spell::correct(&lower) {
            return word.replacen(core, &crate::spell::like_case(core, &fix), 1);
        }
    }
    word.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_marks_by_place() {
        assert_eq!(small_mark(3.0, 3.0, 0.05)[0].0, '.');
        assert_eq!(small_mark(3.0, 9.0, 0.0)[0].0, ',');
        assert_eq!(small_mark(3.0, 9.0, 0.9)[0].0, '\'');
        assert_eq!(small_mark(12.0, 2.0, 0.4)[0].0, '-');
        assert_eq!(small_mark(12.0, 2.0, 0.0)[0].0, '_');
    }

    #[test]
    fn words_are_cheaper_than_letters() {
        let (lex, p) = (Lexicon::get(), Params::default());
        let read = |s: &str| {
            let mut st = State {
                score: 0.0,
                text: String::new(),
                token: 0,
                run: Run::None,
                run_len: 0,
                held: 0.0,
                last: Last::Start,
                had_word: false,
                fresh: false,
                starts: Vec::new(),
                before: None,
            };
            for c in s.chars() {
                if c == ' ' {
                    st.space(lex, &p);
                } else {
                    st.push(c, 0.0, 0, lex, &p);
                }
            }
            st.end_run(lex, &p);
            st.score
        };
        assert!(read("milk") > read("mjlk") + 5.0);
        assert!(read("the cat") > read("thecat"));
        assert!(read("Monday") > read("MonDay"));
        assert!(read("don't") > read("dont") && read("don't") > read("don.t"));
        assert!(read("end.") > read("end#"));
        assert!(read("42") > read("4z"));
        assert!(read("NASA") > read("NAsa"));
        // the held score is paid back exactly: a word costs the same however it is reached
        assert!((read("a") - p.w_lex * lex.ln_p_word("a").unwrap()).abs() < 1e-3);
        // the word before counts: "of the" is likelier than "of they"
        assert!(read("of the") - read("of they") > read("the") - read("they") + 0.3);
    }

    #[test]
    fn gaps() {
        let p = Params::default();
        let (yes, no) = space_odds(30.0, 30.0, p.space_at, &p);
        assert!(yes > -0.1 && no < -3.0);
        let (yes, no) = space_odds(3.0, 30.0, p.space_at, &p);
        assert!(no > -0.1 && yes < -3.0);
    }
}
