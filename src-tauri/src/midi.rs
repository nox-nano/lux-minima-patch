//! The virtual MIDI ports other programs plug into. Inputs land on the engine's
//! command queue, and outputs are written from their own thread so that the
//! audio callback never waits on the MIDI system.

use crate::source::Queue;
use lux_core::midi::{In, Msg, Out};
use rtrb::Consumer;

/// Names as they appear in other programs' port lists.
pub const NOX_OUT: &str = "lux-minima nox out";
pub const LUX_IN: &str = "lux-minima lux in";
pub const LUX_OUT: &str = "lux-minima lux out";
pub const VOX_IN: &str = "lux-minima vox in";

/// Channel messages only: clock and system messages have no meaning here.
fn parse(bytes: &[u8]) -> Option<Msg> {
    let status = *bytes.first()?;
    (0x80..0xF0).contains(&status).then(|| [status, bytes.get(1).copied().unwrap_or(0), bytes.get(2).copied().unwrap_or(0)])
}

/// The bytes to send: program change and channel pressure are two long, and
/// CoreMIDI would pass a third on as a stray.
fn wire(msg: &Msg) -> &[u8] {
    &msg[..if matches!(msg[0] & 0xF0, 0xC0 | 0xD0) { 2 } else { 3 }]
}

#[cfg(unix)]
mod ports {
    use super::*;
    use lux_core::engine::Command;
    use midir::os::unix::{VirtualInput, VirtualOutput};
    use midir::{MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn input(name: &str, to: In, queue: Queue) -> Result<MidiInputConnection<()>, String> {
        let mut m = MidiInput::new(name).map_err(|e| e.to_string())?;
        m.ignore(midir::Ignore::All);
        m.create_virtual(
            name,
            move |_, bytes, _| {
                if let Some(msg) = parse(bytes) {
                    queue.send(Command::Midi(to, msg));
                }
            },
            (),
        )
        .map_err(|e| e.to_string())
    }

    fn output(name: &str) -> Result<MidiOutputConnection, String> {
        MidiOutput::new(name).map_err(|e| e.to_string())?.create_virtual(name).map_err(|e| e.to_string())
    }

    /// Opens the four ports and keeps them open. Returns one line for each problem.
    pub fn start(queue: Queue, mut outgoing: Consumer<(Out, Msg)>) -> Vec<String> {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut problems = vec![];
            let mut note = |name: &str, e: &String| problems.push(format!("{name}: {e}"));
            let inputs: Vec<_> = [(LUX_IN, In::Lux), (VOX_IN, In::Vox)]
                .into_iter()
                .filter_map(|(name, to)| input(name, to, queue.clone()).map_err(|e| note(name, &e)).ok())
                .collect();
            let mut nox = output(NOX_OUT).map_err(|e| note(NOX_OUT, &e)).ok();
            let mut lux = output(LUX_OUT).map_err(|e| note(LUX_OUT, &e)).ok();
            let _ = tx.send(problems);
            let _keep_open = inputs;
            loop {
                let mut idle = true;
                while let Ok((port, msg)) = outgoing.pop() {
                    idle = false;
                    let conn = match port {
                        Out::Nox => nox.as_mut(),
                        Out::Lux => lux.as_mut(),
                    };
                    if let Some(c) = conn {
                        let _ = c.send(wire(&msg));
                    }
                }
                if idle {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        });
        rx.recv().unwrap_or_else(|_| vec!["midi thread stopped".into()])
    }
}

#[cfg(unix)]
pub use ports::start;

/// Windows has no virtual ports. A loopback driver such as loopMIDI would be needed.
#[cfg(not(unix))]
pub fn start(_queue: Queue, _outgoing: Consumer<(Out, Msg)>) -> Vec<String> {
    vec!["virtual midi ports need Linux or macOS".into()]
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use lux_core::engine::Command;
    use midir::{Ignore, MidiInput, MidiOutput};
    use rtrb::RingBuffer;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn only_channel_messages_are_taken() {
        assert_eq!(parse(&[0x90, 60, 100]), Some([0x90, 60, 100]));
        assert_eq!(parse(&[0xC2, 5]), Some([0xC2, 5, 0]));
        assert_eq!(parse(&[0xF8]), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn short_messages_go_out_short() {
        assert_eq!(wire(&[0x90, 60, 100]), [0x90, 60, 100]);
        assert_eq!(wire(&[0xD0, 90, 0]), [0xD0, 90]);
    }

    /// Goes through the real MIDI system, so it passes trivially on a machine without one.
    #[test]
    fn the_ports_carry_messages_both_ways() {
        if cfg!(target_os = "linux") && !std::path::Path::new("/dev/snd/seq").exists() {
            eprintln!("no ALSA sequencer here, skipping");
            return;
        }
        let (cmd_tx, mut cmd_rx) = RingBuffer::new(64);
        let (mut out_tx, out_rx) = RingBuffer::new(64);
        let problems = start(Queue(Arc::new(Mutex::new(cmd_tx))), out_rx);
        assert!(problems.is_empty(), "{problems:?}");

        // Another program sends to lux in and vox in.
        for (name, msg) in [(LUX_IN, [0x90, 60, 100]), (VOX_IN, [0x99, 36, 90])] {
            let client = MidiOutput::new("test sender").unwrap();
            let port = client.ports().into_iter().find(|p| client.port_name(p).unwrap().contains(name)).expect(name);
            let mut conn = client.connect(&port, "t").unwrap();
            conn.send(&msg).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut got = vec![];
        while let Ok(c) = cmd_rx.pop() {
            if let Command::Midi(to, m) = c {
                got.push((to, m));
            }
        }
        assert_eq!(got, vec![(In::Lux, [0x90, 60, 100]), (In::Vox, [0x99, 36, 90])]);

        // Another program listens to nox out.
        let mut listener = MidiInput::new("test listener").unwrap();
        listener.ignore(Ignore::None);
        let port = listener.ports().into_iter().find(|p| listener.port_name(p).unwrap().contains(NOX_OUT)).expect("nox out");
        let heard = Arc::new(Mutex::new(vec![]));
        let sink = heard.clone();
        let _conn = listener.connect(&port, "t", move |_, b, _| sink.lock().unwrap().push(b.to_vec()), ()).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        out_tx.push((Out::Nox, [0x95, 40, 127])).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(*heard.lock().unwrap(), vec![vec![0x95, 40, 127]]);
    }
}
