//! The handwriting reader on pages whose text is known (`tools/hwr/make_pages.py`):
//! hand-printed letters of writers the classifier never saw, set on the ruled page.

use rosie_notes::hwr;
use rosie_notes::ink::Ink;

fn read(ink: &str) -> String {
    hwr::recognize(&Ink::from_text(ink).unwrap(), &mut |_, _| {})
}

/// The least number of single-character changes that turn `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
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

const LIST: (&str, &str) = (
    include_str!("fixtures/note-list.ink"),
    include_str!("fixtures/note-list.md"),
);
const RECIPE: (&str, &str) = (
    include_str!("fixtures/note-recipe.ink"),
    include_str!("fixtures/note-recipe.md"),
);
const MARKS: (&str, &str) = (
    include_str!("fixtures/note-marks.ink"),
    include_str!("fixtures/note-marks.md"),
);
const LINES: [(&str, &str); 2] = [
    (
        include_str!("fixtures/lines1-00.ink"),
        include_str!("fixtures/lines1-00.md"),
    ),
    (
        include_str!("fixtures/lines1-05.ink"),
        include_str!("fixtures/lines1-05.md"),
    ),
];

/// What each line of a Markdown text is, without what it says.
fn shape(md: &str) -> Vec<String> {
    md.lines()
        .map(|l| {
            let t = l.trim_start();
            let indent = l.len() - t.len();
            let kind = if t.is_empty() {
                ""
            } else if t.starts_with("- [x] ") {
                "done"
            } else if t.starts_with("- [ ] ") {
                "task"
            } else if t.starts_with("- ") {
                "item"
            } else if t.starts_with("> ") {
                "quote"
            } else if t == "---" {
                "rule"
            } else if t.starts_with('#') {
                &t[..t.find(' ').unwrap_or(1)]
            } else if t.chars().next().is_some_and(|c| c.is_ascii_digit()) && t.contains(". ") {
                "number"
            } else {
                "text"
            };
            format!("{indent}{kind}")
        })
        .collect()
}

#[test]
fn a_list_keeps_its_shape() {
    let got = read(LIST.0);
    assert_eq!(shape(&got), shape(LIST.1.trim_end()), "{got}");
}

#[test]
fn a_recipe_keeps_its_shape() {
    let got = read(RECIPE.0);
    assert_eq!(shape(&got), shape(RECIPE.1.trim_end()), "{got}");
    // the three lines of the paragraph are one
    assert_eq!(
        got.split("\n\n").count(),
        RECIPE.1.trim_end().split("\n\n").count()
    );
}

#[test]
fn underlines_and_crossings_out() {
    let got = read(MARKS.0);
    assert_eq!(shape(&got), shape(MARKS.1.trim_end()), "{got}");
    let lines: Vec<&str> = got.lines().collect();
    assert!(
        lines[0].starts_with("## ") && !lines[0].contains("**"),
        "{got}"
    );
    // one word bold in the middle of its line, one crossed out
    assert_eq!(lines[2].matches("**").count(), 2, "{got}");
    assert!(
        !lines[2].starts_with("**") && !lines[2].ends_with("**"),
        "{got}"
    );
    assert_eq!(lines[4].matches("~~").count(), 2, "{got}");
}

#[test]
fn most_of_it_is_read_right() {
    let (mut wrong, mut of) = (0, 0);
    for (ink, md) in LINES.iter().chain([LIST, RECIPE, MARKS].iter()) {
        let (want, got) = (md.trim_end(), read(ink));
        wrong += distance(want, &got);
        of += want.chars().count();
    }
    let share = 100.0 * wrong as f32 / of as f32;
    println!("{wrong} of {of} characters wrong: {share:.1}%");
    // 2.3% when this was written; a change that doubles it has broken something.
    assert!(share < 5.0, "{share:.1}% of the characters were read wrong");
}

#[test]
fn nothing_written_is_nothing_read() {
    assert_eq!(read("ink 1 825 1016 84\npage\n"), "");
    // a lone dot is a full stop, not a crash
    assert_eq!(read("ink 1 825 1016 84\npage\n100,80\n"), ".");
}

/// Scribbles of every kind are read as something, never a crash: dots, long strokes,
/// strokes over each other, off the ruling and off the page.
#[test]
fn any_scribble_is_read_without_a_crash() {
    let mut seed = 0x2545f491u32;
    let mut next = |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % n) as i32
    };
    for page in 0..24 {
        let mut ink = Ink::new(825, 1016, 84);
        for _ in 0..(1 + next(60)) {
            let (mut x, mut y) = (next(900) - 40, next(1100) - 40);
            let mut s = rosie_notes::ink::Stroke::start(x, y);
            // short strokes mostly, sometimes one across the page
            let (len, reach) = if next(8) == 0 {
                (40, 60)
            } else {
                (next(12), 1 + next(20))
            };
            for _ in 0..len {
                x += next(2 * reach as u32 + 1) - reach;
                y += next(2 * reach as u32 + 1) - reach;
                s.push(x, y);
            }
            ink.add(page % 3, s);
        }
        let mut seen = 0;
        let md = hwr::recognize(&ink, &mut |done, of| {
            assert!(done <= of);
            seen = done;
        });
        assert!(seen > 0);
        assert!(!md.contains("\n\n\n"), "{md:?}");
    }
}
