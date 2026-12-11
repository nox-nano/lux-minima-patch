//! Reads an image, a video or the camera through ffmpeg, which hands over raw
//! pixels whatever the codec. Each frame is cut into cells for the engine.

use lux_core::engine::Command;
use lux_core::media;
use rtrb::Producer;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command as Process, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Pixels per cell, per side.
const SUB: usize = 4;
const FPS: u32 = 12;
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];

/// The ffmpeg bundled beside the app's executable comes first. Without one,
/// an app opened from the Finder gets a bare PATH without Homebrew, so look
/// where Homebrew and MacPorts put ffmpeg before falling back to PATH.
fn ffmpeg() -> std::path::PathBuf {
    let bundled = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("ffmpeg")));
    if let Some(p) = bundled.filter(|p| p.is_file()) {
        return p;
    }
    const KNOWN: &[&str] = &["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/opt/local/bin/ffmpeg"];
    if cfg!(target_os = "macos") {
        if let Some(p) = KNOWN.iter().find(|p| Path::new(p).exists()) {
            return p.into();
        }
    }
    "ffmpeg".into()
}

#[derive(Clone)]
pub enum Input {
    File(String),
    Camera,
}

#[derive(Clone)]
pub struct Queue(pub Arc<Mutex<Producer<Command>>>);

impl Queue {
    pub fn send(&self, c: Command) {
        let mut c = c;
        loop {
            // A full queue means the audio thread is mid-block. It drains within milliseconds.
            match self.0.lock().unwrap().push(c) {
                Ok(()) => return,
                Err(rtrb::PushError::Full(back)) => c = back,
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[derive(Default)]
pub struct Picture {
    pub seq: u64,
    pub rgb: Vec<u8>,
}

pub struct Source {
    queue: Queue,
    pub picture: Arc<Mutex<Picture>>,
    generation: Arc<AtomicU64>,
    child: Arc<Mutex<Option<Child>>>,
    current: Mutex<Option<Input>>,
}

fn args(input: &Input, w: usize, h: usize) -> Vec<String> {
    let (sw, sh) = (w * SUB, h * SUB);
    let cover = format!("scale={sw}:{sh}:force_original_aspect_ratio=increase:flags=area,crop={sw}:{sh}");
    let mut a: Vec<String> = ["-v", "error", "-nostdin"].iter().map(|s| s.to_string()).collect();
    let mut add = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
    let moving = format!("{cover},fps={FPS}");
    match input {
        // AVFoundation refuses its default rate on most Macs, so ask for 30.
        Input::Camera if cfg!(target_os = "macos") => add(&["-f", "avfoundation", "-framerate", "30", "-i", "0:none", "-vf", &moving]),
        Input::Camera => add(&["-f", "v4l2", "-i", "/dev/video0", "-vf", &moving]),
        Input::File(path) => {
            let ext = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if IMAGES.contains(&ext.as_str()) {
                add(&["-i", path, "-vf", &cover, "-frames:v", "1"]);
            } else {
                add(&["-re", "-stream_loop", "-1", "-i", path, "-vf", &moving]);
            }
        }
    }
    add(&["-pix_fmt", "rgb24", "-f", "rawvideo", "-"]);
    a
}

impl Source {
    pub fn new(queue: Queue) -> Self {
        Self { queue, picture: Default::default(), generation: Default::default(), child: Default::default(), current: Mutex::new(None) }
    }

    fn halt(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    pub fn stop(&self) {
        self.halt();
        *self.current.lock().unwrap() = None;
        self.queue.send(Command::Source(false));
    }

    /// Read again at a new grid size. A knob drag lands here, so it doesn't wait.
    pub fn restart(&self, w: usize, h: usize) {
        let input = self.current.lock().unwrap().clone();
        if let Some(input) = input {
            let _ = self.spawn(input, w, h);
        }
    }

    /// Start reading, and wait for the first frame so a bad file reports an error.
    pub fn open(&self, input: Input, w: usize, h: usize) -> Result<(), String> {
        let first = self.spawn(input.clone(), w, h)?;
        match first.recv_timeout(Duration::from_secs(6)) {
            Ok(Ok(())) => {
                *self.current.lock().unwrap() = Some(input);
                Ok(())
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err("no picture arrived from ffmpeg".into()),
        }
    }

    fn spawn(&self, input: Input, w: usize, h: usize) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        self.halt();
        let id = self.generation.load(Ordering::SeqCst);
        let mut child = Process::new(ffmpeg())
            .args(args(&input, w, h))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not start ffmpeg: {e}"))?;
        let mut out = child.stdout.take().ok_or("no ffmpeg output")?;
        let mut err = child.stderr.take().ok_or("no ffmpeg errors")?;
        *self.child.lock().unwrap() = Some(child);

        let (first_tx, first_rx) = channel();
        let (queue, picture, generation) = (self.queue.clone(), self.picture.clone(), self.generation.clone());
        std::thread::spawn(move || {
            let mut rgb = vec![0u8; w * SUB * h * SUB * 3];
            let mut cells = vec![0u8; w * h];
            let mut mean = vec![0u8; w * h * 3];
            let mut last = vec![0u8; w * h];
            let mut started = false;
            while out.read_exact(&mut rgb).is_ok() {
                if generation.load(Ordering::SeqCst) != id {
                    return;
                }
                // The desktop keeps the standard colour ranges; the browser can move them.
                media::analyse(&rgb, w, h, SUB, &media::Hues::default(), &mut cells, &mut mean);
                if !started {
                    queue.send(Command::Source(true));
                    let _ = first_tx.send(Ok(()));
                    started = true;
                }
                for (i, (new, old)) in cells.iter().zip(last.iter_mut()).enumerate() {
                    if new != old {
                        *old = *new;
                        queue.send(Command::Input((i % w) as u8, (i / w) as u8, *new));
                    }
                }
                let mut p = picture.lock().unwrap();
                p.seq += 1;
                p.rgb.clear();
                p.rgb.extend_from_slice(&mean);
            }
            if !started {
                let mut text = String::new();
                let _ = err.read_to_string(&mut text);
                let line = text.lines().last().unwrap_or("ffmpeg could not read this source").to_string();
                let _ = first_tx.send(Err(line));
            }
        });
        Ok(first_rx)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.halt();
    }
}
