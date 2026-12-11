import { api, type Frame, type ParamDef } from './bridge'
import { type Control, EntropyField, Fader, Knob, Readout, Slider } from './controls'
import { C, CHANNELS, fit } from './theme'
import luxMark from './assets/lux.svg?raw'
import noxMark from './assets/nox.svg?raw'
import voxMark from './assets/vox.svg?raw'

const MARKS: Record<string, string> = { nox: noxMark, lux: luxMark, vox: voxMark }

export const NAMES = ['bass', 'pluck', 'bell', 'keys', 'glass', 'pad', 'reed', 'sine', 'drum']
/** The kit is its own engine, so these don't apply to it. */
const DRUM_HIDES = ['c8.wave', 'c8.fm', 'c8.fmr', 'c8.atk', 'c8.lp', 'c8.sus']

type Make = new (id: number, d: ParamDef, hint: (s: string) => void, select: () => void) => Control

/** Every setting, each module in its own style: vox knobs, a lux field and faders, nox sliders. */
export class Panel {
  private controls: Control[] = []
  private order: number[] = []
  private modules: Record<string, HTMLElement> = {}
  private marks: Record<string, HTMLElement> = {}
  private selected = -1
  private auto = false
  private field: EntropyField
  private spectrum: Spectrum
  private at: (name: string) => number
  channel = 0

  constructor(host: HTMLElement, private defs: ParamDef[], private hint: (s: string) => void) {
    const [top, bottom] = [...host.children] as HTMLElement[]
    this.at = (name) => defs.findIndex((d) => d.name === name)

    const vox = this.mark('vox', top)
    for (let c = 0; c < 9; c++) this.named(`c${c}`, top, vox, `${c} ${NAMES[c]}`)
    this.named('out', top, vox, 'out')

    const lux = this.mark('lux', bottom)
    this.modules.lux = this.marks.lux = lux
    const [k, eps] = ['k', 'eps'].map((name) => this.add(this.at(name), Readout))
    this.field = new EntropyField(k, eps, hint)
    lux.append(this.field.el)
    this.fill('lux', this.row(lux), Fader, ['k', 'eps'])

    const nox = this.mark('nox', bottom)
    this.modules.nox = this.marks.nox = this.marks.auto = nox
    const sliders = document.createElement('div')
    sliders.className = 'sliders'
    nox.append(sliders)
    this.fill('nox', sliders, Slider)
    const wave = document.createElement('div')
    wave.className = 'group off'
    sliders.append(wave)
    this.modules.auto = wave
    this.fill('auto', wave, Slider)

    this.spectrum = new Spectrum(defs, hint)
    nox.append(this.spectrum.el)

    this.showChannel()
    this.select(this.order[0])
  }

  private mark(name: string, parent: HTMLElement) {
    const el = document.createElement('div')
    el.className = 'module'
    const m = document.createElement('div')
    m.className = 'mark'
    m.innerHTML = MARKS[name]
    el.append(m)
    parent.append(el)
    return el
  }

  private row(parent: HTMLElement) {
    const row = document.createElement('div')
    row.className = 'row'
    parent.append(row)
    return row
  }

  private named(group: string, parent: HTMLElement, mark: HTMLElement, title: string) {
    const mod = document.createElement('div')
    mod.className = 'module named'
    const name = document.createElement('div')
    name.className = 'name'
    name.textContent = title
    mod.append(name)
    parent.append(mod)
    this.modules[group] = mod
    this.marks[group] = mark
    this.fill(group, this.row(mod), Knob, group === 'c8' ? DRUM_HIDES : [])
  }

  private add(i: number, make: Make) {
    const c = new make(i, this.defs[i], this.hint, () => this.select(i))
    this.controls[i] = c
    this.order.push(i)
    return c
  }

  private fill(group: string, into: HTMLElement, make: Make, skip: string[] = []) {
    this.defs.forEach((d, i) => {
      // Mute lives on the mixer strip.
      if (d.group !== group || d.name.endsWith('.on') || skip.includes(d.name)) return
      into.append(this.add(i, make).el)
    })
  }

  private showChannel() {
    for (let c = 0; c < 9; c++) this.modules[`c${c}`].classList.toggle('off', c !== this.channel)
  }

  setChannel(c: number) {
    if (c === this.channel) return
    const before = this.controls[this.selected]
    const field = before.d.group === `c${this.channel}` ? before.d.name.split('.')[1] : ''
    this.channel = c
    this.showChannel()
    // Stay on the same control of the new colour.
    if (field) {
      const i = this.order.find((k) => this.controls[k].d.name === `c${c}.${field}`)
      if (i !== undefined) this.select(i)
    }
  }

  private visible() {
    return this.order.filter((i) => {
      const g = this.controls[i].d.group
      return g === 'auto' ? this.auto : !g.startsWith('c') || g === `c${this.channel}`
    })
  }

  private select(i: number) {
    const before = this.controls[this.selected]
    if (before) {
      before.mark(false)
      this.marks[before.d.group]?.classList.remove('on')
    }
    this.selected = i
    this.controls[i].mark(true)
    this.marks[this.controls[i].d.group]?.classList.add('on')
  }

  move(dir: number) {
    const v = this.visible()
    this.select(v[(v.indexOf(this.selected) + dir + v.length) % v.length])
  }

  step(dir: number, fine: boolean) { this.controls[this.selected].step(dir, fine) }

  /** A control by its name, to place it somewhere else. */
  control(name: string): Control | undefined { return this.controls[this.at(name)] }

  /** The lux field with its two readouts. */
  get fieldEl() { return this.field.el }

  /** Makes a control for a setting the panel leaves out (the browser's colour and range settings). */
  extra(name: string, make: Make = Slider) {
    const i = this.at(name)
    return this.controls[i] ?? this.add(i, make)
  }

  /** Takes controls out of the panel and out of the arrow keys' reach. The web build drops vox's. */
  hide(gone: (d: ParamDef) => boolean) {
    this.order = this.order.filter((i) => {
      const keep = !gone(this.controls[i].d)
      if (!keep) this.controls[i].el.style.display = 'none'
      return keep
    })
    if (gone(this.controls[this.selected].d)) this.select(this.order[0])
  }

  sync(f: Frame) {
    f.values.forEach((v, i) => this.controls[i]?.update(v))
    this.field.sync(f, f.values[this.at('span')], f.values[this.at('k')], f.values[this.at('eps')])
    this.spectrum.sync(f)
    // The automaton's own settings only show while it runs.
    const auto = !f.media && f.values[this.at('auto')] > 0.5
    if (auto !== this.auto) {
      this.auto = auto
      this.modules.auto.classList.toggle('off', !auto)
      if (!auto && this.controls[this.selected].d.group === 'auto') this.select(this.order[0])
    }
  }
}

export const HUES = ['red', 'orange', 'yellow', 'green', 'cyan', 'blue', 'violet', 'grey']
const HUE_W = 44
const HUE_H = 41

/** Nox: the colour ranges of the spectrum, each above the instrument it plays. Click to change it. */
class Spectrum {
  el = document.createElement('canvas')
  private g: CanvasRenderingContext2D
  private ids: number[]
  private now: number[] = []
  private painted = ''

  constructor(defs: ParamDef[], hint: (s: string) => void) {
    this.ids = HUES.map((h) => defs.findIndex((d) => d.name === h))
    this.el.className = 'spectrum'
    this.g = this.el.getContext('2d')!
    fit(this.el, this.g, HUE_W * HUES.length, HUE_H)
    const hue = (e: MouseEvent) => Math.floor((e.clientX - this.el.getBoundingClientRect().left) / HUE_W)
    const turn = (h: number, dir: number) => {
      if (h < 0 || h >= HUES.length) return
      const v = ((this.now[h] ?? h) + dir + 9) % 9
      this.now[h] = v
      api.setParam(this.ids[h], v)
      this.paint()
    }
    this.el.addEventListener('pointermove', (e) => {
      const h = hue(e)
      if (h >= 0 && h < HUES.length) hint(`${HUES[h]}: plays ${NAMES[this.now[h] ?? h]}. click for the next instrument, shift-click or right-click for the one before, double-click to reset`)
    })
    this.el.addEventListener('pointerleave', () => hint(''))
    this.el.addEventListener('click', (e) => turn(hue(e), e.shiftKey ? -1 : 1))
    this.el.addEventListener('contextmenu', (e) => { e.preventDefault(); turn(hue(e), -1) })
    this.el.addEventListener('wheel', (e) => { e.preventDefault(); turn(hue(e), e.deltaY < 0 ? 1 : -1) }, { passive: false })
    this.el.addEventListener('dblclick', (e) => {
      const h = hue(e)
      if (h < 0 || h >= HUES.length) return
      this.now[h] = h
      api.setParam(this.ids[h], h)
      this.paint()
    })
  }

  sync(f: Frame) {
    this.now = this.ids.map((i) => Math.round(f.values[i]))
    this.paint()
  }

  private paint() {
    const key = this.now.join()
    if (key === this.painted) return
    this.painted = key
    const g = this.g
    g.clearRect(0, 0, HUE_W * HUES.length, HUE_H)
    g.font = "500 11px 'JetBrains Mono', monospace"
    g.textBaseline = 'middle'
    g.textAlign = 'left'
    HUES.forEach((name, h) => {
      const x = h * HUE_W
      const to = this.now[h] ?? h
      g.fillStyle = C.f_low
      g.fillText(name.slice(0, 3), x, 7)
      g.fillStyle = CHANNELS[h][2]
      g.fillRect(x, 17, HUE_W - 8, 4)
      g.fillStyle = CHANNELS[to][2]
      g.fillRect(x, 23, HUE_W - 8, 2)
      g.fillStyle = to === h ? C.f_med : C.f_high
      g.fillText(NAMES[to], x, 34)
    })
  }
}

const METER = 110

/** One cell per colour: select it, mute it, see it play. Then the output level. */
export class Strip {
  private g: CanvasRenderingContext2D
  private w = 0
  private readonly h = 46
  private held: [number, number] = [0, 0]
  private frame?: Frame

  constructor(canvas: HTMLCanvasElement, index: Record<string, number>, knobs: Panel) {
    this.g = canvas.getContext('2d', { alpha: false })!
    new ResizeObserver(() => {
      this.w = canvas.getBoundingClientRect().width
      fit(canvas, this.g, this.w, this.h)
      canvas.style.width = '100%'
      this.g.font = "500 11px 'JetBrains Mono', monospace"
      this.g.textBaseline = 'middle'
    }).observe(canvas.parentElement!)

    const on = (c: number) => (this.frame?.values[index[`c${c}.on`]] ?? 1) > 0.5
    const setOn = (c: number, v: boolean) => api.setParam(index[`c${c}.on`], v ? 1 : 0)
    this.toggle = (c) => setOn(c, !on(c))
    this.solo = (c) => {
      const alone = [0, 1, 2, 3, 4, 5, 6, 7, 8].every((n) => on(n) === (n === c))
      for (let n = 0; n < 9; n++) setOn(n, alone || n === c)
    }
    this.knobs = knobs
    canvas.addEventListener('pointerdown', (e) => {
      const x = e.clientX - canvas.getBoundingClientRect().left
      const cell = (this.w - METER) / 9
      const c = Math.floor(x / cell)
      if (c < 0 || c > 8) return
      if (e.shiftKey) this.solo(c)
      else if (x > (c + 1) * cell - 22) this.toggle(c)
      else this.knobs.setChannel(c)
    })
  }

  toggle: (c: number) => void
  solo: (c: number) => void
  private knobs: Panel

  draw(f: Frame, index: Record<string, number>) {
    this.frame = f
    const { g, w, h } = this
    if (!w) return
    g.fillStyle = C.background
    g.fillRect(0, 0, w, h)
    const cell = (w - METER) / 9
    const env = [0, 0, 0, 0, 0, 0, 0, 0, 0]
    for (const v of f.voices) if (v.channel < 9) env[v.channel] = Math.max(env[v.channel], v.env)
    for (let c = 0; c < 9; c++) {
      const x = c * cell
      const inner = cell - 10
      const on = f.values[index[`c${c}.on`]] > 0.5
      const vol = f.values[index[`c${c}.vol`]] / 1.5
      const colour = CHANNELS[c][on ? 2 : 0]
      const chosen = c === this.knobs.channel
      if (chosen) { g.fillStyle = C.b_inv; g.fillRect(x, 0, inner, 2) }
      g.textAlign = 'left'
      g.fillStyle = colour
      g.fillText(String(c), x, 12)
      g.fillStyle = on ? (chosen ? C.f_high : C.f_med) : C.f_low
      g.fillText(NAMES[c], x + 12, 12)
      g.textAlign = 'right'
      g.fillStyle = on ? C.f_low : C.b_inv
      g.fillText('m', x + inner, 12)
      g.fillStyle = C.b_low
      g.fillRect(x, 26, inner, 2)
      g.fillStyle = on ? C.f_med : C.f_low
      g.fillRect(x, 26, inner * vol, 2)
      g.fillStyle = colour
      g.fillRect(x, 33, on ? inner * Math.min(1, env[c]) : 0, 6)
    }
    // Falls gently, so a brief peak can be read.
    this.held = [Math.max(f.peak[0], this.held[0] * 0.72), Math.max(f.peak[1], this.held[1] * 0.72)]
    const x = w - METER + 8
    const width = METER - 8
    g.textAlign = 'left'
    g.fillStyle = C.f_low
    g.fillText('out', x, 12)
    this.held.forEach((v, i) => {
      const y = 26 + i * 9
      g.fillStyle = '#1c1c1c'
      g.fillRect(x, y, width, 6)
      g.fillStyle = v >= 0.98 ? C.b_inv : C.b_med
      g.fillRect(x, y, width * Math.min(1, v), 6)
    })
  }
}

const ROWS = 10

/** Sounding tones as ratios to their chord's lowest note. */
export class VoiceList {
  private g: CanvasRenderingContext2D
  constructor(canvas: HTMLCanvasElement) {
    this.g = canvas.getContext('2d', { alpha: false })!
    fit(canvas, this.g, 220, ROWS * 13)
    this.g.font = "500 11px 'JetBrains Mono', monospace"
    this.g.textBaseline = 'middle'
  }

  draw(f: Frame) {
    const g = this.g
    g.fillStyle = C.background
    g.fillRect(0, 0, 220, ROWS * 13)
    const sorted = [...f.voices].sort((a, b) => Number(b.held) - Number(a.held) || a.freq - b.freq)
    sorted.slice(0, ROWS).forEach((v, i) => {
      const y = i * 13 + 7
      g.fillStyle = v.held ? C.b_inv : C.f_high
      g.fillText(v.q ? `${v.p}/${v.q}` : '--', 0, y)
      g.fillStyle = v.held ? C.b_inv : C.b_med
      g.fillRect(52, y - 2, Math.max(1, v.env * 168), 4)
    })
  }
}

export class Picture {
  private g: CanvasRenderingContext2D
  private img?: ImageData
  constructor(private canvas: HTMLCanvasElement) { this.g = canvas.getContext('2d', { alpha: false })! }

  draw(f: Frame) {
    if (!this.img || this.img.width !== f.w || this.img.height !== f.h) {
      this.canvas.width = f.w; this.canvas.height = f.h
      this.img = this.g.createImageData(f.w, f.h)
    }
    const d = this.img.data
    for (let i = 0, j = 0; i < f.w * f.h * 3; i += 3, j += 4) {
      d[j] = f.picture[i]; d[j + 1] = f.picture[i + 1]; d[j + 2] = f.picture[i + 2]; d[j + 3] = 255
    }
    this.g.putImageData(this.img, 0, 0)
  }

  clear(f: Frame) {
    this.canvas.width = f.w; this.canvas.height = f.h
    this.img = undefined
  }
}
