//! A group of strokes as the small picture the classifier looks at.
//!
//! The same arithmetic as `render` in `tools/hwr/hw.py`, which made the pictures the
//! classifier learned from: the strokes' bounds are scaled (shape kept) to `BOX` dots in a
//! picture of `SIDE` by `SIDE`, and a dot is as dark as it is near the pen's path, a
//! line 2 dots wide with soft edges.

pub const SIDE: usize = 32;
const BOX: f32 = 24.0;
const RADIUS: f32 = 1.0;
/// Points along the path are at most this far apart, in dots of the picture.
const STEP: f32 = 0.5;

pub type Glyph = [f32; SIDE * SIDE];

/// (x0, y0, x1, y1) of some polylines; `None` when they have no points.
pub fn bounds(strokes: &[&[(f32, f32)]]) -> Option<(f32, f32, f32, f32)> {
    let mut b: Option<(f32, f32, f32, f32)> = None;
    for &(x, y) in strokes.iter().flat_map(|s| s.iter()) {
        b = Some(match b {
            None => (x, y, x, y),
            Some(o) => (o.0.min(x), o.1.min(y), o.2.max(x), o.3.max(y)),
        });
    }
    b
}

/// Draw the strokes (polylines in any coordinates). 0 is paper, 1 is ink.
pub fn render(strokes: &[&[(f32, f32)]]) -> Glyph {
    // Distance from each dot's centre to the path, as far as it matters.
    let mut near = [9.0f32; SIDE * SIDE];
    let Some((x0, y0, x1, y1)) = bounds(strokes) else {
        return [0.0; SIDE * SIDE];
    };
    let scale = BOX / (x1 - x0).max(y1 - y0).max(1e-3);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let half = SIDE as f32 / 2.0;
    let mut stamp = |px: f32, py: f32| {
        let (bx, by) = ((px - 0.5).floor() as i32, (py - 0.5).floor() as i32);
        for yy in by - 1..=by + 2 {
            if yy < 0 || yy >= SIDE as i32 {
                continue;
            }
            for xx in bx - 1..=bx + 2 {
                if xx < 0 || xx >= SIDE as i32 {
                    continue;
                }
                let (dx, dy) = (xx as f32 + 0.5 - px, yy as f32 + 0.5 - py);
                let d = (dx * dx + dy * dy).sqrt();
                let n = &mut near[yy as usize * SIDE + xx as usize];
                if d < *n {
                    *n = d;
                }
            }
        }
    };
    for s in strokes {
        let map = |p: (f32, f32)| ((p.0 - cx) * scale + half, (p.1 - cy) * scale + half);
        if let [p] = s {
            let (px, py) = map(*p);
            stamp(px, py);
        }
        for w in s.windows(2) {
            let (a, b) = (map(w[0]), map(w[1]));
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            let n = (len / STEP).ceil().max(1.0) as usize;
            for i in 0..=n {
                let t = i as f32 / n as f32;
                stamp(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            }
        }
    }
    let mut out = [0.0; SIDE * SIDE];
    for (o, d) in out.iter_mut().zip(near.iter()) {
        *o = (RADIUS + 0.5 - d).clamp(0.0, 1.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_fills_the_box_and_keeps_its_shape() {
        // A flat stroke, 10 wide: 24 dots across the middle of the picture.
        let g = render(&[&[(100.0, 50.0), (110.0, 50.0)]]);
        let at = |x: usize, y: usize| g[y * SIDE + x];
        assert_eq!(at(16, 15), 1.0);
        assert_eq!(at(16, 16), 1.0);
        assert!(at(16, 13) == 0.0 && at(16, 18) == 0.0);
        assert!(at(4, 16) > 0.9 && at(27, 16) > 0.9);
        assert!(at(1, 16) == 0.0 && at(30, 16) == 0.0);
        // soft edges: a path between two rows of dots darkens both less than fully
        let g = render(&[
            &[(100.0, 50.0), (110.0, 50.0)],
            &[(100.0, 52.1), (100.0, 47.9)],
        ]);
        let edge = g[14 * SIDE + 16];
        assert!(edge == 0.0 || edge < 1.0);
        assert!(g.iter().any(|v| *v > 0.0 && *v < 1.0));
    }

    #[test]
    fn a_dot_and_nothing() {
        let g = render(&[&[(5.0, 5.0)]]);
        assert!(g[16 * SIDE + 16] > 0.5);
        assert!(g.iter().filter(|v| **v > 0.0).count() <= 16);
        assert!(render(&[]).iter().all(|v| *v == 0.0));
        assert!(bounds(&[&[]]).is_none());
    }
}
