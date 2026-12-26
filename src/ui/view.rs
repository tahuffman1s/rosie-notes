//! A note as it is read: Markdown laid out in pages (`mdview`) and drawn.

use super::Msg;
use crate::mdview::{self, Deco, Face, Line, Marker, Metrics};
use rosie_app::rosie_ui::canvas::Canvas;
use rosie_app::rosie_ui::text::Text;
use rosie_app::rosie_ui::theme::*;
use rosie_app::rosie_ui::widget::Ctx as WCtx;
use rosie_app::rosie_ui::widget::*;
use rosie_app::rosie_ui::Rect;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// Left and right of the text.
pub const PAD: i32 = MARGIN;
const INDENT: i32 = 36;

pub fn style_of(f: Face) -> TextStyle {
    let mut st = match (f.heading, f.code) {
        (1, _) => TextStyle::new(Family::Serif, 20.0, 600, 1.25),
        (2, _) => TextStyle::new(Family::Serif, 16.0, 600, 1.25),
        (3, _) => TextStyle::new(Family::Serif, 13.5, 700, 1.3),
        (4, _) => TextStyle::new(Family::Serif, 12.0, 700, 1.4),
        (_, true) => MONO,
        _ => BODY_SERIF,
    };
    if f.bold {
        st = st.weight(700);
    }
    if f.italic {
        st = st.italic();
    }
    if f.quote {
        st = st.color(INK_2);
    }
    st
}

fn line_h(f: Face) -> i32 {
    let st = style_of(f);
    (st.px() * st.line_height).ceil() as i32
}

/// A text laid out for reading: its lines, cut into pages.
pub struct Doc {
    pub lines: Rc<Vec<Line>>,
    pub pages: Vec<Range<usize>>,
    pub page: usize,
}

impl Doc {
    /// Lay `text` out `width` dots wide in pages `height` high; with more than one page
    /// each is `pager_h` lower, for the row that turns them.
    pub fn new(
        text: &str,
        plain: bool,
        t: &mut Text,
        width: u32,
        height: i32,
        pager_h: i32,
    ) -> Doc {
        let heading = |n| {
            line_h(Face {
                heading: n,
                ..Face::default()
            })
        };
        let code = Face {
            code: true,
            ..Face::default()
        };
        let m = Metrics {
            width: width as i32 - 2 * PAD,
            body_h: line_h(Face::default()),
            heading_h: [heading(1), heading(2), heading(3), heading(4)],
            code_h: line_h(code) + 4,
            indent: INDENT,
            gap: 14,
        };
        let mut seen: HashMap<(String, Face), f32> = HashMap::new();
        let mut measure = |s: &str, f: Face| -> f32 {
            // Layout does not depend on what only changes the colour or a line through it.
            let key = Face {
                strike: false,
                quote: false,
                ..f
            };
            if let Some(w) = seen.get(&(s.to_string(), key)) {
                return *w;
            }
            // A space alone measures as nothing: take it between two letters.
            let w = if s == " " {
                t.width("a a", &style_of(f)) as f32 - t.width("aa", &style_of(f)) as f32
            } else {
                t.width(s, &style_of(f)) as f32
            };
            seen.insert((s.to_string(), key), w);
            w
        };
        let blocks = mdview::parse(text, plain);
        let lines = mdview::layout(&blocks, &m, &mut measure);
        let mut pages = mdview::paginate(&lines, height);
        if pages.len() > 1 {
            pages = mdview::paginate(&lines, height - pager_h);
        }
        Doc {
            lines: Rc::new(lines),
            pages,
            page: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn turn(&mut self, by: isize) {
        self.page = (self.page as isize + by).clamp(0, self.pages.len() as isize - 1) as usize;
    }

    /// Show the page that has source line `line` (from 0).
    pub fn go_to_line(&mut self, line: usize) {
        if let Some(i) = self.lines.iter().rposition(|l| l.src <= line) {
            self.page = self.pages.iter().position(|p| p.contains(&i)).unwrap_or(0);
        }
    }

    /// The widget for the page shown.
    pub fn widget(&self) -> El<Msg> {
        DocView {
            lines: self.lines.clone(),
            range: self.pages[self.page.min(self.pages.len() - 1)].clone(),
            tasks: Vec::new(),
            r: Rect::new(0, 0, 0, 0),
        }
        .el()
    }
}

struct DocView {
    lines: Rc<Vec<Line>>,
    range: Range<usize>,
    /// Where the page's task boxes are, and their source lines.
    tasks: Vec<(Rect, usize)>,
    r: Rect,
}

impl DocView {
    /// Line `i` of the page and where its top is.
    fn rows(&self) -> impl Iterator<Item = (&Line, i32)> {
        let mut y = self.r.y + 12;
        self.lines[self.range.clone()]
            .iter()
            .enumerate()
            .map(move |(i, l)| {
                if i > 0 {
                    y += l.gap;
                }
                let top = y;
                y += l.h;
                (l, top)
            })
    }
}

impl Widget<Msg> for DocView {
    fn measure(&mut self, _: &mut WCtx, max_w: u32, max_h: u32) -> (u32, u32) {
        (max_w, max_h)
    }
    fn layout(&mut self, _: &mut WCtx, r: Rect) {
        self.r = r;
        let mut tasks = Vec::new();
        for (l, y) in self.rows() {
            if let Deco::Marker(_, Marker::Task(_)) = l.deco {
                // the whole first line of the item is the target: a box alone is too small
                tasks.push((Rect::new(r.x, y - 6, r.w, (l.h + 12) as u32), l.src));
            }
        }
        self.tasks = tasks;
    }
    fn draw(&self, cx: &mut WCtx, c: &mut Canvas) {
        let r = self.r;
        let x0 = r.x + PAD;
        let w = r.w as i32 - 2 * PAD;
        for (l, y) in self.rows() {
            let x = x0 + l.x;
            let mid = y + l.h / 2;
            match &l.deco {
                Deco::Marker(level, Marker::Bullet) => {
                    let (bx, by) = ((x - INDENT / 2) as f32, mid as f32 + 1.0);
                    match level {
                        0 => c.fill_circle(bx, by, 4.5, INK),
                        1 => c.stroke_circle(bx, by, 4.5, 2.0, INK),
                        _ => c.fill_rect(Rect::new(bx as i32 - 3, by as i32 - 3, 7, 7), INK),
                    }
                }
                Deco::Marker(_, Marker::Number(n)) => {
                    let st = style_of(Face::default());
                    let rect = Rect::new(x - INDENT - 8, y, INDENT as u32, l.h as u32 + 8);
                    cx.text
                        .draw(c, &format!("{n}."), &st, rect, TextAlign::Right, Some(1));
                }
                Deco::Marker(_, Marker::Task(done)) => {
                    let b = Rect::new(x - INDENT + 4, mid - 11, 22, 22);
                    c.stroke_rounded(b, 4.0, 2.0, INK);
                    if *done {
                        let (bx, by) = (b.x as f32, b.y as f32);
                        c.line(bx + 5.0, by + 11.0, bx + 9.5, by + 16.0, 2.5, INK);
                        c.line(bx + 9.5, by + 16.0, bx + 17.0, by + 6.0, 2.5, INK);
                    }
                }
                Deco::Quote => c.fill_rect(Rect::new(x0 + 8, y - 2, 4, l.h as u32 + 4), INK_3),
                Deco::Code => c.fill_rect(Rect::new(x0 - 8, y, (w + 16) as u32, l.h as u32), FILL),
                Deco::Rule => c.fill_rect(Rect::new(x0, mid, w as u32, 2), LINE),
                Deco::Underline(level) => {
                    let t = if *level == 1 { 2 } else { 1 };
                    c.fill_rect(Rect::new(x0, y + l.h - 2, w as u32, t), LINE)
                }
                Deco::None => {}
            }
            for run in &l.runs {
                let st = style_of(run.face);
                let rx = x + run.x;
                if run.face.code && l.deco != Deco::Code {
                    c.fill_rounded(
                        Rect::new(rx - 3, y + 3, run.w as u32 + 6, l.h as u32 - 6),
                        4.0,
                        FILL,
                    );
                }
                // Room to the right edge: the measured width is only what the layout used.
                let room = (r.right() - rx).max(1) as u32;
                cx.text.draw(
                    c,
                    &run.text,
                    &st,
                    Rect::new(rx, y, room, l.h as u32 + 8),
                    TextAlign::Left,
                    Some(1),
                );
                if run.face.strike {
                    c.fill_rect(Rect::new(rx, mid + 2, run.w as u32, 2), st.color);
                }
            }
        }
    }
    fn rect(&self) -> Rect {
        self.r
    }
    fn tap(&self, x: i32, y: i32) -> Option<(Msg, Rect)> {
        let (r, src) = self.tasks.iter().find(|(r, _)| r.contains(x, y))?;
        Some((Msg::ToggleTask(*src), *r))
    }
}
