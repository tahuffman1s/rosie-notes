use rosie_app::rosie_platform::sim::headless_in;
use rosie_app::rosie_platform::{
    Display, DisplayCaps, Event, Frame, Input, Key, Rect, Refresh, TouchPhase, Waveform,
};
use rosie_app::{run_with, AppEnv};
use rosie_notes::ui::Notes;
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

fn tap(x: i32, y: i32, t: u64) -> Vec<Vec<Event>> {
    let e = |phase, time_ms| {
        vec![Event::Touch {
            id: 0,
            phase,
            x,
            y,
            time_ms,
        }]
    };
    vec![e(TouchPhase::Down, t), e(TouchPhase::Up, t + 50)]
}

fn run(root: &std::path::Path, script: Vec<Vec<Event>>) -> i32 {
    let (p, h) = headless_in(root);
    h.borrow_mut().script = script.into();
    let env = AppEnv::from_lookup(|k| match k {
        "ROSIE_SIM_ROOT" => Some(root.to_string_lossy().into()),
        "ROSIE_APP_DATA" => Some(root.join("data").to_string_lossy().into()),
        _ => None,
    });
    run_with(Notes::new(env), p, env_clone(root)).unwrap()
}

fn env_clone(root: &std::path::Path) -> AppEnv {
    AppEnv::from_lookup(|k| match k {
        "ROSIE_SIM_ROOT" => Some(root.to_string_lossy().into()),
        "ROSIE_APP_DATA" => Some(root.join("data").to_string_lossy().into()),
        _ => None,
    })
}

fn kb(c: char) -> (i32, i32) {
    // key centres of the letter rows (see the keyboard layout); only the letters used here
    let rows = ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm,."];
    let ys = [844, 922, 1000, 1078];
    for (r, row) in rows.iter().enumerate() {
        if let Some(i) = row.find(c) {
            let x = match r {
                2 => 50 + i as i32 * 90 + (i as i32) / 3,
                _ => 46 + i as i32 * 81,
            };
            return (x + if r == 3 { 82 } else { 0 }, ys[r]);
        }
    }
    panic!("no key {c}")
}

#[test]
fn new_note_typed_saved_listed_and_home_exits() {
    let root = tempfile::tempdir().unwrap();
    let mut t = 1000;
    let mut s = Vec::new();
    let mut add = |s: &mut Vec<Vec<Event>>, x, y| {
        s.extend(tap(x, y, t));
        t += 300;
    };
    add(&mut s, 765, 148); // + (a new note: the page to write on)
    add(&mut s, 565, 76); // Type (keyboard open, "# " prefilled)
    for c in "hi".chars() {
        let (x, y) = kb(c);
        add(&mut s, x, y);
    }
    add(&mut s, 60, 76); // X: save, and the note as it is read
    add(&mut s, 60, 76); // X: back to the list
    s.push(vec![Event::Key {
        key: Key::Home,
        down: true,
        time_ms: t + 500,
    }]);
    assert_eq!(run(root.path(), s), 0);
    let text = fs::read_to_string(root.path().join("notes/hi.md")).unwrap();
    assert_eq!(text, "# hi");
}

#[test]
fn untouched_new_note_writes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let mut s = tap(765, 148, 1000);
    s.extend(tap(60, 76, 1300));
    run(root.path(), s);
    let n = fs::read_dir(root.path().join("notes")).unwrap().count();
    assert_eq!(n, 0);
}

#[test]
fn delete_asks_for_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("notes");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("a.md"), "# A\nbody").unwrap();
    // open, More, Delete, then "Keep it": file stays
    let mut s = tap(300, 230, 1000);
    s.extend(tap(714, 148, 1300));
    s.extend(tap(300, 440, 1600));
    s.extend(tap(412, 433, 1900));
    run(root.path(), s);
    // screenshot-independent check of the "Keep it" path
    assert!(d.join("a.md").exists());
    // open, More, Delete, confirm: gone
    let mut s = tap(300, 230, 1000);
    s.extend(tap(714, 148, 1300));
    s.extend(tap(300, 440, 1600));
    s.extend(tap(412, 337, 1900));
    run(root.path(), s);
    assert!(!d.join("a.md").exists());
}

#[test]
fn search_finds_and_opens_a_hit() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("notes");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("a.md"), "# A\nthe milk is here").unwrap();
    let mut t = 1000;
    let mut s = Vec::new();
    for (x, y) in [(700, 148)].into_iter().chain("milk".chars().map(kb)) {
        s.extend(tap(x, y, t));
        t += 300;
    }
    s.extend(tap(300, 230, t)); // the hit opens the note at its line
    s.push(vec![Event::Key {
        key: Key::Home,
        down: true,
        time_ms: t + 600,
    }]);
    assert_eq!(run(root.path(), s), 0);
    assert_eq!(
        fs::read_to_string(d.join("a.md")).unwrap(),
        "# A\nthe milk is here"
    );
}

fn typed(code: u16, ch: Option<char>, shift: bool, t: u64) -> Vec<Event> {
    use rosie_app::rosie_platform::Mods;
    let mods = Mods {
        shift,
        ..Mods::default()
    };
    vec![
        Event::Typed {
            code,
            down: true,
            repeat: false,
            mods,
            ch,
            time_ms: t,
        },
        Event::Typed {
            code,
            down: false,
            repeat: false,
            mods,
            ch,
            time_ms: t + 30,
        },
    ]
}

#[test]
fn hardware_keyboard_types_into_a_new_note() {
    let root = tempfile::tempdir().unwrap();
    let mut s = vec![vec![Event::Devices {
        keyboards: 1,
        pointers: 0,
        time_ms: 900,
    }]];
    s.extend(tap(765, 148, 1000)); // + (a new note: the page to write on)
    s.extend(tap(565, 76, 1250)); // Type ("# " prefilled)
    let mut t = 1500;
    // "Hi" with Shift, Enter, "x", Backspace, "yo"
    for (code, ch, shift) in [
        (35, 'H', true),
        (23, 'i', false),
        (28, '\0', false),
        (45, 'x', false),
        (14, '\0', false),
        (21, 'y', false),
        (24, 'o', false),
    ] {
        s.push(typed(code, (ch != '\0').then_some(ch), shift, t));
        t += 100;
    }
    s.extend(tap(60, 76, t)); // X: save, and the note as it is read
    s.push(vec![Event::Key {
        key: Key::Home,
        down: true,
        time_ms: t + 500,
    }]);
    assert_eq!(run(root.path(), s), 0);
    let text = fs::read_to_string(root.path().join("notes/Hi.md")).unwrap();
    assert_eq!(text, "# Hi\nyo");
}

/// A finger drawn from one point through the others.
fn stroke(points: &[(i32, i32)], t: u64) -> Vec<Vec<Event>> {
    let n = points.len();
    points
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| {
            let phase = match i {
                0 => TouchPhase::Down,
                i if i + 1 == n => TouchPhase::Up,
                _ => TouchPhase::Move,
            };
            vec![Event::Touch {
                id: 0,
                phase,
                x,
                y,
                time_ms: t + 10 * i as u64,
            }]
        })
        .collect()
}

fn home(t: u64) -> Vec<Event> {
    vec![Event::Key {
        key: Key::Home,
        down: true,
        time_ms: t,
    }]
}

fn ink_of(root: &std::path::Path, note: &str) -> rosie_notes::ink::Ink {
    let text = fs::read_to_string(root.join(format!("notes/.{note}.ink"))).unwrap();
    rosie_notes::ink::Ink::from_text(&text).unwrap()
}

#[test]
fn handwriting_is_kept_with_eraser_undo_and_pages() {
    let root = tempfile::tempdir().unwrap();
    let mut s = tap(765, 148, 1000); // +
    s.extend(stroke(&[(100, 300), (200, 310), (300, 300)], 1300));
    s.extend(stroke(&[(100, 500), (200, 510), (300, 500)], 1600));
    s.extend(tap(400, 700, 1900)); // a dot
    s.extend(tap(358, 148, 2200)); // Eraser
    s.extend(stroke(&[(200, 250), (200, 300), (200, 350)], 2500)); // across the first stroke
    s.extend(tap(145, 148, 2800)); // Pen
    s.extend(tap(765, 148, 3100)); // the next page
    s.extend(stroke(&[(50, 400), (90, 440), (50, 480)], 3400));
    s.extend(stroke(&[(500, 400), (590, 440)], 3700));
    s.extend(tap(500, 148, 4000)); // Undo: the last stroke goes
    s.push(home(4500));
    assert_eq!(run(root.path(), s), 0);
    // A note of handwriting alone is kept under a name of its own, with no text yet.
    assert_eq!(
        fs::read_to_string(root.path().join("notes/Handwriting.md")).unwrap(),
        ""
    );
    let ink = ink_of(root.path(), "Handwriting.md");
    assert_eq!(ink.pages.len(), 2);
    let first: Vec<usize> = ink.pages[0].strokes.iter().map(|s| s.pts.len()).collect();
    assert_eq!(first, vec![3, 1]);
    // page coordinates: the page starts under the tools
    assert_eq!(ink.pages[0].strokes[0].pts[0], (100, 500 - 184));
    assert_eq!(ink.pages[1].strokes.len(), 1);
    assert_eq!(
        ink.pages[1].strokes[0].pts,
        vec![(50, 216), (90, 256), (50, 296)]
    );
}

#[test]
fn an_empty_page_leaves_nothing_behind() {
    let root = tempfile::tempdir().unwrap();
    let mut s = tap(765, 148, 1000); // +
    s.extend(stroke(&[(100, 300), (300, 300)], 1300));
    s.extend(tap(500, 148, 1600)); // Undo
    s.extend(tap(700, 76, 1900)); // Convert: nothing is written, the page stays
    s.extend(tap(60, 76, 2200)); // X
    s.push(home(2600));
    assert_eq!(run(root.path(), s), 0);
    assert_eq!(fs::read_dir(root.path().join("notes")).unwrap().count(), 0);
}

#[test]
fn handwriting_becomes_markdown_in_the_note() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("notes");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("Plans.md"), "# Plans\n\nSome text.").unwrap();
    fs::write(
        d.join(".Plans.md.ink"),
        include_str!("fixtures/note-list.ink"),
    )
    .unwrap();
    let mut s = tap(300, 230, 1000); // open: the note as it is read
    s.extend(tap(300, 220, 1300)); // "Handwriting not yet turned into text"
    s.extend(tap(700, 76, 1600)); // Convert
    s.extend(tap(600, 1155, 1900)); // Add to note
    s.push(home(2400));
    assert_eq!(run(root.path(), s), 0);
    let text = fs::read_to_string(d.join("Plans.md")).unwrap();
    let (old, new) = text.split_at("# Plans\n\nSome text.\n\n".len());
    assert_eq!(old, "# Plans\n\nSome text.\n\n");
    // What the page says is checked in tests/hwr.rs; here, that it arrived as Markdown.
    let lines: Vec<&str> = new.lines().collect();
    assert!(lines[0].starts_with("# "), "{new}");
    assert_eq!(
        lines.iter().filter(|l| l.starts_with("- ")).count(),
        4,
        "{new}"
    );
    assert_eq!(
        lines.iter().filter(|l| l.starts_with("    - ")).count(),
        2,
        "{new}"
    );
    assert!(
        lines.iter().any(|l| l.starts_with("- [x] "))
            && lines.iter().any(|l| l.starts_with("- [ ] ")),
        "{new}"
    );
    // and the handwriting is gone
    assert!(!d.join(".Plans.md.ink").exists());
}

#[test]
fn back_from_the_review_keeps_the_handwriting() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("notes");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("Plans.md"), "# Plans").unwrap();
    let ink = include_str!("fixtures/note-marks.ink");
    fs::write(d.join(".Plans.md.ink"), ink).unwrap();
    let mut s = tap(300, 230, 1000);
    s.extend(tap(170, 148, 1300)); // Write
    s.extend(tap(700, 76, 1600)); // Convert
    s.extend(tap(220, 1155, 1900)); // Back to handwriting
    s.extend(tap(60, 76, 2200)); // X: the note
    s.push(home(2600));
    assert_eq!(run(root.path(), s), 0);
    assert_eq!(fs::read_to_string(d.join("Plans.md")).unwrap(), "# Plans");
    assert_eq!(fs::read_to_string(d.join(".Plans.md.ink")).unwrap(), ink);
}

#[test]
fn a_task_is_ticked_where_the_note_is_read() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("notes");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("a.md"), "# List\n\n- [ ] milk\n- [x] eggs\n").unwrap();
    let mut s = tap(300, 230, 1000); // open
    s.extend(tap(300, 282, 1300)); // the first task
    s.push(home(1700));
    assert_eq!(run(root.path(), s), 0);
    assert_eq!(
        fs::read_to_string(d.join("a.md")).unwrap(),
        "# List\n\n- [x] milk\n- [x] eggs\n"
    );
}

#[test]
fn spelling_is_put_right_from_the_menu() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("notes");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("a.md"), "# Tomorow\n\nRecieve the parcel.").unwrap();
    let mut s = tap(300, 230, 1000); // open
    s.extend(tap(714, 148, 1300)); // More
    s.extend(tap(300, 250, 1600)); // Check spelling
    s.push(home(2000));
    assert_eq!(run(root.path(), s), 0);
    assert_eq!(
        fs::read_to_string(d.join("a.md")).unwrap(),
        "# Tomorrow\n\nReceive the parcel."
    );
}

#[test]
fn ink_at_the_edge_of_the_page_reaches_the_panel() {
    // The page is not a whole number of tiles wide: a stroke in the strip left over
    // at the right edge is shown like any other.
    let root = tempfile::tempdir().unwrap();
    let (p, h) = headless_in(root.path());
    let mut s = tap(765, 148, 1000);
    s.extend(stroke(&[(822, 400), (822, 500), (822, 600)], 1300));
    h.borrow_mut().script = s.into();
    run_with(
        Notes::new(env_clone(root.path())),
        p,
        env_clone(root.path()),
    )
    .unwrap();
    let out = root.path().join("edge.png");
    h.borrow().save_png(&out).unwrap();
    let decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(&out).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (825, 1200));
    let px =
        |x: usize, y: usize| buf[y * info.line_size + x * info.line_size / info.width as usize];
    assert!(px(822, 500) < 64, "the stroke is on the panel");
    assert!(px(700, 500) > 200, "and nothing where nothing was drawn");
}

/// The simulated display with a direct mode. Keeps what it is asked to show while somebody
/// writes (Notes keeps the panel ready then).
struct Direct {
    inner: Box<dyn Display>,
    writing: bool,
    shown: Rc<RefCell<Vec<Refresh>>>,
}

impl Display for Direct {
    fn size(&self) -> (u32, u32) {
        self.inner.size()
    }
    fn dpi(&self) -> u32 {
        self.inner.dpi()
    }
    fn present(&mut self, frame: &Frame, refresh: &[Refresh]) -> std::io::Result<()> {
        if self.writing {
            self.shown.borrow_mut().extend_from_slice(refresh);
        }
        self.inner.present(frame, refresh)
    }
    fn game_mode(&mut self, on: bool) {
        self.writing = on;
    }
    fn wait_idle(&mut self, timeout: std::time::Duration) -> std::io::Result<()> {
        self.inner.wait_idle(timeout)
    }
    fn caps(&mut self) -> DisplayCaps {
        DisplayCaps {
            direct: true,
            ..self.inner.caps()
        }
    }
}

/// The script at the pace of a finger.
struct Slowly(Box<dyn Input>);

impl Input for Slowly {
    fn poll(&mut self, t: Option<std::time::Duration>) -> std::io::Result<Vec<Event>> {
        std::thread::sleep(std::time::Duration::from_millis(25));
        self.0.poll(t)
    }
}

#[test]
fn ink_at_the_edges_is_as_quick_as_anywhere() {
    let root = tempfile::tempdir().unwrap();
    let (mut p, h) = headless_in(root.path());
    let shown = Rc::new(RefCell::new(Vec::new()));
    p.display = Box::new(Direct {
        inner: p.display,
        writing: false,
        shown: shown.clone(),
    });
    p.input = Box::new(Slowly(p.input));
    let mut s = tap(765, 148, 1000); // +
    let right: Vec<_> = (0..8).map(|i| (822, 400 + i * 20)).collect();
    let low: Vec<_> = (0..8).map(|i| (300 + i * 20, 1197)).collect();
    s.extend(stroke(&right, 1300));
    s.extend(stroke(&low, 1600));
    s.push(home(2000));
    h.borrow_mut().script = s.into();
    let env = env_clone(root.path());
    assert_eq!(
        run_with(Notes::new(env), p, env_clone(root.path())).unwrap(),
        0
    );
    let (page, edges) = (
        Rect::new(0, 184, 825, 1016),
        [Rect::new(820, 400, 5, 140), Rect::new(300, 1192, 140, 8)],
    );
    let shown = shown.borrow();
    for edge in edges {
        let quick: Vec<&Refresh> = shown
            .iter()
            .filter(|r| !r.rect.intersect(&edge).is_empty())
            .filter(|r| !matches!(r.waveform, Waveform::Gl16 | Waveform::Gc16))
            .collect();
        // The pen is followed, all the way in the direct mode, and the tools above the page
        // are left alone.
        assert!(quick.len() >= 4, "{quick:?}");
        for r in quick {
            assert_eq!(r.waveform, Waveform::Direct, "{r:?}");
            assert_eq!(r.rect.intersect(&page), r.rect, "{r:?}");
        }
    }
}
