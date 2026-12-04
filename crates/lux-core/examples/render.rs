//! Offline render: cargo run -p lux-core --release --example render -- <demo|file.nox> <seconds> <out.wav> [scope.pgm]

use lux_core::{chord::ChordMap, engine::Engine, nox::EventKind, patch, params::P};
use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).map(String::as_str).unwrap_or("minima");
    let seconds: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(30.0);
    let out = args.get(3).map(String::as_str).unwrap_or("out.wav");

    let text = patch::demo(name).map(str::to_string).unwrap_or_else(|| std::fs::read_to_string(name).expect("patch"));
    let p = patch::parse(&text);
    let sr = 48_000u32;
    let (w, h) = (p.w.max(4), p.rows.len().max(4));
    let mut e = Engine::new(sr as f64, Arc::new(ChordMap::build(w, h, 2.0, 8, 0.02)));
    for c in p.commands() { e.apply(c) }

    let mut wav = hound::WavWriter::create(out, hound::WavSpec { channels: 2, sample_rate: sr, bits_per_sample: 32, sample_format: hound::SampleFormat::Float }).unwrap();
    let block = (sr as f64 * 60.0 / (e.params[P::Bpm as usize] * 4.0)) as usize;
    let mut buf = vec![0f32; block * 2];
    let (mut peak, mut sum, mut n) = (0f32, 0f64, 0u64);
    let (mut ears, mut caustics, mut played, mut max_voices, mut max_vortex, mut ticks) = (0, 0, 0, 0, 0, 0u64);
    let size = 512usize;
    let mut pix = vec![0f32; size * size];
    let total = (seconds * sr as f64) as usize / block;
    for _ in 0..total {
        e.render(&mut buf);
        for v in &buf { wav.write_sample(*v).unwrap(); peak = peak.max(v.abs()); sum += (*v as f64).powi(2); n += 1 }
        ears += e.nox.events.iter().filter(|x| x.kind == EventKind::Ear).count();
        caustics += e.nox.events.iter().filter(|x| x.kind == EventKind::Caustic).count();
        played += e.lux.n_played;
        max_voices = max_voices.max(e.vox.active());
        max_vortex = max_vortex.max(e.vox.voices.iter().filter(|v| matches!(v.tag, lux_core::vox::Tag::Drone(_))).count());
        ticks += 1;
        for f in buf.chunks(2) {
            let px = ((f[0] as f64 * 0.9 + 1.0) * 0.5 * (size - 1) as f64) as usize;
            let py = ((-f[1] as f64 * 0.9 + 1.0) * 0.5 * (size - 1) as f64) as usize;
            if px < size && py < size { pix[py * size + px] += 1.0 }
        }
    }
    wav.finalize().unwrap();
    println!("{name}: {ticks} ticks, peak {peak:.3}, rms {:.3}, ears {ears}, caustics {caustics}, notes {played}, max voices {max_voices}, max drones {max_vortex}", (sum / n as f64).sqrt());
    println!("{}", e.nox.text());
    if let Some(path) = args.get(4) {
        let m = pix.iter().cloned().fold(1.0, f32::max).ln();
        let mut b = format!("P5 {size} {size} 255\n").into_bytes();
        b.extend(pix.iter().map(|v| ((v + 1.0).ln() / m * 255.0) as u8));
        std::fs::write(path, b).unwrap();
    }
}
