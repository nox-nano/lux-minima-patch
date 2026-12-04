//! Nox: the grid of glyphs. By default it only holds what was typed: digits 0-7
//! are colours, read by the same head as a picture (see `Engine::tick`). With
//! `auto` on, it is an excitable automaton on a torus:
//!
//!   .        rest
//!   1        a wave front. It ignites resting neighbours.
//!   2-9 a-z  the tail. A cell walks the orbit 1, M, M^2 ... mod N and rests when it closes.
//!   #        wall
//!   A-Z      clock: fires every 1 to 26 ticks
//!   ?        dice: fires at random
//!   :        ear: makes a note when a wave reaches it
//!   @        sun: a held tone
//!
//! All cells update at once from the previous state. Because a tail is a cycle,
//! every cell has a phase, and around four cells that phase can wind by a full
//! turn. Those plaquettes are the cores of spirals: phase singularities.

pub const MAX_W: usize = 128;
pub const MAX_H: usize = 64;
pub const MAX_CELLS: usize = MAX_W * MAX_H;
pub const MAX_EVENTS: usize = 512;
pub const MAX_VORTICES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Ear,
    Caustic,
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub x: u8,
    pub y: u8,
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vortex {
    pub x: u8,
    pub y: u8,
    pub charge: i8,
}

pub fn digit(s: u8) -> u8 {
    match s {
        0 => b'.',
        1..=9 => b'0' + s,
        _ => b'a' + (s - 10),
    }
}

pub fn value(g: u8) -> Option<u8> {
    match g {
        b'1'..=b'9' => Some(g - b'0'),
        b'a'..=b'z' => Some(g - b'a' + 10),
        _ => None,
    }
}

pub fn writable(g: u8) -> bool {
    matches!(g, b'.' | b'#' | b'?' | b':' | b'@' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z')
}

pub struct Nox {
    pub w: usize,
    pub h: usize,
    pub cells: Box<[u8; MAX_CELLS]>,
    back: Box<[u8; MAX_CELLS]>,
    hot: Box<[bool; MAX_CELLS]>,
    heard: Box<[bool; MAX_CELLS]>,
    pub tick: u64,
    rng: u64,
    next: [u8; 256],
    /// Phase position on the cycle: rest is 0, the k-th orbit state is k + 1.
    phase: [u8; 256],
    cycle: i32,
    pub threshold: u32,
    pub caustic: u32,
    pub dice: f64,
    pub events: Vec<Event>,
    pub vortices: Vec<Vortex>,
}

impl Nox {
    pub fn new(w: usize, h: usize) -> Self {
        let mut n = Self {
            w: w.clamp(4, MAX_W),
            h: h.clamp(4, MAX_H),
            cells: Box::new([b'.'; MAX_CELLS]),
            back: Box::new([b'.'; MAX_CELLS]),
            hot: Box::new([false; MAX_CELLS]),
            heard: Box::new([false; MAX_CELLS]),
            tick: 0,
            rng: 0x9E37_79B9_7F4A_7C15,
            next: [b'.'; 256],
            phase: [0; 256],
            cycle: 2,
            threshold: 1,
            caustic: 5,
            dice: 0.06,
            events: Vec::with_capacity(MAX_EVENTS),
            vortices: Vec::with_capacity(MAX_VORTICES),
        };
        n.set_orbit(2, 9);
        n
    }

    /// Build the tail from the orbit of 1 under multiplication by m mod n. It
    /// stops at 0, or at the first repeat, so a non-coprime m still comes to rest.
    pub fn set_orbit(&mut self, m: u32, n: u32) {
        self.next = [b'.'; 256];
        self.phase = [0; 256];
        let mut seen = [false; 37];
        let mut s = 1 % n.max(1);
        let mut k = 0u8;
        let mut prev: Option<u8> = None;
        while s != 0 && !seen[s as usize] {
            seen[s as usize] = true;
            let g = digit(s as u8);
            self.phase[g as usize] = k + 1;
            if let Some(p) = prev {
                self.next[p as usize] = g;
            }
            prev = Some(g);
            k += 1;
            s = s * m % n;
        }
        self.cycle = k as i32 + 1;
    }

    pub fn orbit_len(&self) -> usize {
        self.cycle as usize - 1
    }

    #[inline]
    fn at(&self, x: usize, y: usize) -> usize {
        y * MAX_W + x
    }

    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.cells[self.at(x, y)]
    }

    pub fn set(&mut self, x: usize, y: usize, g: u8) {
        if x < self.w && y < self.h && writable(g) {
            let i = self.at(x, y);
            self.cells[i] = g;
        }
    }

    pub fn clear(&mut self) {
        self.cells.fill(b'.');
        self.heard.fill(false);
        self.tick = 0;
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        self.w = w.clamp(4, MAX_W);
        self.h = h.clamp(4, MAX_H);
    }

    #[inline]
    fn roll(&mut self) -> f64 {
        // xorshift64*: deterministic, so a patch replays the same way.
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn step(&mut self) {
        let (w, h) = (self.w, self.h);
        let tick = self.tick;
        for y in 0..h {
            for x in 0..w {
                let i = self.at(x, y);
                let g = self.cells[i];
                let fires = match g {
                    b'1' => true,
                    b'A'..=b'Z' => tick % ((g - b'A') as u64 + 1) == 0,
                    b'?' => self.roll() < self.dice,
                    _ => false,
                };
                self.hot[i] = fires;
            }
        }

        self.events.clear();
        // Alternating von Neumann and Moore neighbourhoods rounds the wave into
        // an octagon. Caustics always count all eight neighbours.
        let moore_only = tick % 2 == 0;
        for y in 0..h {
            let (up, down) = ((y + h - 1) % h, (y + 1) % h);
            for x in 0..w {
                let (left, right) = ((x + w - 1) % w, (x + 1) % w);
                let i = self.at(x, y);
                let g = self.cells[i];
                let n4 = self.hot[self.at(x, up)] as u32
                    + self.hot[self.at(x, down)] as u32
                    + self.hot[self.at(left, y)] as u32
                    + self.hot[self.at(right, y)] as u32;
                let n8 = n4
                    + self.hot[self.at(left, up)] as u32
                    + self.hot[self.at(right, up)] as u32
                    + self.hot[self.at(left, down)] as u32
                    + self.hot[self.at(right, down)] as u32;
                let mut out = g;
                match g {
                    b'.' => {
                        let count = if moore_only { n8 } else { n4 };
                        if count >= self.threshold {
                            out = b'1';
                            if n8 >= self.caustic {
                                self.push(x, y, EventKind::Caustic);
                            }
                        }
                    }
                    b':' => {
                        let now = n8 > 0;
                        if now && !self.heard[i] {
                            self.push(x, y, EventKind::Ear);
                        }
                        self.heard[i] = now;
                    }
                    b'1'..=b'9' | b'a'..=b'z' => out = self.next[g as usize],
                    _ => {}
                }
                self.back[i] = out;
            }
        }
        std::mem::swap(&mut self.cells, &mut self.back);
        self.find_vortices();
        self.tick = tick + 1;
    }

    fn push(&mut self, x: usize, y: usize, kind: EventKind) {
        if self.events.len() < MAX_EVENTS {
            self.events.push(Event { x: x as u8, y: y as u8, kind });
        }
    }

    /// Wrapped phase step around the cycle, in (-m/2, m/2].
    #[inline]
    fn turn(&self, a: u8, b: u8) -> i32 {
        let m = self.cycle;
        let d = (self.phase[b as usize] as i32 - self.phase[a as usize] as i32).rem_euclid(m);
        if d * 2 > m {
            d - m
        } else {
            d
        }
    }

    fn find_vortices(&mut self) {
        self.vortices.clear();
        let (w, h) = (self.w, self.h);
        for y in 0..h {
            let down = (y + 1) % h;
            for x in 0..w {
                let right = (x + 1) % w;
                let (a, b, c, d) = (self.get(x, y), self.get(right, y), self.get(right, down), self.get(x, down));
                let total = self.turn(a, b) + self.turn(b, c) + self.turn(c, d) + self.turn(d, a);
                if total != 0 && self.vortices.len() < MAX_VORTICES {
                    self.vortices.push(Vortex { x: x as u8, y: y as u8, charge: (total / self.cycle) as i8 });
                }
            }
        }
    }

    pub fn text(&self) -> String {
        let mut s = String::with_capacity((self.w + 1) * self.h);
        for y in 0..self.h {
            for x in 0..self.w {
                s.push(self.get(x, y) as char);
            }
            s.push('\n');
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_is_the_vortex_sequence() {
        let mut n = Nox::new(12, 12);
        n.set(5, 5, b'1');
        let mut seq = vec![n.get(5, 5)];
        for _ in 0..6 {
            n.step();
            seq.push(n.get(5, 5));
        }
        assert_eq!(seq, b"124875.");
    }

    #[test]
    fn a_non_coprime_orbit_still_comes_to_rest() {
        let mut n = Nox::new(12, 12);
        n.set_orbit(2, 12); // 1 2 4 8 4 8 ... would never close
        assert_eq!(n.orbit_len(), 4);
        n.set(5, 5, b'1');
        for _ in 0..4 {
            n.step();
        }
        assert_eq!(n.get(5, 5), b'.');
    }

    #[test]
    fn plane_waves_carry_no_charge() {
        let mut n = Nox::new(40, 40);
        for y in 0..40 {
            n.set(10, y, b'1');
            n.set(9, y, b'2');
        }
        for _ in 0..30 {
            n.step();
            assert!(n.vortices.is_empty(), "tick {}: {:?}", n.tick, n.vortices);
        }
    }

    /// A broken wave segment curls at both ends.
    fn spiral_seed() -> Nox {
        let mut n = Nox::new(48, 32);
        for x in 14..34 {
            n.set(x, 16, b'1');
            n.set(x, 15, b'2');
        }
        n
    }

    #[test]
    fn a_broken_wave_makes_a_pair_of_opposite_singularities() {
        let mut n = spiral_seed();
        let mut seen = (false, false);
        for _ in 0..200 {
            n.step();
            if n.tick > 100 {
                seen.0 |= n.vortices.iter().any(|v| v.charge > 0);
                seen.1 |= n.vortices.iter().any(|v| v.charge < 0);
            }
        }
        assert!(seen.0 && seen.1, "{}\n{:?}", n.text(), n.vortices);
    }

    #[test]
    fn colliding_waves_make_caustics() {
        let mut n = Nox::new(48, 32);
        for y in 0..32 {
            n.set(10, y, b'1');
            n.set(9, y, b'2');
            n.set(30, y, b'1');
            n.set(31, y, b'2');
        }
        let mut count = 0;
        for _ in 0..30 {
            n.step();
            count += n.events.iter().filter(|e| e.kind == EventKind::Caustic).count();
        }
        assert!(count > 0);
    }

    #[test]
    fn clocks_tick_in_ratio() {
        let mut n = Nox::new(16, 16);
        n.set(4, 4, b'C');
        n.set(6, 4, b':');
        let mut hits = vec![];
        for _ in 0..24 {
            n.step();
            if !n.events.is_empty() {
                hits.push(n.tick);
            }
        }
        assert!(hits.len() >= 2, "{hits:?}");
    }
}
