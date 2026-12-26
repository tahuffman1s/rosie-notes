//! The classifier: a small convolutional network that says which character a picture
//! of `raster::SIDE` squared dots shows. Three 3x3 convolutions, each halved by taking
//! the largest of every four, and two full layers. Trained by `tools/hwr/train.py` on
//! NIST Special Database 19 (hand-printed letters and digits) and on handwriting fonts
//! (for the signs the database lacks); the weights are built in (`assets/hwr/model.bin`,
//! written by `tools/hwr/export.py`, one byte a weight).

use super::raster::{Glyph, SIDE};
use std::sync::OnceLock;

static MODEL: &[u8] = include_bytes!("../../assets/hwr/model.bin");

/// The class for two letters taken as one: not a character.
pub const JUNK: char = '\0';
/// The classes for a box drawn by hand, empty and with a tick or a cross in it.
pub const BOX: char = '\u{1}';
pub const TICKED: char = '\u{2}';

struct Layer {
    n_in: usize,
    n_out: usize,
    /// Convolution: [out][in][3][3]. Full: [out][in].
    w: Vec<f32>,
    b: Vec<f32>,
}

pub struct Net {
    pub classes: Vec<char>,
    conv: Vec<Layer>,
    full: Vec<Layer>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn u16(&mut self) -> usize {
        let b = self.take(2);
        u16::from_le_bytes([b[0], b[1]]) as usize
    }
    fn f32s(&mut self, n: usize) -> Vec<f32> {
        let b = self.take(4 * n);
        (0..n)
            .map(|i| f32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]))
            .collect()
    }
    /// A layer: sizes, a scale for each output, the weights as bytes, the biases.
    fn layer(&mut self, taps: usize) -> Layer {
        let (n_in, n_out) = (self.u16(), self.u16());
        let scale = self.f32s(n_out);
        let per = n_in * taps;
        let raw = self.take(n_out * per);
        let w = raw
            .iter()
            .enumerate()
            .map(|(i, v)| *v as i8 as f32 * scale[i / per])
            .collect();
        let b = self.f32s(n_out);
        Layer { n_in, n_out, w, b }
    }
}

impl Net {
    pub fn get() -> &'static Net {
        static N: OnceLock<Net> = OnceLock::new();
        N.get_or_init(|| Net::unpack(MODEL))
    }

    fn unpack(blob: &[u8]) -> Net {
        let mut r = Reader(blob);
        assert_eq!(r.take(4), b"HWR1", "assets/hwr/model.bin is not a model");
        let n = r.u16();
        let classes = r.take(n).iter().map(|b| *b as char).collect();
        let conv = (0..3).map(|_| r.layer(9)).collect();
        let full = (0..2).map(|_| r.layer(1)).collect();
        Net {
            classes,
            conv,
            full,
        }
    }

    /// ln of how likely each class is (in the order of `classes`).
    pub fn classify(&self, glyph: &Glyph) -> Vec<f32> {
        let mut side = SIDE;
        let mut x: Vec<f32> = glyph.to_vec();
        for l in &self.conv {
            x = conv_relu_pool(l, &x, side);
            side /= 2;
        }
        let mut h = full(&self.full[0], &x);
        h.iter_mut().for_each(|v| *v = v.max(0.0));
        let mut out = full(&self.full[1], &h);
        // ln softmax
        let top = out.iter().cloned().fold(f32::MIN, f32::max);
        let sum: f32 = out.iter().map(|v| (v - top).exp()).sum();
        let shift = top + sum.ln();
        out.iter_mut().for_each(|v| *v -= shift);
        out
    }
}

fn full(l: &Layer, x: &[f32]) -> Vec<f32> {
    (0..l.n_out)
        .map(|o| {
            let w = &l.w[o * l.n_in..(o + 1) * l.n_in];
            l.b[o] + w.iter().zip(x).map(|(a, b)| a * b).sum::<f32>()
        })
        .collect()
}

/// A 3x3 convolution of `x` (`n_in` planes of `side` squared, zeros around), negative
/// sums cut to zero, then the largest of every 2x2: `n_out` planes of half the side.
fn conv_relu_pool(l: &Layer, x: &[f32], side: usize) -> Vec<f32> {
    let pad = side + 2;
    // The planes with a border of zeros, so that the sums need no edge cases.
    let mut xin = vec![0.0f32; l.n_in * pad * pad];
    for c in 0..l.n_in {
        for y in 0..side {
            let to = c * pad * pad + (y + 1) * pad + 1;
            xin[to..to + side].copy_from_slice(&x[c * side * side + y * side..][..side]);
        }
    }
    let half = side / 2;
    let mut out = vec![0.0f32; l.n_out * half * half];
    let mut plane = vec![0.0f32; side * side];
    for o in 0..l.n_out {
        plane.fill(l.b[o]);
        for c in 0..l.n_in {
            let w = &l.w[(o * l.n_in + c) * 9..][..9];
            let src = &xin[c * pad * pad..][..pad * pad];
            for (k, wv) in w.iter().enumerate() {
                if *wv == 0.0 {
                    continue;
                }
                let (ky, kx) = (k / 3, k % 3);
                for y in 0..side {
                    let row = &src[(y + ky) * pad + kx..][..side];
                    let dst = &mut plane[y * side..][..side];
                    for (d, s) in dst.iter_mut().zip(row) {
                        *d += wv * s;
                    }
                }
            }
        }
        for y in 0..half {
            for xx in 0..half {
                let i = 2 * y * side + 2 * xx;
                let m = plane[i]
                    .max(plane[i + 1])
                    .max(plane[i + side])
                    .max(plane[i + side + 1]);
                out[o * half * half + y * half + xx] = m.max(0.0);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hwr::raster;

    /// Pictures and the answers the network gave for them where it was trained
    /// (`tools/hwr/export.py`): the same pictures must be drawn here from the same
    /// points, and the same answers come out.
    #[test]
    fn the_answers_it_was_trained_to_give() {
        let blob: &[u8] = include_bytes!("../../tests/fixtures/hwr_vectors.bin");
        let net = Net::get();
        let mut r = Reader(blob);
        let count = r.u16();
        assert!(count >= 8);
        for _ in 0..count {
            let n = r.u16();
            let xy = r.f32s(2 * n);
            // The points are a thinned picture, not a path: each is a stroke of its own.
            let pts: Vec<[(f32, f32); 1]> = (0..n).map(|i| [(xy[2 * i], xy[2 * i + 1])]).collect();
            let strokes: Vec<&[(f32, f32)]> = pts.iter().map(|p| p.as_slice()).collect();
            let want = r.f32s(net.classes.len());
            let got = net.classify(&raster::render(&strokes));
            let best = |v: &[f32]| (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
            assert_eq!(best(&got), best(&want));
            for (g, w) in got.iter().zip(&want) {
                // sure answers to a hundredth; what is as good as impossible may differ more
                assert!((g - w).abs() < 0.02 || (*w < -6.0 && *g < -6.0), "{g} {w}");
            }
        }
        assert!(r.0.is_empty());
    }

    #[test]
    fn classes() {
        let net = Net::get();
        for c in "aZ09?#-".chars() {
            assert!(net.classes.contains(&c), "{c}");
        }
        assert_eq!(net.classes.last(), Some(&JUNK));
        assert!(net.classes.contains(&BOX) && net.classes.contains(&TICKED));
    }
}
