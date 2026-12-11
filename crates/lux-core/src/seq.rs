//! The sequencer half of nox: decides what fires each tick, from a drawing, a
//! picture or the automaton, and says so in MIDI.
//!
//! A cell becomes a note: the row is the pitch, the colour the channel and the
//! brightness the velocity. Its place on the grid goes just before, as two
//! controllers, which is how lux finds its chord.

use crate::chord::ChordMap;
use crate::media;
use crate::midi::{self, Msg, CC_X, CC_Y, DRUMS, HELD};
use crate::nox::{EventKind, Nox, MAX_CELLS, MAX_W};
use crate::params::{Values, P};

pub const MAX_PICKS: usize = 8;
const MAX_GATES: usize = 128;
const MAX_HELD: usize = 6;
const MAX_SUNS: usize = 3;
const MAX_TRACKS: usize = 3;
/// The drawn colour that means drums.
const DRUM_COLOUR: u8 = 8;
/// Which drum each row plays, from the bottom: kick, snare, hats, clap, toms, crash.
const KIT: [u8; 8] = [36, 38, 42, 46, 39, 45, 50, 49];

/// The instrument a colour range plays, as set on the spectrum. Drums stay drums.
fn instrument(colour: u8, p: &Values) -> u8 {
    if colour >= DRUM_COLOUR {
        return DRUM_COLOUR;
    }
    p[P::Red as usize + colour as usize].round().clamp(0.0, DRUM_COLOUR as f64) as u8
}

const SCALES: [&[i32]; 4] = [&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], &[0, 2, 4, 5, 7, 9, 11], &[0, 2, 3, 5, 7, 8, 10], &[0, 2, 4, 7, 9]];

/// A spiral core has to survive this many ticks before it sounds.
const CORE_BIRTH: u32 = 24;
/// A real core winds almost every tick, whereas the line where two waves meet
/// only winds as each front passes. Below this seen/age share it isn't a core.
const CORE_DUTY: f64 = 0.75;
const CORE_GRACE: u32 = 4;
const CORE_REACH: i32 = 3;

#[derive(Clone, Copy, Debug, Default)]
struct Track {
    live: bool,
    x: u8,
    y: u8,
    home: (u8, u8),
    charge: i8,
    age: u32,
    seen: u32,
    unseen: u32,
}

#[derive(Clone, Copy, Default)]
struct Pick {
    x: u8,
    y: u8,
    colour: u8,
    level: f32,
    score: f32,
}

#[derive(Clone, Copy)]
struct Gate {
    ch: u8,
    note: u8,
    left: u32,
}

#[derive(Clone, Copy, PartialEq)]
struct Held {
    x: u8,
    y: u8,
    note: u8,
}

pub struct Sequencer {
    pub out: Vec<Msg>,
    gates: Vec<Gate>,
    held: Vec<Held>,
    tracks: [Track; MAX_TRACKS],
    lit: Box<[bool; MAX_CELLS]>,
}

/// Which semitone above the base a row plays.
fn row_offset(row: usize, scale: usize) -> i32 {
    if scale == 0 {
        return 0;
    }
    let s = SCALES[(scale - 1).min(SCALES.len() - 1)];
    (row / s.len()) as i32 * 12 + s[row % s.len()]
}

impl Sequencer {
    pub fn new() -> Self {
        Self {
            out: Vec::with_capacity(1024),
            gates: Vec::with_capacity(MAX_GATES),
            held: Vec::with_capacity(MAX_HELD),
            tracks: [Track::default(); MAX_TRACKS],
            lit: Box::new([false; MAX_CELLS]),
        }
    }

    fn send(&mut self, m: Msg) {
        if self.out.len() < self.out.capacity() {
            self.out.push(m);
        }
    }

    /// End every note that is sounding. The messages land in `out`.
    pub fn release(&mut self) {
        self.out.clear();
        for i in 0..self.gates.len() {
            let g = self.gates[i];
            self.send(midi::note_off(g.ch, g.note));
        }
        self.gates.clear();
        for i in 0..self.held.len() {
            let h = self.held[i];
            self.send(midi::note_off(HELD, h.note));
        }
        self.held.clear();
        self.tracks = [Track::default(); MAX_TRACKS];
        self.lit.fill(false);
    }

    fn note_for(&self, y: usize, h: usize, p: &Values) -> u8 {
        let row = h.saturating_sub(1 + y);
        let mut offset = row_offset(row, p[P::Scale as usize] as usize);
        let octs = p[P::Octs as usize] as i32;
        if octs > 0 {
            offset %= 12 * octs;
        }
        (p[P::Base as usize] as i32 + offset).clamp(0, 127) as u8
    }

    fn place(&mut self, ch: u8, x: usize, y: usize, nox: &Nox) {
        self.send(midi::cc(ch, CC_X, midi::to_cc(x, nox.w)));
        self.send(midi::cc(ch, CC_Y, midi::to_cc(y, nox.h)));
    }

    fn fire(&mut self, pick: Pick, nox: &Nox, p: &Values) {
        let (x, y) = (pick.x as usize, pick.y as usize);
        let (ch, note) = match instrument(pick.colour, p) {
            DRUM_COLOUR => (DRUMS, KIT[nox.h.saturating_sub(1 + y) % KIT.len()]),
            c => (c, self.note_for(y, nox.h, p)),
        };
        // A note still held is ended first, so its note-off can't cut the new one.
        if let Some(i) = self.gates.iter().position(|g| g.ch == ch && g.note == note) {
            self.gates.swap_remove(i);
            self.send(midi::note_off(ch, note));
        }
        self.place(ch, x, y, nox);
        let (lo, hi) = (p[P::VMin as usize] as f32, p[P::VMax as usize] as f32);
        self.send(midi::note_on(ch, note, (lo + (hi - lo) * pick.level).round().clamp(1.0, 127.0) as u8));
        if self.gates.len() < MAX_GATES {
            self.gates.push(Gate { ch, note, left: p[P::Gate as usize] as u32 });
        } else {
            self.send(midi::note_off(ch, note));
        }
    }

    /// Keep the strongest `poly` firings: bright cells in consonant places.
    fn offer(top: &mut [Pick; MAX_PICKS], n: &mut usize, poly: usize, map: &ChordMap, x: u8, y: u8, colour: u8, level: f32) {
        if x as usize >= map.w || y as usize >= map.h {
            return;
        }
        let shade = map.shade[y as usize * map.w + x as usize] as f32;
        let score = level * (1.0 + shade);
        let pick = Pick { x, y, colour, level, score };
        if *n < poly {
            top[*n] = pick;
            *n += 1;
        } else if let Some(lowest) = top[..*n].iter_mut().min_by(|a, b| a.score.total_cmp(&b.score)) {
            if score > lowest.score {
                *lowest = pick;
            }
        }
    }

    fn read(&mut self, nox: &Nox, media: Option<&[u8; MAX_CELLS]>, map: &ChordMap, p: &Values, poly: usize, top: &mut [Pick; MAX_PICKS], n: &mut usize) {
        let need = (p[P::Thr as usize] * 31.0).ceil() as u8;
        let sweep = p[P::Read as usize] < 0.5;
        let head = (nox.tick as usize).wrapping_sub(1) % nox.w;
        for y in 0..nox.h {
            for x in 0..nox.w {
                let i = y * MAX_W + x;
                let (level, colour) = match media {
                    Some(input) => (media::level(input[i]), media::channel(input[i])),
                    None => match nox.get(x, y) {
                        g @ b'0'..=b'8' => (31, g - b'0'),
                        _ => (0, 0),
                    },
                };
                let active = level >= need && level > 0;
                let fires = if sweep { x == head && active } else { active && !self.lit[i] };
                self.lit[i] = active;
                if fires {
                    Self::offer(top, n, poly, map, x as u8, y as u8, colour, level as f32 / 31.0);
                }
            }
        }
    }

    fn track_vortices(&mut self, nox: &Nox) {
        for t in self.tracks.iter_mut().filter(|t| t.live) {
            t.unseen += 1;
            t.age += 1;
        }
        let (w, h) = (nox.w as i32, nox.h as i32);
        for v in &nox.vortices {
            let hit = self.tracks.iter_mut().find(|t| {
                let dx = (t.x as i32 - v.x as i32).rem_euclid(w);
                let dy = (t.y as i32 - v.y as i32).rem_euclid(h);
                t.live && t.charge == v.charge && dx.min(w - dx) <= CORE_REACH && dy.min(h - dy) <= CORE_REACH
            });
            if let Some(t) = hit {
                t.x = v.x;
                t.y = v.y;
                t.unseen = 0;
                t.seen += 1;
            } else if let Some(t) = self.tracks.iter_mut().find(|t| !t.live) {
                *t = Track { live: true, x: v.x, y: v.y, home: (v.x, v.y), charge: v.charge, ..Track::default() };
            }
        }
        for t in self.tracks.iter_mut() {
            if t.unseen > CORE_GRACE {
                t.live = false;
            }
        }
    }

    /// Suns and spiral cores are notes held for as long as they exist.
    fn update_held(&mut self, nox: &Nox, p: &Values) {
        let mut want = [Held { x: 0, y: 0, note: 0 }; MAX_HELD];
        let mut n = 0;
        let mut add = |seq: &Self, x: usize, y: usize| {
            let note = seq.note_for(y, nox.h, p);
            if n < MAX_HELD && !want[..n].iter().any(|h| h.note == note) {
                want[n] = Held { x: x as u8, y: y as u8, note };
                n += 1;
            }
        };
        let mut suns = 0;
        'scan: for y in 0..nox.h {
            for x in 0..nox.w {
                if nox.get(x, y) == b'@' {
                    add(self, x, y);
                    suns += 1;
                    if suns == MAX_SUNS {
                        break 'scan;
                    }
                }
            }
        }
        self.track_vortices(nox);
        for t in self.tracks {
            if t.live && t.age >= CORE_BIRTH && t.seen as f64 >= t.age as f64 * CORE_DUTY {
                add(self, t.home.0 as usize, t.home.1 as usize);
            }
        }
        let want = &want[..n];
        let mut i = 0;
        while i < self.held.len() {
            let h = self.held[i];
            if want.contains(&h) {
                i += 1;
            } else {
                self.held.swap_remove(i);
                self.send(midi::note_off(HELD, h.note));
            }
        }
        for h in want {
            if !self.held.contains(h) {
                self.held.push(*h);
                self.place(HELD, h.x as usize, h.y as usize, nox);
                self.send(midi::note_on(HELD, h.note, 100));
            }
        }
    }

    /// `media` is a picture's cells. Without one, the grid's own digits are read.
    pub fn tick(&mut self, nox: &Nox, media: Option<&[u8; MAX_CELLS]>, automaton: bool, map: &ChordMap, p: &Values) {
        self.out.clear();
        let mut i = 0;
        while i < self.gates.len() {
            self.gates[i].left -= 1;
            if self.gates[i].left == 0 {
                let g = self.gates.swap_remove(i);
                self.send(midi::note_off(g.ch, g.note));
            } else {
                i += 1;
            }
        }

        let poly = (p[P::Poly as usize] as usize).clamp(1, MAX_PICKS);
        let mut top = [Pick::default(); MAX_PICKS];
        let mut n = 0;
        if automaton {
            self.update_held(nox, p);
            for e in &nox.events {
                let (colour, level) = if e.kind == EventKind::Ear { (3, 0.9) } else { (1, 0.55) };
                Self::offer(&mut top, &mut n, poly, map, e.x, e.y, colour, level);
            }
        } else {
            while let Some(h) = self.held.pop() {
                self.send(midi::note_off(HELD, h.note));
            }
            self.read(nox, media, map, p, poly, &mut top, &mut n);
        }
        for pick in &top[..n] {
            self.fire(*pick, nox, p);
        }
    }
}

impl Default for Sequencer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_climb_the_scale() {
        assert_eq!((0..7).map(|r| row_offset(r, 4)).collect::<Vec<_>>(), [0, 2, 4, 7, 9, 12, 14]);
        assert_eq!(row_offset(13, 1), 13);
        assert_eq!(row_offset(9, 0), 0);
    }

    #[test]
    fn the_spectrum_picks_the_instrument() {
        let mut p = crate::params::defaults();
        assert_eq!((0..9).map(|c| instrument(c, &p)).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        p[P::Red as usize] = 5.0;
        p[P::Blue as usize] = 8.0;
        assert_eq!(instrument(0, &p), 5);
        assert_eq!(instrument(5, &p), DRUM_COLOUR);
        assert_eq!(instrument(DRUM_COLOUR, &p), DRUM_COLOUR);
    }
}
