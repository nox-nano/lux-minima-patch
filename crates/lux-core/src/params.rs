//! One table of every knob. The UI builds itself from this table.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    pub name: &'static str,
    pub group: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// 0 means continuous.
    pub step: f64,
    pub log: bool,
    pub help: &'static str,
}

macro_rules! params {
    ($($id:ident $name:literal $group:literal $min:literal $max:literal $def:literal $step:literal $log:literal $help:literal;)*) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum P { $($id),* }
        pub const PARAMS: &[ParamDef] = &[
            $(ParamDef { name: $name, group: $group, min: $min, max: $max, default: $def, step: $step, log: $log, help: $help }),*
        ];
    };
}

params! {
    Low  "low"  "out" -12.0  12.0  0.0   0.0  false "low shelf, in dB";
    High "high" "out" -12.0  12.0  0.0   0.0  false "high shelf, in dB";
    Cut  "cut"  "out" 200.0  18000.0 18000.0 0.0 true "master low-pass, in Hz";
    Rev  "rev"  "out" 0.0    1.0   0.3   0.0  false "reverb level";
    Size "size" "out" 0.0    1.0   0.65  0.0  false "reverb length";
    Dly  "dly"  "out" 0.0    1.0   0.15  0.0  false "ping-pong delay level";
    Time "time" "out" 1.0    8.0   3.0   1.0  false "delay time, in ticks";
    Fb   "fb"   "out" 0.0    0.9   0.55  0.0  false "delay feedback";
    Drv  "drv"  "out" 0.0    1.0   0.15  0.0  false "soft saturation";
    Gain "gain" "out" 0.0    1.0   0.7   0.0  false "master level";

    Snap "snap" "lux" 0.0    1.0   1.0   0.0  false "0 keeps the cell's raw pitch, 1 locks to the exact chord. Between, the figure turns";
    Span "span" "lux" 1.0    4.0   2.0   1.0  false "octaves across the grid";
    K    "k"    "lux" 3.0    16.0  8.0   1.0  false "relations with whole numbers up to k are counted";
    Eps  "eps"  "lux" 0.002  0.2   0.02  0.0  true  "epsilon: how sharply the peaks are capped";
    Dry  "dry"  "lux" 0.0    1.0   0.5   0.0  false "how loud the incoming note itself is under its chord";
    Wid  "wid"  "lux" 0.0    1.0   1.0   0.0  false "right channel delay: 0 draws a line, 1 is a quarter cycle and draws a circle";
    ShU  "shu"  "lux" 0.0    1.0   0.15  0.0  false "chord shape for notes that send no place: across the plane";
    ShV  "shv"  "lux" 0.0    1.0   0.61  0.0  false "chord shape for notes that send no place: up the plane";
    ToVox ">vox" "lux" 0.0   1.0   1.0   1.0  false "internal cable from lux to vox. Turn off when lux out goes through another app";

    Bpm  "bpm"  "nox" 20.0   300.0 120.0 1.0  false "beats per minute, four ticks to the beat";
    Rows "rows" "nox" 4.0    48.0  24.0  2.0  false "how finely the source is divided: rows, with twice as many columns";
    Thr  "thr"  "nox" 0.0    1.0   0.35  0.0  false "brightness a cell needs to be active";
    Read "read" "nox" 0.0    1.0   0.0   1.0  false "0 sweeps one column per tick, 1 fires cells as they light up (for video)";

    Auto "auto" "nox"  0.0   1.0   0.0   1.0  false "0 plays the digits drawn on the grid, 1 runs the grid as the wave automaton";
    Base "base" "nox" 0.0    127.0 36.0  1.0  false "midi note of the bottom row";
    Scale "scale" "nox" 0.0  4.0   4.0   1.0  false "what the rows climb: one note, chromatic, major, minor or pentatonic";
    Gate "gate" "nox" 1.0    16.0  1.0   1.0  false "note length, in ticks";
    Poly "poly" "nox" 1.0    8.0   2.0   1.0  false "how many cells may fire per tick, strongest first";
    ToLux ">lux" "nox" 0.0   1.0   1.0   1.0  false "internal cable from nox to lux. Turn off when nox out goes through another app";
    M    "m"    "auto" 1.0   35.0  2.0   1.0  false "multiplier: the tail of a wave is the orbit 1, M, M^2 ... mod N";
    N    "n"    "auto" 2.0   36.0  9.0   1.0  false "modulus: the circle the orbit runs on";
    T    "t"    "auto" 1.0   8.0   1.0   1.0  false "threshold: excited neighbours needed to ignite";
    C    "c"    "auto" 1.0   8.0   5.0   1.0  false "caustic: excited neighbours at which an ignition makes a note";
    Dice "dice" "auto" 0.0   1.0   0.06  0.0  false "chance per tick that a ? fires";

    Red    "red"    "map" 0.0 8.0 0.0 1.0 false "the instrument red plays, 8 for the drums";
    Orange "orange" "map" 0.0 8.0 1.0 1.0 false "the instrument orange plays, 8 for the drums";
    Yellow "yellow" "map" 0.0 8.0 2.0 1.0 false "the instrument yellow plays, 8 for the drums";
    Green  "green"  "map" 0.0 8.0 3.0 1.0 false "the instrument green plays, 8 for the drums";
    Cyan   "cyan"   "map" 0.0 8.0 4.0 1.0 false "the instrument cyan plays, 8 for the drums";
    Blue   "blue"   "map" 0.0 8.0 5.0 1.0 false "the instrument blue plays, 8 for the drums";
    Violet "violet" "map" 0.0 8.0 6.0 1.0 false "the instrument violet plays, 8 for the drums";
    Grey   "grey"   "map" 0.0 8.0 7.0 1.0 false "the instrument grey and white play, 8 for the drums";

    HOrange "orange.h" "hue" 0.0 360.0 15.0  1.0 false "hue, in degrees, where the orange range begins";
    HYellow "yellow.h" "hue" 0.0 360.0 45.0  1.0 false "hue, in degrees, where the yellow range begins";
    HGreen  "green.h"  "hue" 0.0 360.0 75.0  1.0 false "hue, in degrees, where the green range begins";
    HCyan   "cyan.h"   "hue" 0.0 360.0 165.0 1.0 false "hue, in degrees, where the cyan range begins";
    HBlue   "blue.h"   "hue" 0.0 360.0 200.0 1.0 false "hue, in degrees, where the blue range begins";
    HViolet "violet.h" "hue" 0.0 360.0 260.0 1.0 false "hue, in degrees, where the violet range begins";
    HRed    "red.h"    "hue" 0.0 360.0 345.0 1.0 false "hue, in degrees, where the red range begins. It runs round to orange";
    GreySat "grey.s"   "hue" 0.0 1.0   0.2   0.0 false "saturation below which a pixel counts as grey";

    Octs "octs" "range" 0.0  8.0   0.0   1.0  false "octaves the rows fit into before they wrap round to the base. 0 never wraps";
    VMin "vmin" "range" 0.0  127.0 0.0   1.0  false "velocity of the dimmest cell that plays";
    VMax "vmax" "range" 0.0  127.0 127.0 1.0  false "velocity of the brightest cell";
}

/// Fixed knobs, before the per-channel ones.
pub const COUNT: usize = PARAMS.len();
pub const CHANNELS: usize = 9;
/// The last channel is the drum kit: it only uses level, octave, decay, pan and send.
pub const DRUM: usize = 8;

/// Per-channel settings, in the order of `CH_FIELDS`.
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum F {
    On,
    Vol,
    Wave,
    Oct,
    Fm,
    Fmr,
    Atk,
    Dec,
    Lp,
    Pan,
    Send,
    Sus,
}

struct Field {
    name: &'static str,
    min: f64,
    max: f64,
    step: f64,
    log: bool,
    help: &'static str,
}

const CH_FIELDS: [Field; 12] = [
    Field { name: "on", min: 0.0, max: 1.0, step: 1.0, log: false, help: "plays or mutes this colour" },
    Field { name: "vol", min: 0.0, max: 1.5, step: 0.0, log: false, help: "this colour's level" },
    Field { name: "wave", min: 0.0, max: 3.0, step: 1.0, log: false, help: "waveform: sine, triangle, saw or square" },
    Field { name: "oct", min: -2.0, max: 2.0, step: 1.0, log: false, help: "octave shift" },
    Field { name: "fm", min: 0.0, max: 4.0, step: 0.0, log: false, help: "phase modulation depth: brightness that decays with the note" },
    Field { name: "fmr", min: 0.25, max: 8.0, step: 0.0, log: true, help: "modulator ratio. Whole numbers are harmonic, others are metallic" },
    Field { name: "atk", min: 1.0, max: 1000.0, step: 0.0, log: true, help: "attack, in ms" },
    Field { name: "dec", min: 20.0, max: 6000.0, step: 0.0, log: true, help: "decay, in ms" },
    Field { name: "lp", min: 100.0, max: 16000.0, step: 0.0, log: true, help: "this colour's low-pass filter, in Hz" },
    Field { name: "pan", min: -1.0, max: 1.0, step: 0.0, log: false, help: "stereo position" },
    Field { name: "send", min: 0.0, max: 1.0, step: 0.0, log: false, help: "how much of this colour goes to the reverb" },
    Field { name: "sus", min: 0.0, max: 1.0, step: 0.0, log: false, help: "level held until the note-off. 0 lets the note ring out on its decay" },
];

pub const FIELDS: usize = CH_FIELDS.len();
pub const TOTAL: usize = COUNT + CHANNELS * FIELDS;

/// Starting sound of each colour: vol, wave, oct, fm, fmr, atk, dec, lp, pan, send, sus.
const INSTRUMENTS: [[f64; 11]; CHANNELS] = [
    [1.1, 0.0, -1.0, 0.9, 1.0, 6.0, 900.0, 16000.0, 0.0, 0.5, 0.0],
    [0.9, 0.0, 0.0, 1.3, 3.0, 2.0, 320.0, 16000.0, 0.0, 1.0, 0.0],
    [0.7, 0.0, 1.0, 1.8, 3.5, 2.0, 1800.0, 16000.0, 0.0, 1.0, 0.0],
    [1.0, 0.0, 0.0, 0.5, 2.0, 5.0, 800.0, 16000.0, 0.0, 1.0, 0.0],
    [0.7, 0.0, 1.0, 0.7, 5.0, 2.0, 500.0, 16000.0, 0.0, 1.0, 0.0],
    [0.9, 0.0, 0.0, 0.2, 2.0, 320.0, 2600.0, 16000.0, 0.0, 1.0, 0.6],
    [0.75, 0.0, 0.0, 2.0, 1.0, 30.0, 700.0, 16000.0, 0.0, 1.0, 0.5],
    [1.0, 0.0, 0.0, 0.0, 1.0, 4.0, 1000.0, 16000.0, 0.0, 1.0, 0.0],
    [1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 400.0, 16000.0, 0.0, 0.6, 0.0],
];

pub type Values = [f64; TOTAL];

/// Index of a channel's field in `Values`.
#[inline]
pub const fn ch(channel: usize, field: F) -> usize {
    COUNT + channel * FIELDS + field as usize
}

/// Every knob, fixed then per-channel. Named like `c3.dec`.
pub fn all() -> &'static [ParamDef] {
    static ALL: OnceLock<Vec<ParamDef>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = PARAMS.to_vec();
        for c in 0..CHANNELS {
            let group: &'static str = Box::leak(format!("c{c}").into_boxed_str());
            for (i, f) in CH_FIELDS.iter().enumerate() {
                let name: &'static str = Box::leak(format!("c{c}.{}", f.name).into_boxed_str());
                let default = if i == 0 { 1.0 } else { INSTRUMENTS[c][i - 1] };
                v.push(ParamDef { name, group, min: f.min, max: f.max, default, step: f.step, log: f.log, help: f.help });
            }
        }
        v
    })
}

pub fn defaults() -> Values {
    let mut v = [0.0; TOTAL];
    for (i, d) in all().iter().enumerate() {
        v[i] = d.default;
    }
    v
}

pub fn find(name: &str) -> Option<usize> {
    all().iter().position(|d| d.name == name)
}

pub fn clamp(i: usize, v: f64) -> f64 {
    let d = &all()[i];
    let v = v.clamp(d.min, d.max);
    if d.step > 0.0 {
        (v / d.step).round() * d.step
    } else {
        v
    }
}
