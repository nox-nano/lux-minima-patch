//! Lux Minima core: everything that makes a sound or a number.
//!
//! nox  the sequencer: a drawing, image, video, camera or automaton, sent as MIDI
//! lux  the harmonizer: takes MIDI and sends chords from the plane
//! vox  eight instruments and a drum kit, played by MIDI, on a quadrature synth

pub mod chord;
pub mod engine;
pub mod lux;
pub mod media;
pub mod midi;
pub mod nox;
pub mod params;
pub mod patch;
pub mod seq;
pub mod snapshot;
pub mod vox;
