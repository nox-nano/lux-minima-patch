//! lux-core for the browser. Two web workers load this module: the clock,
//! which owns the engine, and a helper, which builds chord maps and answers
//! the slow questions so the clock never waits.
//!
//! The ABI is plain numbers. Bytes go in through `alloc`, and every function
//! that answers with bytes leaves them in one shared buffer, read at `out_ptr`
//! for the returned length, before the next call replaces them.

use lux_core::chord::{self, ChordMap, Peak};
use lux_core::engine::{Command, Engine};
use lux_core::media;
use lux_core::midi::{In, Out};
use lux_core::params::{self, P};
use lux_core::patch;
use lux_core::snapshot::{Encoder, Snapshot};
use std::cell::RefCell;
use std::sync::Arc;

/// Pixels per cell, per side, as on the desktop.
pub const SUB: usize = 4;
/// Frames between engine snapshots, as on the desktop.
const PUBLISH_EVERY: usize = 800;

struct World {
    engine: Engine,
    map: Arc<ChordMap>,
    snapshot: Snapshot,
    encoder: Encoder,
    stereo: Vec<f32>,
    midi: Vec<u8>,
    unpublished: usize,
    picture: Vec<u8>,
    picture_seq: u64,
    cells: Vec<u8>,
    last: Vec<u8>,
    started: bool,
}

thread_local! {
    static WORLD: RefCell<Option<World>> = const { RefCell::new(None) };
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn answer(bytes: Vec<u8>) -> usize {
    let n = bytes.len();
    OUT.with(|o| *o.borrow_mut() = bytes);
    n
}

fn with_world<R>(f: impl FnOnce(&mut World) -> R) -> R {
    WORLD.with(|w| f(w.borrow_mut().as_mut().expect("engine_new first")))
}

/// # Safety
/// `ptr` and `len` must describe bytes handed out by `alloc`.
unsafe fn input<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len.max(1)];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` must come from `alloc` with the same `len`.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, len.max(1), len.max(1)));
}

#[no_mangle]
pub extern "C" fn out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn num(v: f64) -> String {
    if v.is_finite() { format!("{v}") } else { "0".into() }
}

/// Every parameter, as the JSON the desktop's `params` command returns.
#[no_mangle]
pub extern "C" fn params_json() -> usize {
    let items: Vec<String> = params::all()
        .iter()
        .map(|d| {
            format!(
                "{{\"name\":{},\"group\":{},\"min\":{},\"max\":{},\"default\":{},\"step\":{},\"log\":{},\"help\":{}}}",
                json_str(d.name), json_str(d.group), num(d.min), num(d.max), num(d.default), num(d.step), d.log, json_str(d.help)
            )
        })
        .collect();
    answer(format!("[{}]", items.join(",")).into_bytes())
}

/// The demo patches' names, as a JSON array.
#[no_mangle]
pub extern "C" fn demos_json() -> usize {
    let names: Vec<String> = patch::DEMOS.iter().map(|d| json_str(d.0)).collect();
    answer(format!("[{}]", names.join(",")).into_bytes())
}

/// A demo patch's text, or nothing.
///
/// # Safety
/// See `input`.
#[no_mangle]
pub unsafe extern "C" fn demo_text(ptr: *const u8, len: usize) -> usize {
    let name = std::str::from_utf8(input(ptr, len)).unwrap_or("");
    answer(patch::demo(name).unwrap_or("").as_bytes().to_vec())
}

/// The field along one row, as little-endian f32s.
#[no_mangle]
pub extern "C" fn field_slice(span: f64, k: u32, eps: f64, n: usize) -> usize {
    let v = chord::slice(span.clamp(1.0, 4.0), k.clamp(3, 16), eps.clamp(0.002, 0.2), n.clamp(2, 1024));
    answer(v.iter().flat_map(|f| f.to_le_bytes()).collect())
}

fn put_map(m: &ChordMap) -> Vec<u8> {
    let mut b = Vec::with_capacity(32 + m.shade.len() * 3 + m.peaks.len() * 20);
    b.extend_from_slice(&(m.w as u32).to_le_bytes());
    b.extend_from_slice(&(m.h as u32).to_le_bytes());
    b.extend_from_slice(&m.span.to_le_bytes());
    b.extend_from_slice(&m.k.to_le_bytes());
    b.extend_from_slice(&m.eps.to_le_bytes());
    b.extend_from_slice(&(m.peaks.len() as u32).to_le_bytes());
    b.extend_from_slice(&m.shade);
    for o in &m.owner {
        b.extend_from_slice(&o.to_le_bytes());
    }
    for p in &m.peaks {
        for v in [p.a, p.b, p.c] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&p.u.to_le_bytes());
        b.extend_from_slice(&p.v.to_le_bytes());
        b.extend_from_slice(&p.lines.to_le_bytes());
        b.extend_from_slice(&[p.x, p.y]);
    }
    b
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_at_checked(N)?;
        self.0 = rest;
        head.try_into().ok()
    }
    fn u16(&mut self) -> Option<u16> { self.take().map(u16::from_le_bytes) }
    fn u32(&mut self) -> Option<u32> { self.take().map(u32::from_le_bytes) }
    fn f32(&mut self) -> Option<f32> { self.take().map(f32::from_le_bytes) }
    fn f64(&mut self) -> Option<f64> { self.take().map(f64::from_le_bytes) }
    fn u8(&mut self) -> Option<u8> { self.take::<1>().map(|b| b[0]) }
}

fn get_map(bytes: &[u8]) -> Option<ChordMap> {
    let mut r = Reader(bytes);
    let (w, h) = (r.u32()? as usize, r.u32()? as usize);
    let (span, k, eps, n) = (r.f64()?, r.u32()?, r.f64()?, r.u32()? as usize);
    let shade = (0..w * h).map(|_| r.u8()).collect::<Option<Vec<_>>>()?;
    let owner = (0..w * h).map(|_| r.u16()).collect::<Option<Vec<_>>>()?;
    let peaks = (0..n)
        .map(|_| Some(Peak { a: r.u16()?, b: r.u16()?, c: r.u16()?, u: r.f32()?, v: r.f32()?, lines: r.u16()?, x: r.u8()?, y: r.u8()? }))
        .collect::<Option<Vec<_>>>()?;
    Some(ChordMap { w, h, span, k, eps, shade, owner, peaks })
}

/// Builds a chord map and answers it packed for `engine_set_map`.
#[no_mangle]
pub extern "C" fn map_build(w: usize, h: usize, span: f64, k: u32, eps: f64) -> usize {
    answer(put_map(&ChordMap::build(w, h, span, k, eps)))
}

/// A patch as commands, 12 bytes each: kind, three small arguments and an f64.
/// Kinds as in `engine_command`.
///
/// # Safety
/// See `input`.
#[no_mangle]
pub unsafe extern "C" fn patch_commands(ptr: *const u8, len: usize) -> usize {
    let text = String::from_utf8_lossy(input(ptr, len));
    let mut b = vec![];
    for c in patch::parse(&text).commands() {
        let (kind, a, x, y, v) = match c {
            Command::Set(x, y, g) => (0, x, y, g, 0.0),
            Command::Clear => (3, 0, 0, 0, 0.0),
            Command::Size(w, h) => (4, w, h, 0, 0.0),
            Command::Param(i, v) => (5, i, 0, 0, v),
            _ => continue,
        };
        b.extend_from_slice(&[kind, a, x, y]);
        b.extend_from_slice(&v.to_le_bytes());
    }
    answer(b)
}

/// Starts the engine with the default map.
#[no_mangle]
pub extern "C" fn engine_new(sample_rate: f64) {
    let d = params::defaults();
    let rows = d[P::Rows as usize] as usize;
    let map = Arc::new(ChordMap::build(rows * 2, rows, d[P::Span as usize], d[P::K as usize] as u32, d[P::Eps as usize]));
    let engine = Engine::new(sample_rate, map.clone());
    let snapshot = Snapshot::new(engine.vox.voices);
    WORLD.with(|w| {
        *w.borrow_mut() = Some(World {
            engine,
            map,
            snapshot,
            encoder: Encoder::default(),
            stereo: vec![0.0; 1 << 14],
            midi: Vec::with_capacity(4096),
            unpublished: 0,
            picture: vec![],
            picture_seq: 0,
            cells: vec![],
            last: vec![],
            started: false,
        })
    });
}

/// 0 set x y glyph, 1 input x y byte, 2 source on, 3 clear, 4 size w h,
/// 5 param id value, 6 play on, 7 panic.
#[no_mangle]
pub extern "C" fn engine_command(kind: u32, a: u32, b: u32, c: u32, v: f64) {
    let cmd = match kind {
        0 => Command::Set(a as u8, b as u8, c as u8),
        1 => Command::Input(a as u8, b as u8, c as u8),
        2 => Command::Source(a != 0),
        3 => Command::Clear,
        4 => Command::Size(a as u8, b as u8),
        5 if (a as usize) < params::TOTAL => Command::Param(a as u8, v),
        6 => Command::Play(a != 0),
        7 => Command::Panic,
        _ => return,
    };
    with_world(|w| w.engine.apply(cmd));
}

/// A message from a MIDI input: port 0 is lux in, 1 is vox in.
#[no_mangle]
pub extern "C" fn engine_midi(port: u32, status: u32, d1: u32, d2: u32) {
    let to = if port == 0 { In::Lux } else { In::Vox };
    with_world(|w| w.engine.apply(Command::Midi(to, [status as u8, d1 as u8, d2 as u8])));
}

/// Hands the engine a map packed by `map_build`. Returns false if it didn't parse.
///
/// # Safety
/// See `input`.
#[no_mangle]
pub unsafe extern "C" fn engine_set_map(ptr: *const u8, len: usize) -> bool {
    let Some(m) = get_map(input(ptr, len)) else { return false };
    let m = Arc::new(m);
    with_world(|w| {
        w.map = m.clone();
        w.engine.apply(Command::Map(m));
    });
    true
}

/// Runs the clock for `frames` frames. The MIDI it sent waits at `out_ptr`,
/// four bytes a message: port (0 nox out, 1 lux out), status, two data bytes.
/// Returns the number of messages.
#[no_mangle]
pub extern "C" fn engine_render(frames: usize) -> usize {
    with_world(|w| {
        let n = (frames * 2).min(w.stereo.len());
        w.engine.render(&mut w.stereo[..n]);
        drop(w.engine.take_trash());
        w.midi.clear();
        let midi = &mut w.midi;
        w.engine.drain_midi(|port, m| {
            midi.extend_from_slice(&[if port == Out::Nox { 0 } else { 1 }, m[0], m[1], m[2]]);
        });
        w.unpublished += n / 2;
        if w.unpublished >= PUBLISH_EVERY {
            w.engine.snapshot(&mut w.snapshot);
            w.unpublished = 0;
        }
        let count = w.midi.len() / 4;
        let bytes = w.midi.clone();
        answer(bytes);
        count
    })
}

/// One frame for the window, in the layout src/bridge.ts parses.
#[no_mangle]
pub extern "C" fn engine_frame() -> usize {
    with_world(|w| {
        let bytes = w.encoder.encode(&w.snapshot, &w.map, (w.picture_seq, &w.picture), false);
        answer(bytes)
    })
}

/// The current state as patch text.
#[no_mangle]
pub extern "C" fn engine_save() -> usize {
    with_world(|w| {
        w.engine.snapshot(&mut w.snapshot);
        answer(patch::serialize(&w.snapshot.params, &w.snapshot.grid_text()).into_bytes())
    })
}

/// A source is about to send pictures: the next one counts as the first.
#[no_mangle]
pub extern "C" fn engine_source_start() {
    with_world(|w| {
        w.started = false;
        w.last.clear();
    });
}

/// Back to the grid.
#[no_mangle]
pub extern "C" fn engine_source_stop() {
    with_world(|w| {
        w.started = false;
        w.engine.apply(Command::Source(false));
    });
}

/// One picture from the source: RGBA, `w * SUB` by `h * SUB` pixels for a
/// grid of `w` by `h` cells. Mirrors the reading loop in src-tauri/src/source.rs.
///
/// # Safety
/// See `input`.
#[no_mangle]
pub unsafe extern "C" fn engine_picture(ptr: *const u8, len: usize, w: usize, h: usize) -> bool {
    let rgba = input(ptr, len);
    if w == 0 || h == 0 || rgba.len() != w * SUB * h * SUB * 4 {
        return false;
    }
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    with_world(|world| {
        world.cells.resize(w * h, 0);
        let mut mean = vec![0u8; w * h * 3];
        let hues = media::Hues::from_params(&world.engine.params);
        media::analyse(&rgb, w, h, SUB, &hues, &mut world.cells, &mut mean);
        if world.last.len() != w * h {
            world.last = vec![0; w * h];
        }
        if !world.started {
            world.engine.apply(Command::Source(true));
            world.started = true;
        }
        for (i, (new, old)) in world.cells.iter().zip(world.last.iter_mut()).enumerate() {
            if new != old {
                *old = *new;
                world.engine.apply(Command::Input((i % w) as u8, (i / w) as u8, *new));
            }
        }
        world.picture = mean;
        world.picture_seq += 1;
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_survives_packing() {
        let m = ChordMap::build(16, 8, 2.0, 8, 0.02);
        let back = get_map(&put_map(&m)).unwrap();
        assert_eq!((back.w, back.h, back.k, back.shade.clone(), back.owner.clone()), (m.w, m.h, m.k, m.shade.clone(), m.owner.clone()));
        assert_eq!(back.peaks.len(), m.peaks.len());
        assert_eq!((back.peaks[3].a, back.peaks[3].x, back.peaks[3].u), (m.peaks[3].a, m.peaks[3].x, m.peaks[3].u));
        assert!(get_map(&put_map(&m)[..40]).is_none());
    }

    #[test]
    fn the_params_are_json() {
        let n = params_json();
        let text = OUT.with(|o| String::from_utf8(o.borrow()[..n].to_vec()).unwrap());
        assert!(text.starts_with("[{\"name\":\"low\""));
        assert_eq!(text.matches("\"name\"").count(), params::TOTAL);
    }

    #[test]
    fn a_patch_becomes_commands() {
        let text = b"; bpm 90\n1...\n....\n....\n...2\n";
        let n = unsafe { patch_commands(text.as_ptr(), text.len()) };
        let b = OUT.with(|o| o.borrow()[..n].to_vec());
        let kinds: Vec<u8> = b.chunks(12).map(|c| c[0]).collect();
        assert_eq!(kinds, [3, 4, 5, 0, 0]);
    }

    #[test]
    fn the_clock_sends_notes() {
        engine_new(48_000.0);
        unsafe { patch_commands(patch::demo("minima").unwrap().as_ptr(), patch::demo("minima").unwrap().len()) };
        let cmds = OUT.with(|o| o.borrow().clone());
        for c in cmds.chunks(12) {
            engine_command(c[0] as u32, c[1] as u32, c[2] as u32, c[3] as u32, f64::from_le_bytes(c[4..12].try_into().unwrap()));
        }
        engine_command(6, 1, 0, 0, 0.0);
        let mut notes = 0;
        for _ in 0..(48_000 * 4 / 128) {
            let n = engine_render(128);
            let b = OUT.with(|o| o.borrow()[..n * 4].to_vec());
            notes += b.chunks(4).filter(|m| m[1] & 0xF0 == 0x90 && m[3] > 0).count();
        }
        assert!(notes > 0, "four seconds of minima sent no notes");
        assert!(engine_frame() > 26);
    }
}
