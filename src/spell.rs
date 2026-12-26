//! Spelling: is this a word, what was meant, and a pass over a whole note.

use crate::hwr::lexicon::Lexicon;

const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz'";

/// Every string one slip away from `w`: a letter dropped, two swapped, one wrong, one extra.
fn edits1(w: &[u8], out: &mut Vec<Vec<u8>>) {
    for i in 0..=w.len() {
        if i < w.len() {
            out.push([&w[..i], &w[i + 1..]].concat());
            for &c in LETTERS {
                if c != w[i] {
                    out.push([&w[..i], &[c][..], &w[i + 1..]].concat());
                }
            }
        }
        if i + 1 < w.len() && w[i] != w[i + 1] {
            let mut t = w.to_vec();
            t.swap(i, i + 1);
            out.push(t);
        }
        for &c in LETTERS {
            out.push([&w[..i], &[c][..], &w[i..]].concat());
        }
    }
}

/// Words that `word` (lower case) may be a slip of, the likeliest first, each with how
/// common it is (1..=126) and how many slips away (1 or 2). Empty for a word that is
/// spelt right.
pub fn suggest(word: &str) -> Vec<(String, u8, u8)> {
    let lex = Lexicon::get();
    if lex.contains(word) || word.is_empty() || !word.bytes().all(|b| LETTERS.contains(&b)) {
        return Vec::new();
    }
    let mut found: Vec<(String, u8, u8)> = Vec::new();
    let mut first = Vec::new();
    edits1(word.as_bytes(), &mut first);
    let add = |cands: &[Vec<u8>], dist: u8, found: &mut Vec<(String, u8, u8)>| {
        for c in cands {
            let Ok(s) = std::str::from_utf8(c) else {
                continue;
            };
            if let Some(q) = lex.rank(s) {
                if !found.iter().any(|f| f.0 == s) {
                    found.push((s.to_string(), q, dist));
                }
            }
        }
    };
    add(&first, 1, &mut found);
    // Two slips only in a word long enough that the right one is still plain, and only
    // when one slip leads to nothing but rare words ("definatly" is one swap from
    // "defiantly").
    if word.len() >= 5 && !found.iter().any(|f| f.1 >= COMMON) {
        let mut second = Vec::new();
        for f in &first {
            second.clear();
            edits1(f, &mut second);
            add(&second, 2, &mut found);
        }
    }
    // The more common word first; a second slip must be made up for by a word about
    // fifty times as common.
    let score = |f: &(String, u8, u8)| f.1 as i32 - 30 * (f.2 as i32 - 1);
    found.sort_by(|a, b| score(b).cmp(&score(a)).then(a.0.cmp(&b.0)));
    found
}

/// A word this common (about one in a million words of text) is one that people mean.
const COMMON: u8 = 36;

/// The word that was meant, when that is clear enough to put it there unasked: a single
/// slip in a word of four letters or more, and one candidate well ahead of the others.
pub fn correct(word: &str) -> Option<String> {
    if word.len() < 4 {
        return None;
    }
    let s = suggest(word);
    let best = s.first()?;
    if best.2 != 1 || best.1 < COMMON {
        return None;
    }
    // One step of q is a factor of 1.14 in how common a word is: 9 steps are about 3.
    match s.iter().find(|n| n.2 == 1 && n.0 != best.0) {
        Some(next) if next.1 + 9 > best.1 => None,
        _ => Some(best.0.clone()),
    }
}

/// `to` with the capitals of `from`: all capitals, a first capital, or none.
pub fn like_case(from: &str, to: &str) -> String {
    let letters = || from.chars().filter(|c| c.is_alphabetic());
    if letters().count() > 1 && letters().all(char::is_uppercase) {
        to.to_uppercase()
    } else if from.chars().next().is_some_and(char::is_uppercase) {
        let mut c = to.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    } else {
        to.to_string()
    }
}

/// Correct the spelling of a Markdown text where what was meant is clear. Code, links,
/// words with digits, words in capitals and names (a capital inside a sentence) are left
/// alone. Returns the text and what was changed, as (was, now).
pub fn correct_text(text: &str) -> (String, Vec<(String, String)>) {
    let mut out = String::with_capacity(text.len());
    let mut changes = Vec::new();
    let mut fence = false;
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            out.push_str(line);
            continue;
        }
        if fence || line.starts_with("    ") && !t.starts_with(['-', '*', '+']) {
            out.push_str(line);
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut code = false;
        // Whether a capital here would be the start of a sentence rather than a name.
        let mut fresh = true;
        while i < chars.len() {
            let c = chars[i];
            if c == '`' {
                code = !code;
            }
            let wordy = |c: char| c.is_alphanumeric() || c == '\'' || c == '_';
            if code || !wordy(c) {
                if matches!(c, '.' | '!' | '?' | ':') {
                    fresh = true;
                } else if !c.is_whitespace()
                    && !matches!(c, '#' | '-' | '*' | '>' | '"' | '(' | '[' | ']')
                {
                    fresh = false;
                }
                out.push(c);
                i += 1;
                continue;
            }
            let start = i;
            while i < chars.len()
                && (wordy(chars[i])
                    || matches!(chars[i], '.' | '/' | '@' | ':')
                        && chars.get(i + 1).is_some_and(|n| wordy(*n)))
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let core = word.trim_matches('\'');
            let plain = core.chars().all(|c| c.is_ascii_alphabetic() || c == '\'');
            let capital = core.chars().next().is_some_and(char::is_uppercase);
            let rest_lower = core.chars().skip(1).all(|c| !c.is_uppercase());
            let fixed = (plain && rest_lower && (!capital || fresh))
                .then(|| correct(&core.to_lowercase()))
                .flatten()
                .map(|w| word.replacen(core, &like_case(core, &w), 1));
            match fixed {
                Some(f) => {
                    out.push_str(&f);
                    changes.push((word, f));
                }
                None => out.push_str(&word),
            }
            fresh = false;
        }
    }
    (out, changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions() {
        assert!(suggest("milk").is_empty());
        assert_eq!(suggest("recieve")[0].0, "receive");
        assert_eq!(suggest("teh")[0].0, "the");
        assert_eq!(suggest("becuase")[0].0, "because");
        // two slips
        let s = suggest("definatly");
        assert_eq!((s[0].0.as_str(), s[0].2), ("definitely", 2));
        assert!(suggest("x9").is_empty());
    }

    #[test]
    fn corrects_only_what_is_clear() {
        assert_eq!(correct("recieve").as_deref(), Some("receive"));
        assert_eq!(correct("tomorow").as_deref(), Some("tomorrow"));
        assert_eq!(correct("grocries").as_deref(), Some("groceries"));
        // short, or a toss-up between words about as common
        assert_eq!(correct("teh"), None);
        assert_eq!(correct("bok"), None);
        assert_eq!(correct("definatly"), None);
        assert_eq!(correct("milk"), None);
    }

    #[test]
    fn case_follows_the_word() {
        assert_eq!(like_case("Recieve", "receive"), "Receive");
        assert_eq!(like_case("RECIEVE", "receive"), "RECEIVE");
        assert_eq!(like_case("recieve", "receive"), "receive");
    }

    #[test]
    fn whole_text() {
        let src = "# Tomorow\n\n- Recieve the `recieve` parcel\n- ask Zbigniew, see recieve.example.com\n\n```\nrecieve\n```\nIt was definatly NASAA. Becuase 2nd.";
        let (out, changes) = correct_text(src);
        assert_eq!(
            out,
            "# Tomorrow\n\n- Receive the `recieve` parcel\n- ask Zbigniew, see recieve.example.com\n\n```\nrecieve\n```\nIt was definatly NASAA. Because 2nd."
        );
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0], ("Tomorow".to_string(), "Tomorrow".to_string()));
        let same = "Nothing to fix here, it's fine.";
        assert_eq!(correct_text(same).0, same);
    }
}
