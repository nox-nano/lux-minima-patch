//! The MIDI that runs between the modules and out of the virtual ports.

pub type Msg = [u8; 3];

/// Channel 10 in MIDI's own counting: the drum kit, which lux passes through.
pub const DRUMS: u8 = 9;
/// Channel 16: notes that ring until their note-off, on a pure tone.
pub const HELD: u8 = 15;

/// Where on the chord plane a note sits, sent just before it.
pub const CC_X: u8 = 74;
pub const CC_Y: u8 = 71;
const ALL_NOTES_OFF: u8 = 123;

/// Ports that send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    Nox,
    Lux,
}

/// Ports that receive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum In {
    Lux,
    Vox,
}

pub fn note_on(ch: u8, note: u8, vel: u8) -> Msg {
    [0x90 | ch, note, vel]
}

pub fn note_off(ch: u8, note: u8) -> Msg {
    [0x80 | ch, note, 0]
}

pub fn cc(ch: u8, number: u8, value: u8) -> Msg {
    [0xB0 | ch, number, value]
}

pub fn all_notes_off(ch: u8) -> Msg {
    cc(ch, ALL_NOTES_OFF, 0)
}

pub fn is_note(m: Msg) -> bool {
    matches!(m[0] & 0xF0, 0x80 | 0x90)
}

/// Equal temperament at A440.
pub fn freq(note: f64) -> f64 {
    440.0 * 2f64.powf((note - 69.0) / 12.0)
}

/// The nearest MIDI note to a frequency, or None off the end of the keyboard.
pub fn nearest(freq: f64) -> Option<u8> {
    let n = (69.0 + 12.0 * (freq / 440.0).log2()).round();
    (0.0..=127.0).contains(&n).then_some(n as u8)
}

/// A cell coordinate as a controller value, and back. Grids are at most 128
/// wide, so no two cells share a value.
pub fn to_cc(i: usize, n: usize) -> u8 {
    (i * 127 + (n - 1) / 2).checked_div(n - 1).unwrap_or(0) as u8
}

pub fn from_cc(v: u8, n: usize) -> usize {
    (v as usize * (n - 1) + 63) / 127
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_survives_the_trip_through_a_controller() {
        for n in [4, 24, 48, 64, 96, 127, 128] {
            for i in 0..n {
                assert_eq!(from_cc(to_cc(i, n), n), i, "{i} of {n}");
            }
        }
    }

    #[test]
    fn pitch_conversions_agree() {
        assert_eq!(nearest(freq(60.0)), Some(60));
        assert_eq!(nearest(freq(60.0) * 1.5), Some(67));
        assert_eq!(nearest(30_000.0), None);
    }
}
