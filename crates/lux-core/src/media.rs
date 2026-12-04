//! Turns a picture into grid cells. Each cell is divided into `sub` x `sub`
//! pixels: their brightness gives its activation, and the colour range holding
//! the most colour gives its channel.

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

/// The colour range of a saturated pixel: red, orange, yellow, green, cyan, blue, violet.
fn hue_range(r: f32, g: f32, b: f32, max: f32, min: f32) -> u8 {
    let d = max - min;
    let h = if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    match h {
        h if !(15.0..345.0).contains(&h) => 0,
        h if h < 45.0 => 1,
        h if h < 75.0 => 2,
        h if h < 165.0 => 3,
        h if h < 200.0 => 4,
        h if h < 260.0 => 5,
        _ => 6,
    }
}

/// `rgb` is `w*sub` by `h*sub` packed RGB. Fills `cells` (w*h) and `mean` (w*h*3).
pub fn analyse(rgb: &[u8], w: usize, h: usize, sub: usize, cells: &mut [u8], mean: &mut [u8]) {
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
                    if sat < 0.2 {
                        weight[GREY as usize] += max * 0.5;
                    } else {
                        weight[hue_range(r, g, b, max, min) as usize] += max * sat;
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
        analyse(&px, 1, 1, 4, &mut c, &mut m);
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
        analyse(&px, 1, 1, 4, &mut c, &mut m);
        assert_eq!(channel(c[0]), 5);
    }
}
