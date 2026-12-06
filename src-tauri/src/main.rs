#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod midi;
mod source;

use audio::Rec;
use lux_core::chord::ChordMap;
use lux_core::engine::{Command, Engine};
use lux_core::params::{self, P};
use lux_core::patch;
use lux_core::snapshot::{Encoder, Snapshot};
use rtrb::RingBuffer;
use serde::Serialize;
use source::{Input, Queue, Source};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;

/// What the chord map depends on.
#[derive(Clone, Copy)]
struct MapSpec {
    w: usize,
    h: usize,
    span: f64,
    k: u32,
    eps: f64,
}

struct App {
    queue: Queue,
    snapshot: Arc<Mutex<Snapshot>>,
    map: Arc<Mutex<Arc<ChordMap>>>,
    builder: Sender<MapSpec>,
    spec: Mutex<MapSpec>,
    source: Source,
    recording: Arc<AtomicBool>,
    rec_tx: Sender<Rec>,
    rec_done: Mutex<Receiver<Result<PathBuf, String>>>,
    generation: Arc<AtomicU64>,
    midi_problems: Vec<String>,
}

impl App {
    fn send(&self, c: Command) {
        self.queue.send(c);
    }

    fn resize(&self, w: usize, h: usize) {
        self.send(Command::Size(w as u8, h as u8));
        {
            let mut spec = self.spec.lock().unwrap();
            spec.w = w;
            spec.h = h;
            let _ = self.builder.send(*spec);
        }
        self.source.restart(w, h);
    }

    fn send_param(&self, id: usize, value: f64) {
        self.send(Command::Param(id as u8, value));
        let v = params::clamp(id, value);
        if id == P::Rows as usize {
            self.resize(v as usize * 2, v as usize);
        } else if id == P::K as usize || id == P::Eps as usize || id == P::Span as usize {
            let mut spec = self.spec.lock().unwrap();
            if id == P::K as usize {
                spec.k = v as u32;
            } else if id == P::Eps as usize {
                spec.eps = v;
            } else {
                spec.span = v;
            }
            let _ = self.builder.send(*spec);
        }
    }

    fn apply_patch(&self, p: &patch::Patch) {
        for c in p.commands() {
            match c {
                Command::Param(i, v) => self.send_param(i as usize, v),
                Command::Size(w, h) => self.resize(w as usize, h as usize),
                c => self.send(c),
            }
        }
    }

    fn size(&self) -> (usize, usize) {
        let s = self.spec.lock().unwrap();
        (s.w, s.h)
    }
}

#[derive(Serialize)]
struct ParamJson {
    name: &'static str,
    group: &'static str,
    min: f64,
    max: f64,
    default: f64,
    step: f64,
    log: bool,
    help: &'static str,
}

#[tauri::command]
fn params() -> Vec<ParamJson> {
    params::all().iter().map(|d| ParamJson { name: d.name, group: d.group, min: d.min, max: d.max, default: d.default, step: d.step, log: d.log, help: d.help }).collect()
}

/// Streams frames to the window. A reload subscribes again and ends the old stream.
#[tauri::command]
fn subscribe(channel: Channel<InvokeResponseBody>, app: State<'_, App>) {
    let id = app.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let generation = app.generation.clone();
    let snapshot = app.snapshot.clone();
    let map = app.map.clone();
    let picture = app.source.picture.clone();
    let recording = app.recording.clone();
    std::thread::spawn(move || {
        let mut encoder = Encoder::default();
        while generation.load(Ordering::SeqCst) == id {
            let m = map.lock().unwrap().clone();
            let bytes = {
                let p = picture.lock().unwrap();
                encoder.encode(&snapshot.lock().unwrap(), &m, (p.seq, &p.rgb), recording.load(Ordering::Relaxed))
            };
            if channel.send(InvokeResponseBody::Raw(bytes)).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(33));
        }
    });
}

#[tauri::command(async)]
fn open_source(path: String, app: State<'_, App>) -> Result<(), String> {
    let (w, h) = app.size();
    app.source.open(Input::File(path), w, h)
}

#[tauri::command(async)]
fn open_camera(app: State<'_, App>) -> Result<(), String> {
    if cfg!(target_os = "linux") && !std::path::Path::new("/dev/video0").exists() {
        return Err("no camera found at /dev/video0".into());
    }
    let (w, h) = app.size();
    app.source.open(Input::Camera, w, h)
}

/// What went wrong opening the ports, if anything.
#[tauri::command]
fn midi_problems(app: State<'_, App>) -> Vec<String> {
    app.midi_problems.clone()
}

#[tauri::command(async)]
fn field_slice(span: f64, k: u32, eps: f64, n: usize) -> Vec<f32> {
    lux_core::chord::slice(span.clamp(1.0, 4.0), k.clamp(3, 16), eps.clamp(0.002, 0.2), n.clamp(2, 1024))
}

#[tauri::command]
fn stop_source(app: State<'_, App>) {
    app.source.stop();
}

#[tauri::command]
fn set_param(id: usize, value: f64, app: State<'_, App>) {
    if id < params::TOTAL {
        app.send_param(id, value);
    }
}

#[tauri::command]
fn set_cells(cells: Vec<(u8, u8, u8)>, app: State<'_, App>) {
    for (x, y, g) in cells {
        app.send(Command::Set(x, y, g));
    }
}

#[tauri::command]
fn clear(app: State<'_, App>) {
    app.send(Command::Clear);
}

#[tauri::command]
fn play(on: bool, app: State<'_, App>) {
    app.send(Command::Play(on));
}

#[tauri::command]
fn panic(app: State<'_, App>) {
    app.send(Command::Panic);
}

#[tauri::command]
fn resize(w: usize, h: usize, app: State<'_, App>) {
    app.resize(w.clamp(4, 128), h.clamp(4, 64));
}

fn home_dir(sub: &str) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let dir = PathBuf::from(home).join("Music/lux-minima").join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn patch_path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("bad patch name: {name}"));
    }
    Ok(home_dir("patches")?.join(format!("{name}.nox")))
}

#[tauri::command]
fn save(name: String, app: State<'_, App>) -> Result<String, String> {
    let path = patch_path(&name)?;
    let text = {
        let s = app.snapshot.lock().unwrap();
        patch::serialize(&s.params, &s.grid_text())
    };
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn load(name: String, app: State<'_, App>) -> Result<String, String> {
    let path = patch_path(&name)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => patch::demo(&name).ok_or(format!("no patch named {name}"))?.to_string(),
    };
    app.apply_patch(&patch::parse(&text));
    Ok(format!("loaded {name}"))
}

#[tauri::command]
fn patches() -> Result<Vec<String>, String> {
    let mut out: Vec<String> = patch::DEMOS.iter().map(|d| d.0.to_string()).collect();
    for e in std::fs::read_dir(home_dir("patches")?).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "nox") {
            if let Some(s) = p.file_stem().and_then(|s| s.to_str()) {
                if !out.iter().any(|n| n == s) {
                    out.push(s.to_string());
                }
            }
        }
    }
    Ok(out)
}

#[tauri::command]
fn record(on: bool, app: State<'_, App>) -> Result<String, String> {
    let done = app.rec_done.lock().unwrap();
    if on {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
        let path = home_dir("recordings")?.join(format!("lux-{stamp}.wav"));
        app.rec_tx.send(Rec::Start(path)).map_err(|e| e.to_string())?;
    } else {
        app.recording.store(false, Ordering::Relaxed);
        app.rec_tx.send(Rec::Stop).map_err(|e| e.to_string())?;
    }
    let path = done.recv_timeout(Duration::from_secs(5)).map_err(|e| e.to_string())??;
    Ok(path.display().to_string())
}

fn main() {
    let d = params::defaults();
    let rows = d[P::Rows as usize] as usize;
    let spec = MapSpec { w: rows * 2, h: rows, span: d[P::Span as usize], k: d[P::K as usize] as u32, eps: d[P::Eps as usize] };
    let first = Arc::new(ChordMap::build(spec.w, spec.h, spec.span, spec.k, spec.eps));
    let map = Arc::new(Mutex::new(first.clone()));

    let sr = audio::sample_rate();
    let engine = Engine::new(sr as f64, first);

    let (cmd_tx, cmd_rx) = RingBuffer::new(32_768);
    let (tape_tx, tape_rx) = RingBuffer::new(sr as usize * 2 * 8);
    let snapshot = Arc::new(Mutex::new(Snapshot::new(engine.vox.voices)));
    let recording = Arc::new(AtomicBool::new(false));
    let queue = Queue(Arc::new(Mutex::new(cmd_tx)));

    let (midi_tx, midi_rx) = RingBuffer::new(8192);
    let trouble = midi::start(queue.clone(), midi_rx);
    for p in &trouble {
        eprintln!("lux minima: midi: {p}");
    }
    let mut trash = audio::start(engine, cmd_rx, snapshot.clone(), recording.clone(), tape_tx, midi_tx);

    let (rec_tx, rec_rx) = channel();
    let (done_tx, done_rx) = channel();
    audio::recorder(sr, tape_rx, rec_rx, recording.clone(), done_tx);

    // Rebuilds the map off the audio thread. Only the newest request matters
    // while a knob is being turned.
    let (builder, requests) = channel::<MapSpec>();
    {
        let map = map.clone();
        let queue = queue.clone();
        std::thread::spawn(move || {
            while let Ok(mut want) = requests.recv() {
                std::thread::sleep(Duration::from_millis(40));
                while let Ok(newer) = requests.try_recv() {
                    want = newer;
                }
                let m = Arc::new(ChordMap::build(want.w, want.h, want.span, want.k, want.eps));
                *map.lock().unwrap() = m.clone();
                queue.send(Command::Map(m));
                while trash.pop().is_ok() {}
            }
        });
    }

    let app = App {
        source: Source::new(queue.clone()),
        queue,
        snapshot,
        map,
        builder,
        spec: Mutex::new(spec),
        recording,
        rec_tx,
        rec_done: Mutex::new(done_rx),
        generation: Arc::new(AtomicU64::new(0)),
        midi_problems: trouble,
    };
    if let Ok(path) = std::env::var("LUX_SOURCE") {
        let (w, h) = app.size();
        if let Err(e) = app.source.open(Input::File(path), w, h) {
            eprintln!("lux minima: {e}");
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app)
        .invoke_handler(tauri::generate_handler![params, subscribe, midi_problems, field_slice, open_source, open_camera, stop_source, set_param, set_cells, clear, play, panic, resize, save, load, patches, record])
        .run(tauri::generate_context!())
        .expect("error while running lux minima");
}
