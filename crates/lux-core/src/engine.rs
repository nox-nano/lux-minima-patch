//! Ties the three modules to one sample clock. A tick falls on an exact sample,
//! which is why this lives with the audio rather than the UI.

use crate::chord::ChordMap;
use crate::lux::Lux;
use crate::midi::{self, In, Msg, Out};
use crate::nox::{Nox, MAX_CELLS, MAX_W};
use crate::params::{self, Values, P};
use crate::seq::Sequencer;
use crate::snapshot::{Snapshot, SCOPE_RING};
use crate::vox::Vox;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum Command {
    Set(u8, u8, u8),
    Input(u8, u8, u8),
    Source(bool),
    Clear,
    Size(u8, u8),
    Param(u8, f64),
    Play(bool),
    Panic,
    Map(Arc<ChordMap>),
    Midi(In, Msg),
}

const OUTBOX: usize = 4096;

pub struct Engine {
    sr: f64,
    pub nox: Nox,
    pub lux: Lux,
    pub vox: Vox,
    pub params: Values,
    pub playing: bool,
    input: Box<[u8; MAX_CELLS]>,
    seq: Sequencer,
    outbox: Vec<(Out, Msg)>,
    media_on: bool,
    until_tick: f64,
    samples_per_tick: f64,
    scope: Box<[f32; SCOPE_RING * 2]>,
    scope_written: u64,
    peak: [f32; 2],
    trash: Option<Arc<ChordMap>>,
}

impl Engine {
    pub fn new(sr: f64, map: Arc<ChordMap>) -> Self {
        let mut e = Self {
            sr,
            nox: Nox::new(map.w, map.h),
            lux: Lux::new(map),
            vox: Vox::new(sr),
            params: params::defaults(),
            playing: true,
            input: Box::new([0; MAX_CELLS]),
            seq: Sequencer::new(),
            outbox: Vec::with_capacity(OUTBOX),
            media_on: false,
            until_tick: 0.0,
            samples_per_tick: 0.0,
            scope: Box::new([0.0; SCOPE_RING * 2]),
            scope_written: 0,
            peak: [0.0; 2],
            trash: None,
        };
        e.refresh();
        e
    }

    fn refresh(&mut self) {
        let p = &self.params;
        self.samples_per_tick = self.sr * 60.0 / (p[P::Bpm as usize] * 4.0);
        self.nox.set_orbit(p[P::M as usize] as u32, p[P::N as usize] as u32);
        self.nox.threshold = p[P::T as usize] as u32;
        self.nox.caustic = p[P::C as usize] as u32;
        self.nox.dice = p[P::Dice as usize];
        self.vox.configure(p, self.samples_per_tick);
    }

    pub fn apply(&mut self, c: Command) {
        match c {
            Command::Set(x, y, g) => self.nox.set(x as usize, y as usize, g),
            Command::Input(x, y, b) => self.input[y as usize * MAX_W + x as usize] = b,
            Command::Source(on) => {
                self.media_on = on;
                self.input.fill(0);
                self.silence();
                self.lux.reset();
            }
            Command::Clear => {
                self.nox.clear();
                self.silence();
                self.lux.reset();
            }
            Command::Size(w, h) => {
                self.nox.resize(w as usize, h as usize);
                self.input.fill(0);
            }
            Command::Param(i, v) => {
                let i = i as usize;
                if i < params::TOTAL {
                    self.params[i] = params::clamp(i, v);
                    if i == P::ToLux as usize {
                        self.silence();
                        self.lux.forget_places();
                    }
                    self.refresh();
                }
            }
            Command::Play(on) => {
                self.playing = on;
                if !on {
                    self.silence();
                }
            }
            Command::Panic => {
                self.silence();
                self.lux.reset();
                self.vox.panic();
                for ch in 0..16 {
                    self.emit(Out::Nox, midi::all_notes_off(ch));
                    self.emit(Out::Lux, midi::all_notes_off(ch));
                }
            }
            Command::Midi(In::Lux, m) => self.to_lux(m),
            Command::Midi(In::Vox, m) => self.vox.midi(m),
            Command::Map(m) => {
                // The old map goes back to the host: freeing memory here could
                // glitch the audio thread.
                self.trash = Some(std::mem::replace(&mut self.lux.map, m));
                self.lux.hits.fill(0);
            }
        }
    }

    pub fn take_trash(&mut self) -> Option<Arc<ChordMap>> {
        self.trash.take()
    }

    fn emit(&mut self, port: Out, m: Msg) {
        if self.outbox.len() < OUTBOX {
            self.outbox.push((port, m));
        }
    }

    /// Hand over what the ports should send.
    pub fn drain_midi(&mut self, mut send: impl FnMut(Out, Msg)) {
        for (port, m) in self.outbox.drain(..) {
            send(port, m);
        }
    }

    fn to_lux(&mut self, m: Msg) {
        self.lux.feed(m, &self.params);
        let cabled = self.params[P::ToVox as usize] > 0.5;
        for i in 0..self.lux.out.len() {
            let sent = self.lux.out[i];
            self.emit(Out::Lux, sent);
            if cabled && !midi::is_note(sent) {
                self.vox.midi(sent);
            }
        }
        if cabled {
            for t in &self.lux.tones {
                self.vox.tone(t);
            }
        }
    }

    /// Send on what the sequencer just said, out of its port and down the cable.
    fn flush_nox(&mut self) {
        let cabled = self.params[P::ToLux as usize] > 0.5;
        for i in 0..self.seq.out.len() {
            let m = self.seq.out[i];
            self.emit(Out::Nox, m);
            if cabled {
                self.to_lux(m);
            }
        }
        self.seq.out.clear();
    }

    fn silence(&mut self) {
        self.seq.release();
        self.flush_nox();
    }

    fn tick(&mut self) {
        self.lux.begin_tick();
        let automaton = !self.media_on && self.params[P::Auto as usize] > 0.5;
        if automaton {
            self.nox.step();
        } else {
            // The automaton rests, but its tick still drives the read head.
            self.nox.tick += 1;
        }
        let picture = self.media_on.then_some(&*self.input);
        self.seq.tick(&self.nox, picture, automaton, &self.lux.map, &self.params);
        self.flush_nox();
    }

    /// Fill interleaved stereo.
    pub fn render(&mut self, out: &mut [f32]) {
        for frame in out.chunks_exact_mut(2) {
            if self.playing {
                self.until_tick -= 1.0;
                if self.until_tick <= 0.0 {
                    self.tick();
                    self.until_tick += self.samples_per_tick;
                }
            }
            let (dl, dr, l, r) = self.vox.sample();
            let w = (self.scope_written as usize % SCOPE_RING) * 2;
            self.scope[w] = dl;
            self.scope[w + 1] = dr;
            self.scope_written += 1;
            self.peak[0] = self.peak[0].max(l.abs());
            self.peak[1] = self.peak[1].max(r.abs());
            frame[0] = l;
            frame[1] = r;
        }
    }

    /// Allocation-free copy of everything the UI draws.
    pub fn snapshot(&mut self, s: &mut Snapshot) {
        s.peak = std::mem::take(&mut self.peak);
        s.w = self.nox.w;
        s.h = self.nox.h;
        s.tick = self.nox.tick;
        s.playing = self.playing;
        s.media_on = self.media_on;
        s.orbit_len = self.nox.orbit_len();
        s.params = self.params;
        s.cells.copy_from_slice(&self.nox.cells[..]);
        s.input.copy_from_slice(&self.input[..]);
        s.vortices.clear();
        s.vortices.extend_from_slice(&self.nox.vortices);
        s.voices = self.vox.voices;
        s.played = self.lux.played;
        s.n_played = self.lux.n_played;
        s.hits.copy_from_slice(&self.lux.hits[..]);
        s.scope.copy_from_slice(&self.scope[..]);
        s.scope_written = self.scope_written;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media;
    use crate::midi::{In, Out};
    use crate::params::F;
    use crate::patch;
    use crate::vox::Tag;

    fn map() -> Arc<ChordMap> {
        Arc::new(ChordMap::build(48, 24, 2.0, 8, 0.02))
    }

    fn engine(name: &str) -> Engine {
        let mut e = Engine::new(48_000.0, map());
        for c in patch::parse(patch::demo(name).unwrap()).commands() {
            e.apply(c);
        }
        e
    }

    #[test]
    fn a_sun_locks_to_an_exact_ratio_with_the_root() {
        let mut e = engine("fifth");
        let mut buf = vec![0f32; 48_000 * 2];
        e.render(&mut buf);
        let mut freqs: Vec<f64> = e.vox.voices.iter().filter(|v| matches!(v.tag, Tag::Drone(_))).map(|v| v.freq).collect();
        freqs.sort_by(f64::total_cmp);
        assert_eq!(freqs.len(), 2, "{freqs:?}");
        assert!((freqs[1] / freqs[0] - 1.5).abs() < 1e-9, "{freqs:?}");
    }

    #[test]
    fn every_demo_is_audible_and_never_clips() {
        for name in patch::DEMOS.iter().map(|d| d.0) {
            let mut e = engine(name);
            let mut buf = vec![0f32; 48_000 * 2 * 20];
            e.render(&mut buf);
            let peak = buf.iter().fold(0f32, |a, b| a.max(b.abs()));
            let rms = (buf.iter().map(|v| (v * v) as f64).sum::<f64>() / buf.len() as f64).sqrt();
            assert!(peak <= 1.0, "{name} clipped: {peak}");
            assert!(rms > 0.005, "{name} is silent: {rms}");
        }
    }

    fn lit(e: &mut Engine, cells: &[(u8, u8, u8)]) {
        e.apply(Command::Source(true));
        for &(x, y, ch) in cells {
            e.apply(Command::Input(x, y, media::pack(31, ch)));
        }
    }

    fn played_rms(setup: impl Fn(&mut Engine), high_only: bool) -> f64 {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Param(P::Dry as u8, 0.0));
        e.apply(Command::Param(P::Rev as u8, 0.0));
        e.apply(Command::Param(P::Dly as u8, 0.0));
        e.apply(Command::Param(P::Read as u8, 1.0));
        setup(&mut e);
        lit(&mut e, &[(14, 12, 3)]);
        let mut buf = vec![0f32; 24_000 * 2];
        e.render(&mut buf);
        let mut sum = 0f64;
        for w in buf.chunks(2).collect::<Vec<_>>().windows(2) {
            let v = if high_only { w[1][0] - w[0][0] } else { w[1][0] };
            sum += (v * v) as f64;
        }
        (sum / buf.len() as f64).sqrt()
    }

    fn set(e: &mut Engine, c: usize, f: F, v: f64) {
        e.apply(Command::Param(params::ch(c, f) as u8, v));
    }

    #[test]
    fn muting_a_colour_silences_it() {
        assert!(played_rms(|_| {}, false) > 0.01);
        assert_eq!(played_rms(|e| set(e, 3, F::On, 0.0), false), 0.0);
    }

    #[test]
    fn the_channel_filter_removes_highs() {
        let bright = |e: &mut Engine| { set(e, 3, F::Wave, 2.0); set(e, 3, F::Fm, 0.0) };
        let open = played_rms(bright, true);
        let shut = played_rms(move |e| { bright(e); set(e, 3, F::Lp, 200.0) }, true);
        assert!(shut < open * 0.3, "{shut} vs {open}");
    }

    #[test]
    fn the_output_cut_removes_highs() {
        let open = played_rms(|e| set(e, 3, F::Wave, 2.0), true);
        let shut = played_rms(|e| { set(e, 3, F::Wave, 2.0); e.apply(Command::Param(P::Cut as u8, 300.0)) }, true);
        assert!(shut < open * 0.4, "{shut} vs {open}");
    }

    #[test]
    fn every_waveform_stays_in_range() {
        for wave in 0..4 {
            let r = played_rms(move |e| { set(e, 3, F::Wave, wave as f64); set(e, 3, F::Vol, 1.5) }, false);
            assert!(r > 0.01 && r < 1.0, "{wave}: {r}");
        }
    }

    #[test]
    fn the_head_only_reads_its_own_column() {
        let mut e = Engine::new(48_000.0, map());
        lit(&mut e, &[(10, 12, 5)]);
        // 48 columns at 120 bpm, 8 ticks a second: under one full pass.
        let mut buf = vec![0f32; (48_000.0 * 5.9) as usize * 2];
        e.render(&mut buf);
        assert_eq!(e.lux.hits.iter().sum::<u32>(), 1);
    }

    #[test]
    fn an_empty_grid_is_silent() {
        let mut e = Engine::new(48_000.0, map());
        let mut buf = vec![0f32; 48_000 * 2];
        e.render(&mut buf);
        assert!(e.nox.text().bytes().all(|g| g == b'.' || g == b'\n'));
        assert_eq!(buf.iter().fold(0f32, |a, b| a.max(b.abs())), 0.0);
    }

    #[test]
    fn a_drawn_digit_plays_its_colour_when_the_head_reaches_it() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Set(10, 12, b'3'));
        // Under one full pass, as in the_head_only_reads_its_own_column.
        let mut buf = vec![0f32; (48_000.0 * 5.9) as usize * 2];
        e.render(&mut buf);
        assert_eq!(e.lux.hits.iter().sum::<u32>(), 1);
        assert_eq!(e.lux.played[0].channel, 3);
        assert!(buf.iter().any(|v| v.abs() > 0.01));
    }

    #[test]
    fn digits_stay_put_when_drawing() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Set(10, 12, b'1'));
        e.apply(Command::Set(11, 12, b'0'));
        let mut buf = vec![0f32; 48_000 * 2];
        e.render(&mut buf);
        assert_eq!((e.nox.get(10, 12), e.nox.get(11, 12), e.nox.get(12, 12)), (b'1', b'0', b'.'));
    }

    #[test]
    fn a_drawing_survives_opening_and_closing_a_source() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Set(10, 12, b'5'));
        e.apply(Command::Source(true));
        e.apply(Command::Source(false));
        assert_eq!(e.nox.get(10, 12), b'5');
    }

    fn sent(e: &mut Engine) -> Vec<(Out, Msg)> {
        let mut out = vec![];
        e.drain_midi(|p, m| out.push((p, m)));
        out
    }

    fn notes(out: &[(Out, Msg)], port: Out, status: u8) -> Vec<Msg> {
        out.iter().filter(|(p, m)| *p == port && m[0] & 0xF0 == status).map(|(_, m)| *m).collect()
    }

    fn sound(e: &mut Engine, seconds: f64) -> f32 {
        let mut buf = vec![0f32; (48_000.0 * seconds) as usize * 2];
        e.render(&mut buf);
        buf.iter().fold(0f32, |a, b| a.max(b.abs()))
    }

    #[test]
    fn nox_says_what_it_plays_in_midi() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Set(1, 23, b'5'));
        e.apply(Command::Set(1, 21, b'5'));
        let mut buf = vec![0f32; 48_000 * 2];
        e.render(&mut buf);
        let out = sent(&mut e);
        // Bottom row is the base, and two rows up is two steps of the pentatonic.
        let on = notes(&out, Out::Nox, 0x90);
        assert_eq!(on, vec![[0x95, 40, 127], [0x95, 36, 127]].into_iter().collect::<Vec<_>>());
        assert_eq!(notes(&out, Out::Nox, 0x80).len(), 2);
    }

    #[test]
    fn the_range_wraps_the_rows_and_scales_velocity() {
        let mut e = Engine::new(48_000.0, map());
        // Pentatonic, one octave: the sixth row up (14 semitones) folds to 2.
        e.apply(Command::Param(P::Octs as u8, 1.0));
        e.apply(Command::Param(P::VMin as u8, 40.0));
        e.apply(Command::Param(P::VMax as u8, 60.0));
        e.apply(Command::Set(1, 17, b'5'));
        let mut buf = vec![0f32; 48_000 * 2];
        e.render(&mut buf);
        let on = notes(&sent(&mut e), Out::Nox, 0x90);
        assert_eq!(on, vec![[0x95, 38, 60]]);
    }

    #[test]
    fn lux_turns_a_note_into_an_exact_chord() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Midi(In::Lux, [0x90, 60, 100]));
        let mut freqs: Vec<f64> = e.vox.voices.iter().filter(|v| v.tag == Tag::Note).map(|v| v.freq).collect();
        freqs.sort_by(f64::total_cmp);
        assert_eq!(freqs.len(), 3, "{freqs:?}");
        assert!((freqs[1] / freqs[0] - 1.25).abs() < 1e-9 && (freqs[2] / freqs[0] - 1.5).abs() < 1e-9, "{freqs:?}");
        let out = sent(&mut e);
        let on: Vec<u8> = notes(&out, Out::Lux, 0x90).iter().map(|m| m[1]).collect();
        assert_eq!(on, [60, 64, 67]);

        e.apply(Command::Midi(In::Lux, [0x80, 60, 0]));
        let off: Vec<u8> = notes(&sent(&mut e), Out::Lux, 0x80).iter().map(|m| m[1]).collect();
        assert_eq!(off, [60, 64, 67]);
    }

    #[test]
    fn a_place_sent_by_controller_changes_the_chord() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Midi(In::Lux, [0xB0, 74, 0]));
        e.apply(Command::Midi(In::Lux, [0xB0, 71, 127]));
        e.apply(Command::Midi(In::Lux, [0x90, 60, 100]));
        // The corner by unison holds no third tone to add.
        assert!(e.vox.voices.iter().filter(|v| v.tag == Tag::Note).count() < 3);
    }

    #[test]
    fn the_cables_can_be_pulled() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Param(P::ToVox as u8, 0.0));
        e.apply(Command::Midi(In::Lux, [0x90, 60, 100]));
        assert_eq!(e.vox.active(), 0);
        assert_eq!(notes(&sent(&mut e), Out::Lux, 0x90).len(), 3);

        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Param(P::ToLux as u8, 0.0));
        e.apply(Command::Set(1, 23, b'5'));
        assert_eq!(sound(&mut e, 0.5), 0.0);
        let out = sent(&mut e);
        assert_eq!(notes(&out, Out::Nox, 0x90).len(), 1);
        assert!(notes(&out, Out::Lux, 0x90).is_empty());
    }

    #[test]
    fn vox_plays_notes_from_outside() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Midi(In::Vox, [0x93, 69, 100]));
        let v = e.vox.voices.iter().find(|v| v.tag == Tag::Note).expect("a voice");
        assert!((v.freq - 440.0).abs() < 1e-9);
        assert!(sound(&mut e, 0.2) > 0.01);
    }

    #[test]
    fn a_sustained_colour_holds_until_its_note_off() {
        let mut e = Engine::new(48_000.0, map());
        set(&mut e, 3, F::Sus, 0.7);
        set(&mut e, 3, F::Dec, 100.0);
        e.apply(Command::Midi(In::Vox, [0x93, 69, 100]));
        sound(&mut e, 1.0);
        assert_eq!(e.vox.active(), 1);
        e.apply(Command::Midi(In::Vox, [0x83, 69, 0]));
        sound(&mut e, 1.0);
        assert_eq!(e.vox.active(), 0);
    }

    #[test]
    fn every_drum_is_audible_and_in_range() {
        for key in [36, 37, 38, 39, 42, 45, 46, 49] {
            let mut e = Engine::new(48_000.0, map());
            e.apply(Command::Midi(In::Vox, [0x99, key, 127]));
            let peak = sound(&mut e, 0.4);
            assert!(peak > 0.05 && peak <= 1.0, "{key}: {peak}");
        }
    }

    #[test]
    fn lux_passes_drums_through() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Midi(In::Lux, [0x99, 36, 127]));
        assert_eq!(notes(&sent(&mut e), Out::Lux, 0x90), vec![[0x99, 36, 127]]);
        assert!(sound(&mut e, 0.2) > 0.05);
    }

    #[test]
    fn a_drawn_eight_is_a_drum() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Set(1, 23, b'8'));
        e.apply(Command::Set(2, 22, b'8'));
        sound(&mut e, 1.0);
        let on: Vec<u8> = notes(&sent(&mut e), Out::Nox, 0x90).iter().map(|m| m[1]).collect();
        assert_eq!(on, [36, 38]);
    }

    #[test]
    fn stopping_ends_every_note() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Param(P::Gate as u8, 16.0));
        e.apply(Command::Set(0, 23, b'5'));
        sound(&mut e, 0.05);
        let started = notes(&sent(&mut e), Out::Lux, 0x90).len();
        e.apply(Command::Play(false));
        assert_eq!(notes(&sent(&mut e), Out::Lux, 0x80).len(), started);
    }

    #[test]
    fn frame_mode_fires_only_as_a_cell_lights_up() {
        let mut e = Engine::new(48_000.0, map());
        e.apply(Command::Param(P::Read as u8, 1.0));
        lit(&mut e, &[(10, 12, 3)]);
        let mut buf = vec![0f32; 48_000 * 2];
        e.render(&mut buf);
        assert_eq!(e.lux.hits.iter().sum::<u32>(), 1);
    }
}
