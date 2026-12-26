//! The word list: English words with how common each is, and which words follow which.
//! The handwriting reader walks it letter by letter; the spelling check looks words up
//! in it.
//!
//! Built into the program (`assets/hwr/words.bin` and `pairs.bin`, made by
//! `tools/hwr/make_words.py` from SymSpell's frequency dictionaries) and unpacked the
//! first time it is used.

use std::sync::OnceLock;

static WORDS: &[u8] = include_bytes!("../../assets/hwr/words.bin");
static PAIRS: &[u8] = include_bytes!("../../assets/hwr/pairs.bin");

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Node {
    ch: u8,
    /// How common the word that ends here is (1..=126); 0: no word ends here.
    q: u8,
    /// The most common word at or below this node.
    best: u8,
    child: u32,
    next: u32,
    /// The number of the word that ends here: its place in the list.
    word: u32,
}

pub struct Lexicon {
    nodes: Vec<Node>,
    /// ln of the sum of all counts.
    ln_total: f32,
    /// How common each word is, by its number.
    rank_of: Vec<u8>,
    /// For each word, where its followers start in `followers` (one more at the end).
    follows: Vec<u32>,
    /// Followers in order of their numbers: the number in the high 24 bits, how common
    /// the pair is in the low 8.
    followers: Vec<u32>,
    /// ln of the number pair counts are divided by to compare them with word counts.
    ln_pair_scale: f32,
}

/// A place in the word list: the letters read so far are the start of a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct At(u32);

/// The count a frequency step stands for (see `make_words.py`).
fn count(q: u8) -> f64 {
    10f64.powf(4.0 + q as f64 / 18.0)
}

/// `pairs.bin` (see `make_words.py`) as, for each word, where its followers start, and
/// the followers.
fn unpack_pairs(blob: &[u8], words: usize) -> (Vec<u32>, Vec<u32>, f32) {
    let scale = f32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]);
    let mut i = 4;
    let varint = |i: &mut usize| -> u32 {
        let (mut v, mut shift) = (0u32, 0);
        loop {
            let b = blob[*i];
            *i += 1;
            v |= ((b & 0x7f) as u32) << shift;
            if b < 0x80 {
                return v;
            }
            shift += 7;
        }
    };
    let mut follows = vec![0u32; words + 1];
    let mut followers: Vec<u32> = Vec::new();
    let mut first = 0usize;
    while i < blob.len() {
        first += varint(&mut i) as usize;
        let n = varint(&mut i);
        let mut second = 0u32;
        for _ in 0..n {
            second += varint(&mut i);
            followers.push(second << 8 | blob[i] as u32);
            i += 1;
        }
        follows[first + 1] = n;
    }
    // counts to places
    for w in 0..words {
        follows[w + 1] += follows[w];
    }
    (follows, followers, scale)
}

impl Lexicon {
    pub fn get() -> &'static Lexicon {
        static L: OnceLock<Lexicon> = OnceLock::new();
        L.get_or_init(|| Lexicon::unpack(WORDS))
    }

    fn unpack(blob: &[u8]) -> Lexicon {
        let root = Node {
            ch: 0,
            q: 0,
            best: 0,
            child: NONE,
            next: NONE,
            word: NONE,
        };
        let mut nodes = vec![root];
        // The nodes of the word before, letter by letter, and each node's last child.
        let mut path: Vec<u32> = vec![0];
        let mut last_child: Vec<u32> = vec![NONE];
        let mut total = 0f64;
        let mut rank_of: Vec<u8> = Vec::new();
        let mut i = 0;
        while i < blob.len() {
            let shared = blob[i] as usize;
            i += 1;
            path.truncate(shared + 1);
            while blob[i] < 0x80 {
                let parent = *path.last().unwrap() as usize;
                let id = nodes.len() as u32;
                nodes.push(Node {
                    ch: blob[i],
                    ..root
                });
                last_child.push(NONE);
                // Words come in order, so a new letter is always the parent's last child.
                match last_child[parent] {
                    NONE => nodes[parent].child = id,
                    sib => nodes[sib as usize].next = id,
                }
                last_child[parent] = id;
                path.push(id);
                i += 1;
            }
            let q = blob[i] - 0x80;
            i += 1;
            let end = &mut nodes[*path.last().unwrap() as usize];
            end.q = q;
            end.word = rank_of.len() as u32;
            rank_of.push(q);
            for &n in &path {
                let b = &mut nodes[n as usize].best;
                *b = (*b).max(q);
            }
            total += count(q);
        }
        let (follows, followers, scale) = unpack_pairs(PAIRS, rank_of.len());
        Lexicon {
            nodes,
            ln_total: total.ln() as f32,
            rank_of,
            follows,
            followers,
            ln_pair_scale: scale.ln(),
        }
    }

    /// The number of the word that ends here, if one does.
    pub fn word(&self, at: At) -> Option<u32> {
        let w = self.nodes[at.0 as usize].word;
        (w != NONE).then_some(w)
    }

    /// ln of the share of the uses of word `first` that are followed by word `second`;
    /// `None` when the pair is not known.
    pub fn ln_p_after(&self, first: u32, second: u32) -> Option<f32> {
        let (a, b) = (
            self.follows[first as usize] as usize,
            self.follows[first as usize + 1] as usize,
        );
        let list = &self.followers[a..b];
        let i = list.binary_search_by(|e| (e >> 8).cmp(&second)).ok()?;
        let pair = (10f64.powf(6.5 + (list[i] & 0xff) as f64 / 18.0)).ln() as f32;
        let word = count(self.rank_of[first as usize]).ln() as f32;
        Some((pair - self.ln_pair_scale - word).min(-0.05))
    }

    /// The number of `word` (lower case), if it is a word.
    pub fn number(&self, word: &str) -> Option<u32> {
        self.word(self.find(word)?)
    }

    pub fn root(&self) -> At {
        At(0)
    }

    /// One letter on (a lower-case letter or an apostrophe).
    pub fn step(&self, at: At, ch: u8) -> Option<At> {
        let mut c = self.nodes[at.0 as usize].child;
        while c != NONE {
            let n = &self.nodes[c as usize];
            if n.ch == ch {
                return Some(At(c));
            }
            c = n.next;
        }
        None
    }

    /// The letters that can follow.
    pub fn next_letters(&self, at: At) -> impl Iterator<Item = (u8, At)> + '_ {
        let mut c = self.nodes[at.0 as usize].child;
        std::iter::from_fn(move || {
            if c == NONE {
                return None;
            }
            let n = &self.nodes[c as usize];
            let out = (n.ch, At(c));
            c = n.next;
            Some(out)
        })
    }

    /// ln of the share of all text that the word ending here makes up; `None` when no
    /// word ends here.
    pub fn ln_p(&self, at: At) -> Option<f32> {
        let q = self.nodes[at.0 as usize].q;
        (q > 0).then(|| self.ln_of(q))
    }

    /// The same for the most common word that starts with the letters read so far.
    pub fn ln_p_best(&self, at: At) -> f32 {
        self.ln_of(self.nodes[at.0 as usize].best)
    }

    fn ln_of(&self, q: u8) -> f32 {
        (count(q).ln() as f32) - self.ln_total
    }

    fn find(&self, word: &str) -> Option<At> {
        let mut at = self.root();
        for b in word.bytes() {
            at = self.step(at, b)?;
        }
        Some(at)
    }

    /// How common `word` (lower case) is, 1..=126; `None` when it is not a word.
    pub fn rank(&self, word: &str) -> Option<u8> {
        let q = self.nodes[self.find(word)?.0 as usize].q;
        (q > 0).then_some(q)
    }

    pub fn contains(&self, word: &str) -> bool {
        self.rank(word).is_some()
    }

    /// ln of the word's share of all text, if it is a word.
    pub fn ln_p_word(&self, word: &str) -> Option<f32> {
        self.rank(word).map(|q| self.ln_of(q))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_how_common_they_are() {
        let l = Lexicon::get();
        assert!(l.contains("the") && l.contains("handwriting") && l.contains("don't"));
        assert!(!l.contains("teh") && !l.contains("") && !l.contains("b"));
        assert!(l.contains("a") && l.contains("i"));
        assert!(l.rank("the") > l.rank("then"));
        assert!(l.rank("milk") > l.rank("milch"));
        let (the, zyg) = (l.ln_p_word("the").unwrap(), l.ln_p_word("zygote").unwrap());
        assert!(the > -4.0 && the < -2.0, "{the}");
        assert!(zyg < -12.0);
    }

    #[test]
    fn what_follows_what() {
        let l = Lexicon::get();
        let n = |w: &str| l.number(w).unwrap();
        let after = |a: &str, b: &str| l.ln_p_after(n(a), n(b));
        // about a quarter of all "of" is "of the"
        let of_the = after("of", "the").unwrap().exp();
        assert!(of_the > 0.1 && of_the < 0.5, "{of_the}");
        assert!(after("pieces", "of").unwrap() > after("pieces", "and").unwrap_or(-99.0));
        assert!(after("milk", "zygote").is_none());
        // far likelier after its word than anywhere
        assert!(after("all", "along").unwrap() > l.ln_p_word("along").unwrap() + 2.0);
        assert!(l.number("teh").is_none());
    }

    #[test]
    fn walking_letter_by_letter() {
        let l = Lexicon::get();
        let mut at = l.root();
        for b in b"groc" {
            at = l.step(at, *b).unwrap();
        }
        assert!(l.ln_p(at).is_none());
        // the best word below "groc" is "grocery", more common than "groceries"
        assert!(l.ln_p_best(at) > l.ln_p_word("groceries").unwrap());
        assert!(l.step(at, b'q').is_none());
        assert!(l.next_letters(at).any(|(c, _)| c == b'e'));
        assert_eq!(l.ln_p_best(l.root()), l.ln_p_word("the").unwrap());
    }
}
