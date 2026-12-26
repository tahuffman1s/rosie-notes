//! A page of strokes sorted into lines, and each line into atoms.

use crate::ink::Stroke;

/// A stroke with its bounds.
#[derive(Clone, Debug)]
pub struct Path {
    pub pts: Vec<(f32, f32)>,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Path {
    fn new(s: &Stroke) -> Path {
        let pts: Vec<(f32, f32)> = s.pts.iter().map(|p| (p.0 as f32, p.1 as f32)).collect();
        let (x0, y0, x1, y1) = super::raster::bounds(&[&pts]).unwrap_or((0.0, 0.0, 0.0, 0.0));
        Path {
            pts,
            x0,
            y0,
            x1,
            y1,
        }
    }
    pub fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> f32 {
        self.y1 - self.y0
    }
}

/// Strokes that lie over one another: one character, or a part of one.
#[derive(Clone, Debug)]
pub struct Atom {
    /// Indices into the page's paths.
    pub strokes: Vec<usize>,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Atom {
    pub fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> f32 {
        self.y1 - self.y0
    }
    fn add(&mut self, o: &Atom) {
        self.strokes.extend(&o.strokes);
        self.x0 = self.x0.min(o.x0);
        self.y0 = self.y0.min(o.y0);
        self.x1 = self.x1.max(o.x1);
        self.y1 = self.y1.max(o.y1);
    }
}

/// What a long flat stroke is to the line it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// Under these columns of the line.
    Under(f32, f32),
    /// Through them.
    Through(f32, f32),
}

#[derive(Clone, Debug)]
pub struct LineInk {
    /// Left to right.
    pub atoms: Vec<Atom>,
    pub marks: Vec<Mark>,
    /// The first ruled row it stands in (from 0) and how many it takes.
    pub row: usize,
    pub rows: usize,
    /// Where the letters stand (at the middle of the line; see [`LineInk::base_at`]),
    /// how high a capital is and how high a small letter.
    pub baseline: f32,
    /// How much the line rises (negative) or sinks for every dot to the right.
    pub slope: f32,
    pub cap: f32,
    pub xh: f32,
    /// A rule across the page and nothing else.
    pub rule: bool,
}

impl LineInk {
    /// The baseline at column `x`.
    pub fn base_at(&self, x: f32) -> f32 {
        let mid = (self.x0() + self.x1()) / 2.0;
        self.baseline + self.slope * (x - mid)
    }
    pub fn x0(&self) -> f32 {
        self.atoms.first().map_or(0.0, |a| a.x0)
    }
    pub fn x1(&self) -> f32 {
        self.atoms.iter().map(|a| a.x1).fold(0.0, f32::max)
    }
}

pub struct PageInk {
    pub paths: Vec<Path>,
    pub lines: Vec<LineInk>,
    pub width: f32,
    pub pitch: f32,
}

/// The value a share `q` (0..=1) of the way through `v` sorted.
fn quantile(v: &mut [f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f32 * q).round() as usize]
}

impl PageInk {
    pub fn new(strokes: &[Stroke], width: f32, pitch: f32) -> PageInk {
        let paths: Vec<Path> = strokes
            .iter()
            .filter(|s| !s.pts.is_empty())
            .map(Path::new)
            .collect();
        // A long flat stroke is not writing: an underline, a crossing-out or a rule.
        let flat = |p: &Path| p.w() > 0.8 * pitch && p.h() < 0.3 * pitch && p.h() < 0.16 * p.w();
        // The row a height belongs to. Writing stands on the ruled lines (y = pitch,
        // 2 pitch, ...) and its middle is a third of a row above them; what hangs a
        // little below a line still belongs to it.
        let row_of = |y: f32| ((y + 0.85 * pitch) / pitch).floor().max(1.0) as usize - 1;
        let mut rows: Vec<Vec<usize>> = Vec::new();
        let mut flats: Vec<usize> = Vec::new();
        for (i, p) in paths.iter().enumerate() {
            if flat(p) {
                flats.push(i);
                continue;
            }
            let r = row_of((p.y0 + p.y1) / 2.0);
            if rows.len() <= r {
                rows.resize(r + 1, Vec::new());
            }
            rows[r].push(i);
        }
        // Writing does not keep to the ruling: a line drifts up or down as it goes. Each
        // row's strokes say where its line really runs, and every stroke is then given
        // to the line it is nearest to at its own place (a comma at the end of a line
        // that sank belongs to that line, not to the one below).
        let runs: Vec<Option<(f32, f32, f32)>> =
            rows.iter().map(|m| run_of(&paths, m, pitch)).collect();
        let middle = |r: usize, x: f32| -> f32 {
            let base = match runs.get(r).copied().flatten() {
                Some((x_mid, y_mid, slope)) => y_mid + slope * (x - x_mid),
                None => (r + 1) as f32 * pitch,
            };
            base - 0.35 * pitch
        };
        let mut moved: Vec<Vec<usize>> = vec![Vec::new(); rows.len() + 1];
        let by_line = |r: usize, p: &Path| -> usize {
            let (x, y) = ((p.x0 + p.x1) / 2.0, (p.y0 + p.y1) / 2.0);
            [r.wrapping_sub(1), r, r + 1]
                .into_iter()
                .filter(|&o| o <= rows.len())
                .min_by(|&a, &b| {
                    (middle(a, x) - y)
                        .abs()
                        .total_cmp(&(middle(b, x) - y).abs())
                })
                .unwrap_or(r)
        };
        // Letters first, by where the lines run.
        let letter = |p: &Path| p.w().max(p.h()) >= 0.3 * pitch;
        for r in 0..rows.len() {
            for &i in rows[r].iter().filter(|&&i| letter(&paths[i])) {
                moved[by_line(r, &paths[i])].push(i);
            }
        }
        // Then the small marks (dots, commas, apostrophes). One that lies clearly in a
        // line's band belongs to it; one between two lines goes to the line of the
        // letter it stands nearest to, which says more than its height on the page.
        let letters = moved.clone();
        for r in 0..rows.len() {
            for &i in rows[r].iter().filter(|&&i| !letter(&paths[i])) {
                let p = &paths[i];
                let away = |t: &Path| {
                    let dx = (t.x0 - p.x1).max(p.x0 - t.x1).max(0.0);
                    let dy = (t.y0 - p.y1).max(p.y0 - t.y1).max(0.0);
                    dx.hypot(dy)
                };
                let nearest = [r.wrapping_sub(1), r, r + 1]
                    .into_iter()
                    .filter(|&o| o < letters.len())
                    .flat_map(|o| letters[o].iter().map(move |&t| (o, t)))
                    .map(|(o, t)| (o, away(&paths[t])))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let own = by_line(r, p);
                let (x, y) = ((p.x0 + p.x1) / 2.0, (p.y0 + p.y1) / 2.0);
                let off = |o: usize| (middle(o, x) - y).abs();
                let between = [own.wrapping_sub(1), own + 1]
                    .into_iter()
                    .any(|o| o <= rows.len() && off(o) - off(own) < 0.3 * pitch);
                let to = match nearest {
                    Some((o, d)) if between && d <= 0.8 * pitch => o,
                    _ => own,
                };
                moved[to].push(i);
            }
        }
        while moved.last().is_some_and(Vec::is_empty) {
            moved.pop();
        }
        let mut rows = moved;
        // A stroke that lies across a bigger one of the row above or below is a part of
        // that writing (the bowl of a tall R, the bar of a big T), whatever its own middle.
        for r in 0..rows.len() {
            let mut k = 0;
            while k < rows[r].len() {
                let s = &paths[rows[r][k]];
                let area = (s.w().max(2.0)) * (s.h().max(2.0));
                let across = |t: &Path| {
                    let w = s.x1.min(t.x1) - s.x0.max(t.x0);
                    let h = s.y1.min(t.y1) - s.y0.max(t.y0);
                    // beside it, not above or below it
                    let mid = (s.y0 + s.y1) / 2.0;
                    if t.h() <= 1.2 * s.h() || mid < t.y0 || mid > t.y1 || w < -4.0 || h < -4.0 {
                        return false;
                    }
                    (w > 0.0 && h > 0.0 && w.max(2.0) * h.max(2.0) >= 0.3 * area)
                        || touches(s, t, 4.0)
                };
                let to = [r.wrapping_sub(1), r + 1]
                    .into_iter()
                    .find(|&o| o < rows.len() && rows[o].iter().any(|&i| across(&paths[i])));
                match to {
                    Some(o) => {
                        let i = rows[r].remove(k);
                        rows[o].push(i);
                    }
                    None => k += 1,
                }
            }
        }
        // A letter of big writing may be made of two strokes of which one lies in the row
        // above (the bowl of an R over its leg): strokes of neighbouring rows that touch
        // and together make something as wide as a letter, more than a row high, are one
        // letter, and it stands in the lower row.
        for r in 0..rows.len().saturating_sub(1) {
            let mut k = 0;
            while k < rows[r].len() {
                let s = &paths[rows[r][k]];
                // The upper stroke lies across the ruled line its row stands on, well
                // above it and well below: a letter of that row would stand on the line.
                let ruled = (r + 1) as f32 * pitch;
                let across = s.y0 < ruled - 0.2 * pitch && s.y1 > ruled + 0.28 * pitch;
                let one_letter = |t: &Path| {
                    let h = s.y1.max(t.y1) - s.y0.min(t.y0);
                    across
                        && s.h().min(t.h()) >= 0.4 * pitch
                        && h >= 1.1 * pitch
                        && touches(s, t, 4.0)
                };
                if rows[r + 1].iter().any(|&i| one_letter(&paths[i])) {
                    let i = rows[r].remove(k);
                    rows[r + 1].push(i);
                } else {
                    k += 1;
                }
            }
        }
        // Big writing stands on the lower of its two rows and fills the upper one with the
        // tops of its letters (the bar of a T, the bowl of an R): where the letters of a
        // row reach well up into the row above, and nothing in that row stands on its own
        // ruled line, what is in it belongs to them.
        for r in 0..rows.len().saturating_sub(1) {
            let ruled = (r + 1) as f32 * pitch;
            // Big: taller than letters of ordinary writing are, tails and all.
            let big = rows[r + 1]
                .iter()
                .filter(|&&i| paths[i].h() >= 0.75 * pitch)
                .count();
            let reach_up = rows[r + 1]
                .iter()
                .filter(|&&i| paths[i].y0 < ruled - 0.15 * pitch)
                .count();
            let standing = rows[r]
                .iter()
                .map(|&i| &paths[i])
                .filter(|p| p.h() >= 0.3 * pitch && (p.y1 - ruled).abs() < 0.18 * pitch)
                .count();
            if (reach_up >= 2 || (reach_up >= 1 && big >= 2))
                && standing <= 1
                && !rows[r].is_empty()
            {
                let upper = std::mem::take(&mut rows[r]);
                rows[r + 1].extend(upper);
            }
        }
        // Writing twice as big takes two rows: rows are joined where several strokes
        // reach well into both.
        let mut span = vec![1usize; rows.len()];
        let mut first: Vec<usize> = (0..rows.len()).collect();
        let mut r = 0;
        while r + 1 < rows.len() {
            let edge = first[r + 1] as f32 * pitch + 0.15 * pitch;
            let both = |i: &&usize| {
                paths[**i].y0 < edge - 0.3 * pitch && paths[**i].y1 > edge + 0.3 * pitch
            };
            let n = rows[r].iter().chain(&rows[r + 1]).filter(both).count();
            let of = rows[r].len() + rows[r + 1].len();
            if n >= 2 && n * 4 >= of {
                let lower = std::mem::take(&mut rows[r + 1]);
                rows[r].extend(lower);
                rows.remove(r + 1);
                first.remove(r + 1);
                span[r] += span.remove(r + 1);
            } else {
                r += 1;
            }
        }
        let mut lines: Vec<LineInk> = Vec::new();
        let mut members_of: Vec<Vec<usize>> = Vec::new();
        for ((members, rows_taken), row) in rows.into_iter().zip(span).zip(first) {
            if !members.is_empty() {
                let mut l = make_line(&paths, members.clone(), pitch * rows_taken as f32);
                l.row = row;
                l.rows = rows_taken;
                lines.push(l);
                members_of.push(members);
            }
        }
        // Each flat stroke goes to the line it marks, or is a rule of its own.
        for i in flats {
            let p = &paths[i];
            let y = (p.y0 + p.y1) / 2.0;
            let over = |l: &LineInk| {
                l.atoms
                    .iter()
                    .filter(|a| a.x1 > p.x0 && a.x0 < p.x1)
                    .count()
            };
            let hit = lines.iter_mut().find_map(|l| {
                if l.rule || over(l) == 0 {
                    return None;
                }
                let up = (l.base_at((p.x0 + p.x1) / 2.0) - y) / l.cap;
                if (-0.9..-0.04).contains(&up) {
                    Some((l, Mark::Under(p.x0, p.x1)))
                } else if (0.15..0.85).contains(&up) && over(l) >= 2 {
                    Some((l, Mark::Through(p.x0, p.x1)))
                } else {
                    None
                }
            });
            match hit {
                Some((l, m)) => l.marks.push(m),
                None if p.w() >= 0.4 * width => {
                    let r = row_of(y);
                    lines.push(LineInk {
                        atoms: Vec::new(),
                        marks: Vec::new(),
                        row: r,
                        rows: 1,
                        baseline: y,
                        slope: 0.0,
                        cap: 0.6 * pitch,
                        xh: 0.38 * pitch,
                        rule: true,
                    });
                    members_of.push(Vec::new());
                }
                // A stroke of the writing after all (a long dash, the bar of a wide T):
                // its row's line is made again with it.
                None => {
                    let r = row_of(y);
                    let near = |l: &LineInk| !l.rule && r + 1 >= l.row && r < l.row + l.rows + 1;
                    let home =
                        (0..members_of.len())
                            .filter(|&k| near(&lines[k]))
                            .min_by(|&a, &b| {
                                (lines[a].baseline - 0.4 * lines[a].cap - y)
                                    .abs()
                                    .total_cmp(&(lines[b].baseline - 0.4 * lines[b].cap - y).abs())
                            });
                    match home {
                        Some(k) => {
                            members_of[k].push(i);
                            let mut l = make_line(
                                &paths,
                                members_of[k].clone(),
                                pitch * lines[k].rows as f32,
                            );
                            (l.row, l.rows, l.marks) = (
                                lines[k].row,
                                lines[k].rows,
                                std::mem::take(&mut lines[k].marks),
                            );
                            lines[k] = l;
                        }
                        None => {
                            let mut l = make_line(&paths, vec![i], pitch);
                            l.row = r;
                            lines.push(l);
                            members_of.push(vec![i]);
                        }
                    }
                }
            }
        }
        lines.sort_by(|a, b| a.row.cmp(&b.row).then(a.baseline.total_cmp(&b.baseline)));
        // How big the page's writing is; without lines enough to say, the ruling.
        let mut caps: Vec<f32> = lines
            .iter()
            .filter(|l| l.atoms.len() >= 4 && l.rows == 1)
            .map(|l| l.cap)
            .collect();
        let typical = if caps.is_empty() {
            0.6 * pitch
        } else {
            quantile(&mut caps, 0.5)
        };
        // A line without a tall letter ("we can run") measures its small letters as its
        // capitals; so does a line of a few marks.
        for l in lines.iter_mut().filter(|l| !l.rule && l.rows == 1) {
            if l.cap < 0.8 * typical {
                let small = l.cap;
                l.cap = typical;
                l.xh = if small > 0.5 * typical {
                    small
                } else {
                    0.64 * typical
                };
            }
        }
        PageInk {
            paths,
            lines,
            width,
            pitch,
        }
    }
}

fn make_line(paths: &[Path], members: Vec<usize>, pitch: f32) -> LineInk {
    let mut atoms: Vec<Atom> = members
        .iter()
        .map(|&i| {
            let p = &paths[i];
            Atom {
                strokes: vec![i],
                x0: p.x0,
                y0: p.y0,
                x1: p.x1,
                y1: p.y1,
            }
        })
        .collect();
    atoms.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    // Strokes one of which lies mostly within the columns of the other are parts of one
    // character: the bar of a t and its stem, the dot of an i, the two strokes of an x.
    let mut merged = true;
    while merged {
        merged = false;
        let mut i = 0;
        while i < atoms.len() {
            let mut j = i + 1;
            while j < atoms.len() && atoms[j].x0 <= atoms[i].x1 {
                let (a, b) = (&atoms[i], &atoms[j]);
                let over = a.x1.min(b.x1) - a.x0.max(b.x0);
                let narrow = a.w().min(b.w()).max(4.0);
                // A stroke too narrow to overlap by much (a dot, a stem) must lie within.
                let (thin, wide) = if a.w() < b.w() { (a, b) } else { (b, a) };
                let within = thin.w() < 4.0 && thin.x0 >= wide.x0 - 1.0 && thin.x1 <= wide.x1 + 1.0;
                if over >= 0.6 * narrow || within {
                    let b = atoms.remove(j);
                    atoms[i].add(&b);
                    merged = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        atoms.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    }
    // Where the letters stand: most atoms that are letters end on the baseline; a few
    // hang below it (g, y), and marks (dots, bars) end above it. The line may slant.
    let tallest = atoms.iter().map(|a| a.h()).fold(0.0, f32::max);
    let body: Vec<&Atom> = atoms
        .iter()
        .filter(|a| a.h() > 0.45 * tallest.max(1.0))
        .collect();
    let x_mid = match (atoms.first(), atoms.iter().map(|a| a.x1).reduce(f32::max)) {
        (Some(a), Some(x1)) => (a.x0 + x1) / 2.0,
        _ => 0.0,
    };
    let slope = slope_of(
        &body
            .iter()
            .map(|a| ((a.x0 + a.x1) / 2.0, a.y1))
            .collect::<Vec<_>>(),
    );
    let level = |a: &Atom, y: f32| y - slope * ((a.x0 + a.x1) / 2.0 - x_mid);
    let mut bottoms: Vec<f32> = body.iter().map(|a| level(a, a.y1)).collect();
    let baseline = if bottoms.is_empty() {
        atoms.iter().map(|a| a.y1).fold(0.0, f32::max)
    } else {
        quantile(&mut bottoms, 0.4)
    };
    let mut rises: Vec<f32> = body
        .iter()
        .map(|a| baseline - level(a, a.y0))
        .filter(|r| *r > 0.0)
        .collect();
    // A capital's height: the tallest of them, leaving out what is far taller than
    // the rest (strokes of two letters caught as one). A line with a single tall
    // letter among small ones still shows it.
    let middle = quantile(&mut rises, 0.5);
    let mut cap = rises
        .iter()
        .cloned()
        .filter(|r| *r <= 1.9 * middle)
        .fold(0.0, f32::max)
        .min(pitch);
    if cap < 0.2 * pitch {
        // dots and dashes only
        cap = 0.6 * pitch;
    }
    let mut small: Vec<f32> = rises
        .iter()
        .cloned()
        .filter(|r| *r > 0.4 * cap && *r < 0.8 * cap)
        .collect();
    let xh = if small.len() >= 2 {
        quantile(&mut small, 0.5)
    } else {
        0.64 * cap
    };
    LineInk {
        atoms,
        marks: Vec::new(),
        row: 0,
        rows: 1,
        baseline,
        slope,
        cap,
        xh,
        rule: false,
    }
}

/// Whether two strokes come within `reach` dots of each other.
fn touches(a: &Path, b: &Path, reach: f32) -> bool {
    let near = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
        let (dx, dy) = (r.0 - q.0, r.1 - q.1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((p.0 - q.0) * dx + (p.1 - q.1) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (ex, ey) = (q.0 + t * dx - p.0, q.1 + t * dy - p.1);
        ex * ex + ey * ey <= reach * reach
    };
    let one_way = |a: &Path, b: &Path| {
        a.pts.iter().any(|&p| match b.pts.as_slice() {
            [q] => near(p, *q, *q),
            pts => pts.windows(2).any(|w| near(p, w[0], w[1])),
        })
    };
    one_way(a, b) || one_way(b, a)
}

/// How much a line through these points (column, height) sinks for each dot to the
/// right: the middle heights of their left and right halves compared, so that a letter
/// hanging below the line or a mark above it does not tilt it. 0 for too few points
/// or too short a line to tell.
fn slope_of(points: &[(f32, f32)]) -> f32 {
    if points.len() < 6 {
        return 0.0;
    }
    let mut p = points.to_vec();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (left, right) = p.split_at(p.len() / 2);
    let mid = |v: &[(f32, f32)], f: fn(&(f32, f32)) -> f32| {
        let mut q: Vec<f32> = v.iter().map(f).collect();
        quantile(&mut q, 0.5)
    };
    let dx = mid(right, |p| p.0) - mid(left, |p| p.0);
    if dx < 120.0 {
        return 0.0;
    }
    ((mid(right, |p| p.1) - mid(left, |p| p.1)) / dx).clamp(-0.08, 0.08)
}

/// Where the writing of a ruled row runs: (a column, the baseline there, the slope),
/// from the strokes first given to the row. `None` when they are too few to say.
fn run_of(paths: &[Path], members: &[usize], pitch: f32) -> Option<(f32, f32, f32)> {
    // Strokes big enough to be letters; their lower ends are on the baseline, mostly.
    let body: Vec<(f32, f32)> = members
        .iter()
        .map(|&i| &paths[i])
        .filter(|p| p.h() > 0.25 * pitch)
        .map(|p| ((p.x0 + p.x1) / 2.0, p.y1))
        .collect();
    if body.len() < 3 {
        return None;
    }
    let slope = slope_of(&body);
    let mut xs: Vec<f32> = body.iter().map(|p| p.0).collect();
    let x_mid = quantile(&mut xs, 0.5);
    let mut ys: Vec<f32> = body.iter().map(|p| p.1 - slope * (p.0 - x_mid)).collect();
    Some((x_mid, quantile(&mut ys, 0.4), slope))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(pts: &[(i32, i32)]) -> Stroke {
        Stroke {
            pts: pts.iter().map(|p| (p.0 as i16, p.1 as i16)).collect(),
        }
    }

    /// A box of a letter standing on `base`, `h` high.
    fn letter(x: i32, base: i32, w: i32, h: i32) -> Stroke {
        stroke(&[
            (x, base),
            (x, base - h),
            (x + w, base - h),
            (x + w, base),
            (x, base),
        ])
    }

    #[test]
    #[allow(clippy::vec_init_then_push)]
    fn rows_atoms_and_sizes() {
        let p = 84;
        let mut s = Vec::new();
        // row 0: three letters; the second has a dot over it and a bar across it
        s.push(letter(100, p, 20, 50));
        s.push(letter(140, p, 20, 30));
        s.push(stroke(&[(150, p - 45)]));
        s.push(stroke(&[(135, p - 15), (165, p - 15)]));
        s.push(letter(180, p, 20, 30));
        s.push(letter(210, p, 20, 30));
        // a comma hanging under the line stays in row 0
        s.push(stroke(&[(240, p - 2), (236, p + 8)]));
        // row 2
        s.push(letter(100, 3 * p, 20, 50));
        let page = PageInk::new(&s, 825.0, p as f32);
        assert_eq!(page.lines.len(), 2);
        let l = &page.lines[0];
        assert_eq!((l.row, l.rows), (0, 1));
        assert_eq!(l.atoms.len(), 5);
        assert_eq!(l.atoms[1].strokes.len(), 3);
        assert_eq!(l.baseline, p as f32);
        assert_eq!(l.cap, 50.0);
        assert_eq!(l.xh, 30.0);
        assert_eq!(page.lines[1].row, 2);
    }

    #[test]
    fn underline_crossing_out_and_rule() {
        let p = 84;
        let mut s = Vec::new();
        for i in 0..6 {
            s.push(letter(100 + 40 * i, p, 25, 45));
        }
        s.push(stroke(&[(95, p + 10), (230, p + 12)]));
        s.push(stroke(&[(220, p - 22), (330, p - 20), (345, p - 24)]));
        s.push(stroke(&[(60, 3 * p - 30), (700, 3 * p - 28)]));
        let page = PageInk::new(&s, 825.0, p as f32);
        assert_eq!(page.lines.len(), 2);
        assert_eq!(page.lines[0].atoms.len(), 6);
        assert_eq!(
            page.lines[0].marks,
            vec![Mark::Under(95.0, 230.0), Mark::Through(220.0, 345.0)]
        );
        assert!(page.lines[1].rule);
        assert_eq!(page.lines[1].row, 2);
    }

    #[test]
    fn big_writing_takes_two_rows() {
        let p = 84;
        let mut s = Vec::new();
        for i in 0..4 {
            s.push(letter(100 + 90 * i, 2 * p, 60, 130));
        }
        s.push(letter(100, 3 * p, 20, 45));
        s.push(letter(140, 3 * p, 20, 45));
        let page = PageInk::new(&s, 825.0, p as f32);
        assert_eq!(page.lines.len(), 2);
        assert_eq!((page.lines[0].row, page.lines[0].rows), (0, 2));
        assert_eq!(page.lines[0].cap, 130.0);
        assert_eq!(page.lines[1].row, 2);
    }

    #[test]
    fn a_line_that_sinks_keeps_its_comma() {
        let p = 84;
        let mut s = Vec::new();
        // twelve letters sinking 30 dots over the width of the page, and a comma after
        // the last, which hangs lower than where the ruling puts the next row
        for i in 0..12 {
            s.push(letter(60 + 55 * i, p + (30 * i) / 11, 30, 40));
        }
        s.push(stroke(&[
            (60 + 55 * 11 + 40, p + 30),
            (60 + 55 * 11 + 37, p + 44),
        ]));
        // the row below: its letters, on the ruling
        for i in 0..6 {
            s.push(letter(60 + 55 * i, 2 * p, 30, 40));
        }
        let page = PageInk::new(&s, 825.0, p as f32);
        assert_eq!(page.lines.len(), 2);
        assert_eq!(page.lines[0].atoms.len(), 13);
        assert_eq!(page.lines[1].atoms.len(), 6);
        let l = &page.lines[0];
        assert!(l.slope > 0.03 && l.slope < 0.06, "{}", l.slope);
        // the baseline is where the letters stand, at both ends
        assert!((l.base_at(60.0) - p as f32).abs() < 5.0);
        assert!((l.base_at(680.0) - (p + 30) as f32).abs() < 5.0);
    }

    #[test]
    fn a_big_letter_of_three_strokes_is_one() {
        let p = 84;
        let mut s = Vec::new();
        // an R twice as big: its stem, its bowl (which lies in the upper row) and its leg
        s.push(stroke(&[(100, 50), (100, 2 * p)]));
        s.push(stroke(&[(100, 50), (190, 60), (185, 110), (104, 114)]));
        s.push(stroke(&[(104, 114), (190, 2 * p)]));
        for i in 0..4 {
            s.push(letter(230 + 100 * i, 2 * p, 70, 100));
        }
        let page = PageInk::new(&s, 825.0, p as f32);
        assert_eq!(page.lines.len(), 1);
        assert_eq!(page.lines[0].atoms.len(), 5);
        assert_eq!(page.lines[0].atoms[0].strokes.len(), 3);
        // A wide letter of the row above that a tall one below reaches up to stays there.
        let mut s = Vec::new();
        for i in 0..5 {
            s.push(letter(100 + 60 * i, p, 50, 50));
            s.push(letter(100 + 60 * i, 2 * p, 30, 80));
        }
        let page = PageInk::new(&s, 825.0, p as f32);
        assert_eq!(page.lines.len(), 2);
        assert_eq!(
            (page.lines[0].atoms.len(), page.lines[1].atoms.len()),
            (5, 5)
        );
        assert_eq!(page.lines[1].cap, 80.0);
    }
}
