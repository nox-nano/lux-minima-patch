// The range window's keyboard: every MIDI note, with the ones the grid's rows
// play marked, the base in amber, and notes flashing as they play. Click or
// drag on it to move the base. Mirrors note_for in crates/lux-core/src/seq.rs.
import { api, type Frame } from '../bridge'
import { C, fit } from '../theme'

const SCALES = [[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], [0, 2, 4, 5, 7, 9, 11], [0, 2, 3, 5, 7, 8, 10], [0, 2, 4, 7, 9]]
const NOTES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']
const BLACK = [1, 3, 6, 8, 10]
const KEY_W = 3
const W = 128 * KEY_W
const H = 44
/** The grid's drum channel, 10 counted from 0. */
const DRUMS = 9

/** As Ableton names them: 60 is C3. */
export const noteName = (n: number) => `${NOTES[n % 12]}${Math.floor(n / 12) - 2}`

function rowNote(row: number, base: number, scale: number, octs: number) {
  let off = 0
  if (scale > 0) {
    const s = SCALES[Math.min(scale - 1, SCALES.length - 1)]
    off = Math.floor(row / s.length) * 12 + s[row % s.length]
  }
  if (octs > 0) off %= 12 * octs
  return Math.max(0, Math.min(127, base + off))
}

export class Keyboard {
  el = document.createElement('div')
  private canvas = document.createElement('canvas')
  private g: CanvasRenderingContext2D
  private text = document.createElement('div')
  private flash = new Float64Array(128)
  private lastTick = -1
  private painted = ''

  constructor(private base: number, private hint: (s: string) => void) {
    this.el.className = 'keyboard'
    this.g = this.canvas.getContext('2d')!
    fit(this.canvas, this.g, W, H)
    this.text.className = 'note'
    this.el.append(this.canvas, this.text)
    const at = (e: PointerEvent) => Math.max(0, Math.min(127, Math.floor((e.clientX - this.canvas.getBoundingClientRect().left) / KEY_W)))
    this.canvas.addEventListener('pointerdown', (e) => {
      this.canvas.setPointerCapture(e.pointerId)
      api.setParam(this.base, at(e))
      const move = (m: PointerEvent) => api.setParam(this.base, at(m))
      const up = () => { this.canvas.removeEventListener('pointermove', move); this.canvas.removeEventListener('pointerup', up) }
      this.canvas.addEventListener('pointermove', move)
      this.canvas.addEventListener('pointerup', up)
    })
    this.canvas.addEventListener('pointermove', (e) => this.hint(`${noteName(at(e))} (${at(e)}). click or drag to set the bottom row's note`))
    this.canvas.addEventListener('pointerleave', () => this.hint(''))
  }

  sync(f: Frame, base: number, scale: number, octs: number, now: number) {
    const notes = new Set<number>()
    for (let row = 0; row < f.h; row++) notes.add(rowNote(row, base, scale, octs))
    if (f.tick !== this.lastTick) {
      this.lastTick = f.tick
      for (const p of f.played) if (p.channel !== DRUMS && p.y < f.h) this.flash[rowNote(f.h - 1 - p.y, base, scale, octs)] = now + 220
    }
    const lit = [...notes].filter((n) => this.flash[n] > now)
    const key = `${base},${scale},${octs},${f.h},${lit.join()}`
    if (key === this.painted) return
    this.painted = key
    const lo = Math.min(...notes)
    const hi = Math.max(...notes)
    const text = `${f.h} rows play ${notes.size} notes, ${noteName(lo)} to ${noteName(hi)} (${lo}-${hi})`
    if (this.text.textContent !== text) this.text.textContent = text

    const g = this.g
    g.clearRect(0, 0, W, H)
    const top = 14
    for (let n = 0; n < 128; n++) {
      const x = n * KEY_W
      const black = BLACK.includes(n % 12)
      const used = notes.has(n)
      g.fillStyle = this.flash[n] > now && used ? C.b_inv : used ? C.b_med : black ? '#161616' : '#2a2a2a'
      g.fillRect(x, top + (black ? 0 : 6), KEY_W - 1, H - top - (black ? 12 : 6))
      if (n === base) { g.fillStyle = C.b_inv; g.fillRect(x, H - 4, KEY_W - 1, 4) }
    }
    g.font = "500 10px 'JetBrains Mono', monospace"
    g.textBaseline = 'top'
    g.fillStyle = C.f_low
    for (let o = 0; o < 11; o++) g.fillText(`C${o - 2}`, o * 12 * KEY_W, 0)
  }
}
