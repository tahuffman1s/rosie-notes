//! The handwriting screen: a ruled page drawn on with a finger or a stylus.
//!
//! The SDK's loop delivers taps, long presses and swipes, not the path of a finger, so
//! while this screen is shown the app reads the input itself ([`Notes::ink_loop`]): a
//! touch on the page is a stroke, drawn with Tusche in the panel's quickest mode as it is
//! made; a touch on a control is a tap on the widget tree, as in the SDK's loop. A message
//! that leaves the screen ends the loop and goes back to the SDK's.

use super::{Msg, Notes, Screen};
use crate::ink::{Ink, Stroke};
use rosie_app::rosie_platform::{
    nav_key, retry_busy, Event, Key, TouchPhase, SUSPEND_RETRIES, SUSPEND_RETRY_GAP,
};
use rosie_app::rosie_ui::canvas::Canvas;
use rosie_app::rosie_ui::icons::Icon;
use rosie_app::rosie_ui::refresh::Change;
use rosie_app::rosie_ui::theme::*;
use rosie_app::rosie_ui::widget::Ctx as WCtx;
use rosie_app::rosie_ui::widget::*;
use rosie_app::rosie_ui::Rect;
use rosie_app::{Ctx, Flow};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tusche::present::{Flush, Options, Presenter, Rest};
use tusche::{Pace, Profile};

/// The page starts under the status bar, the header and the tools.
pub const INK_TOP: i32 = STATUS_H as i32 + 72 + 72;
/// Between two ruled lines: 14 mm, a finger's handwriting.
pub const PITCH: u32 = 84;
/// The pen, in dots.
const PEN: u32 = 3;
/// How near the eraser must come to a stroke.
const ERASER: i32 = 14;
/// The side of the tiles the panel is given: 33 of them across the reader's 825 dots.
const TILE: u32 = 25;
/// A touch on a control that moves further than this is not a tap.
const SLOP: i32 = 24;
/// The panel is kept ready to draw for this long after the last touch.
const AWAKE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pen,
    Eraser,
}

/// The writing area on a screen of this size.
pub fn area(size: (u32, u32)) -> Rect {
    Rect::new(0, INK_TOP, size.0, size.1.saturating_sub(INK_TOP as u32))
}

/// The tiles that hold the page `a`. They end where the page ends below and begin a little
/// above it, under the tools, so that every line of the page is in one.
fn tiled(a: Rect) -> tusche::Rect {
    let h = a.h.div_ceil(TILE) * TILE;
    tusche::Rect::new(a.x, a.bottom() - h as i32, a.w, h)
}

/// An empty page for a screen of this size.
pub fn new_ink(size: (u32, u32)) -> Ink {
    let a = area(size);
    Ink::new(a.w, a.h, PITCH)
}

/// Draw the page: paper, ruled lines, strokes. On Tusche's canvas, so that what is drawn
/// here is dot for dot what was drawn while writing.
fn paint_page(c: &mut tusche::Canvas, a: tusche::Rect, strokes: &[Stroke]) {
    let before = c.clip();
    c.set_clip(a.intersect(&before));
    c.rect(a, tusche::Ink::White);
    let mut y = a.y + PITCH as i32;
    while y < a.bottom() {
        c.rect(tusche::Rect::new(a.x, y, a.w, 1), tusche::Ink::Grey(LINE));
        y += PITCH as i32;
    }
    for s in strokes {
        paint_stroke(c, (a.x, a.y), s);
    }
    c.set_clip(before);
}

fn paint_stroke(c: &mut tusche::Canvas, origin: (i32, i32), s: &Stroke) {
    let at = |p: (i16, i16)| (origin.0 + p.0 as i32, origin.1 + p.1 as i32);
    match s.pts.as_slice() {
        [] => {}
        [p] => paint_dot(c, at(*p)),
        pts => pts
            .windows(2)
            .for_each(|w| c.line(at(w[0]), at(w[1]), PEN, tusche::Ink::Black)),
    }
}

/// A touch that did not move: a full stop, the dot of an i.
fn paint_dot(c: &mut tusche::Canvas, p: (i32, i32)) {
    c.disc(p.0, p.1, PEN as i32 - 1, tusche::Ink::Black);
}

/// The page as a widget, for the tree the screen is drawn from.
struct PageView {
    strokes: Rc<Vec<Stroke>>,
    /// Say how to write (on a first page with nothing on it yet).
    hint: bool,
    r: Rect,
}

impl Widget<Msg> for PageView {
    fn measure(&mut self, _: &mut WCtx, max_w: u32, max_h: u32) -> (u32, u32) {
        (max_w, max_h)
    }
    fn layout(&mut self, _: &mut WCtx, r: Rect) {
        self.r = r;
    }
    fn draw(&self, cx: &mut WCtx, c: &mut Canvas) {
        let a = tusche::Rect::new(self.r.x, self.r.y, self.r.w, self.r.h);
        tusche_rosie::on(c, |t| paint_page(t, a, &self.strokes));
        if self.hint {
            // An empty first page says how to write; the first stroke takes it away.
            let lines = [
                "Write on the lines, letter by letter.",
                "#  a heading          -  a list item          1.  a numbered one",
                "a box: a task          an empty row: a new paragraph",
                "underlined: bold          crossed out: struck through",
            ];
            let mut y = self.r.y + 7 * PITCH as i32 + 14;
            for l in lines {
                let r = Rect::new(self.r.x, y, self.r.w, PITCH);
                cx.text
                    .draw(c, l, &BODY.color(INK_3), r, TextAlign::Center, Some(1));
                y += PITCH as i32;
            }
        }
    }
    fn rect(&self) -> Rect {
        self.r
    }
    fn tap(&self, x: i32, y: i32) -> Option<(Msg, Rect)> {
        // Reached only when the SDK's loop has the input: go back to reading it here.
        self.r
            .contains(x, y)
            .then(|| (Msg::InkResume, Rect::new(x, y, 0, 0)))
    }
}

/// What the loop ends with.
enum End {
    /// A control was tapped or a key pressed.
    Msg(Msg),
    Home,
    Power,
    /// The simulator's script is used up.
    Script,
}

impl Notes {
    pub(super) fn view_ink(&mut self, cx: &Ctx) -> El<Msg> {
        let (title, strokes, page, pages, undo, redo) = match self.open.as_ref() {
            Some(o) => {
                let ink = o.ink.as_ref();
                (
                    self.status.clone().unwrap_or_else(|| o.title("New note")),
                    ink.map(|i| i.page(o.ink_page).strokes.clone())
                        .unwrap_or_default(),
                    o.ink_page,
                    ink.map_or(1, |i| i.pages.len()).max(o.ink_page + 1),
                    ink.is_some_and(Ink::can_undo),
                    ink.is_some_and(Ink::can_redo),
                )
            }
            None => (String::new(), Vec::new(), 0, 1, false, false),
        };
        let header = row(vec![icon_button(Icon::Close, Msg::Close).el()])
            .flex(1, label(title, TITLE).lines(1).el())
            .push(secondary("Type", Msg::Type).el())
            .push(primary("Convert", Msg::Convert).el())
            .gap(S)
            .padding(Insets::new(4, MARGIN, 4, MARGIN - S))
            .cross(Cross::Center);
        let sel = if self.tool == Tool::Eraser { 1 } else { 0 };
        let grey = |on: bool| if on { INK } else { INK_3 };
        let tools = row(vec![])
            .flex(
                1,
                segmented(vec!["Pen".into(), "Eraser".into()], sel, Msg::InkTool).el(),
            )
            .push(
                icon_button(Icon::Hero("arrow-uturn-left"), Msg::InkUndo)
                    .enabled(undo)
                    .grey(grey(undo))
                    .el(),
            )
            .push(
                icon_button(Icon::Hero("arrow-uturn-right"), Msg::InkRedo)
                    .enabled(redo)
                    .grey(grey(redo))
                    .el(),
            )
            .push(
                icon_button(Icon::Hero("chevron-left"), Msg::InkPage(-1))
                    .enabled(page > 0)
                    .grey(grey(page > 0))
                    .el(),
            )
            .push(
                sized(
                    Some(64),
                    None,
                    label(format!("{}/{}", page + 1, pages), LABEL)
                        .center()
                        .el(),
                )
                .el(),
            )
            .push(icon_button(Icon::Hero("chevron-right"), Msg::InkPage(1)).el())
            .gap(S)
            .cross(Cross::Center)
            .padding((4, MARGIN - S, 4, MARGIN));
        let page_view = PageView {
            hint: strokes.is_empty() && page == 0 && pages == 1 && !undo && !redo,
            strokes: Rc::new(strokes),
            r: Rect::new(0, 0, 0, 0),
        };
        column(vec![])
            .fixed(STATUS_H, rosie_app::ui::app_status_bar(cx).el())
            .fixed(72, header.el())
            .fixed(72, tools.el())
            .flex(1, page_view.el())
            .el()
    }

    /// Start writing in the open note: its handwriting is read, or a first page made.
    pub(super) fn enter_ink(&mut self, cx: &mut Ctx) -> Flow {
        let size = cx.size();
        let Some(o) = self.open.as_mut() else {
            return Flow::Stay;
        };
        if o.ink.is_none() {
            let saved = o.path.as_ref().and_then(|p| self.store.read_ink(p));
            let mut ink = saved
                .as_deref()
                .and_then(Ink::from_text)
                .unwrap_or_else(|| new_ink(size));
            ink.mark_saved();
            // Go on where the writing ends.
            o.ink_page = ink.pages.iter().rposition(|p| !p.is_empty()).unwrap_or(0);
            o.ink = Some(ink);
        }
        self.tool = Tool::Pen;
        self.screen = Screen::Ink;
        self.status = None;
        self.ink_loop(cx)
    }

    /// Write the handwriting beside its note. A new note with handwriting and no text yet
    /// gets a file to keep it by.
    pub(super) fn save_ink(&mut self) -> bool {
        let Some(o) = self.open.as_mut() else {
            return true;
        };
        let Some(ink) = o.ink.as_mut() else {
            return true;
        };
        if !ink.is_changed() {
            return true;
        }
        ink.trim();
        o.ink_page = o.ink_page.min(ink.pages.len() - 1);
        if o.path.is_none() {
            if ink.is_empty() {
                return true;
            }
            match self
                .store
                .create(super::INK_NOTE, "md", None, &o.editor.text())
            {
                Ok(p) => {
                    o.path = Some(p);
                    o.editor.mark_saved();
                }
                Err(e) => {
                    self.status = Some(format!("Could not save: {e}"));
                    return false;
                }
            }
        }
        let path = o.path.clone().unwrap_or_default();
        let text = (!ink.is_empty()).then(|| ink.to_text());
        match self.store.save_ink(&path, text.as_deref()) {
            Ok(()) => {
                ink.mark_saved();
                true
            }
            Err(e) => {
                self.status = Some(format!("Could not save: {e}"));
                false
            }
        }
    }

    /// A message on the handwriting screen. `None`: it was dealt with and the screen
    /// stays; otherwise the screen was left (or the app is), and this is what to do next.
    pub(super) fn ink_msg(&mut self, msg: Msg, cx: &mut Ctx) -> Option<Flow> {
        let Some(o) = self.open.as_mut() else {
            self.screen = Screen::List;
            return Some(Flow::Redraw(Change::Screen));
        };
        let ink = o.ink.get_or_insert_with(|| new_ink(cx.size()));
        match msg {
            Msg::InkResume => {}
            Msg::Convert if ink.is_empty() => self.status = Some("Nothing is written yet.".into()),
            Msg::InkTool(i) => self.tool = if i == 1 { Tool::Eraser } else { Tool::Pen },
            Msg::InkUndo => {
                if let Some(p) = ink.undo() {
                    o.ink_page = p;
                }
            }
            Msg::InkRedo => {
                if let Some(p) = ink.redo() {
                    o.ink_page = p;
                }
            }
            Msg::InkPage(d) => {
                // A page after the last is there to be written on; left empty it is not kept.
                let last = ink.pages.len() - 1;
                let most = if ink.pages[last].is_empty() {
                    last
                } else {
                    last + 1
                };
                o.ink_page = (o.ink_page as isize + d).clamp(0, most as isize) as usize;
                ink.ensure_page(o.ink_page);
            }
            other => return Some(self.leave_ink(other, cx)),
        }
        None
    }

    /// Leave the handwriting screen with a message that belongs to another one.
    fn leave_ink(&mut self, msg: Msg, cx: &mut Ctx) -> Flow {
        if !self.save_ink() {
            return Flow::Redraw(Change::Content);
        }
        match msg {
            Msg::Close | Msg::Back | Msg::Cancel => {
                let kept = self.open.as_ref().is_some_and(|o| o.path.is_some());
                if kept {
                    self.show_note(cx);
                } else {
                    self.open = None;
                    self.screen = Screen::List;
                    self.reload();
                }
                Flow::Redraw(Change::Screen)
            }
            // Everything else is handled where every screen's messages are.
            other => {
                self.screen = Screen::View;
                self.update_plain(other, cx)
            }
        }
    }

    /// Read the input while the handwriting screen is shown; returns when it is left.
    pub(super) fn ink_loop(&mut self, cx: &mut Ctx) -> Flow {
        let mut change = Change::Screen;
        loop {
            let end = match self.ink_session(cx, change) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("notes: {e}");
                    self.save_ink();
                    return Flow::Exit(1);
                }
            };
            change = Change::Content;
            match end {
                End::Script => return Flow::Redraw(Change::Content),
                End::Home => {
                    self.save_ink();
                    return Flow::Exit(0);
                }
                End::Power => {
                    self.save_ink();
                    let p = cx.platform_mut();
                    let _ = p.display.wait_idle(Duration::from_secs(2));
                    if let Some(power) = p.power.as_mut() {
                        let _ = retry_busy(SUSPEND_RETRIES, SUSPEND_RETRY_GAP, || power.suspend());
                    }
                    if p.name != "sim" {
                        // The key that woke the device is still queued.
                        let _ = p.input.poll(Some(Duration::from_millis(50)));
                    }
                    cx.request_full_refresh();
                    change = Change::Screen;
                }
                End::Msg(m) => {
                    if let Some(flow) = self.ink_msg(m, cx) {
                        return flow;
                    }
                }
            }
        }
    }

    /// Draw the screen, then take strokes until something else happens.
    fn ink_session(&mut self, cx: &mut Ctx, change: Change) -> std::io::Result<End> {
        let size = cx.size();
        let mut tree = self.view_ink(cx);
        let mut c = Canvas::new(size.0, size.1);
        render(&mut tree, cx.text_mut(), &mut c);
        cx.draw_raw_as(change, |dst| dst.pixels.copy_from_slice(&c.pixels))?;

        let a = area(size);
        let ta = tusche::Rect::new(a.x, a.y, a.w, a.h);
        let mut tc = tusche::Canvas::with_pixels(c.pixels, size.0 as usize);
        let tiles = tiled(a);
        tc.set_tiles(tiles, TILE);
        let opts = Options {
            rest: Some(Rest {
                still_ms: 900,
                ..Rest::default()
            }),
            ..Options::default()
        };
        // New ink only ever turns dots that stood still, so a tile may go out again at
        // once: the pen is followed as closely as the panel allows.
        let mut show = Presenter::new(tiles, TILE, Pace::looks(&Profile::default(), 50), opts);
        show.set_clip(Some(ta));
        show.redrawn(&tc.frame());
        let quick = tusche_rosie::quickest(cx);
        let sim = cx.platform_mut().name == "sim";
        let started = Instant::now();
        let mut awake: Option<Instant> = None;
        // The finger that writes: its id, the stroke so far and where it was last.
        let mut pen: Option<(u32, Stroke, (i32, i32))> = None;
        // A finger that came down on a control.
        let mut press: Option<(u32, i32, i32)> = None;
        // Something was drawn quick and not yet shown clean.
        let mut rough = false;
        let mut erased = false;

        let end = 'run: loop {
            let wait = if pen.is_some() || rough || !show.at_rest() {
                Some(Duration::from_millis(30))
            } else if awake.is_some() {
                Some(Duration::from_secs(1))
            } else {
                None
            };
            let events = cx.platform_mut().input.poll(wait)?;
            if events.is_empty() && sim {
                break End::Script;
            }
            for ev in events {
                match ev {
                    Event::Touch {
                        id,
                        phase: TouchPhase::Down,
                        x,
                        y,
                        ..
                    } => {
                        if pen.is_some() || press.is_some() {
                            continue;
                        }
                        if !a.contains(x, y) {
                            press = Some((id, x, y));
                            continue;
                        }
                        if awake.is_none() {
                            cx.platform_mut().display.game_mode(true);
                        }
                        awake = Some(Instant::now());
                        let p = (x - a.x, y - a.y);
                        pen = Some((id, Stroke::start(p.0, p.1), p));
                        if self.tool == Tool::Eraser {
                            erased |= self.erase(&mut tc, ta, p, p);
                        }
                    }
                    Event::Touch {
                        id, phase, x, y, ..
                    } => {
                        let up = phase == TouchPhase::Up;
                        if let Some((pid, x0, y0)) = press.filter(|p| p.0 == id) {
                            if up {
                                press = None;
                                let moved = (x - x0).abs() > SLOP || (y - y0).abs() > SLOP;
                                if let Some((m, _)) = tree.tap(x0, y0).filter(|_| !moved) {
                                    break 'run End::Msg(m);
                                }
                            }
                            let _ = pid;
                            continue;
                        }
                        let Some((pid, stroke, last)) = pen.as_mut() else {
                            continue;
                        };
                        if *pid != id {
                            continue;
                        }
                        // The page ends where the controls begin: a stroke stays on it.
                        let p = (
                            (x - a.x).clamp(0, a.w as i32 - 1),
                            (y - a.y).clamp(0, a.h as i32 - 1),
                        );
                        awake = Some(Instant::now());
                        if self.tool == Tool::Eraser {
                            let from = *last;
                            *last = p;
                            erased |= self.erase(&mut tc, ta, from, p);
                        } else if stroke.push(p.0, p.1) {
                            tc.line(
                                (a.x + last.0, a.y + last.1),
                                (a.x + p.0, a.y + p.1),
                                PEN,
                                tusche::Ink::Black,
                            );
                            *last = p;
                        }
                        if up {
                            let (_, stroke, _) = pen.take().unwrap();
                            if self.tool == Tool::Pen {
                                if stroke.pts.len() == 1 {
                                    paint_dot(&mut tc, (a.x + p.0, a.y + p.1));
                                }
                                if let Some(o) = self.open.as_mut() {
                                    let page = o.ink_page;
                                    let first = o.ink.as_ref().is_some_and(|i| !i.can_undo());
                                    if let Some(ink) = o.ink.as_mut() {
                                        ink.add(page, stroke);
                                    }
                                    // Undo was greyed out until now: show that it can be used.
                                    if first {
                                        erased = true;
                                    }
                                }
                            }
                        }
                    }
                    Event::Key {
                        key, down: true, ..
                    } => {
                        if let Some(e) = key_end(key) {
                            break 'run e;
                        }
                    }
                    Event::Typed {
                        code,
                        down: true,
                        mods,
                        ..
                    } => {
                        if let Some(e) = nav_key(code, mods).and_then(key_end) {
                            break 'run e;
                        }
                    }
                    _ => {}
                }
            }
            let now = started.elapsed().as_millis() as u64;
            let mut panel = tusche_rosie::Display::new(cx, quick);
            let (flush, stray) = show.flush_canvas(now, &mut panel, &mut tc);
            match flush {
                Flush::Sent { .. } | Flush::Full => rough = true,
                Flush::Rested { .. } => rough = false,
                Flush::Idle | Flush::Unchanged => {}
            }
            // On a screen that is not a whole number of tiles across, what is drawn in the
            // strip left over at its right edge goes to the panel here.
            if let Some(rect) = stray {
                use tusche::{Mode, Panel};
                let mode = if panel.supports(Mode::Direct) {
                    Mode::Direct
                } else {
                    Mode::Mono
                };
                let update = tusche::Update { rect, mode };
                let _ = panel.present(&tc.frame(), &[update]);
            }
            // The controls say what can be undone: drawn again when that changed, between
            // strokes, never under the pen.
            if erased && pen.is_none() {
                break End::Msg(Msg::InkResume);
            }
            if pen.is_none() && awake.is_some_and(|t| t.elapsed() > AWAKE) {
                cx.platform_mut().display.game_mode(false);
                awake = None;
            }
        };
        // A stroke cut short by a key is kept.
        if let Some((_, stroke, _)) = pen.take() {
            if self.tool == Tool::Pen {
                if let Some(o) = self.open.as_mut() {
                    let page = o.ink_page;
                    if let Some(ink) = o.ink.as_mut() {
                        ink.add(page, stroke);
                    }
                }
            }
        }
        if awake.is_some() {
            cx.platform_mut().display.game_mode(false);
        }
        // The SDK's picture of the screen is the one with the ink on it.
        cx.draw_raw(|dst| dst.pixels.copy_from_slice(tc.pixels()))?;
        Ok(end)
    }

    /// Rub out what the eraser passes over on its way from `from` to `to` (page
    /// coordinates), and draw that part of the page again.
    fn erase(
        &mut self,
        tc: &mut tusche::Canvas,
        a: tusche::Rect,
        from: (i32, i32),
        to: (i32, i32),
    ) -> bool {
        let Some(o) = self.open.as_mut() else {
            return false;
        };
        let page = o.ink_page;
        let Some(ink) = o.ink.as_mut() else {
            return false;
        };
        let Some((x0, y0, x1, y1)) = ink.erase(page, from, to, ERASER) else {
            return false;
        };
        let pad = PEN as i32 + 1;
        let hole = tusche::Rect::new(
            a.x + x0 - pad,
            a.y + y0 - pad,
            (x1 - x0 + 2 * pad + 1) as u32,
            (y1 - y0 + 2 * pad + 1) as u32,
        )
        .intersect(&a);
        let before = tc.clip();
        tc.set_clip(hole);
        paint_page(tc, a, &ink.page(page).strokes);
        tc.set_clip(before);
        true
    }
}

fn key_end(key: Key) -> Option<End> {
    Some(match key {
        Key::Home => End::Home,
        Key::Power => End::Power,
        Key::Back => End::Msg(Msg::Close),
        Key::PageForward => End::Msg(Msg::InkPage(1)),
        Key::PageBack => End::Msg(Msg::InkPage(-1)),
        _ => return None,
    })
}
