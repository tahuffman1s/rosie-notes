//! Handwriting as it was drawn: strokes on pages, with undo, an eraser and a text file
//! format. No UI and no recognition here (that is `hwr`).
//!
//! Coordinates are dots of the writing area, (0, 0) at its top left.

/// One line drawn without lifting the finger.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Stroke {
    pub pts: Vec<(i16, i16)>,
}

/// Points closer than this to the one before are not kept.
const MIN_STEP: i32 = 2;

impl Stroke {
    pub fn start(x: i32, y: i32) -> Stroke {
        Stroke {
            pts: vec![(x as i16, y as i16)],
        }
    }

    /// Add a point; `false` when it is too near the last to be worth keeping.
    pub fn push(&mut self, x: i32, y: i32) -> bool {
        if let Some(&(lx, ly)) = self.pts.last() {
            let (dx, dy) = (x - lx as i32, y - ly as i32);
            if dx * dx + dy * dy < MIN_STEP * MIN_STEP {
                return false;
            }
        }
        self.pts.push((x as i16, y as i16));
        true
    }

    /// (x0, y0, x1, y1), both ends included.
    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y) in &self.pts {
            b.0 = b.0.min(x as i32);
            b.1 = b.1.min(y as i32);
            b.2 = b.2.max(x as i32);
            b.3 = b.3.max(y as i32);
        }
        b
    }

    /// Path length in dots.
    pub fn length(&self) -> f32 {
        self.pts
            .windows(2)
            .map(|w| {
                let (dx, dy) = ((w[1].0 - w[0].0) as f32, (w[1].1 - w[0].1) as f32);
                (dx * dx + dy * dy).sqrt()
            })
            .sum()
    }

    /// Whether the stroke comes within `r` dots of the segment a-b.
    pub fn near_segment(&self, a: (i32, i32), b: (i32, i32), r: i32) -> bool {
        let (x0, y0, x1, y1) = self.bounds();
        if a.0.max(b.0) < x0 - r
            || a.0.min(b.0) > x1 + r
            || a.1.max(b.1) < y0 - r
            || a.1.min(b.1) > y1 + r
        {
            return false;
        }
        let r2 = (r * r) as f32;
        let pt = |p: (i16, i16)| (p.0 as f32, p.1 as f32);
        let (a, b) = ((a.0 as f32, a.1 as f32), (b.0 as f32, b.1 as f32));
        if self.pts.len() == 1 {
            return seg_point_d2(a, b, pt(self.pts[0])) <= r2;
        }
        self.pts
            .windows(2)
            .any(|w| seg_seg_d2(a, b, pt(w[0]), pt(w[1])) <= r2)
    }
}

fn seg_point_d2(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    qx * qx + qy * qy
}

fn cross(o: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn seg_seg_d2(a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) -> f32 {
    let (d1, d2, d3, d4) = (
        cross(c, d, a),
        cross(c, d, b),
        cross(a, b, c),
        cross(a, b, d),
    );
    if (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0) {
        return 0.0;
    }
    seg_point_d2(a, b, c)
        .min(seg_point_d2(a, b, d))
        .min(seg_point_d2(c, d, a))
        .min(seg_point_d2(c, d, b))
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Page {
    pub strokes: Vec<Stroke>,
}

impl Page {
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }
}

#[derive(Clone, Debug)]
enum Op {
    Add(usize),
    /// Strokes taken out, with the places they had (ascending).
    Erase(usize, Vec<(usize, Stroke)>),
}

/// A note's handwriting: pages of strokes, the size of the area they were written on and
/// the distance between its ruled lines.
#[derive(Clone, Debug)]
pub struct Ink {
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub pages: Vec<Page>,
    undo: Vec<Op>,
    redo: Vec<(Op, Option<Stroke>)>,
    changed: bool,
}

impl Ink {
    pub fn new(width: u32, height: u32, pitch: u32) -> Ink {
        Ink {
            width,
            height,
            pitch,
            pages: vec![Page::default()],
            undo: Vec::new(),
            redo: Vec::new(),
            changed: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pages.iter().all(Page::is_empty)
    }

    /// Changed since it was read or last [`mark_saved`](Ink::mark_saved).
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    pub fn mark_saved(&mut self) {
        self.changed = false;
    }

    pub fn page(&self, i: usize) -> &Page {
        &self.pages[i.min(self.pages.len() - 1)]
    }

    /// Make sure page `i` exists (a new one is added after the last).
    pub fn ensure_page(&mut self, i: usize) {
        while self.pages.len() <= i {
            self.pages.push(Page::default());
        }
    }

    /// Empty pages at the end are not kept (the first always is).
    pub fn trim(&mut self) {
        while self.pages.len() > 1 && self.pages.last().is_some_and(Page::is_empty) {
            self.pages.pop();
        }
    }

    pub fn add(&mut self, page: usize, s: Stroke) {
        self.ensure_page(page);
        self.pages[page].strokes.push(s);
        self.undo.push(Op::Add(page));
        self.redo.clear();
        self.changed = true;
    }

    /// Take out every stroke of `page` within `r` dots of the segment a-b. Returns the
    /// bounds of what went, if anything did.
    pub fn erase(
        &mut self,
        page: usize,
        a: (i32, i32),
        b: (i32, i32),
        r: i32,
    ) -> Option<(i32, i32, i32, i32)> {
        let p = self.pages.get_mut(page)?;
        let mut gone = Vec::new();
        let mut i = 0;
        let mut at = 0;
        while i < p.strokes.len() {
            if p.strokes[i].near_segment(a, b, r) {
                gone.push((at, p.strokes.remove(i)));
            } else {
                i += 1;
            }
            at += 1;
        }
        if gone.is_empty() {
            return None;
        }
        let bounds = union_bounds(gone.iter().map(|(_, s)| s));
        // One drag of the eraser is one step to undo.
        self.undo.push(Op::Erase(page, gone));
        self.redo.clear();
        self.changed = true;
        bounds
    }

    /// Everything on `page` goes; undone in one step.
    pub fn clear_page(&mut self, page: usize) -> bool {
        let Some(p) = self.pages.get_mut(page) else {
            return false;
        };
        if p.strokes.is_empty() {
            return false;
        }
        let gone: Vec<(usize, Stroke)> = std::mem::take(&mut p.strokes)
            .into_iter()
            .enumerate()
            .collect();
        self.undo.push(Op::Erase(page, gone));
        self.redo.clear();
        self.changed = true;
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Undo the last step; the page it was on.
    pub fn undo(&mut self) -> Option<usize> {
        let op = self.undo.pop()?;
        self.changed = true;
        match op {
            Op::Add(page) => {
                let s = self.pages[page].strokes.pop();
                self.redo.push((Op::Add(page), s));
                Some(page)
            }
            Op::Erase(page, gone) => {
                for (at, s) in &gone {
                    let v = &mut self.pages[page].strokes;
                    v.insert((*at).min(v.len()), s.clone());
                }
                self.redo.push((Op::Erase(page, gone), None));
                Some(page)
            }
        }
    }

    pub fn redo(&mut self) -> Option<usize> {
        let (op, stroke) = self.redo.pop()?;
        self.changed = true;
        match op {
            Op::Add(page) => {
                self.pages[page].strokes.extend(stroke);
                self.undo.push(Op::Add(page));
                Some(page)
            }
            Op::Erase(page, gone) => {
                for (at, _) in gone.iter().rev() {
                    let v = &mut self.pages[page].strokes;
                    if *at < v.len() {
                        v.remove(*at);
                    }
                }
                self.undo.push(Op::Erase(page, gone));
                Some(page)
            }
        }
    }

    /// The file format: a header line, then `page` lines, each followed by one line a
    /// stroke: the first point as `x,y`, every other as the step from the one before.
    pub fn to_text(&self) -> String {
        let mut out = format!("ink 1 {} {} {}\n", self.width, self.height, self.pitch);
        for p in &self.pages {
            out.push_str("page\n");
            for s in &p.strokes {
                let mut last = (0i16, 0i16);
                for (i, &(x, y)) in s.pts.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    out.push_str(&format!("{},{}", x - last.0, y - last.1));
                    last = (x, y);
                }
                out.push('\n');
            }
        }
        out
    }

    pub fn from_text(text: &str) -> Option<Ink> {
        let mut lines = text.lines();
        let head: Vec<&str> = lines.next()?.split_whitespace().collect();
        if head.len() != 5 || head[0] != "ink" || head[1] != "1" {
            return None;
        }
        let num = |s: &str| s.parse::<u32>().ok().filter(|v| (1..=20000).contains(v));
        let mut ink = Ink::new(num(head[2])?, num(head[3])?, num(head[4])?);
        ink.pages.clear();
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if line == "page" {
                ink.pages.push(Page::default());
                continue;
            }
            let page = ink.pages.last_mut()?;
            let mut s = Stroke::default();
            let (mut x, mut y) = (0i32, 0i32);
            for p in line.split(' ') {
                let (a, b) = p.split_once(',')?;
                x += a.parse::<i32>().ok()?;
                y += b.parse::<i32>().ok()?;
                if !(-32000..=32000).contains(&x) || !(-32000..=32000).contains(&y) {
                    return None;
                }
                s.pts.push((x as i16, y as i16));
            }
            if !s.pts.is_empty() {
                page.strokes.push(s);
            }
        }
        if ink.pages.is_empty() {
            ink.pages.push(Page::default());
        }
        Some(ink)
    }
}

/// The bounds of some strokes together.
pub fn union_bounds<'a>(strokes: impl Iterator<Item = &'a Stroke>) -> Option<(i32, i32, i32, i32)> {
    let mut b: Option<(i32, i32, i32, i32)> = None;
    for s in strokes {
        let n = s.bounds();
        b = Some(match b {
            None => n,
            Some(o) => (o.0.min(n.0), o.1.min(n.1), o.2.max(n.2), o.3.max(n.3)),
        });
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x0: i32, y0: i32, x1: i32, y1: i32) -> Stroke {
        let mut s = Stroke::start(x0, y0);
        s.push(x1, y1);
        s
    }

    #[test]
    fn close_points_are_dropped() {
        let mut s = Stroke::start(10, 10);
        assert!(!s.push(11, 10));
        assert!(s.push(13, 10));
        assert_eq!(s.pts.len(), 2);
        assert_eq!(s.bounds(), (10, 10, 13, 10));
        assert_eq!(s.length(), 3.0);
    }

    #[test]
    fn text_round_trip() {
        let mut ink = Ink::new(825, 1000, 84);
        ink.add(0, line(10, 20, 300, 25));
        ink.add(2, line(5, 5, 6, 900));
        let text = ink.to_text();
        assert!(text.starts_with("ink 1 825 1000 84\npage\n10,20 290,5\npage\npage\n5,5 1,895\n"));
        let back = Ink::from_text(&text).unwrap();
        assert_eq!(back.pages, ink.pages);
        assert_eq!((back.width, back.height, back.pitch), (825, 1000, 84));
        assert!(!back.is_changed());
        assert!(Ink::from_text("nonsense").is_none());
        assert!(Ink::from_text("ink 1 825 1000 84\npage\n1,x\n").is_none());
    }

    #[test]
    fn undo_and_redo_of_strokes_and_erasing() {
        let mut ink = Ink::new(100, 100, 20);
        ink.add(0, line(0, 10, 50, 10));
        ink.add(0, line(0, 30, 50, 30));
        ink.add(0, line(0, 50, 50, 50));
        // a vertical drag through the first two
        let b = ink.erase(0, (25, 0), (25, 35), 4).unwrap();
        assert_eq!(b, (0, 10, 50, 30));
        assert_eq!(ink.pages[0].strokes, vec![line(0, 50, 50, 50)]);
        assert!(ink.erase(0, (90, 90), (95, 95), 4).is_none());
        assert_eq!(ink.undo(), Some(0));
        assert_eq!(ink.pages[0].strokes.len(), 3);
        assert_eq!(ink.pages[0].strokes[0], line(0, 10, 50, 10));
        assert_eq!(ink.redo(), Some(0));
        assert_eq!(ink.pages[0].strokes.len(), 1);
        ink.undo();
        ink.undo();
        assert_eq!(ink.pages[0].strokes.len(), 2);
        ink.redo();
        assert_eq!(ink.pages[0].strokes[2], line(0, 50, 50, 50));
        // a new stroke forgets what could be redone
        ink.undo();
        ink.add(0, line(1, 1, 9, 9));
        assert!(!ink.can_redo());
    }

    #[test]
    fn clear_and_trim() {
        let mut ink = Ink::new(100, 100, 20);
        ink.add(0, line(0, 0, 5, 5));
        ink.ensure_page(3);
        assert_eq!(ink.pages.len(), 4);
        ink.trim();
        assert_eq!(ink.pages.len(), 1);
        assert!(ink.clear_page(0));
        assert!(ink.is_empty());
        assert!(!ink.clear_page(0));
        ink.undo();
        assert!(!ink.is_empty());
    }

    #[test]
    fn eraser_reaches_a_dot_and_a_crossing() {
        let dot = Stroke::start(40, 40);
        assert!(dot.near_segment((30, 40), (38, 40), 3));
        assert!(!dot.near_segment((30, 40), (34, 40), 3));
        let s = line(0, 0, 100, 100);
        assert!(s.near_segment((0, 100), (100, 0), 0));
        assert!(!s.near_segment((60, 0), (100, 30), 5));
    }
}
