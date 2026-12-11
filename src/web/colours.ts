// The colours window: where each colour range begins on the hue circle, what
// each range plays, and how it is drawn on the grid. The hues of the picture
// now open are drawn above the circle, so the ranges can be fitted to it.
import { api, type Frame } from '../bridge'
import { C, CHANNELS, fit } from '../theme'
import { HUES } from '../vox'
import { Picker } from './picker'

/** Settings in the order of the ranges: red, orange, ... violet. */
const STARTS = HUES.slice(0, 7).map((h) => `${h}.h`)
const DEFAULT_STARTS = [345, 15, 45, 75, 165, 200, 260]
/** The same seven ranges, each 360/7 degrees wide, centred on its own colour. */
const EVEN_STARTS = DEFAULT_STARTS.map((_, i) => Math.round(((i * 360) / 7 - 360 / 14 + 360) % 360))
const COLOUR_KEY = 'lux-minima/colour/'
const STANDARD = CHANNELS.map((c) => [...c])

const W = 360
const PAD = 6
const HIST_H = 34
const BAR_Y = HIST_H + 4
const BAR_H = 12
const BAND_Y = BAR_Y + BAR_H + 2
const BAND_H = 16
const H = BAND_Y + BAND_H + 10

/** Hue in degrees and saturation of an RGB colour. */
export function hueOf(r: number, g: number, b: number): [number, number] {
  const max = Math.max(r, g, b)
  const min = Math.min(r, g, b)
  const sat = max > 0 ? (max - min) / max : 0
  if (max === min) return [0, 0]
  const d = max - min
  const h = max === r ? 60 * ((((g - b) / d) % 6) + 6) % 360 : max === g ? 60 * ((b - r) / d + 2) : 60 * ((r - g) / d + 4)
  return [h, sat]
}

/** The range holding hue `h`: the one that began most recently going round. */
export function rangeOf(h: number, starts: number[]) {
  let best = 0
  let gap = Infinity
  starts.forEach((s, c) => {
    const d = (((h - s) % 360) + 360) % 360
    if (d < gap) { gap = d; best = c }
  })
  return best
}

const hex = (n: number) => n.toString(16).padStart(2, '0')
const rgb = (s: string) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16))
const shade = (s: string, t: number) => `#${rgb(s).map((v) => hex(Math.round(v * t))).join('')}`

/** Draws range `c` with `bright` on the grid: dim and middle follow from it. */
function setLook(c: number, bright: string | undefined) {
  if (!bright) { CHANNELS[c].splice(0, 3, ...STANDARD[c]); return }
  CHANNELS[c].splice(0, 3, shade(bright, 0.54), shade(bright, 0.82), bright)
}

export class Colours {
  el = document.createElement('div')
  private g: CanvasRenderingContext2D
  private canvas = document.createElement('canvas')
  private ids: number[]
  private plays: number[]
  private starts = [...DEFAULT_STARTS]
  private hist = new Float32Array(360)
  private greyShare = 0
  private seen?: Uint8Array
  private media = false
  private marker = -1
  private painted = ''
  private dragging = -1
  private rows: { from: HTMLElement; select: HTMLSelectElement; swatch: HTMLElement }[] = []
  private picker = new Picker()

  constructor(index: Record<string, number>, grey: HTMLElement, private hint: (s: string) => void, private repaint: () => void) {
    this.el.className = 'colours'
    this.ids = STARTS.map((n) => index[n])
    this.plays = HUES.map((h) => index[h])
    this.g = this.canvas.getContext('2d')!
    fit(this.canvas, this.g, W + PAD * 2, H)
    this.canvas.className = 'hues'

    const presets = document.createElement('div')
    presets.className = 'links'
    const link = (text: string, help: string, act: () => void) => {
      const a = document.createElement('a')
      a.textContent = text
      a.title = help
      a.addEventListener('click', act)
      presets.append(a)
    }
    link('standard', 'the ranges as they first were', () => this.setStarts(DEFAULT_STARTS))
    link('even', 'seven equal ranges, each centred on its colour', () => this.setStarts(EVEN_STARTS))
    link('fit', 'move each boundary to the quietest hue between two ranges of the picture', () => this.fit())
    link('plain looks', 'draw the grid in the standard colours', () => {
      for (let c = 0; c < 8; c++) { localStorage.removeItem(COLOUR_KEY + c); setLook(c, undefined) }
      this.syncSwatches()
      this.repaint()
    })

    const list = document.createElement('div')
    list.className = 'ranges'
    HUES.forEach((name, c) => {
      const row = document.createElement('div')
      row.className = 'range-row'
      const swatch = document.createElement('a')
      swatch.className = 'swatch'
      swatch.title = `how ${name} is drawn on the grid: click to pick it from the source`
      swatch.addEventListener('click', () => {
        if (this.picker.isOpen) { this.picker.close(); return }
        this.picker.open(row, `${c} ${name}`, CHANNELS[c][2], this.starts, (hex) => {
          if (hex) localStorage.setItem(COLOUR_KEY + c, hex)
          else localStorage.removeItem(COLOUR_KEY + c)
          setLook(c, hex)
          this.syncSwatches()
          this.painted = ''
          this.repaint()
        })
      })
      const label = document.createElement('span')
      label.className = 'name'
      label.textContent = `${c} ${name}`
      const from = document.createElement('span')
      from.className = 'from'
      const select = document.createElement('select')
      select.title = `the MIDI channel ${name} plays on`
      for (let v = 0; v < 9; v++) {
        const o = document.createElement('option')
        o.value = String(v)
        o.textContent = v === 8 ? 'drums (10)' : `ch ${v + 1}`
        select.append(o)
      }
      select.addEventListener('change', () => api.setParam(this.plays[c], Number(select.value)))
      row.append(swatch, label, from, select)
      list.append(row)
      this.rows.push({ from, select, swatch })
    })

    for (let c = 0; c < 8; c++) setLook(c, localStorage.getItem(COLOUR_KEY + c) ?? undefined)
    this.syncSwatches()

    const note = document.createElement('p')
    note.className = 'note'
    note.textContent = 'drag a white mark to move where a range begins. above: the hues of the picture now open. amber: the cell under the cursor.'
    this.el.append(this.canvas, presets, grey, list, note, this.picker.el)
    this.listen()
  }

  /** Esc closes the picker before the window. */
  closePicker() {
    if (!this.picker.isOpen) return false
    this.picker.close()
    return true
  }

  private syncSwatches() {
    this.rows.forEach((r, c) => { r.swatch.style.background = CHANNELS[c][2] })
  }

  private setStarts(s: number[]) {
    s.forEach((v, c) => api.setParam(this.ids[c], v))
    this.starts = [...s]
    this.painted = ''
  }

  /** Each boundary slides to the emptiest hue near it, so ranges split the picture where it has least colour. */
  private fit() {
    const total = this.hist.reduce((a, b) => a + b, 0)
    if (!total) { this.hint('fit needs a picture: open one first'); return }
    const smooth = (h: number) => {
      let s = 0
      for (let d = -6; d <= 6; d++) s += this.hist[(h + d + 360) % 360]
      return s
    }
    const next = this.starts.map((s) => {
      let best = s
      let low = Infinity
      for (let d = -20; d <= 20; d++) {
        const h = (Math.round(s) + d + 360) % 360
        const v = smooth(h) + Math.abs(d) * 1e-4 * total
        if (v < low) { low = v; best = h }
      }
      return best
    })
    this.setStarts(next)
  }

  private listen() {
    const c = this.canvas
    const at = (e: PointerEvent) => {
      const r = c.getBoundingClientRect()
      return ((e.clientX - r.left - PAD) / W) * 360
    }
    const near = (h: number) => {
      let best = -1
      let gap = 8
      this.starts.forEach((s, i) => {
        const d = Math.min(Math.abs(h - s), 360 - Math.abs(h - s))
        if (d < gap) { gap = d; best = i }
      })
      return best
    }
    c.addEventListener('pointerdown', (e) => {
      const h = at(e)
      this.dragging = near(h)
      if (this.dragging < 0) return
      c.setPointerCapture(e.pointerId)
    })
    c.addEventListener('pointermove', (e) => {
      const h = at(e)
      if (this.dragging >= 0) {
        const v = Math.round(((h % 360) + 360) % 360)
        this.starts[this.dragging] = v
        api.setParam(this.ids[this.dragging], v)
        this.painted = ''
        this.paint()
      }
      const i = this.dragging >= 0 ? this.dragging : near(h)
      const hue = Math.round(((h % 360) + 360) % 360)
      this.hint(i >= 0 ? `${HUES[i]} begins at ${this.starts[i]}°. drag to move it, double-click for the standard ranges` : `${hue}° is ${HUES[rangeOf(hue, this.starts)]}`)
      c.style.cursor = i >= 0 ? 'ew-resize' : 'default'
    })
    c.addEventListener('pointerup', () => { this.dragging = -1 })
    c.addEventListener('pointerleave', () => this.hint(''))
    c.addEventListener('dblclick', () => this.setStarts(DEFAULT_STARTS))
  }

  /** `hover` is the cell under the cursor, if any. */
  sync(f: Frame, hover: [number, number] | undefined, greySat: number) {
    if (this.dragging < 0) this.starts = this.ids.map((i) => f.values[i])
    this.rows.forEach((r, c) => {
      r.from.textContent = c === 7 ? `s<${greySat.toFixed(2).replace(/^0/, '')}` : `${Math.round(this.starts[c])}°`
      const v = String(Math.round(f.values[this.plays[c]]))
      if (r.select.value !== v && document.activeElement !== r.select) r.select.value = v
    })

    // A new picture arrives as a new array.
    if (f.picture !== this.seen || !f.media) {
      this.seen = f.picture
      this.hist.fill(0)
      let grey = 0
      let all = 0
      if (f.media) for (let i = 0; i < f.w * f.h; i++) {
        const [r, g, b] = [f.picture[i * 3], f.picture[i * 3 + 1], f.picture[i * 3 + 2]]
        const [h, s] = hueOf(r, g, b)
        const v = Math.max(r, g, b) / 255
        all += v
        if (s < greySat) grey += v
        else this.hist[Math.floor(h) % 360] += v * s
      }
      this.greyShare = all ? grey / all : 0
    }
    this.marker = -1
    if (f.media && hover && hover[0] < f.w && hover[1] < f.h) {
      const i = hover[1] * f.w + hover[0]
      const [h, s] = hueOf(f.picture[i * 3], f.picture[i * 3 + 1], f.picture[i * 3 + 2])
      if (s >= greySat) this.marker = h
    }
    this.media = f.media
    this.picker.hover = hover
    this.picker.sync(f, this.starts)
    this.paint()
  }

  private paint() {
    const media = this.media
    const key = `${media}|${this.starts.join()}|${this.marker.toFixed(0)}|${this.hist[0]}|${this.hist.reduce((a, b) => a + b, 0).toFixed(2)}|${CHANNELS.map((c) => c[2]).join()}`
    if (key === this.painted) return
    this.painted = key
    const g = this.g
    g.clearRect(0, 0, W + PAD * 2, H)
    g.save()
    g.translate(PAD, 0)

    // The picture's hues.
    const peak = Math.max(1e-6, ...this.hist)
    for (let h = 0; h < 360; h++) {
      const v = this.hist[h] / peak
      if (!v) continue
      g.fillStyle = `hsl(${h},70%,55%)`
      const bh = Math.max(1, Math.sqrt(v) * (HIST_H - 4))
      g.fillRect(h, HIST_H - bh, 1, bh)
    }
    g.font = "500 11px 'JetBrains Mono', monospace"
    g.textBaseline = 'top'
    g.fillStyle = C.f_low
    if (!media) g.fillText('open a picture to see its hues here', 0, 10)
    else if (this.greyShare > 0.01) { g.textAlign = 'right'; g.fillText(`grey ${Math.round(this.greyShare * 100)}%`, W, 0); g.textAlign = 'left' }

    // The hue circle, opened out.
    for (let h = 0; h < 360; h++) {
      g.fillStyle = `hsl(${h},90%,50%)`
      g.fillRect(h, BAR_Y, 1, BAR_H)
    }
    // Each range in its own colour, as drawn on the grid.
    for (let h = 0; h < 360; h++) {
      const c = rangeOf(h, this.starts)
      g.fillStyle = CHANNELS[c][1]
      g.fillRect(h, BAND_Y, 1, BAND_H)
    }
    g.textBaseline = 'middle'
    this.starts.forEach((s, c) => {
      // Label each range at its middle.
      const next = Math.min(...this.starts.map((o) => (((o - s) % 360) + 360) % 360).filter((d) => d > 0), 360)
      if (next < 18) return
      const mid = (s + next / 2) % 360
      g.fillStyle = C.background
      g.fillText(String(c), mid - 3, BAND_Y + BAND_H / 2 + 1)
    })
    for (const s of this.starts) {
      g.fillStyle = C.f_high
      g.fillRect(Math.round(s) - 1, BAR_Y - 2, 2, BAND_Y + BAND_H - BAR_Y + 2)
      g.beginPath()
      g.moveTo(s, BAND_Y + BAND_H + 1)
      g.lineTo(s - 4, H - 1)
      g.lineTo(s + 4, H - 1)
      g.fill()
    }
    if (this.marker >= 0) {
      g.fillStyle = C.b_inv
      g.fillRect(Math.round(this.marker) - 1, 0, 2, BAND_Y + BAND_H)
    }
    g.restore()
  }
}
