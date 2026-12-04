//! What the UI needs, copied out of the audio thread and packed into a binary frame.

use crate::chord::ChordMap;
use crate::lux::{Played, MAX_PEAKS, MAX_PLAYED};
use crate::nox::{Vortex, MAX_CELLS, MAX_VORTICES, MAX_W};
use crate::params::{self, Values};
use crate::vox::{Tag, Voice, VOICES};
use std::sync::Arc;

pub const SCOPE_RING: usize = 1024;
pub const SCOPE_SEND: usize = 512;
const SHOWN_HITS: usize = 12;

const HAS_GRID: u8 = 1;
const HAS_MAP: u8 = 2;
const HAS_VALUES: u8 = 4;
const HAS_INPUT: u8 = 8;
const HAS_PICTURE: u8 = 16;

pub struct Snapshot {
    pub w: usize,
    pub h: usize,
    pub tick: u64,
    pub playing: bool,
    pub media_on: bool,
    pub orbit_len: usize,
    pub params: Values,
    pub cells: Box<[u8; MAX_CELLS]>,
    pub input: Box<[u8; MAX_CELLS]>,
    pub vortices: Vec<Vortex>,
    pub voices: [Voice; VOICES],
    pub played: [Played; MAX_PLAYED],
    pub n_played: usize,
    pub hits: Box<[u32; MAX_PEAKS]>,
    pub scope: Box<[f32; SCOPE_RING * 2]>,
    pub scope_written: u64,
    pub peak: [f32; 2],
}

impl Snapshot {
    pub fn new(voices: [Voice; VOICES]) -> Self {
        Self {
            w: 48,
            h: 24,
            tick: 0,
            playing: false,
            media_on: false,
            orbit_len: 0,
            params: params::defaults(),
            cells: Box::new([b'.'; MAX_CELLS]),
            input: Box::new([0; MAX_CELLS]),
            vortices: Vec::with_capacity(MAX_VORTICES),
            voices,
            played: [Played::default(); MAX_PLAYED],
            n_played: 0,
            hits: Box::new([0; MAX_PEAKS]),
            scope: Box::new([0.0; SCOPE_RING * 2]),
            scope_written: 0,
            peak: [0.0; 2],
        }
    }

    pub fn grid_text(&self) -> String {
        let mut s = String::with_capacity((self.w + 1) * self.h);
        for y in 0..self.h {
            for x in 0..self.w {
                s.push(self.cells[y * MAX_W + x] as char);
            }
            s.push('\n');
        }
        s
    }
}

/// Packs frames for one window, leaving out whatever hasn't changed since the
/// last one. The layout is mirrored by src/bridge.ts.
/// Packs frames for one window, leaving out whatever hasn't changed since the
/// last one. The layout is mirrored by src/bridge.ts.
#[derive(Default)]
pub struct Encoder {
    scope: u64,
    cells: Vec<u8>,
    input: Vec<u8>,
    map_sent: usize,
    picture_sent: u64,
    values: Vec<u64>,
    started: bool,
    bytes: Vec<u8>,
}

fn changed(mine: &mut Vec<u8>, s: &[u8; MAX_CELLS], w: usize, h: usize) -> bool {
    mine.resize(w * h, 0);
    let mut any = false;
    for y in 0..h {
        let row = &s[y * MAX_W..y * MAX_W + w];
        let to = &mut mine[y * w..(y + 1) * w];
        if to != row {
            to.copy_from_slice(row);
            any = true;
        }
    }
    any
}

impl Encoder {
    pub fn encode(&mut self, s: &Snapshot, map: &Arc<ChordMap>, picture: (u64, &[u8]), recording: bool) -> Vec<u8> {
        let new = (s.scope_written.saturating_sub(self.scope) as usize).min(SCOPE_SEND);
        let live: Vec<&Voice> = s.voices.iter().filter(|v| v.tag != Tag::Free).collect();
        let current = map.w == s.w && map.h == s.h;
        let mut top: Vec<(u32, usize)> = if current {
            s.hits.iter().take(map.peaks.len()).enumerate().filter(|(_, n)| **n > 0).map(|(i, n)| (*n, i)).collect()
        } else {
            vec![]
        };
        top.sort_unstable_by(|a, b| b.cmp(a));
        top.truncate(SHOWN_HITS);

        let first = !self.started;
        let new_size = self.cells.len() != s.w * s.h;
        let grid = changed(&mut self.cells, &s.cells, s.w, s.h) || first || new_size;
        let input = changed(&mut self.input, &s.input, s.w, s.h) || first || new_size;
        self.started = true;

        let b = &mut self.bytes;
        b.clear();
        b.extend_from_slice(&(s.tick as u32).to_le_bytes());
        b.extend_from_slice(&[s.w as u8, s.h as u8, s.playing as u8, recording as u8]);
        b.extend_from_slice(&(new as u16).to_le_bytes());
        b.extend_from_slice(&[s.orbit_len as u8, live.len() as u8, s.n_played as u8, s.vortices.len() as u8]);
        let flags_at = b.len();
        b.extend_from_slice(&[0, s.media_on as u8, top.len() as u8, 0]);
        b.extend_from_slice(&s.peak[0].to_le_bytes());
        b.extend_from_slice(&s.peak[1].to_le_bytes());

        let end = s.scope_written as usize;
        for n in (end - new)..end {
            let i = (n % SCOPE_RING) * 2;
            for v in [s.scope[i], s.scope[i + 1]] {
                b.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
            }
        }
        self.scope = s.scope_written;

        for v in &live {
            b.extend_from_slice(&(v.freq as f32).to_le_bytes());
            b.extend_from_slice(&(v.env as f32).to_le_bytes());
            b.extend_from_slice(&(v.p as u16).to_le_bytes());
            b.extend_from_slice(&(v.q as u16).to_le_bytes());
            b.extend_from_slice(&[matches!(v.tag, Tag::Drone(_)) as u8, v.channel, 0, 0]);
        }
        for p in &s.played[..s.n_played] {
            b.extend_from_slice(&[p.x, p.y, p.channel, 0]);
        }
        for v in &s.vortices {
            b.extend_from_slice(&[v.x, v.y, v.charge as u8, 0]);
        }
        for (n, i) in &top {
            let p = map.peaks[*i];
            b.extend_from_slice(&[p.x, p.y]);
            b.extend_from_slice(&(*n as u16).to_le_bytes());
        }

        let mut flags = 0;
        if grid {
            flags |= HAS_GRID;
            b.extend_from_slice(&self.cells);
        }
        if input {
            flags |= HAS_INPUT;
            b.extend_from_slice(&self.input);
        }
        let map_id = Arc::as_ptr(map) as usize;
        if current && (map_id != self.map_sent || new_size) {
            self.map_sent = map_id;
            flags |= HAS_MAP;
            let at = b.len();
            b.extend_from_slice(&map.shade);
            for p in &map.peaks {
                b[at + p.y as usize * map.w + p.x as usize] |= 0x80;
            }
            for owner in &map.owner {
                let p = map.peaks[*owner as usize];
                b.extend_from_slice(&[p.a as u8, p.b as u8, p.c as u8]);
            }
        }
        if picture.0 != self.picture_sent && picture.1.len() == s.w * s.h * 3 {
            self.picture_sent = picture.0;
            flags |= HAS_PICTURE;
            b.extend_from_slice(picture.1);
        }
        let values: Vec<u64> = s.params.iter().map(|v| v.to_bits()).collect();
        if values != self.values {
            self.values = values;
            flags |= HAS_VALUES;
            for v in &s.params {
                b.extend_from_slice(&(*v as f32).to_le_bytes());
            }
        }
        b[flags_at] = flags;
        b.clone()
    }
}
