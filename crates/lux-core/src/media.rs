//! Turns a picture into grid cells. Each cell is divided into `sub` x `sub`
//! pixels: their brightness gives its activation, and the colour range holding
//! the most colour gives its channel.

use crate::params::{Values, P};

pub const CHANNELS: usize = 8;
pub const GREY: u8 = 7;

/// Packs into one byte: low 5 bits level (0..=31), high 3 bits channel.
#[inline]
pub fn pack(level: u8, channel: u8) -> u8 {
    level.min(31) | (channel << 5)
}

#[inline]
pub fn level(b: u8) -> u8 {
    b & 31
}

#[inline]
pub fn channel(b: u8) -> u8 {
    b >> 5
}

/// Where each colour range begins on the hue circle, and how grey is grey.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hues {
    /// Degrees where red, orange, yellow, green, cyan, blue and violet begin.
    /// Each range runs on to the next start round the circle, in any order.
    pub start: [f32; 7],
    /// Saturation below which a pixel is grey.
    pub grey: f32,
}

impl Default for Hues {
    fn default() -> Self {
        Self { start: [345.0, 15.0, 45.0, 75.0, 165.0, 200.0, 260.0], grey: 0.2 }
    }
}

impl Hues {
    pub fn from_params(p: &Values) -> Self {
        let order = [P::HRed, P::HOrange, P::HYellow, P::HGreen, P::HCyan, P::HBlue, P::HViolet];
        Self { start: order.map(|i| p[i as usize] as f32), grey: p[P::GreySat as usize] as f32 }
    }

    /// The range holding hue `h`: the one that began most recently going round.
    pub fn range(&self, h: f32) -> u8 {
        let mut best = 0u8;
        let mut gap = f32::MAX;
        for (c, &s) in self.start.iter().enumerate() {
            let d = (h - s).rem_euclid(360.0);
            if d < gap {
                gap = d;
                best = c as u8;
            }
        }
        best
    }
}

/// Hue in degrees of a pixel that has some colour.
fn hue(r: f32, g: f32, b: f32, max: f32, min: f32) -> f32 {
    let d = max - min;
    if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    }
}

/// `rgb` is `w*sub` by `h*sub` packed RGB. Fills `cells` (w*h) and `mean` (w*h*3).
pub fn analyse(rgb: &[u8], w: usize, h: usize, sub: usize, hues: &Hues, cells: &mut [u8], mean: &mut [u8]) {
    let stride = w * sub * 3;
    for y in 0..h {
        for x in 0..w {
            let mut weight = [0f32; CHANNELS];
            let (mut sum, mut tr, mut tg, mut tb) = (0f32, 0u32, 0u32, 0u32);
            for sy in 0..sub {
                let row = (y * sub + sy) * stride;
                for sx in 0..sub {
                    let i = row + (x * sub + sx) * 3;
                    let (ri, gi, bi) = (rgb[i], rgb[i + 1], rgb[i + 2]);
                    tr += ri as u32;
                    tg += gi as u32;
                    tb += bi as u32;
                    let (r, g, b) = (ri as f32 / 255.0, gi as f32 / 255.0, bi as f32 / 255.0);
                    let max = r.max(g).max(b);
                    let min = r.min(g).min(b);
                    sum += max;
                    let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
                    if sat < hues.grey || max == min {
                        weight[GREY as usize] += max * 0.5;
                    } else {
                        weight[hues.range(hue(r, g, b, max, min)) as usize] += max * sat;
                    }
                }
            }
            let n = (sub * sub) as f32;
            let ch = (0..CHANNELS).max_by(|a, b| weight[*a].total_cmp(&weight[*b])).unwrap_or(0) as u8;
            cells[y * w + x] = pack((sum / n * 31.0).round() as u8, ch);
            let m = &mut mean[(y * w + x) * 3..(y * w + x) * 3 + 3];
            m[0] = (tr / n as u32) as u8;
            m[1] = (tg / n as u32) as u8;
            m[2] = (tb / n as u32) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(rgb: [u8; 3]) -> u8 {
        let px: Vec<u8> = rgb.iter().cycle().take(16 * 3).cloned().collect();
        let (mut c, mut m) = ([0u8; 1], [0u8; 3]);
        analyse(&px, 1, 1, 4, &Hues::default(), &mut c, &mut m);
        c[0]
    }

    #[test]
    fn colour_ranges_pick_the_channel() {
        assert_eq!(channel(one([255, 0, 0])), 0);
        assert_eq!(channel(one([255, 140, 0])), 1);
        assert_eq!(channel(one([240, 240, 0])), 2);
        assert_eq!(channel(one([0, 255, 0])), 3);
        assert_eq!(channel(one([0, 240, 255])), 4);
        assert_eq!(channel(one([0, 0, 255])), 5);
        assert_eq!(channel(one([180, 0, 255])), 6);
        assert_eq!(channel(one([200, 200, 200])), GREY);
    }

    #[test]
    fn the_ranges_can_move() {
        // Pure yellow sits at 60 degrees: move green's start below it.
        let mut hues = Hues::default();
        hues.start[3] = 55.0;
        let px: Vec<u8> = [240u8, 240, 0].iter().cycle().take(16 * 3).cloned().collect();
        let (mut c, mut m) = ([0u8; 1], [0u8; 3]);
        analyse(&px, 1, 1, 4, &hues, &mut c, &mut m);
        assert_eq!(channel(c[0]), 3);
        // Grey takes a pale colour once the bar is raised.
        hues.grey = 0.6;
        let px: Vec<u8> = [255u8, 150, 150].iter().cycle().take(16 * 3).cloned().collect();
        analyse(&px, 1, 1, 4, &hues, &mut c, &mut m);
        assert_eq!(channel(c[0]), GREY);
        assert_eq!(Hues::from_params(&crate::params::defaults()), Hues::default());
    }

    #[test]
    fn brightness_is_the_activation() {
        assert_eq!(level(one([0, 0, 0])), 0);
        assert_eq!(level(one([255, 0, 0])), 31);
        assert!(level(one([128, 0, 0])) < 20);
    }

    #[test]
    fn the_dominant_colour_of_a_cell_wins() {
        // Three quarters blue, one quarter red.
        let mut px = vec![];
        for i in 0..16 {
            px.extend_from_slice(if i % 4 == 0 { &[255, 0, 0] } else { &[0, 0, 255] });
        }
        let (mut c, mut m) = ([0u8; 1], [0u8; 3]);
        analyse(&px, 1, 1, 4, &Hues::default(), &mut c, &mut m);
        assert_eq!(channel(c[0]), 5);
    }
}
