//! Lux: the harmonizer. A note comes in and a chord goes out, built on that
//! note. The chord's shape is a place on the plane: each cell belongs to one
//! peak, and snap slides it onto that peak's exact ratios.
//!
//! The place comes from controllers 74 and 71, which nox sends before each note
//! and any other source may send too. Until they arrive, the shu and shv knobs
//! choose it. Exact pitches go to `tones`. MIDI has no room for them, so `out`
//! carries the nearest notes.

use crate::chord::ChordMap;
use crate::midi::{self, Msg, CC_X, CC_Y, DRUMS, HELD};
use crate::params::{Values, P};
use std::f64::consts::TAU;
use std::sync::Arc;

pub const MAX_PEAKS: usize = 512;
pub const MAX_PLAYED: usize = 8;
const UNSET: u8 = 255;
const MAX_TONES: usize = 3;

#[derive(Clone, Copy, Debug, Default)]
pub struct Played {
    pub x: u8,
    pub y: u8,
    pub channel: u8,
    pub a: u16,
    pub b: u16,
    pub c: u16,
}

struct Shape {
    first: f64,
    second: f64,
    peak: usize,
    a: u32,
    b: u32,
    c: u32,
}

/// One tone starting or stopping, at its exact pitch.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub ch: u8,
    /// The nearest MIDI note, which also identifies the tone at its note-off.
    pub id: u8,
    pub on: bool,
    pub freq: f64,
    pub level: f64,
    pub pan: f64,
    pub p: u32,
    pub q: u32,
}

pub struct Lux {
    pub map: Arc<ChordMap>,
    pub played: [Played; MAX_PLAYED],
    pub n_played: usize,
    /// Notes that have landed on each peak.
    pub hits: Box<[u32; MAX_PEAKS]>,
    pub tones: Vec<Tone>,
    pub out: Vec<Msg>,
    place: [[u8; 2]; 16],
    /// For each note being held in: the notes it started.
    sounding: Box<[[[u8; MAX_TONES]; 128]; 16]>,
    /// How many chords hold each outgoing note, so one can't end another's.
    holders: Box<[[u8; 128]; 16]>,
}

impl Lux {
    pub fn new(map: Arc<ChordMap>) -> Self {
        Self {
            map,
            played: [Played::default(); MAX_PLAYED],
            n_played: 0,
            hits: Box::new([0; MAX_PEAKS]),
            tones: Vec::with_capacity(64),
            out: Vec::with_capacity(64),
            place: [[UNSET; 2]; 16],
            sounding: Box::new([[[UNSET; MAX_TONES]; 128]; 16]),
            holders: Box::new([[0; 128]; 16]),
        }
    }

    pub fn reset(&mut self) {
        self.n_played = 0;
        self.hits.fill(0);
        self.forget_places();
        for ch in self.sounding.iter_mut() {
            ch.fill([UNSET; MAX_TONES]);
        }
        self.holders.fill([0; 128]);
    }

    /// Back to the knobs, until a source sends a place again.
    pub fn forget_places(&mut self) {
        self.place = [[UNSET; 2]; 16];
    }

    pub fn begin_tick(&mut self) {
        self.n_played = 0;
    }

    /// The two upper tones of a cell, as ratios to the note.
    fn shape(&self, x: usize, y: usize, snap: f64) -> Option<Shape> {
        let m = &self.map;
        if x >= m.w || y >= m.h {
            return None;
        }
        let index = m.owner[y * m.w + x] as usize;
        let p = m.peaks.get(index)?;
        let (u, v) = m.at(x, y);
        let slide = |raw: f64, n: u16| {
            let exact = n as f64 / p.a as f64;
            if snap >= 1.0 {
                exact
            } else {
                2f64.powf(raw * (1.0 - snap) + exact.log2() * snap)
            }
        };
        Some(Shape { first: slide(u, p.b), second: slide(v, p.c), peak: index, a: p.a as u32, b: p.b as u32, c: p.c as u32 })
    }

    fn cell(&self, ch: u8, p: &Values) -> (usize, usize) {
        let (w, h) = (self.map.w, self.map.h);
        let [cx, cy] = self.place[ch as usize];
        let x = if cx != UNSET { midi::from_cc(cx, w) } else { (p[P::ShU as usize] * (w - 1) as f64).round() as usize };
        let y = if cy != UNSET { midi::from_cc(cy, h) } else { ((1.0 - p[P::ShV as usize]) * (h - 1) as f64).round() as usize };
        (x, y)
    }

    /// Take one message. Results are left in `tones` and `out`.
    pub fn feed(&mut self, m: Msg, p: &Values) {
        self.tones.clear();
        self.out.clear();
        let ch = m[0] & 15;
        match m[0] & 0xF0 {
            0x90 if m[2] > 0 => self.note_on(ch, m[1], m[2], p),
            0x80 | 0x90 => self.note_off(ch, m[1]),
            0xB0 if m[1] == CC_X => self.place[ch as usize][0] = m[2],
            0xB0 if m[1] == CC_Y => self.place[ch as usize][1] = m[2],
            _ => self.out.push(m),
        }
    }

    fn start(&mut self, ch: u8, from: u8, slot: usize, freq: f64, vel: f64, level: f64, pan: f64, ratio: (u32, u32)) {
        let Some(id) = midi::nearest(freq) else { return };
        self.sounding[ch as usize][from as usize][slot] = id;
        let held = &mut self.holders[ch as usize][id as usize];
        *held = held.saturating_add(1);
        self.out.push(midi::note_on(ch, id, (vel.round() as u8).clamp(1, 127)));
        self.tones.push(Tone { ch, id, on: true, freq, level, pan, p: ratio.0, q: ratio.1 });
    }

    fn note_on(&mut self, ch: u8, note: u8, vel: u8, p: &Values) {
        self.note_off(ch, note);
        let root = midi::freq(note as f64);
        if ch == DRUMS {
            self.start(ch, note, 0, root, vel as f64, vel as f64 / 127.0, 0.0, (0, 0));
            return;
        }
        let (x, y) = self.cell(ch, p);
        let Some(s) = self.shape(x, y, p[P::Snap as usize]) else { return };
        let level = 0.14 + 0.2 * vel as f64 / 127.0;
        let pan = (TAU * y as f64 / self.map.h as f64).sin() * 0.35;
        let dry = p[P::Dry as usize];

        let mut struck = [0f64; MAX_TONES];
        let mut n = 0;
        if dry > 0.0 {
            self.start(ch, note, n, root, vel as f64 * dry, level * dry, pan, (1, 1));
            struck[n] = root;
            n += 1;
        }
        // A held note keeps to one tone above it, so a few of them stay clear.
        let uppers = [(s.first, s.b), (s.second, s.c)];
        for (ratio, top) in &uppers[..if ch == HELD { 1 } else { 2 }] {
            let f = root * ratio;
            // A tone already in the chord, or the note itself, adds nothing.
            let same = struck[..n].iter().any(|t| (1200.0 * (t / f).log2()).abs() < 15.0);
            if !same && (ratio - 1.0).abs() > 1e-6 {
                self.start(ch, note, n, f, vel as f64, level, pan, (*top, s.a));
                struck[n] = f;
                n += 1;
            }
        }
        self.hits[s.peak] += 1;
        if self.n_played < MAX_PLAYED {
            self.played[self.n_played] = Played { x: x as u8, y: y as u8, channel: ch, a: s.a as u16, b: s.b as u16, c: s.c as u16 };
            self.n_played += 1;
        }
    }

    fn note_off(&mut self, ch: u8, note: u8) {
        let slots = std::mem::replace(&mut self.sounding[ch as usize][note as usize], [UNSET; MAX_TONES]);
        for id in slots.into_iter().filter(|id| *id != UNSET) {
            self.tones.push(Tone { ch, id, on: false, freq: 0.0, level: 0.0, pan: 0.0, p: 0, q: 0 });
            let held = &mut self.holders[ch as usize][id as usize];
            *held = held.saturating_sub(1);
            if *held == 0 {
                self.out.push(midi::note_off(ch, id));
            }
        }
    }
}
