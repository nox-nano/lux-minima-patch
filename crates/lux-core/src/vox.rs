//! Vox: a quadrature voice bank. Each tone goes to the left channel and, a
//! quarter cycle later, to the right, so the stereo pair is one hand going
//! round. Sum several and a vectorscope draws their relation.
//!
//! Each of the eight colour channels has its own instrument, read live from
//! the parameter table, and they meet in one output section.

use crate::lux::Tone;
use crate::midi::{self, Msg, DRUMS, HELD};
use crate::params::{self, Values, CHANNELS, DRUM, F, P};
use std::f64::consts::{PI, TAU};

pub const VOICES: usize = 16;
const HITS: usize = 8;

const TABLE: usize = 4096;
const HARMONICS: usize = 16;
/// Held tones use a plain extra slot: pure, unfiltered, not on the mixer.
const DRONE_CHANNEL: usize = CHANNELS;

/// One period each of sine, triangle, saw and square, all band-limited.
fn tables() -> Vec<Vec<f64>> {
    (0..4)
        .map(|wave| {
            let mut t: Vec<f64> = (0..=TABLE + 1)
                .map(|i| {
                    let th = TAU * i as f64 / TABLE as f64;
                    (1..=HARMONICS)
                        .map(|n| {
                            let k = n as f64;
                            match wave {
                                0 if n == 1 => th.cos(),
                                1 if n % 2 == 1 => (k * th).cos() / (k * k),
                                2 => (k * th).sin() / k,
                                3 if n % 2 == 1 => (k * th).sin() / k,
                                _ => 0.0,
                            }
                        })
                        .sum()
                })
                .collect();
            let peak = t.iter().fold(0f64, |a, b| a.max(b.abs()));
            t.iter_mut().for_each(|v| *v /= peak);
            t
        })
        .collect()
}

/// One period of a table, read at a phase in turns.
#[inline]
fn read(table: &[f64], turns: f64) -> f64 {
    let x = (turns - turns.floor()) * TABLE as f64;
    let i = x as usize;
    let a = table[i];
    a + (table[i + 1] - a) * (x - i as f64)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tag {
    Free,
    Note,
    Drone(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub tag: Tag,
    pub freq: f64,
    pub channel: u8,
    target: f64,
    phase: f64,
    mod_phase: f64,
    pub env: f64,
    attacking: bool,
    level: f64,
    pan: f64,
    /// Filter state: two integrators for each ear.
    svf: [f64; 4],
    pub p: u32,
    pub q: u32,
    keep: bool,
    /// The MIDI channel and note that started it, and whether that note is still down.
    midi: u8,
    id: u8,
    gated: bool,
    /// Pitch before any bend.
    base: f64,
}

const IDLE: Voice = Voice {
    tag: Tag::Free,
    freq: 0.0,
    channel: 0,
    target: 0.0,
    phase: 0.0,
    mod_phase: 0.0,
    env: 0.0,
    attacking: false,
    level: 0.0,
    pan: 0.0,
    svf: [0.0; 4],
    p: 1,
    q: 1,
    keep: false,
    midi: 0,
    id: 0,
    gated: false,
    base: 0.0,
};

#[derive(Clone, Copy, PartialEq)]
enum Kit {
    Off,
    Kick,
    Snare,
    Clap,
    Hat,
    Open,
    Tom,
    Cymbal,
}

/// One drum, sounding.
#[derive(Clone, Copy)]
struct Hit {
    kit: Kit,
    env: f64,
    decay: f64,
    freq: f64,
    phase: f64,
    /// The fall in pitch that makes a kick a kick.
    sweep: f64,
    level: f64,
    low: f64,
    age: f64,
}

const SILENT: Hit = Hit { kit: Kit::Off, env: 0.0, decay: 0.0, freq: 0.0, phase: 0.0, sweep: 0.0, level: 0.0, low: 0.0, age: 0.0 };

/// A channel's settings, turned into what the sample loop needs.
#[derive(Clone, Copy)]
struct Patch {
    on: bool,
    vol: f64,
    wave: usize,
    octave: i32,
    fm: f64,
    fmr: f64,
    attack: f64,
    decay: f64,
    pan: f64,
    send: f64,
    sustain: f64,
    /// Low-pass coefficients, or None when it's wide open.
    lp: Option<[f64; 3]>,
}

const OPEN: Patch = Patch { on: true, vol: 1.0, wave: 0, octave: 0, fm: 0.0, fmr: 1.0, attack: 0.01, decay: 0.999, pan: 0.0, send: 1.0, sustain: 0.0, lp: None };

/// Coefficients of a two-pole state-variable low-pass.
fn lowpass(fc: f64, sr: f64) -> [f64; 3] {
    let g = (PI * fc.min(sr * 0.45) / sr).tan();
    let k = 1.414;
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    [a1, a2, g * a2]
}

#[inline]
fn run_lp(c: &[f64; 3], s1: &mut f64, s2: &mut f64, x: f64) -> f64 {
    let v3 = x - *s2;
    let v1 = c[0] * *s1 + c[1] * v3;
    let v2 = *s2 + c[1] * *s1 + c[2] * v3;
    *s1 = 2.0 * v1 - *s1;
    *s2 = 2.0 * v2 - *s2;
    v2
}

struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(2)], pos: 0 }
    }
    #[inline]
    fn read(&self, back: usize) -> f32 {
        let n = self.buf.len();
        self.buf[(self.pos + n - back.clamp(1, n - 1)) % n]
    }
    #[inline]
    fn write(&mut self, v: f32) {
        self.buf[self.pos] = v;
        self.pos = (self.pos + 1) % self.buf.len();
    }
}

pub struct Vox {
    sr: f64,
    pub voices: [Voice; VOICES],
    hits: [Hit; HITS],
    noise: u64,
    drum_time: f64,
    drum_tune: f64,
    bend: [f64; 16],
    tables: Vec<Vec<f64>>,
    patches: [Patch; CHANNELS + 1],
    width: f64,
    drone_slew: f64,
    glide: f64,
    gain: f32,
    drive: f32,
    rev: f32,
    dly: f32,
    dly_len: usize,
    dly_fb: f32,
    delay_l: Delay,
    delay_r: Delay,
    fdn: [Delay; 4],
    fdn_len: [usize; 4],
    fdn_lp: [f32; 4],
    fdn_fb: f32,
    low_gain: f64,
    high_gain: f64,
    shelf: [[f64; 2]; 2],
    shelf_low: f64,
    shelf_high: f64,
    cut: Option<[f64; 3]>,
    cut_state: [f64; 4],
}

impl Vox {
    pub fn new(sr: f64) -> Self {
        let scale = sr / 48_000.0;
        let fdn_len = [1423, 1777, 2137, 2557].map(|n| (n as f64 * scale) as usize);
        Self {
            sr,
            voices: [IDLE; VOICES],
            hits: [SILENT; HITS],
            noise: 0x2545_F491_4F6C_DD1D,
            drum_time: 1.0,
            drum_tune: 1.0,
            bend: [1.0; 16],
            tables: tables(),
            patches: [OPEN; CHANNELS + 1],
            width: 1.0,
            drone_slew: 1.0 - (-1.0 / (0.25 * sr)).exp(),
            glide: 1.0 - (-1.0 / (0.04 * sr)).exp(),
            gain: 0.7,
            drive: 0.15,
            rev: 0.3,
            dly: 0.15,
            dly_len: 1000,
            dly_fb: 0.55,
            delay_l: Delay::new(sr as usize * 4),
            delay_r: Delay::new(sr as usize * 4),
            fdn: fdn_len.map(|n| Delay::new(n + 1)),
            fdn_len,
            fdn_lp: [0.0; 4],
            fdn_fb: 0.86,
            low_gain: 1.0,
            high_gain: 1.0,
            shelf: [[0.0; 2]; 2],
            shelf_low: 1.0 - (-TAU * 250.0 / sr).exp(),
            shelf_high: 1.0 - (-TAU * 4000.0 / sr).exp(),
            cut: None,
            cut_state: [0.0; 4],
        }
    }

    pub fn configure(&mut self, p: &Values, samples_per_tick: f64) {
        for c in 0..CHANNELS {
            let at = |f: F| p[params::ch(c, f)];
            let lp = at(F::Lp);
            self.patches[c] = Patch {
                on: at(F::On) > 0.5,
                vol: at(F::Vol),
                wave: at(F::Wave) as usize,
                octave: at(F::Oct) as i32,
                fm: at(F::Fm),
                fmr: at(F::Fmr),
                attack: 1000.0 / (at(F::Atk) * self.sr),
                // -60 dB over the decay time.
                decay: (-6.9 * 1000.0 / (at(F::Dec) * self.sr)).exp(),
                pan: at(F::Pan),
                send: at(F::Send),
                sustain: at(F::Sus),
                lp: (lp < 15_000.0).then(|| lowpass(lp, self.sr)),
            };
        }
        self.drum_time = p[params::ch(DRUM, F::Dec)] / 400.0;
        self.drum_tune = 2f64.powi(p[params::ch(DRUM, F::Oct)] as i32);
        self.width = p[P::Wid as usize];
        self.gain = p[P::Gain as usize] as f32;
        self.drive = p[P::Drv as usize] as f32;
        self.rev = p[P::Rev as usize] as f32;
        self.fdn_fb = (0.6 + 0.37 * p[P::Size as usize]) as f32;
        self.dly = p[P::Dly as usize] as f32;
        self.dly_fb = p[P::Fb as usize] as f32;
        self.dly_len = (samples_per_tick * p[P::Time as usize]) as usize;
        self.low_gain = 10f64.powf(p[P::Low as usize] / 20.0);
        self.high_gain = 10f64.powf(p[P::High as usize] / 20.0);
        let cut = p[P::Cut as usize];
        self.cut = (cut < 17_000.0).then(|| lowpass(cut, self.sr));
    }

    fn start(v: &mut Voice, tag: Tag, channel: u8, freq: f64, level: f64, pan: f64, p: u32, q: u32) {
        let keep_phase = v.tag != Tag::Free;
        *v = Voice {
            tag,
            channel,
            freq,
            target: freq,
            phase: if keep_phase { v.phase } else { 0.0 },
            env: if keep_phase { v.env } else { 0.0 },
            attacking: true,
            level,
            pan,
            p,
            q,
            keep: true,
            ..IDLE
        };
    }

    /// A tone from lux, at its exact pitch.
    pub fn tone(&mut self, t: &Tone) {
        match (t.ch, t.on) {
            (DRUMS, true) => self.drum(t.id, t.level),
            (DRUMS, false) => {}
            (HELD, true) => self.drone(t.id, t.freq, 0.24 * t.level / 0.3, t.pan, t.p, t.q),
            (ch, true) => self.note(ch % 8, ch, t.id, t.freq, t.level, t.pan, t.p, t.q),
            (ch, false) => self.off(ch, t.id),
        }
    }

    /// A message from outside, in equal temperament.
    pub fn midi(&mut self, m: Msg) {
        let ch = m[0] & 15;
        match m[0] & 0xF0 {
            0x90 if m[2] > 0 => {
                let f = midi::freq(m[1] as f64);
                let v = m[2] as f64 / 127.0;
                match ch {
                    DRUMS => self.drum(m[1], v),
                    HELD => self.drone(m[1], f, 0.24, 0.0, 0, 0),
                    _ => self.note(ch % 8, ch, m[1], f, 0.14 + 0.2 * v, 0.0, 0, 0),
                }
            }
            0x80 | 0x90 => self.off(ch, m[1]),
            0xB0 if m[1] == 123 => self.panic(),
            0xE0 => {
                let semis = ((m[1] as i32 | (m[2] as i32) << 7) - 8192) as f64 / 8192.0 * 2.0;
                self.bend[ch as usize] = 2f64.powf(semis / 12.0);
                for v in self.voices.iter_mut().filter(|v| v.tag == Tag::Note && v.midi == ch) {
                    v.freq = v.base * self.bend[ch as usize];
                    v.target = v.freq;
                }
            }
            _ => {}
        }
    }

    /// Strike a note on an instrument, stealing the quietest note if the bank is full.
    fn note(&mut self, channel: u8, midi: u8, id: u8, freq: f64, level: f64, pan: f64, p: u32, q: u32) {
        let patch = self.patches[channel as usize];
        let slot = self.voices.iter().position(|v| v.tag == Tag::Free).or_else(|| {
            self.voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.tag == Tag::Note)
                .min_by(|a, b| a.1.env.total_cmp(&b.1.env))
                .map(|(i, _)| i)
        });
        if let Some(i) = slot {
            let base = freq * 2f64.powi(patch.octave);
            let v = &mut self.voices[i];
            Self::start(v, Tag::Note, channel, base * self.bend[midi as usize], level, pan, p, q);
            v.id = id;
            v.midi = midi;
            v.gated = true;
            v.base = base;
        }
    }

    /// The note is up: a held voice falls away, and a struck one was already falling.
    fn off(&mut self, ch: u8, id: u8) {
        for v in &mut self.voices {
            match v.tag {
                Tag::Drone(key) if ch == HELD && key == id as u32 => v.keep = false,
                Tag::Note if v.midi == ch && v.id == id => v.gated = false,
                _ => {}
            }
        }
    }

    /// Hold a tone under a stable key until its note-off.
    fn drone(&mut self, id: u8, freq: f64, level: f64, pan: f64, p: u32, q: u32) {
        let tag = Tag::Drone(id as u32);
        if let Some(v) = self.voices.iter_mut().find(|v| v.tag == tag) {
            v.target = freq;
            v.level = level;
            v.keep = true;
            v.p = p;
            v.q = q;
            v.pan = pan;
            return;
        }
        let slot = self.voices.iter().position(|v| v.tag == Tag::Free).or_else(|| self.voices.iter().position(|v| v.tag == Tag::Note));
        if let Some(i) = slot {
            Self::start(&mut self.voices[i], tag, DRONE_CHANNEL as u8, freq, level, pan, p, q);
        }
    }

    /// General MIDI's drum map, near enough. Other keys are silent.
    fn drum(&mut self, key: u8, velocity: f64) {
        let (kit, time, freq) = match key {
            35 | 36 => (Kit::Kick, 0.28, 48.0),
            37 => (Kit::Snare, 0.05, 320.0),
            38 | 40 => (Kit::Snare, 0.16, 185.0),
            39 => (Kit::Clap, 0.18, 0.0),
            41 | 43 => (Kit::Tom, 0.3, 90.0),
            45 | 47 => (Kit::Tom, 0.28, 130.0),
            48 | 50 => (Kit::Tom, 0.25, 175.0),
            42 | 44 => (Kit::Hat, 0.045, 0.0),
            46 => (Kit::Open, 0.3, 0.0),
            49 | 51 | 52 | 53 | 55 | 57 | 59 => (Kit::Cymbal, 0.9, 0.0),
            _ => return,
        };
        // A closed hat chokes an open one, as on the real thing.
        if kit == Kit::Hat {
            for h in self.hits.iter_mut().filter(|h| h.kit == Kit::Open) {
                *h = SILENT;
            }
        }
        let decay = (-6.9 / (time * self.drum_time * self.sr)).exp();
        let slot = (0..HITS).min_by(|a, b| self.hits[*a].env.total_cmp(&self.hits[*b].env)).unwrap_or(0);
        self.hits[slot] = Hit { kit, env: 1.0, decay, freq: freq * self.drum_tune, sweep: 1.0, level: velocity * 0.9, ..SILENT };
    }

    fn drums(&mut self) -> f64 {
        let sr = self.sr;
        let mut sum = 0.0;
        for i in 0..HITS {
            if self.hits[i].kit == Kit::Off {
                continue;
            }
            let mut x = self.noise;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.noise = x;
            let n = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 52) as f64 - 1.0;
            let h = &mut self.hits[i];
            h.env *= h.decay;
            if h.env < 1e-4 {
                *h = SILENT;
                continue;
            }
            h.age += 1.0 / sr;
            h.sweep *= 0.9992;
            let bent = match h.kit {
                Kit::Kick => 1.0 + 4.0 * h.sweep,
                Kit::Tom => 1.0 + 1.2 * h.sweep,
                _ => 1.0,
            };
            h.phase = (h.phase + h.freq * bent / sr).fract();
            let tone = (TAU * h.phase).cos();
            h.low += (n - h.low) * 0.25;
            let bright = n - h.low;
            let v = match h.kit {
                Kit::Kick | Kit::Tom => tone,
                Kit::Snare => 0.45 * tone + 0.8 * n,
                // A few quick bursts before the tail.
                Kit::Clap => bright * if h.age < 0.03 && (h.age * 110.0).fract() > 0.5 { 0.3 } else { 1.0 },
                _ => bright,
            };
            sum += v * h.env * h.level;
        }
        sum
    }

    pub fn panic(&mut self) {
        self.voices = [IDLE; VOICES];
        self.hits = [SILENT; HITS];
    }

    /// Render one stereo sample. Returns (dry left, dry right, out left, out right).
    #[inline]
    pub fn sample(&mut self) -> (f32, f32, f32, f32) {
        let (mut l, mut r, mut bus) = (0.0f64, 0.0f64, 0.0f64);
        let quarter = self.width * 0.25;
        for v in &mut self.voices {
            if v.tag == Tag::Free {
                continue;
            }
            let c = &self.patches[v.channel as usize];
            match v.tag {
                Tag::Drone(_) => {
                    let aim = if v.keep { 1.0 } else { 0.0 };
                    v.env += (aim - v.env) * self.drone_slew;
                    if !v.keep && v.env < 1e-4 {
                        *v = IDLE;
                        continue;
                    }
                    let d = v.target - v.freq;
                    v.freq = if d.abs() < 1e-9 { v.target } else { v.freq + d * self.glide };
                }
                _ => {
                    if v.attacking {
                        v.env += c.attack;
                        if v.env >= 1.0 {
                            v.env = 1.0;
                            v.attacking = false;
                        }
                    } else {
                        let floor = if v.gated { c.sustain } else { 0.0 };
                        v.env = floor + (v.env - floor) * c.decay;
                        if v.env < 1e-4 {
                            *v = IDLE;
                            continue;
                        }
                    }
                }
            }
            let inc = v.freq / self.sr;
            v.phase = (v.phase + inc).fract();
            let m = if c.fm > 0.0 {
                v.mod_phase = (v.mod_phase + inc * c.fmr).fract();
                c.fm * v.env * read(&self.tables[0], v.mod_phase - 0.25)
            } else {
                0.0
            };
            let table = &self.tables[c.wave];
            let th = v.phase + m / TAU;
            let mut a = read(table, th);
            let mut b = read(table, th - quarter);
            if let Some(lp) = &c.lp {
                let [s0, s1, s2, s3] = &mut v.svf;
                a = run_lp(lp, s0, s1, a);
                b = run_lp(lp, s2, s3, b);
            }
            let gain = v.env * v.level * if c.on { c.vol } else { 0.0 };
            let pan = (v.pan + c.pan).clamp(-1.0, 1.0);
            let (gl, gr) = ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0));
            let (vl, vr) = (gain * gl * a, gain * gr * b);
            l += vl;
            r += vr;
            bus += (vl + vr) * c.send;
        }
        let (dl, dr) = (l as f32, r as f32);

        // The drums go to the output and reverb, but stay out of the scope's figure.
        let kit = self.patches[DRUM];
        let beat = self.drums() * if kit.on { kit.vol } else { 0.0 };
        bus += beat * kit.send;
        let (bl, br) = ((1.0 - kit.pan).min(1.0) * beat, (1.0 + kit.pan).min(1.0) * beat);

        // Ping-pong delay.
        let (el, er) = (self.delay_l.read(self.dly_len), self.delay_r.read(self.dly_len));
        self.delay_l.write(dr * 0.6 + er * self.dly_fb);
        self.delay_r.write(dl * 0.6 + el * self.dly_fb);

        // Four-line feedback network with a Householder mix and damping.
        let tap: [f32; 4] = std::array::from_fn(|i| self.fdn[i].read(self.fdn_len[i]));
        let half = (tap[0] + tap[1] + tap[2] + tap[3]) * 0.5;
        let input = bus as f32 * 0.35;
        for i in 0..4 {
            let v = (tap[i] - half) * self.fdn_fb;
            self.fdn_lp[i] += (v - self.fdn_lp[i]) * 0.45;
            self.fdn[i].write(self.fdn_lp[i] + input);
        }
        let (wl, wr) = (tap[0] + tap[2], tap[1] + tap[3]);

        let mut mix = [(dl + el * self.dly + wl * self.rev * 0.5) as f64 + bl, (dr + er * self.dly + wr * self.rev * 0.5) as f64 + br];
        for (i, x) in mix.iter_mut().enumerate() {
            // Shelves: split at a corner, then scale the part below or above it.
            let [lo, hi] = &mut self.shelf[i];
            *lo += (*x - *lo) * self.shelf_low;
            *hi += (*x - *hi) * self.shelf_high;
            *x += *lo * (self.low_gain - 1.0) + (*x - *hi) * (self.high_gain - 1.0);
            if let Some(c) = &self.cut {
                let (a, b) = self.cut_state.split_at_mut(2);
                let s = if i == 0 { a } else { b };
                let (s1, s2) = s.split_at_mut(1);
                *x = run_lp(c, &mut s1[0], &mut s2[0], *x);
            }
        }
        let push = 1.0 + self.drive * 3.0;
        let out = |x: f64| (x as f32 * push).tanh() / push.sqrt() * self.gain;
        (dl, dr, out(mix[0]), out(mix[1]))
    }

    pub fn active(&self) -> usize {
        self.voices.iter().filter(|v| v.tag != Tag::Free).count()
    }
}
