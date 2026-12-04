//! The chord plane: a 2D landscape of harmony.
//!
//! A cell is a chord of three tones: the root and two tones above it, at
//! log2 ratios (u, v). Each relation is a row of whole numbers (i, j, l), and
//! beats at |i f1 + j f2 + l f3|, measured in the chord's geometric mean. The
//! field sums the winding time of every relation:
//!
//! ```text
//! S(u, v) = sum over rows of  1 / (|i + j 2^u + l 2^v| / g + eps)
//! ```
//!
//! Each relation is a line across the plane. Where many cross there is a peak:
//! a chord such as 4:5:6. A cell belongs to the peak that dominates it, the 2D
//! form of harmonic entropy's domains, and that is how a cell finds its harmony.

use crate::lux::MAX_PEAKS;

pub fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Primitive relations through the chord x:y:z, up to sign, with each coefficient within `bound`.
pub fn lines_through(chord: [u32; 3], bound: i32) -> u32 {
    let [x, y, z] = chord.map(|v| v as i32);
    let mut n = 0;
    for i in -bound..=bound {
        for j in -bound..=bound {
            let rest = i * x + j * y;
            if rest % z != 0 {
                continue;
            }
            let l = -rest / z;
            if l.abs() > bound || (i, j, l) == (0, 0, 0) {
                continue;
            }
            let g = gcd(gcd(i.unsigned_abs(), j.unsigned_abs()), l.unsigned_abs());
            let first = if i != 0 { i } else if j != 0 { j } else { l };
            if g == 1 && first > 0 {
                n += 1;
            }
        }
    }
    n
}

/// Primitive rows (i, j, l) up to sign, with signs mixed. Rows whose coefficients
/// share a sign never beat slowly, so they only add a floor.
fn relations(bound: i32) -> Vec<[f32; 3]> {
    let mut rows = Vec::new();
    for i in -bound..=bound {
        for j in -bound..=bound {
            for l in -bound..=bound {
                let first = if i != 0 { i } else if j != 0 { j } else { l };
                let mixed = [i, j, l].iter().any(|n| *n > 0) && [i, j, l].iter().any(|n| *n < 0);
                if first > 0 && mixed && gcd(gcd(i.unsigned_abs(), j.unsigned_abs()), l.unsigned_abs()) == 1 {
                    rows.push([i as f32, j as f32, l as f32]);
                }
            }
        }
    }
    rows
}

/// The bottom edge of the plane, where the third tone sits on the root: the
/// field as a curve over `span` octaves, in `n` samples scaled to 0..=1.
pub fn slice(span: f64, k: u32, eps: f64, n: usize) -> Vec<f32> {
    let rows = relations(k as i32);
    let eps = eps as f32;
    let field: Vec<f32> = (0..n)
        .map(|i| {
            let fu = 2f32.powf((span * (i as f64 + 0.5) / n as f64) as f32);
            let g = fu.cbrt();
            rows.iter().map(|r| 1.0 / ((r[0] + r[1] * fu + r[2]).abs() / g + eps)).sum::<f32>().ln()
        })
        .collect();
    let lo = field.iter().cloned().fold(f32::MAX, f32::min);
    let hi = field.iter().cloned().fold(f32::MIN, f32::max);
    field.iter().map(|f| (f - lo) / (hi - lo).max(1e-6)).collect()
}

#[derive(Clone, Copy, Debug)]
pub struct Peak {
    pub a: u16,
    pub b: u16,
    pub c: u16,
    pub u: f32,
    pub v: f32,
    pub lines: u16,
    pub x: u8,
    pub y: u8,
}

#[derive(Debug)]
pub struct ChordMap {
    pub w: usize,
    pub h: usize,
    pub span: f64,
    pub k: u32,
    pub eps: f64,
    /// 0..=7 for each cell, row by row. 7 is the most consonant.
    pub shade: Vec<u8>,
    /// Index into `peaks` for each cell.
    pub owner: Vec<u16>,
    pub peaks: Vec<Peak>,
}

impl ChordMap {
    /// Height of the plane in octaves, so that cells stay square in pitch.
    pub fn v_span(span: f64, w: usize, h: usize) -> f64 {
        span * h as f64 / w as f64
    }

    /// Log ratios at a cell's centre. Row 0 is the top, so unison sits bottom-left.
    pub fn at(&self, x: usize, y: usize) -> (f64, f64) {
        let v_span = Self::v_span(self.span, self.w, self.h);
        (self.span * (x as f64 + 0.5) / self.w as f64, v_span * (1.0 - (y as f64 + 0.5) / self.h as f64))
    }

    pub fn build(w: usize, h: usize, span: f64, k: u32, eps: f64) -> Self {
        let bound = k as i32;
        let v_span = Self::v_span(span, w, h);

        let rows = relations(bound);

        // Candidate chords in lowest terms, tallest first.
        let limit = (k * 3).min(48);
        let (max_b, max_c) = (2f64.powf(span), 2f64.powf(v_span));
        let mut peaks: Vec<Peak> = Vec::new();
        for a in 1..=limit {
            for b in a..=limit {
                for c in a..=limit {
                    if gcd(gcd(a, b), c) != 1 || b as f64 / a as f64 > max_b || c as f64 / a as f64 > max_c {
                        continue;
                    }
                    let lines = lines_through([a, b, c], bound);
                    if lines >= 3 {
                        let (u, v) = ((b as f64 / a as f64).log2(), (c as f64 / a as f64).log2());
                        let x = (u / span * w as f64).min(w as f64 - 1.0) as u8;
                        let y = ((1.0 - v / v_span) * h as f64).clamp(0.0, h as f64 - 1.0) as u8;
                        peaks.push(Peak { a: a as u16, b: b as u16, c: c as u16, u: u as f32, v: v as f32, lines: lines as u16, x, y });
                    }
                }
            }
        }
        peaks.sort_by_key(|p| std::cmp::Reverse(p.lines));
        peaks.truncate(MAX_PEAKS);

        let mut map = Self { w, h, span, k, eps, shade: vec![0; w * h], owner: vec![0; w * h], peaks };
        let eps32 = eps as f32;
        let cell = (span / w as f64) as f32;
        let sigma = (cell * 1.5).max(0.05);
        let mut field = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let (u, v) = map.at(x, y);
                let (fu, fv) = (2f32.powf(u as f32), 2f32.powf(v as f32));
                let g = (fu * fv).cbrt();
                field[y * w + x] = rows.iter().map(|r| 1.0 / ((r[0] + r[1] * fu + r[2] * fv).abs() / g + eps32)).sum::<f32>().ln();

                let mut best = (0usize, f32::MIN);
                for (i, p) in map.peaks.iter().enumerate() {
                    let (du, dv) = (p.u - u as f32, p.v - v as f32);
                    // The third interval counts too, so all three tones are treated alike.
                    let d2 = (du * du + dv * dv + (du - dv) * (du - dv)) * 0.5;
                    let score = (p.lines as f32).ln() - d2 / (2.0 * sigma * sigma);
                    if score > best.1 {
                        best = (i, score);
                    }
                }
                map.owner[y * w + x] = best.0 as u16;
            }
        }

        let lo = field.iter().cloned().fold(f32::MAX, f32::min);
        let hi = field.iter().cloned().fold(f32::MIN, f32::max);
        for (s, f) in map.shade.iter_mut().zip(&field) {
            *s = (((f - lo) / (hi - lo).max(1e-6)).powf(1.5) * 7.99) as u8;
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_rank_as_in_the_video() {
        let lines = |c| lines_through(c, 8);
        assert!(lines([3, 4, 5]) > lines([4, 5, 6]));
        assert!(lines([4, 5, 6]) > lines([10, 12, 15]));
    }

    #[test]
    fn a_cell_on_the_major_triad_belongs_to_it() {
        let m = ChordMap::build(48, 24, 2.0, 8, 0.02);
        let p = m.peaks.iter().find(|p| (p.a, p.b, p.c) == (4, 5, 6)).expect("4:5:6 is a peak");
        let owner = m.peaks[m.owner[p.y as usize * 48 + p.x as usize] as usize];
        assert!(owner.lines >= p.lines, "{owner:?}");
    }

    #[test]
    fn peaks_are_brighter_than_the_ground() {
        let m = ChordMap::build(48, 24, 2.0, 8, 0.02);
        let p = m.peaks.iter().find(|p| (p.a, p.b, p.c) == (4, 5, 6)).unwrap();
        let mean = m.shade.iter().map(|s| *s as f32).sum::<f32>() / m.shade.len() as f32;
        assert!(m.shade[p.y as usize * 48 + p.x as usize] as f32 > mean);
    }

    /// Curve height near a ratio, with `n` samples over two octaves.
    fn near(curve: &[f32], ratio: f64) -> f32 {
        let i = (f64::log2(ratio) / 2.0 * curve.len() as f64) as usize;
        curve[i.saturating_sub(1)..=i + 1].iter().cloned().fold(0.0, f32::max)
    }

    #[test]
    fn the_slice_peaks_on_simple_ratios() {
        let c = slice(2.0, 8, 0.02, 400);
        assert!(c.iter().all(|v| (0.0..=1.0).contains(v)));
        for (simple, rough) in [(1.5, 1.45), (2.0, 1.9), (1.25, 1.22)] {
            assert!(near(&c, simple) > near(&c, rough), "{simple} vs {rough}");
        }
    }

    #[test]
    fn a_smaller_epsilon_sharpens_the_peaks() {
        let contrast = |eps| {
            let c = slice(2.0, 8, eps, 400);
            near(&c, 1.5) - near(&c, 1.45)
        };
        assert!(contrast(0.005) > contrast(0.15));
    }

    #[test]
    fn unison_is_bottom_left() {
        let m = ChordMap::build(48, 24, 2.0, 8, 0.02);
        let (u, v) = m.at(0, 23);
        assert!(u < 0.05 && v < 0.05);
    }
}
