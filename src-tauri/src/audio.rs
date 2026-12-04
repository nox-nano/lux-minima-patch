//! The realtime side: an output stream that owns the engine, and a thread that
//! writes recordings to disk so the callback never touches the filesystem.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use lux_core::engine::{Command, Engine};
use lux_core::chord::ChordMap;
use lux_core::midi::{Msg, Out};
use lux_core::snapshot::Snapshot;
use rtrb::{Consumer, Producer, RingBuffer};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PUBLISH_EVERY: usize = 800;

pub enum Rec {
    Start(PathBuf),
    Stop,
}

struct Realtime {
    engine: Engine,
    commands: Consumer<Command>,
    snapshot: Arc<Mutex<Snapshot>>,
    trash: Producer<Arc<ChordMap>>,
    recording: Arc<AtomicBool>,
    tape: Producer<f32>,
    midi: Producer<(Out, Msg)>,
    unpublished: usize,
}

impl Realtime {
    fn process(&mut self, out: &mut [f32]) {
        while let Ok(c) = self.commands.pop() {
            self.engine.apply(c);
        }
        if let Some(old) = self.engine.take_trash() {
            let _ = self.trash.push(old);
        }
        self.engine.render(out);
        let midi = &mut self.midi;
        self.engine.drain_midi(|port, m| {
            let _ = midi.push((port, m));
        });
        // Whole blocks only, so a full ring can't swap the channels.
        if self.recording.load(Ordering::Relaxed) && self.tape.slots() >= out.len() {
            for &s in out.iter() {
                let _ = self.tape.push(s);
            }
        }
        // try_lock: if the UI is reading, skip this update instead of waiting.
        // The window draws 30 times a second, so publishing more often is waste.
        self.unpublished += out.len() / 2;
        if self.unpublished >= PUBLISH_EVERY {
            if let Ok(mut s) = self.snapshot.try_lock() {
                self.engine.snapshot(&mut s);
                self.unpublished = 0;
            }
        }
    }
}

pub fn sample_rate() -> u32 {
    if std::env::var_os("LUX_SILENT").is_some() {
        return 48_000;
    }
    cpal::default_host()
        .default_output_device()
        .and_then(|d| d.default_output_config().ok())
        .map(|c| c.sample_rate().0)
        .unwrap_or(48_000)
}

/// Starts playback. Without an output device the engine still runs, silently,
/// so the sequencer and the visuals keep working.
pub fn start(
    engine: Engine,
    commands: Consumer<Command>,
    snapshot: Arc<Mutex<Snapshot>>,
    recording: Arc<AtomicBool>,
    tape: Producer<f32>,
    midi: Producer<(Out, Msg)>,
) -> Consumer<Arc<ChordMap>> {
    let (trash, trash_rx) = RingBuffer::new(16);
    let rt = Arc::new(Mutex::new(Realtime { engine, commands, snapshot, trash, recording, tape, midi, unpublished: 0 }));

    std::thread::spawn(move || {
        match open(rt.clone()) {
            Ok(stream) => {
                std::thread::park();
                drop(stream);
            }
            Err(e) => {
                eprintln!("lux minima: no audio output ({e}), running silently");
                let mut buf = [0f32; 512];
                loop {
                    rt.lock().unwrap().process(&mut buf);
                    std::thread::sleep(Duration::from_micros(5333));
                }
            }
        }
    });
    trash_rx
}

fn open(rt: Arc<Mutex<Realtime>>) -> Result<cpal::Stream, String> {
    if std::env::var_os("LUX_SILENT").is_some() {
        return Err("LUX_SILENT is set".into());
    }
    let device = cpal::default_host().default_output_device().ok_or("no default device")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let channels = supported.channels() as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let stream = match format {
        cpal::SampleFormat::F32 => build(&device, &config, channels, rt, |s| s),
        cpal::SampleFormat::I16 => build(&device, &config, channels, rt, |s| (s * 32767.0) as i16),
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn build<T: cpal::SizedSample + Send + 'static>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    rt: Arc<Mutex<Realtime>>,
    convert: fn(f32) -> T,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    let mut stereo = vec![0f32; 1 << 16];
    device.build_output_stream(
        config,
        move |out: &mut [T], _| {
            let n = (out.len() / channels * 2).min(stereo.len());
            rt.lock().unwrap().process(&mut stereo[..n]);
            for (frame, src) in out.chunks_exact_mut(channels).zip(stereo[..n].chunks_exact(2)) {
                for (c, s) in frame.iter_mut().enumerate() {
                    *s = convert(src[c.min(1)]);
                }
            }
        },
        |e| eprintln!("lux minima: stream error: {e}"),
        None,
    )
}

/// Writes the tape to WAV. Owns all the file I/O for recording.
pub fn recorder(sample_rate: u32, mut tape: Consumer<f32>, msgs: Receiver<Rec>, recording: Arc<AtomicBool>, done: Sender<Result<PathBuf, String>>) {
    std::thread::spawn(move || {
        let spec = hound::WavSpec { channels: 2, sample_rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
        let mut file: Option<(hound::WavWriter<std::io::BufWriter<std::fs::File>>, PathBuf)> = None;
        loop {
            let mut stop = false;
            while let Ok(m) = msgs.try_recv() {
                match m {
                    Rec::Start(path) => {
                        while tape.pop().is_ok() {}
                        match hound::WavWriter::create(&path, spec) {
                            Ok(w) => {
                                file = Some((w, path.clone()));
                                recording.store(true, Ordering::Relaxed);
                                let _ = done.send(Ok(path));
                            }
                            Err(e) => {
                                let _ = done.send(Err(e.to_string()));
                            }
                        }
                    }
                    Rec::Stop => stop = true,
                }
            }
            if let Some((w, _)) = file.as_mut() {
                while let Ok(s) = tape.pop() {
                    let _ = w.write_sample(s);
                }
            }
            if stop {
                match file.take() {
                    Some((w, path)) => {
                        let r = w.finalize().map(|_| path).map_err(|e| e.to_string());
                        let _ = done.send(r);
                    }
                    None => {
                        let _ = done.send(Err("not recording".into()));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
}
