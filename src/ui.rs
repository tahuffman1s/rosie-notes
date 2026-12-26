//! The Rosie UI: note list, search, the note as it is read, the handwriting screen, the
//! review of what was read from it, the editor, menu, rename and delete confirmation.
//! All state transitions are in `update`; `view` only builds widgets.

mod ink_screen;
mod view;

use crate::editor::{Editor, Row};
use crate::hwr;
use crate::ink::Ink;
use crate::markdown::LineKind;
use crate::mdview;
use crate::search;
use crate::store::{safe_filename, title_of, NoteInfo, NoteStore, Sort};
use rosie_app::rosie_platform::{nav_key, Key};
use rosie_app::rosie_ui::canvas::Canvas;
use rosie_app::rosie_ui::icons::Icon;
use rosie_app::rosie_ui::refresh::Change;
use rosie_app::rosie_ui::theme::*;
use rosie_app::rosie_ui::widget::Ctx as WCtx;
use rosie_app::rosie_ui::widget::*;
use rosie_app::rosie_ui::Rect;
use rosie_app::{app_frame, AppEnv, Ctx, Flow, RosieApp, TypedKey};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use ink_screen::Tool;
use view::Doc;

/// The file a note of handwriting alone is kept by until it has text to be named from.
const INK_NOTE: &str = "Handwriting";

const PER_PAGE: usize = 9;
const PER_PAGE_KB: usize = 4;
const EDIT_STYLE: TextStyle = BODY_SERIF;
const PAD: i32 = 24;
/// Headings are bold and wider than the measured regular face: keep this much slack.
const WRAP_SLACK: f32 = 0.95;

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Close,
    Open(String),
    OpenAt(String, usize),
    New,
    SortBy(usize),
    Search,
    Page(isize),
    Key(KeyPress),
    /// A hardware key that moves or deletes in the editor: evdev code, Shift held.
    HwEdit(u16, bool),
    /// Keyboards attached.
    Keyboards(u8),
    FieldTap(usize),
    ShowKeyboard,
    Tap(usize, i32),
    Undo,
    Redo,
    Left,
    Right,
    Up,
    Down,
    Menu,
    Back,
    Save,
    AskRename,
    AskDelete,
    DoDelete,
    Cancel,
    /// Write by hand in the open note.
    Write,
    /// Type in the open note.
    Type,
    /// Tick or untick the task on this line of the note.
    ToggleTask(usize),
    InkTool(usize),
    InkUndo,
    InkRedo,
    InkPage(isize),
    /// Nothing happened; the handwriting screen takes the input again.
    InkResume,
    /// Read the handwriting and show it as text.
    Convert,
    /// Put the text that was read into the note.
    Accept,
    /// Back from the text that was read to the handwriting.
    BackToInk,
    /// Put right the spelling of the open note where what was meant is clear.
    FixSpelling,
}

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    List,
    Search,
    /// The note as it is read: Markdown, drawn.
    View,
    /// Writing by hand.
    Ink,
    /// What was read from the handwriting, before it goes into the note.
    Review,
    Edit,
    Menu,
    Rename,
    Confirm,
}

struct Hit {
    path: String,
    title: String,
    line: usize,
    snippet: String,
}

struct Open {
    /// None until the note is first saved.
    path: Option<String>,
    editor: Editor,
    /// The note's handwriting, once the handwriting screen was opened.
    ink: Option<Ink>,
    ink_page: usize,
}

impl Open {
    /// The note's title: its first line, else its file name, else `fallback`.
    fn title(&self, fallback: &str) -> String {
        let name = self
            .path
            .as_deref()
            .map(|p| p.rsplit('/').next().unwrap_or(p));
        let stem = name.map(|n| n.rsplit_once('.').map_or(n, |(s, _)| s));
        title_of(&self.editor.text(), stem.unwrap_or(fallback))
    }

    fn plain(&self) -> bool {
        self.path
            .as_ref()
            .is_some_and(|p| p.to_ascii_lowercase().ends_with(".txt"))
    }
}

/// Handwriting that was read, shown before it is put into the note.
struct Review {
    md: String,
    doc: Doc,
}

pub struct Notes {
    store: NoteStore,
    data_dir: PathBuf,
    screen: Screen,
    sort: Sort,
    notes: Vec<NoteInfo>,
    page: usize,
    status: Option<String>,
    query: String,
    query_cur: usize,
    rename_cur: usize,
    hits: Vec<Hit>,
    kb: KeyboardState,
    kb_open: bool,
    /// A USB keyboard is attached: the on-screen keyboard stays hidden.
    hw: bool,
    open: Option<Open>,
    rename_text: String,
    widths: Option<Rc<HashMap<char, f32>>>,
    /// The open note laid out for reading.
    doc: Option<Doc>,
    /// The open note has handwriting that is not text yet.
    has_ink: bool,
    review: Option<Review>,
    tool: Tool,
    /// The screen the menu was opened from, and goes back to.
    menu_back: Screen,
}

fn notes_dir(env: &AppEnv) -> PathBuf {
    if let Ok(d) = std::env::var("EROS_NOTES_DIR") {
        if !d.is_empty() {
            return d.into();
        }
    }
    match &env.sim_root {
        Some(r) => r.join("notes"),
        None => env.books.join("notes"),
    }
}

fn date_text(t: SystemTime) -> String {
    let days = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 86400)
        .unwrap_or(0) as i64;
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", y + (m <= 2) as i64, m, d)
}

impl Notes {
    pub fn from_env() -> Notes {
        Notes::new(AppEnv::from_env())
    }

    pub fn new(env: AppEnv) -> Notes {
        let store = NoteStore::new(notes_dir(&env));
        let _ = store.ensure_root();
        let sort = match std::fs::read_to_string(env.data.join("sort")) {
            Ok(s) if s.trim() == "title" => Sort::Title,
            _ => Sort::Modified,
        };
        let mut n = Notes {
            store,
            data_dir: env.data.clone(),
            screen: Screen::List,
            sort,
            notes: Vec::new(),
            page: 0,
            status: None,
            query: String::new(),
            query_cur: 0,
            rename_cur: 0,
            hits: Vec::new(),
            kb: KeyboardState::default(),
            kb_open: true,
            hw: false,
            open: None,
            rename_text: String::new(),
            widths: None,
            doc: None,
            has_ink: false,
            review: None,
            tool: Tool::Pen,
            menu_back: Screen::View,
        };
        n.reload();
        n
    }

    fn reload(&mut self) {
        self.notes = self.store.list(self.sort).unwrap_or_default();
    }

    fn save_sort(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        let _ = std::fs::write(
            self.data_dir.join("sort"),
            if self.sort == Sort::Title {
                "title"
            } else {
                "modified"
            },
        );
    }

    /// Per-char widths of the editing face, so the editor's wrap matches the drawn text.
    fn ensure_widths(&mut self, cx: &mut Ctx) -> Rc<HashMap<char, f32>> {
        if let Some(w) = &self.widths {
            return w.clone();
        }
        let t = cx.text_mut();
        let base = t.width("aa", &EDIT_STYLE) as f32;
        let space = t.width("a a", &EDIT_STYLE) as f32 - base;
        let mut m = HashMap::new();
        let ranges = [0x20u32..0x250, 0x2010..0x2030];
        for r in ranges {
            for u in r {
                if let Some(c) = char::from_u32(u) {
                    if c.is_control() {
                        continue;
                    }
                    // advance = width("aca") - width("aa")
                    let w = if c == ' ' {
                        space
                    } else {
                        t.width(&format!("a{c}a"), &EDIT_STYLE) as f32 - base
                    };
                    m.insert(c, w.max(0.0));
                }
            }
        }
        let rc = Rc::new(m);
        self.widths = Some(rc.clone());
        rc
    }

    fn new_editor(&mut self, cx: &mut Ctx, text: &str) -> Editor {
        let w = self.ensure_widths(cx);
        let fallback = w.get(&'m').copied().unwrap_or(14.0);
        let (sw, _) = cx.size();
        let width = (sw as i32 - 2 * PAD) as f32 * WRAP_SLACK;
        let rows = self.edit_rows(cx);
        Editor::new(
            text,
            width,
            rows,
            Box::new(move |c| w.get(&c).copied().unwrap_or(fallback)),
        )
    }

    /// The on-screen keyboard is showing: wanted, and no USB keyboard attached.
    fn kb_shown(&self) -> bool {
        self.kb_open && !self.hw
    }

    fn row_h() -> i32 {
        (EDIT_STYLE.px() * EDIT_STYLE.line_height).ceil() as i32
    }

    /// Visible editor rows for the current keyboard state.
    fn edit_rows(&self, cx: &Ctx) -> usize {
        let (_, h) = cx.size();
        let kb = if self.kb_shown() { 400 } else { 0 };
        let avail = h as i32 - STATUS_H as i32 - 72 - 72 - kb - 16;
        (avail / Self::row_h()).max(1) as usize
    }

    fn ed(&mut self) -> Option<&mut Editor> {
        self.open.as_mut().map(|o| &mut o.editor)
    }

    /// Write the open note. A new note is created on its first non-empty save.
    fn save(&mut self) -> bool {
        let Some(o) = self.open.as_mut() else {
            return true;
        };
        if !o.editor.is_modified() {
            return true;
        }
        let text = o.editor.text();
        let res = match &o.path {
            Some(p) => self.store.save(p, &text).map(|_| p.clone()),
            None if text.trim().is_empty() => return true,
            None => self
                .store
                .create(&title_of(&text, "untitled"), "md", None, &text),
        };
        match res {
            Ok(p) => {
                o.path = Some(p);
                o.editor.mark_saved();
                true
            }
            Err(e) => {
                self.status = Some(format!("Could not save: {e}"));
                false
            }
        }
    }

    /// Leave the editor: to the note as it is read, or to the list when there is no note
    /// (a new one in which nothing was typed).
    fn leave_editor(&mut self, cx: &mut Ctx) {
        self.save();
        if self.open.as_ref().is_some_and(|o| o.path.is_some()) {
            self.show_note(cx);
        } else {
            self.close_note();
        }
    }

    fn close_note(&mut self) {
        self.open = None;
        self.doc = None;
        self.review = None;
        self.screen = Screen::List;
        self.reload();
    }

    /// Room for a note's text under the frame, the tools and what else is above it.
    fn doc_for(&self, cx: &mut Ctx, text: &str, plain: bool, taken: i32) -> Doc {
        let (w, h) = cx.size();
        let height = h as i32 - STATUS_H as i32 - 72 - 16 - taken;
        Doc::new(text, plain, cx.text_mut(), w, height, 72)
    }

    /// Show the open note as it is read.
    fn show_note(&mut self, cx: &mut Ctx) {
        let Some(o) = self.open.as_ref() else {
            self.close_note();
            return;
        };
        let (text, plain) = (o.editor.text(), o.plain());
        self.has_ink = match &o.ink {
            Some(i) => !i.is_empty(),
            None => o.path.as_ref().is_some_and(|p| self.store.has_ink(p)),
        };
        let page = self.doc.as_ref().map_or(0, |d| d.page);
        let mut doc = self.doc_for(cx, &text, plain, 72 + if self.has_ink { 72 } else { 0 });
        doc.turn(page as isize);
        self.doc = Some(doc);
        self.screen = Screen::View;
    }

    /// Replace the open note's text and write it; the editor starts afresh from it.
    fn set_text(&mut self, cx: &mut Ctx, text: &str) -> bool {
        let Some(mut o) = self.open.take() else {
            return false;
        };
        let res = match &o.path {
            Some(p) => self.store.save(p, text).map(|_| p.clone()),
            None => self
                .store
                .create(&title_of(text, "untitled"), "md", None, text),
        };
        let ok = match res {
            Ok(p) => {
                o.path = Some(p);
                o.editor = self.new_editor(cx, text);
                true
            }
            Err(e) => {
                self.status = Some(format!("Could not save: {e}"));
                false
            }
        };
        self.open = Some(o);
        ok
    }

    /// Read the handwriting and show what it says.
    fn convert(&mut self, cx: &mut Ctx) -> Flow {
        let Some(ink) = self.open.as_ref().and_then(|o| o.ink.clone()) else {
            return Flow::Stay;
        };
        let mut progress = |done: usize, of: usize| show_reading(cx, done, of);
        progress(0, 1);
        let md = hwr::recognize(&ink, &mut progress);
        let doc = self.doc_for(cx, &md, false, 88);
        self.review = Some(Review { md, doc });
        self.screen = Screen::Review;
        Flow::Redraw(Change::Screen)
    }

    /// The text that was read goes to the end of the note, and the handwriting goes.
    fn accept(&mut self, cx: &mut Ctx) -> Flow {
        let Some(r) = self.review.take() else {
            return Flow::Stay;
        };
        let old = self
            .open
            .as_ref()
            .map(|o| o.editor.text())
            .unwrap_or_default();
        let old = if old.trim().is_empty() || old.trim() == "#" {
            ""
        } else {
            old.as_str()
        };
        let sep = match old {
            "" => "",
            o if o.ends_with("\n\n") => "",
            o if o.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        let first_new = format!("{old}{sep}").split('\n').count() - 1;
        if !self.set_text(cx, &format!("{old}{sep}{}", r.md)) {
            self.review = Some(r);
            return Flow::Redraw(Change::Content);
        }
        if let Some(o) = self.open.as_mut() {
            o.ink = None;
            o.ink_page = 0;
            if let Some(p) = o.path.clone() {
                let _ = self.store.save_ink(&p, None);
                // A note that was handwriting alone is named from what it says now.
                let name = p.rsplit('/').next().unwrap_or(&p);
                if old.is_empty() && name.starts_with(INK_NOTE) {
                    if let Ok(np) = self.store.rename(&p, &title_of(&r.md, INK_NOTE)) {
                        o.path = Some(np);
                    }
                }
            }
        }
        self.doc = None;
        self.show_note(cx);
        if let Some(d) = self.doc.as_mut() {
            d.go_to_line(first_new);
        }
        Flow::Redraw(Change::Screen)
    }

    fn open_note(&mut self, cx: &mut Ctx, path: &str, line: Option<usize>) {
        match self.store.read(path) {
            Ok(text) => {
                self.kb_open = false;
                let mut ed = self.new_editor(cx, &text);
                if let Some(l) = line {
                    let mut pos = 0;
                    for (i, ln) in text.split('\n').enumerate() {
                        if i + 1 == l {
                            break;
                        }
                        pos += ln.chars().count() + 1;
                    }
                    ed.set_cursor(pos, false);
                }
                ed.invalidate();
                self.open = Some(Open {
                    path: Some(path.to_string()),
                    editor: ed,
                    ink: None,
                    ink_page: 0,
                });
                self.doc = None;
                self.show_note(cx);
                if let (Some(d), Some(l)) = (self.doc.as_mut(), line) {
                    d.go_to_line(l.saturating_sub(1));
                }
            }
            Err(e) => self.status = Some(format!("Could not open: {e}")),
        }
    }

    fn run_search(&mut self) {
        let q = self.query.trim().to_string();
        self.hits.clear();
        if !q.is_empty() {
            for h in search::search(&self.store, &q, 3) {
                if h.matches.is_empty() {
                    self.hits.push(Hit {
                        path: h.path.clone(),
                        title: h.title.clone(),
                        line: 1,
                        snippet: String::new(),
                    });
                }
                for m in h.matches {
                    self.hits.push(Hit {
                        path: h.path.clone(),
                        title: h.title.clone(),
                        line: m.line,
                        snippet: m.snippet,
                    });
                }
            }
        }
        self.page = 0;
    }

    /// Apply a keyboard key to a scratch string; returns typed text and the control key.
    fn key_text(&mut self, k: KeyPress) -> (String, Option<KeyPress>) {
        let mut s = String::new();
        let out = self.kb.apply(k, &mut s);
        (s, out)
    }

    fn editor_changed(&mut self, cx: &Ctx) -> Flow {
        let rows = self.edit_rows(cx);
        let Some(ed) = self.ed() else {
            return Flow::Stay;
        };
        ed.set_viewport_rows(rows);
        if ed.take_dirty().is_empty() {
            Flow::Stay
        } else {
            Flow::Redraw(Change::Content)
        }
    }

    fn page_count(&self) -> usize {
        let (n, per) = match self.screen {
            Screen::Search => (
                self.hits.len(),
                if self.kb_shown() {
                    PER_PAGE_KB
                } else {
                    PER_PAGE
                },
            ),
            _ => (self.notes.len(), PER_PAGE),
        };
        page_range(n, per, 0).1
    }
}

impl RosieApp for Notes {
    type Msg = Msg;

    fn key(&mut self, key: Key, cx: &mut Ctx) -> Option<Msg> {
        match (key, self.screen) {
            (Key::PageForward, Screen::List | Screen::Search | Screen::View | Screen::Review) => {
                Some(Msg::Page(1))
            }
            (Key::PageBack, Screen::List | Screen::Search | Screen::View | Screen::Review) => {
                Some(Msg::Page(-1))
            }
            (Key::PageForward, Screen::Edit) => {
                if let Some(e) = self.ed() {
                    e.page(1, false);
                }
                let _ = cx;
                Some(Msg::Page(0))
            }
            (Key::PageBack, Screen::Edit) => {
                if let Some(e) = self.ed() {
                    e.page(-1, false);
                }
                Some(Msg::Page(0))
            }
            // Never lose text on Home or Power.
            (Key::Home | Key::Power, Screen::Edit | Screen::Menu | Screen::Confirm) => {
                self.save();
                None
            }
            (Key::Home | Key::Power, Screen::Ink | Screen::Review) => {
                self.save_ink();
                None
            }
            (Key::Back, Screen::Edit) => Some(Msg::Back),
            (Key::Back, Screen::List | Screen::View | Screen::Ink) => Some(Msg::Close),
            (Key::Back, Screen::Review) => Some(Msg::BackToInk),
            (Key::Back, _) => Some(Msg::Cancel),
            _ => None,
        }
    }

    fn typed(&mut self, key: TypedKey, cx: &mut Ctx) -> Option<Msg> {
        let (ctrl, shift) = (key.mods.ctrl, key.mods.shift);
        if key.down && matches!(self.screen, Screen::Edit) {
            // Ctrl+S saves, Ctrl+Z / Ctrl+Y undo and redo; Home/End/Delete/PageUp/PageDown/up/down edit.
            match (ctrl, key.code) {
                (true, 31) => return Some(Msg::Save),
                (true, 44) => return Some(if shift { Msg::Redo } else { Msg::Undo }),
                (true, 21) => return Some(Msg::Redo),
                (false, 103 | 108 | 102 | 107 | 111 | 104 | 109) if !key.mods.alt => {
                    return Some(Msg::HwEdit(key.code, shift))
                }
                _ => {}
            }
        }
        if matches!(self.screen, Screen::Edit | Screen::Search | Screen::Rename) {
            if let Some(k) = key.key_press() {
                return Some(Msg::Key(k));
            }
        }
        // Anything else navigates as on the default path (Esc goes back, page keys turn pages).
        if key.down {
            nav_key(key.code, key.mods).and_then(|k| self.key(k, cx))
        } else {
            None
        }
    }

    fn devices_changed(&mut self, keyboards: u8, _pointers: u8, _cx: &mut Ctx) -> Option<Msg> {
        Some(Msg::Keyboards(keyboards))
    }

    fn swipe(&mut self, dir: rosie_app::rosie_ui::gesture::Dir, _cx: &mut Ctx) -> Option<Msg> {
        use rosie_app::rosie_ui::gesture::Dir;
        match (dir, self.screen) {
            (Dir::Left, Screen::List | Screen::Search | Screen::View | Screen::Review) => {
                Some(Msg::Page(1))
            }
            (Dir::Right, Screen::List | Screen::Search | Screen::View | Screen::Review) => {
                Some(Msg::Page(-1))
            }
            _ => None,
        }
    }

    fn update(&mut self, msg: Msg, cx: &mut Ctx) -> Flow {
        if self.screen == Screen::Ink {
            // The handwriting screen reads its input itself (see `ink_screen`).
            return match self.ink_msg(msg, cx) {
                Some(flow) => flow,
                None => self.ink_loop(cx),
            };
        }
        self.update_plain(msg, cx)
    }

    fn view(&mut self, cx: &Ctx) -> El<Msg> {
        match self.screen {
            Screen::List => self.view_list(cx),
            Screen::Search => self.view_search(cx),
            Screen::View => self.view_note(cx),
            Screen::Ink => self.view_ink(cx),
            Screen::Review => self.view_review(cx),
            Screen::Edit => self.view_edit(cx),
            Screen::Menu => self.view_menu(cx),
            Screen::Rename => self.view_rename(cx),
            Screen::Confirm => self.view_confirm(cx),
        }
    }
}

impl Notes {
    /// Every screen's messages but the handwriting screen's own.
    fn update_plain(&mut self, msg: Msg, cx: &mut Ctx) -> Flow {
        let screen = Change::Screen;
        match msg {
            Msg::Close => match self.screen {
                Screen::List => return Flow::Exit(0),
                Screen::Edit => {
                    self.leave_editor(cx);
                    return Flow::Redraw(screen);
                }
                Screen::View => {
                    self.close_note();
                    return Flow::Redraw(screen);
                }
                _ => return self.update_plain(Msg::Cancel, cx),
            },
            Msg::Back => {
                self.leave_editor(cx);
                return Flow::Redraw(screen);
            }
            Msg::Open(p) => self.open_note(cx, &p, None),
            Msg::OpenAt(p, l) => self.open_note(cx, &p, Some(l)),
            Msg::New => {
                // A new note starts as a page to write on; nothing is kept until
                // something is written or typed.
                let ed = self.new_editor(cx, "");
                self.open = Some(Open {
                    path: None,
                    editor: ed,
                    ink: None,
                    ink_page: 0,
                });
                self.doc = None;
                return self.enter_ink(cx);
            }
            Msg::Write | Msg::BackToInk => {
                self.review = None;
                return self.enter_ink(cx);
            }
            Msg::Type => {
                let fresh = self
                    .open
                    .as_ref()
                    .is_some_and(|o| o.path.is_none() && o.editor.text().is_empty());
                self.kb_open = fresh;
                if fresh {
                    let mut ed = self.new_editor(cx, "# ");
                    ed.move_doc_end(false);
                    // an untouched new note is not "modified": nothing is written until typed
                    ed.mark_saved();
                    if let Some(o) = self.open.as_mut() {
                        o.editor = ed;
                    }
                }
                let rows = self.edit_rows(cx);
                if let Some(e) = self.ed() {
                    e.set_viewport_rows(rows);
                    e.invalidate();
                }
                self.screen = Screen::Edit;
            }
            Msg::ToggleTask(line) => {
                let text = self
                    .open
                    .as_ref()
                    .map(|o| o.editor.text())
                    .unwrap_or_default();
                if let Some(t) = mdview::toggle_task(&text, line) {
                    self.set_text(cx, &t);
                    self.show_note(cx);
                }
                return Flow::Redraw(Change::Content);
            }
            Msg::Convert => return self.convert(cx),
            Msg::FixSpelling => {
                if let Some(e) = self.ed() {
                    let (fixed, changes) = crate::spell::correct_text(&e.text());
                    self.status = Some(match changes.as_slice() {
                        [] => "No spelling to put right.".into(),
                        [(was, now)] => format!("{was} is now {now}. Undo is in the editor."),
                        many => format!(
                            "{} words put right, {} to {} among them. Undo is in the editor.",
                            many.len(),
                            many[0].0,
                            many[0].1
                        ),
                    });
                    if !changes.is_empty() {
                        // One step for the editor's undo.
                        let e = self.ed().unwrap();
                        e.select_all();
                        e.insert_str(&fixed);
                        e.move_doc_start(false);
                        self.save();
                    }
                }
                self.back_from_menu(cx);
            }
            Msg::Accept => return self.accept(cx),
            Msg::InkTool(_) | Msg::InkUndo | Msg::InkRedo | Msg::InkPage(_) | Msg::InkResume => {
                return Flow::Stay
            }
            Msg::SortBy(i) => {
                self.sort = if i == 1 { Sort::Title } else { Sort::Modified };
                self.save_sort();
                self.reload();
                self.page = 0;
                return Flow::Redraw(Change::Content);
            }
            Msg::Search => {
                self.screen = Screen::Search;
                self.query.clear();
                self.query_cur = 0;
                self.hits.clear();
                self.kb = KeyboardState::default();
                self.kb_open = true;
                self.page = 0;
            }
            Msg::Page(d) => {
                if self.screen == Screen::Edit {
                    return self.editor_changed(cx);
                }
                let doc = match self.screen {
                    Screen::View => self.doc.as_mut(),
                    Screen::Review => self.review.as_mut().map(|r| &mut r.doc),
                    _ => None,
                };
                if let Some(doc) = doc {
                    let was = doc.page;
                    doc.turn(d);
                    return if doc.page == was {
                        Flow::Stay
                    } else {
                        Flow::Redraw(Change::Book)
                    };
                }
                let pages = self.page_count();
                self.page = (self.page as isize + d).clamp(0, pages as isize - 1) as usize;
                return Flow::Redraw(Change::Content);
            }
            Msg::ShowKeyboard => {
                self.kb_open = true;
                if self.screen == Screen::Edit {
                    let rows = self.edit_rows(cx);
                    if let Some(e) = self.ed() {
                        e.set_viewport_rows(rows);
                        e.invalidate();
                    }
                }
                return Flow::Redraw(Change::Content);
            }
            Msg::Key(k) => return self.on_key(k, cx),
            Msg::FieldTap(i) => {
                self.kb_open = true;
                match self.screen {
                    Screen::Rename => self.rename_cur = i,
                    _ => self.query_cur = i,
                }
            }
            Msg::Tap(row, x) => {
                let opened = !self.kb_open;
                if opened {
                    self.kb_open = true;
                }
                let rows = self.edit_rows(cx);
                if let Some(e) = self.ed() {
                    if opened {
                        e.set_viewport_rows(rows);
                        e.invalidate();
                    }
                    e.tap(row, (x - PAD) as f32, false);
                }
                return self.editor_changed(cx);
            }
            Msg::Undo | Msg::Redo | Msg::Left | Msg::Right | Msg::Up | Msg::Down => {
                if let Some(e) = self.ed() {
                    match msg {
                        Msg::Undo => {
                            e.undo();
                        }
                        Msg::Redo => {
                            e.redo();
                        }
                        Msg::Left => e.move_left(false),
                        Msg::Right => e.move_right(false),
                        Msg::Up => e.move_up(false),
                        _ => e.move_down(false),
                    }
                }
                return self.editor_changed(cx);
            }
            Msg::HwEdit(code, shift) => {
                if let Some(e) = self.ed() {
                    match code {
                        103 => e.move_up(shift),
                        108 => e.move_down(shift),
                        102 => e.move_home(shift),
                        107 => e.move_end(shift),
                        111 => e.delete_forward(),
                        104 => e.page(-1, shift),
                        _ => e.page(1, shift),
                    }
                }
                self.status = None;
                return self.editor_changed(cx);
            }
            Msg::Keyboards(n) => {
                if (n > 0) == self.hw {
                    return Flow::Stay;
                }
                self.hw = n > 0;
                let rows = self.edit_rows(cx);
                if let Some(e) = self.ed() {
                    e.set_viewport_rows(rows);
                    e.invalidate();
                }
                return Flow::Redraw(Change::Screen);
            }
            Msg::Menu => {
                self.menu_back = self.screen;
                self.screen = Screen::Menu;
            }
            Msg::Save => {
                if self.save() {
                    self.status = Some("Saved.".into());
                }
                self.back_from_menu(cx);
            }
            Msg::AskRename => {
                if !self.save() {
                    self.back_from_menu(cx);
                    return Flow::Redraw(screen);
                }
                let Some(p) = self.open.as_ref().and_then(|o| o.path.clone()) else {
                    self.status =
                        Some("Type something first; the note is named from its first line.".into());
                    self.back_from_menu(cx);
                    return Flow::Redraw(screen);
                };
                let name = p.rsplit('/').next().unwrap_or(&p);
                self.rename_text = name
                    .rsplit_once('.')
                    .map(|(s, _)| s)
                    .unwrap_or(name)
                    .to_string();
                self.rename_cur = self.rename_text.chars().count();
                self.kb = KeyboardState::default();
                self.screen = Screen::Rename;
            }
            Msg::AskDelete => self.screen = Screen::Confirm,
            Msg::DoDelete => {
                if let Some(p) = self.open.as_ref().and_then(|o| o.path.clone()) {
                    if let Err(e) = self.store.delete(&p) {
                        self.status = Some(format!("Could not delete: {e}"));
                    }
                }
                self.close_note();
                self.page = 0;
            }
            Msg::Cancel => {
                match self.screen {
                    Screen::Menu | Screen::Rename | Screen::Confirm => self.back_from_menu(cx),
                    _ => {
                        self.screen = Screen::List;
                        self.reload();
                    }
                }
                self.page = 0;
            }
        }
        Flow::Redraw(screen)
    }

    /// Back to the screen the menu was opened from.
    fn back_from_menu(&mut self, cx: &mut Ctx) {
        if self.menu_back == Screen::Edit {
            self.screen = Screen::Edit;
            if let Some(e) = self.ed() {
                e.invalidate();
            }
        } else {
            self.show_note(cx);
        }
    }

    fn on_key(&mut self, k: KeyPress, cx: &mut Ctx) -> Flow {
        match self.screen {
            Screen::Search => return self.field_key(k, true, cx),
            Screen::Rename => return self.field_key(k, false, cx),
            _ => {}
        }
        let (typed, ctl) = self.key_text(k);
        match self.screen {
            Screen::Edit => {
                match (k, ctl) {
                    (_, Some(KeyPress::Hide)) => {
                        self.kb_open = false;
                        let rows = self.edit_rows(cx);
                        if let Some(e) = self.ed() {
                            e.set_viewport_rows(rows);
                            e.invalidate();
                        }
                        return Flow::Redraw(Change::Content);
                    }
                    (_, Some(KeyPress::Enter)) => {
                        if let Some(e) = self.ed() {
                            e.newline()
                        }
                    }
                    (KeyPress::Backspace, _) => {
                        if let Some(e) = self.ed() {
                            e.backspace()
                        }
                    }
                    (KeyPress::Left, _) => {
                        if let Some(e) = self.ed() {
                            e.move_left(false)
                        }
                    }
                    (KeyPress::Right, _) => {
                        if let Some(e) = self.ed() {
                            e.move_right(false)
                        }
                    }
                    (KeyPress::Shift | KeyPress::Symbols | KeyPress::Letters, _) => {
                        return Flow::Redraw(Change::Content)
                    }
                    _ => {
                        if let Some(e) = self.ed() {
                            e.insert_str(&typed)
                        }
                    }
                }
                self.status = None;
                self.editor_changed(cx)
            }
            _ => Flow::Stay,
        }
    }

    /// Key into the search query or the rename field, edited at its cursor.
    fn field_key(&mut self, k: KeyPress, search: bool, cx: &mut Ctx) -> Flow {
        let (mut text, mut cur) = if search {
            (std::mem::take(&mut self.query), self.query_cur)
        } else {
            (std::mem::take(&mut self.rename_text), self.rename_cur)
        };
        let before = text.clone();
        let ctl = self.kb.apply_at(k, &mut text, &mut cur);
        if search {
            self.query = text;
            self.query_cur = cur;
        } else {
            self.rename_text = text;
            self.rename_cur = cur;
        }
        match ctl {
            Some(KeyPress::Enter) if !search => return self.finish_rename(cx),
            Some(_) => self.kb_open = false,
            None if search && self.query != before => self.run_search(),
            None => {}
        }
        Flow::Redraw(Change::Content)
    }

    fn finish_rename(&mut self, cx: &mut Ctx) -> Flow {
        let name = self.rename_text.trim().to_string();
        if name.is_empty() {
            return Flow::Redraw(Change::Content);
        }
        if let Some(o) = self.open.as_mut() {
            if let Some(p) = o.path.clone() {
                match self.store.rename(&p, &name) {
                    Ok(np) => o.path = Some(np),
                    Err(e) => self.status = Some(format!("Could not rename: {e}")),
                }
            }
        }
        self.back_from_menu(cx);
        Flow::Redraw(Change::Screen)
    }

    fn view_list(&mut self, cx: &Ctx) -> El<Msg> {
        let (range, pages) = page_range(self.notes.len(), PER_PAGE, self.page);
        self.page = self.page.min(pages - 1);
        let sel = if self.sort == Sort::Title { 1 } else { 0 };
        let top = row(vec![])
            .flex(
                1,
                segmented(vec!["Recent".into(), "A-Z".into()], sel, Msg::SortBy).el(),
            )
            .push(icon_button(Icon::Search, Msg::Search).el())
            .push(icon_button(Icon::Plus, Msg::New).el())
            .gap(S)
            .cross(Cross::Center)
            .padding((S, MARGIN - S, S, MARGIN));
        let mut body = column(vec![top.el()]);
        if self.notes.is_empty() {
            let msg = self
                .status
                .clone()
                .unwrap_or_else(|| "No notes yet. Tap + to write one.".into());
            body = body.flex(1, center(label(msg, BODY.color(INK_2)).el()).el());
        } else {
            let (items, n) = (&self.notes[range.clone()], range.len());
            let mut list = column(vec![]);
            for (i, note) in items.iter().enumerate() {
                let folder = note.path.rsplit_once('/').map(|(f, _)| format!("{f}  "));
                let ink = if self.store.has_ink(&note.path) {
                    "  \u{b7}  handwriting"
                } else {
                    ""
                };
                let sub = format!(
                    "{}{}{ink}",
                    folder.unwrap_or_default(),
                    date_text(note.modified)
                );
                let mut r = list_row(&note.title)
                    .subtitle(sub)
                    .trailing(Trailing::Chevron)
                    .on_tap(Msg::Open(note.path.clone()));
                if i + 1 == n {
                    r = r.no_divider();
                }
                list = list.push(r.el());
            }
            body = body.flex(1, list.el());
        }
        if pages > 1 {
            body = body.push(pager_row(self.page, pages));
        }
        app_frame(cx, "Notes", Msg::Close, body.el())
    }

    fn view_search(&mut self, cx: &Ctx) -> El<Msg> {
        let per = if self.kb_shown() {
            PER_PAGE_KB
        } else {
            PER_PAGE
        };
        let (range, pages) = page_range(self.hits.len(), per, self.page);
        self.page = self.page.min(pages - 1);
        let field = text_field(&self.query, "Search notes")
            .focused(self.kb_open)
            .cursor(self.query_cur)
            .on_tap_at(Msg::FieldTap);
        let top = row(vec![])
            .flex(1, field.el())
            .gap(S)
            .padding((S, MARGIN, S, MARGIN));
        let q = self.query.trim().to_string();
        let content: El<Msg> = if q.is_empty() {
            center(label("Type to search all notes.", BODY.color(INK_2)).el()).el()
        } else if self.hits.is_empty() {
            center(
                label(
                    format!("Nothing matches \u{201c}{q}\u{201d}."),
                    BODY.color(INK_2),
                )
                .el(),
            )
            .el()
        } else {
            let n = range.len();
            let mut list = column(vec![]);
            for (i, h) in self.hits[range].iter().enumerate() {
                let sub = if h.snippet.is_empty() {
                    "title match".to_string()
                } else {
                    format!("line {}: {}", h.line, h.snippet)
                };
                let mut r = list_row(&h.title)
                    .subtitle(sub)
                    .on_tap(Msg::OpenAt(h.path.clone(), h.line));
                if i + 1 == n {
                    r = r.no_divider();
                }
                list = list.push(r.el());
            }
            list.el()
        };
        let mut body = column(vec![top.el()]).flex(1, content);
        if pages > 1 {
            body = body.push(pager_row(self.page, pages));
        }
        if self.kb_shown() {
            body = body.push(keyboard(self.kb, Msg::Key).cursor_keys(true).el());
        }
        app_frame(cx, "Search", Msg::Close, body.el())
    }

    /// The note as it is read: this is what opening a note shows.
    fn view_note(&mut self, cx: &Ctx) -> El<Msg> {
        let title = self
            .open
            .as_ref()
            .map(|o| o.title("Note"))
            .unwrap_or_default();
        let tools = row(vec![])
            .flex(
                3,
                primary("Write", Msg::Write).icon(Icon::Hero("pencil")).el(),
            )
            .flex(3, secondary("Type", Msg::Type).el())
            .flex(2, secondary("More", Msg::Menu).el())
            .gap(S)
            .padding((4, MARGIN, 4, MARGIN));
        let mut body = column(vec![]).fixed(72, tools.el());
        if self.has_ink {
            body = body.fixed(
                72,
                list_row("Handwriting not yet turned into text")
                    .subtitle("Tap to go on writing, or to convert it")
                    .trailing(Trailing::Chevron)
                    .on_tap(Msg::Write)
                    .el(),
            );
        }
        match &self.doc {
            Some(d) if !d.is_empty() => {
                body = body.flex(1, d.widget());
                if d.pages.len() > 1 {
                    body = body.push(pager_row(d.page, d.pages.len()));
                }
            }
            _ => {
                let msg = if self.has_ink {
                    "No text yet."
                } else {
                    "Nothing here yet. Write by hand, or type."
                };
                body = body.flex(1, center(label(msg, BODY.color(INK_2)).el()).el());
            }
        }
        if let Some(s) = &self.status {
            body = body.fixed(
                32,
                row(vec![])
                    .padding((0, MARGIN, 0, MARGIN))
                    .flex(1, label(s.clone(), CAPTION).lines(1).el())
                    .el(),
            );
        }
        app_frame(cx, &title, Msg::Close, body.el())
    }

    /// What was read from the handwriting, to be looked over before it goes into the note.
    fn view_review(&mut self, cx: &Ctx) -> El<Msg> {
        let mut body = column(vec![]);
        let mut buttons =
            row(vec![]).flex(1, secondary("Back to handwriting", Msg::BackToInk).el());
        match &self.review {
            Some(r) if !r.doc.is_empty() => {
                body = body.flex(1, r.doc.widget());
                if r.doc.pages.len() > 1 {
                    body = body.push(pager_row(r.doc.page, r.doc.pages.len()));
                }
                buttons = buttons.flex(1, primary("Add to note", Msg::Accept).el());
            }
            _ => {
                let msg = "Nothing could be read from this page.";
                body = body.flex(1, center(label(msg, BODY.color(INK_2)).el()).el());
            }
        }
        body = body.fixed(88, buttons.gap(S).padding((12, MARGIN, 12, MARGIN)).el());
        app_frame(cx, "Your handwriting as text", Msg::BackToInk, body.el())
    }

    fn view_edit(&mut self, cx: &Ctx) -> El<Msg> {
        let (title, rows) = match self.open.as_mut() {
            Some(o) => (o.title("New note"), o.editor.view()),
            None => (String::new(), vec![]),
        };
        let btn = |l: &str, m: Msg| secondary(l, m).el();
        let tools = row(vec![])
            .flex(2, btn("Undo", Msg::Undo))
            .flex(2, btn("Redo", Msg::Redo))
            .flex(1, btn("\u{2191}", Msg::Up))
            .flex(1, btn("\u{2193}", Msg::Down))
            .flex(3, btn("More", Msg::Menu))
            .gap(S)
            .padding((4, MARGIN, 4, MARGIN));
        let view = EditorView {
            rows,
            row_h: Self::row_h(),
            r: Rect::new(0, 0, 0, 0),
        };
        let mut body = column(vec![]).fixed(72, tools.el()).flex(1, view.el());
        if let Some(s) = &self.status {
            body = body.fixed(
                32,
                row(vec![])
                    .padding((0, MARGIN, 0, MARGIN))
                    .flex(1, label(s.clone(), CAPTION).lines(1).el())
                    .el(),
            );
        }
        if self.kb_shown() {
            body = body.push(
                keyboard(self.kb, Msg::Key)
                    .enter_label("Enter")
                    .cursor_keys(true)
                    .el(),
            );
        }
        app_frame(cx, &title, Msg::Close, body.el())
    }

    fn view_menu(&mut self, cx: &Ctx) -> El<Msg> {
        let named = self.open.as_ref().is_some_and(|o| o.path.is_some());
        let body = column(vec![
            list_row("Save")
                .subtitle("Write the note to storage")
                .on_tap(Msg::Save)
                .el(),
            list_row("Check spelling")
                .subtitle("Put right the words that are plainly misspelt")
                .on_tap(Msg::FixSpelling)
                .el(),
            list_row("Rename")
                .subtitle("Change the file name")
                .on_tap(Msg::AskRename)
                .el(),
            list_row("Delete")
                .subtitle(if named {
                    "Remove the note"
                } else {
                    "Discard this unsaved note"
                })
                .on_tap(Msg::AskDelete)
                .no_divider()
                .el(),
        ]);
        let col = column(vec![body.el()]).spacer().push(
            row(vec![])
                .flex(1, quiet("Back to note", Msg::Cancel).el())
                .padding((0, MARGIN, M, MARGIN))
                .el(),
        );
        app_frame(cx, "Note", Msg::Cancel, col.el())
    }

    fn view_rename(&mut self, cx: &Ctx) -> El<Msg> {
        let field = text_field(&self.rename_text, "File name")
            .focused(self.kb_open)
            .cursor(self.rename_cur)
            .on_tap_at(Msg::FieldTap);
        let mut body = column(vec![])
            .push(
                row(vec![])
                    .flex(1, field.el())
                    .padding((M, MARGIN, S, MARGIN))
                    .el(),
            )
            .push(
                row(vec![])
                    .flex(
                        1,
                        label(
                            format!(
                                "Saved as \u{201c}{}\u{201d}",
                                safe_filename(&self.rename_text)
                            ),
                            CAPTION,
                        )
                        .lines(1)
                        .el(),
                    )
                    .padding((0, MARGIN, 0, MARGIN))
                    .el(),
            )
            .spacer();
        if self.kb_shown() {
            body = body.push(
                keyboard(self.kb, Msg::Key)
                    .enter_label("Rename")
                    .cursor_keys(true)
                    .el(),
            );
        }
        app_frame(cx, "Rename note", Msg::Cancel, body.el())
    }

    fn view_confirm(&mut self, cx: &Ctx) -> El<Msg> {
        let title = self
            .open
            .as_ref()
            .map(|o| o.title("this note"))
            .unwrap_or_default();
        let body = column(vec![
            label(format!("Delete \u{201c}{title}\u{201d}?"), HEADLINE)
                .lines(3)
                .el(),
            label("This cannot be undone.", BODY.color(INK_2)).el(),
            primary("Delete", Msg::DoDelete).el(),
            secondary("Keep it", Msg::Cancel).el(),
        ])
        .gap(XL)
        .padding(Insets::xy(MARGIN, XXL));
        app_frame(cx, "Delete note", Msg::Cancel, body.el())
    }
}

/// "Reading your handwriting", with how far it has got. Shown from inside `update`,
/// while the reading runs.
fn show_reading(cx: &mut Ctx, done: usize, of: usize) {
    let (w, h) = cx.size();
    let mut tree: El<Msg> = column(vec![
        label("Reading your handwriting", HEADLINE).center().el(),
        progress(done as f32 / of.max(1) as f32).el(),
        label("Nothing leaves this device.", BODY.color(INK_2))
            .center()
            .el(),
    ])
    .gap(XL)
    .padding(Insets::xy(MARGIN * 2, h as i32 / 3))
    .el();
    let mut c = Canvas::new(w, h);
    render(&mut tree, cx.text_mut(), &mut c);
    let _ = cx.draw_raw_as(Change::Content, |dst| dst.pixels.copy_from_slice(&c.pixels));
}

fn pager_row(page: usize, pages: usize) -> El<Msg> {
    row(vec![])
        .flex(1, pager(page, pages, Msg::Page(-1), Msg::Page(1)).el())
        .padding((S, MARGIN, S, MARGIN))
        .el()
}

// ---------------------------------------------------------------- editor widget

/// Draws the visible editor rows: Markdown styling, selection, cursor. A tap yields
/// `Msg::Tap(row, x)`.
struct EditorView {
    rows: Vec<Row>,
    row_h: i32,
    r: Rect,
}

fn style_for(kind: LineKind) -> TextStyle {
    match kind {
        LineKind::Heading(_) => TextStyle::new(Family::Serif, 12.0, 700, 1.4),
        LineKind::Quote => EDIT_STYLE.color(INK_2),
        _ => EDIT_STYLE,
    }
}

impl Widget<Msg> for EditorView {
    fn measure(&mut self, _: &mut WCtx, max_w: u32, max_h: u32) -> (u32, u32) {
        (max_w, max_h)
    }
    fn layout(&mut self, _: &mut WCtx, r: Rect) {
        self.r = r;
    }
    fn draw(&self, cx: &mut WCtx, c: &mut Canvas) {
        let r = self.r;
        for (i, row) in self.rows.iter().enumerate() {
            let y = r.y + i as i32 * self.row_h;
            if y + self.row_h > r.bottom() {
                break;
            }
            let st = style_for(row.kind);
            let x0 = r.x + PAD;
            let w = r.w.saturating_sub(2 * PAD as u32);
            match row.kind {
                LineKind::CodeBlock | LineKind::CodeFence => {
                    c.fill_rect(Rect::new(r.x + 8, y, r.w - 16, self.row_h as u32), FILL)
                }
                LineKind::Quote => c.fill_rect(Rect::new(r.x + 8, y, 4, self.row_h as u32), INK_2),
                LineKind::Heading(1) | LineKind::Heading(2) if row.first => c.fill_rect(
                    Rect::new(
                        x0,
                        y + self.row_h - 2,
                        w,
                        if matches!(row.kind, LineKind::Heading(1)) {
                            2
                        } else {
                            1
                        },
                    ),
                    LINE,
                ),
                _ => {}
            }
            let xs = |cx: &mut WCtx, n: usize| -> i32 {
                let pre: String = row.text.chars().take(n).collect();
                if pre.is_empty() {
                    0
                } else {
                    cx.text.width(&pre, &st) as i32
                }
            };
            if let Some((a, b)) = row.selection {
                let (xa, xb) = (xs(cx, a), xs(cx, b).max(xs(cx, a) + 6));
                c.fill_rect(
                    Rect::new(x0 + xa, y, (xb - xa) as u32, self.row_h as u32),
                    LINE,
                );
            }
            if !row.text.is_empty() {
                cx.text.draw(
                    c,
                    &row.text,
                    &st,
                    Rect::new(x0, y, w, self.row_h as u32 + 8),
                    TextAlign::Left,
                    Some(1),
                );
            }
            if let Some(col) = row.cursor_col {
                let x = x0 + xs(cx, col);
                c.fill_rect(Rect::new(x, y + 2, 2, self.row_h as u32 - 4), INK);
            }
        }
    }
    fn rect(&self) -> Rect {
        self.r
    }
    fn tap(&self, x: i32, y: i32) -> Option<(Msg, Rect)> {
        if !self.r.contains(x, y) {
            return None;
        }
        let row = ((y - self.r.y) / self.row_h) as usize;
        Some((Msg::Tap(row, x), Rect::new(x - 1, y - 1, 2, 2)))
    }
}
