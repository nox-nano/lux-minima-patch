# lux minima

One app, three MIDI devices in a chain: **nox** is a sequencer, **lux** a harmonizer, **vox** a synth and drum kit that records. Each has its own virtual MIDI ports, so any of them can be used alone with Orca, a DAW or anything else that speaks MIDI.
Tauri v2, bun, TypeScript and Rust. The style follows [Orca](https://github.com/hundredrabbits/Orca) and [Pilot](https://github.com/hundredrabbits/Pilot) by Hundred Rabbits. The code and the automaton are new.

```
sudo pacman -Syu webkit2gtk-4.1     # Linux only
brew install rustup nasm            # macOS only, then: rustup default stable
rustup target add wasm32-unknown-unknown
bun install
./scripts/build-ffmpeg.sh           # macOS only, once: the ffmpeg bundled in the app
bun tauri dev
```

`bun tauri build` makes a macOS app and disk image. It is ad-hoc signed and not notarized, so the first launch on another Mac needs right-click → Open. It carries an LGPL build of [FFmpeg](https://ffmpeg.org) 9.1, built by `scripts/build-ffmpeg.sh` from the unmodified source at https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz.

## In a browser

The web build is nox and lux only, playing other software over Web MIDI: Ableton, Max for Live, or anything with a MIDI input. It runs the same Rust core, compiled to WebAssembly, in two workers: a clock that runs the engine slightly ahead and stamps every message with its time, and a builder for the chord maps. The camera, images and video come through the browser. It needs Web MIDI, so Chrome, Brave or Edge, and https or localhost.

```
bun run dev:web                     # http://localhost:1420
bun run build:web                   # static files in dist-web/
```

On a Mac, enable the IAC Driver in Audio MIDI Setup, choose its bus as nox out and lux out in the page, and take it as a MIDI input on a track in Ableton. Choosing a bus as lux in lets a track play lux. A browser can't open its own ports, so these choices replace the desktop app's virtual ports. Patches are kept in the browser.

The page shows only a bar and the grid. Everything else is in windows opened from the bar (or by name in the commander, such as `colours`), which float over the grid and can be dragged anywhere; esc closes the top one.

- **colours**: drag the white marks to move where each colour range begins on the hue circle (`red.h`, `orange.h` … `violet.h`, in degrees), and `grey` sets how pale a pixel must be to count as grey (`grey.s`). The hues of the open picture are drawn above, `fit` moves each boundary to the quietest hue near it, and `even` gives seven equal ranges. Each range has its MIDI channel and the colour it is drawn in on the grid: click its swatch to pick that colour from the source as nox sees it, or click a cell on the grid while the picker is open (with no source, it offers a palette).
- **range**: a keyboard of the notes the rows play (click it to set `base`), `scale`, `octs` (octaves the rows fit into before wrapping back to the base, 0 never wraps), and `vmin` and `vmax`, the velocities of the dimmest and brightest cells. Note names follow Ableton: 60 is C3.
- **source**, **lux**, **auto**, **midi** and **?** hold the rest.

With a video or the camera open, `pause video` in the bar (or shift+space) holds the source on its picture while the grid plays on; space still pauses everything.

The desktop app keeps the standard colour ranges, but reads `octs`, `vmin` and `vmax` from the commander and from patches.

`Dockerfile` builds the web version and serves it with nginx on port 80, for Dokploy or any Docker host. Put it behind HTTPS.

If the window comes up blank (seen on some NVIDIA setups), start it with `WEBKIT_DISABLE_DMABUF_RENDERER=1 bun tauri dev`. It works, but costs more CPU.

Tests and offline rendering need no window:

```
cargo test -p lux-core -p lux-web
cargo run -p lux-core --release --example render -- minima 60 out.wav
```

## The MIDI chain

```
draw, image, video, cam -> nox -> lux -> vox -> record
                            |    ^  |    ^
                    nox out v    |  v    |
                              lux in  lux out, vox in
```

| port | |
|---|---|
| `lux-minima nox out` | the sequencer's notes |
| `lux-minima lux in` | notes to harmonize |
| `lux-minima lux out` | the chords |
| `lux-minima vox in` | notes for the synth and drums |

The ports appear in other programs while the app runs (on Linux they're ALSA ports). The modules are also joined inside the app by two cables, the `>lux` and `>vox` switches. Turn one off when that connection goes through another program, or every note plays twice.

- **Nox into Ableton:** route `nox out` to a MIDI track, and turn off `>lux` if you only want the notes there.
- **Orca into lux and vox:** send Orca to `lux in`. Grid notes keep playing until you clear the grid.
- **Orca straight into vox:** send it to `vox in`.

**Nox's notes.** The row is the pitch, climbing from `base` by `scale`. The colour is the MIDI channel (1-8), the brightness is the velocity, and drums are on channel 10. Just before each note, controllers 74 and 71 give the cell's column and row. `gate` is the note length in ticks, and `poly` how many cells may fire per tick.

**What lux does.** Each note in becomes a chord built on that note: the note (at `dry` level) and two tones above it. The chord's shape comes from a place on the plane: controllers 74 (across) and 71 (down) if the source sends them, which stay in force on that channel, otherwise the `shu` and `shv` knobs. Those start on 4:5:6. Drums pass straight through. Channel 16 is for held notes, which get one tone above them and ring until the note-off.

**Exact pitch.** Inside the app, lux reaches vox at exact ratios. MIDI has only whole semitones, so `lux out` carries the nearest notes, and a chord that goes out and comes back is in equal temperament.

**Vox's channels.** Channels 1-8 are the eight instruments, 9-16 wrap round onto them except for 10 (drums) and 16 (held). Velocity, note-off and pitch bend (2 semitones) all work, and a colour's `sus` holds a note until its note-off. Most colours have `sus` at 0, so they ring out on their decay.

## How it works

**Nox, the input.** Draw on the grid, or drop in an image or video, or use the camera. It's cut into cells by `rows` (with twice as many columns). Each cell looks at its 16 pixels: brightness gives its activation, and the colour range with the most colour gives its channel, shown as a digit.

| channel | colour | vox instrument |
|---|---|---|
| 0 | red | bass |
| 1 | orange | pluck |
| 2 | yellow | bell |
| 3 | green | keys |
| 4 | cyan | glass |
| 5 | blue | pad |
| 6 | violet | reed |
| 7 | grey, white | sine |

These are the defaults. The **spectrum** strip beside nox's sliders shows each colour range above the instrument it plays: click a colour for the next instrument, shift-click or right-click for the one before, use the wheel, or double-click to reset. Any colour can play any of the eight instruments or the drums (`8`, where the row picks the drum, as when drawing `8`). By name, it's `red:5;blue:8` (also `orange`, `yellow`, `green`, `cyan`, `violet`, `grey`). The mapping applies to pictures, video, the camera, drawn digits and the automaton, and it's saved with patches.

`read` 0 sweeps one column per tick, at bpm speed, which suits still images. `read` 1 fires cells as they light up, which suits video and camera. Cells below `thr` stay silent.

**Lux, the chord plane.** The same grid is a map of harmony. A cell is a chord shape: a note, plus two tones whose ratios to it are given by x and y. Unison is bottom-left. The field is the video's sum of reciprocal beats, extended to three tones:

```
S(u, v) = Σ  1 / (|i + j·2^u + l·2^v| / g + ε)     over whole-number rows (i, j, l), each up to k
```

Each row is a line across the plane, and peaks sit where many lines cross, such as 4:5:6 and 3:4:5. Each cell belongs to the peak that dominates it, as in harmonic entropy's domains. **snap** slides the cell's raw pitches onto that peak's exact ratios. Peaks are marked `+`, and the numbers count how many chords have landed on each one. Hover a cell to see its chord.

This is this project's reading of the video and its screenshots, not a transcription of its source paper or of the xen.wiki formula.

**Vox** plays each tone on its channel's instrument. Left is a cosine and right is the same tone a quarter cycle later, so the panel draws the harmonoscope (teal) together with its caustic chords (amber). The sum of two hands is twice the midpoint of the chord joining them, so these are the same object read two ways.

## No source: draw with numbers

With nothing loaded, the grid starts empty and silent. Move the cursor with the arrows or the mouse and type, as in Orca:

| key | |
|---|---|
| `0-7` | draw that colour (see the channel table above) |
| `8` | draw a drum |
| `.`, backspace | erase |
| shift+arrows, or drag | select a block, so one key fills it |
| ctrl+c, ctrl+x, ctrl+v | copy, cut, paste |

A drawn cell is read like a bright cell of a picture, so `read` 0 plays each column as the head crosses it, and `read` 1 plays a digit once as you type it. `8` draws drums: from the bottom row up, kick, snare, closed hat, open hat, clap, two toms and a crash, then round again. Opening a source covers the drawing, and `stop` brings it back. `save` and `load` keep it, and `clear` wipes it.

## The automaton

The wave automaton from the first prototype is still here. Set `auto:1`, or load a demo patch (they all turn it on), and every glyph below gets typed the same way:

| glyph | |
|---|---|
| `.` | rest |
| `1` | wave front: ignites resting neighbours |
| `2-9 a-z` | tail: walks the orbit `1, M, M², … mod N`, rests when it closes |
| `#` | wall |
| `A-Z` | clock: fires every 1 to 26 ticks |
| `?` | dice |
| `:` | ear: makes a chord when a wave reaches it |
| `@` | sun: a held tone |

## Shaping the sound

Each colour has its own settings: level, waveform, octave, FM and its ratio, attack, decay, low-pass, pan and reverb send. Click a colour on the mixer strip under the grid (or press 0-8 when the keys are on the knobs) to show its knobs. Click its `m` to mute it (or press m), and shift-click to solo it.

The `out` knobs shape the whole mix: low and high shelves, master low-pass, reverb level and length, delay level, time and feedback, drive and gain. The `out` meter turns amber when the level reaches the limit.

Everything can be set by name as well, for example `c3.dec:1200;c3.wave:2;cut:4000`.

## Keys

| | |
|---|---|
| arrows | no source: move the grid cursor |
| esc | no source: switch the arrows and digits between the grid and the knobs |
| left, right | knobs: choose a knob |
| 0-8 | knobs: choose a colour, or 8 for the drums |
| m | knobs: mute the chosen colour |
| up, down | knobs: turn it one step (shift for a fine move) |
| space | play, stop |
| `<` `>` | bpm |
| ctrl+o | open a picture or video (or drop one on the window) |
| tab, ctrl+k | commands |
| ctrl+r | record |
| ctrl+p | stop all voices |

Each module has its own controls. **Vox** uses knobs. **Nox** uses sliders, and `read` and `auto` are two-way switches; the automaton's own sliders appear while `auto` is on. **Lux** draws its field as a curve along the bottom edge of the chord plane, with sounding notes marked on it in amber: drag it right for more relations (`k`) and up for sharper peaks (`eps`). Its other settings are faders.

Controls rest on 16 steps. Drag or use the wheel, hold shift while dragging to leave the steps, and double-click to reset. Hover for a description.

## Commands

Separate with `;`. Any knob by name, for example `snap:.93;bpm:140`, plus:

`src:/path/to/file`, `cam`, `stop`, `load:minima` (also `fifth`, `spiral`, `slits`), `save:name`, `patches`, `clear`, `rec`, `panic`, `size:64x32`

`ffmpeg` must be installed: it reads every source. Patches and recordings go to `~/Music/lux-minima/`.

Start with `LUX_SOURCE=/path/to/file bun tauri dev` to open a source at launch.
