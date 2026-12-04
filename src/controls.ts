import { api, type Frame, type ParamDef } from './bridge'
import { C, fit, SHADES } from './theme'

const START = Math.PI * 0.75
const SWEEP = Math.PI * 1.5
/** Continuous controls rest on this many steps. */
const LEVELS = 16

const WAVES = ['sine', 'tri', 'saw', 'sqr']
/** Two-way settings read as words rather than numbers. */
const NAMED: Record<string, string[]> = { read: ['sweep', 'frame'], auto: ['draw', 'wave'], scale: ['root', 'chrom', 'major', 'minor', 'penta'], '>lux': ['off', 'on'], '>vox': ['off', 'on'] }

function format(v: number, d: ParamDef) {
  if (NAMED[d.name]) return NAMED[d.name][Math.round(v)] ?? ''
  if (d.name.endsWith('.wave')) return WAVES[Math.round(v)] ?? ''
  if (d.name.endsWith('.oct')) return v > 0 ? `+${v}` : String(v)
  if (d.step >= 1) return String(Math.round(v))
  const a = Math.abs(v)
  if (a >= 100) return v.toFixed(0)
  if (a >= 10) return v.toFixed(1)
  return v.toFixed(a > 0 && a < 0.01 ? 3 : 2).replace(/^(-?)0\./, '$1.')
}

const clamp01 = (t: number) => Math.max(0, Math.min(1, t))

/** One setting: everything but its look. */
export abstract class Control {
  el = document.createElement('div')
  protected value = document.createElement('span')
  protected cur = 0
  protected marked = false
  protected steps: number
  private shown = NaN

  constructor(private id: number, readonly d: ParamDef, hint: (s: string) => void, private select: () => void) {
    this.steps = d.step > 0 ? Math.min(32, Math.round((d.max - d.min) / d.step)) : LEVELS
    this.value.className = 'value'
    this.el.addEventListener('pointerenter', () => hint(`${d.name}: ${d.help}`))
    this.el.addEventListener('pointerleave', () => hint(''))
    this.el.addEventListener('dblclick', () => this.reset())
    this.el.addEventListener('wheel', (e) => { e.preventDefault(); select(); this.step(e.deltaY < 0 ? 1 : -1) }, { passive: false })
  }

  protected abstract paint(v: number): void

  protected label() {
    const s = document.createElement('span')
    s.className = 'label'
    s.textContent = this.d.name.split('.').pop()!
    return s
  }

  /** Dragging moves relative to `travel` pixels. Pressing on `track` jumps there first. */
  protected grab(axis: 'x' | 'y', travel: number, track?: HTMLCanvasElement) {
    const pos = (e: PointerEvent) => (axis === 'x' ? e.clientX : -e.clientY)
    this.el.addEventListener('pointerdown', (e) => {
      this.select()
      this.el.setPointerCapture(e.pointerId)
      let anchor = this.norm(this.cur)
      if (track && e.target === track) {
        const r = track.getBoundingClientRect()
        anchor = clamp01(axis === 'x' ? (e.clientX - r.left) / r.width : 1 - (e.clientY - r.top) / r.height)
        this.place(anchor, e.shiftKey)
      }
      let last = pos(e)
      const move = (m: PointerEvent) => {
        anchor = clamp01(anchor + ((pos(m) - last) / travel) * (m.shiftKey ? 0.1 : 1))
        last = pos(m)
        this.place(anchor, m.shiftKey)
      }
      const up = () => { this.el.removeEventListener('pointermove', move); this.el.removeEventListener('pointerup', up) }
      this.el.addEventListener('pointermove', move)
      this.el.addEventListener('pointerup', up)
    })
  }

  protected norm(v: number) {
    const { min, max, log } = this.d
    return log ? Math.log(v / min) / Math.log(max / min) : (v - min) / (max - min)
  }

  private denorm(t: number) {
    const { min, max, log } = this.d
    return log ? min * Math.pow(max / min, t) : min + (max - min) * t
  }

  /** Go to a position from 0 to 1. Fine moves leave the steps. */
  place(t: number, fine: boolean) {
    this.send(this.denorm(fine ? t : Math.round(t * this.steps) / this.steps))
  }

  /** Move to the next step. Fine moves a tenth of one. */
  step(dir: number, fine = false) {
    const at = this.norm(this.cur) * this.steps
    const next = fine ? at + dir * 0.1 : (dir > 0 ? Math.floor(at + 1e-6) + 1 : Math.ceil(at - 1e-6) - 1)
    this.send(this.denorm(Math.max(0, Math.min(this.steps, next)) / this.steps))
  }

  reset() { this.send(this.d.default) }
  pick() { this.select() }

  private send(v: number) {
    this.cur = v
    api.setParam(this.id, v)
    this.update(v, true)
  }

  mark(on: boolean) {
    if (on === this.marked) return
    this.marked = on
    this.el.classList.toggle('on', on)
    this.paint(this.cur)
  }

  update(v: number, force = false) {
    if (v === this.shown && !force) return
    this.shown = v
    this.cur = v
    this.value.textContent = format(v, this.d)
    this.paint(v)
  }

  protected get fill() { return this.marked ? C.b_inv : C.b_med }
}

const KNOB = 46

/** Vox: the modular synth's rotary knob. */
export class Knob extends Control {
  private g: CanvasRenderingContext2D

  constructor(id: number, d: ParamDef, hint: (s: string) => void, select: () => void) {
    super(id, d, hint, select)
    this.el.className = 'control knob'
    const c = document.createElement('canvas')
    this.g = c.getContext('2d')!
    fit(c, this.g, KNOB, KNOB)
    this.el.append(this.label(), c, this.value)
    this.grab('y', 180)
  }

  protected paint(v: number) {
    const g = this.g
    const m = KNOB / 2
    const r = m - 7
    g.clearRect(0, 0, KNOB, KNOB)
    const t = clamp01(this.norm(v))
    const a = START + SWEEP * t
    for (let i = 0; i <= this.steps; i++) {
      const th = START + (SWEEP * i) / this.steps
      g.fillStyle = i / this.steps <= t + 1e-6 ? this.fill : C.b_low
      g.fillRect(m + Math.cos(th) * (m - 2) - 1, m + Math.sin(th) * (m - 2) - 1, 2, 2)
    }
    g.lineWidth = 2
    g.strokeStyle = C.b_low
    g.beginPath(); g.arc(m, m, r, START, START + SWEEP); g.stroke()
    g.strokeStyle = this.fill
    g.beginPath(); g.arc(m, m, r, START, a); g.stroke()
    g.strokeStyle = C.f_high
    g.beginPath(); g.moveTo(m + Math.cos(a) * 6, m + Math.sin(a) * 6); g.lineTo(m + Math.cos(a) * r, m + Math.sin(a) * r); g.stroke()
  }
}

const TRACK = 84
const TRACK_H = 18

/** Nox: a line of settings, with its steps ticked along the track. */
export class Slider extends Control {
  private g: CanvasRenderingContext2D

  constructor(id: number, d: ParamDef, hint: (s: string) => void, select: () => void) {
    super(id, d, hint, select)
    this.el.className = 'control slider'
    const c = document.createElement('canvas')
    this.g = c.getContext('2d')!
    fit(c, this.g, TRACK, TRACK_H)
    this.el.append(this.label(), c, this.value)
    this.grab('x', TRACK, c)
  }

  protected paint(v: number) {
    const g = this.g
    const [edge, width, mid] = [2, TRACK - 4, TRACK_H / 2]
    g.clearRect(0, 0, TRACK, TRACK_H)
    const t = clamp01(this.norm(v))
    for (let i = 0; i <= this.steps; i++) {
      g.fillStyle = i / this.steps <= t + 1e-6 ? this.fill : C.b_low
      g.fillRect(edge + (width * i) / this.steps - 1, mid + 4, 2, 2)
    }
    g.fillStyle = C.b_low
    g.fillRect(edge, mid - 1, width, 2)
    g.fillStyle = this.fill
    g.fillRect(edge, mid - 1, width * t, 2)
    g.fillStyle = C.f_high
    g.fillRect(edge + width * t - 1, mid - 5, 2, 8)
  }
}

const FADER_W = 30
const FADER_H = 46

/** Lux: an upright fader beside the field. */
export class Fader extends Control {
  private g: CanvasRenderingContext2D

  constructor(id: number, d: ParamDef, hint: (s: string) => void, select: () => void) {
    super(id, d, hint, select)
    this.el.className = 'control fader'
    const c = document.createElement('canvas')
    this.g = c.getContext('2d')!
    fit(c, this.g, FADER_W, FADER_H)
    this.el.append(this.label(), c, this.value)
    this.grab('y', FADER_H, c)
  }

  protected paint(v: number) {
    const g = this.g
    const [edge, height, mid] = [2, FADER_H - 4, FADER_W / 2]
    g.clearRect(0, 0, FADER_W, FADER_H)
    const t = clamp01(this.norm(v))
    const y = edge + height * (1 - t)
    for (let i = 0; i <= this.steps; i++) {
      g.fillStyle = i / this.steps <= t + 1e-6 ? this.fill : C.b_low
      g.fillRect(mid + 7, edge + height * (1 - i / this.steps) - 1, 2, 2)
    }
    g.fillStyle = C.b_low
    g.fillRect(mid - 1, edge, 2, height)
    g.fillStyle = this.fill
    g.fillRect(mid - 1, y, 2, edge + height - y)
    g.fillStyle = C.f_high
    g.fillRect(mid - 6, y - 1, 12, 2)
  }
}

/** A value on one line of text. The field's two axes use it. */
export class Readout extends Control {
  constructor(id: number, d: ParamDef, hint: (s: string) => void, select: () => void) {
    super(id, d, hint, select)
    this.el.className = 'control readout'
    this.el.append(this.label(), this.value)
    this.grab('y', 120)
  }

  protected paint() {}
}

const FIELD_W = 200
const FIELD_H = 60

/**
 * Lux: the harmony field drawn as a curve along the bottom edge of the plane,
 * with the notes now sounding marked on it. Dragging reshapes it: rightwards
 * counts more relations, upwards sharpens the peaks.
 */
export class EntropyField {
  el = document.createElement('div')
  private g: CanvasRenderingContext2D
  private curve: number[] = []
  private key = ''
  private busy = false
  private painted = ''

  constructor(k: Control, eps: Control, hint: (s: string) => void) {
    this.el.className = 'field'
    const c = document.createElement('canvas')
    this.g = c.getContext('2d')!
    fit(c, this.g, FIELD_W, FIELD_H)
    const row = document.createElement('div')
    row.className = 'readouts'
    row.append(k.el, eps.el)
    this.el.append(c, row)

    c.addEventListener('pointerenter', () => hint('field: consonance across the grid. Drag right for more relations (k), up for sharper peaks (eps). Amber marks are sounding'))
    c.addEventListener('pointerleave', () => hint(''))
    c.addEventListener('dblclick', () => { k.reset(); eps.reset() })
    c.addEventListener('pointerdown', (e) => {
      k.pick()
      c.setPointerCapture(e.pointerId)
      const move = (m: PointerEvent) => {
        const r = c.getBoundingClientRect()
        k.place(clamp01((m.clientX - r.left) / r.width), false)
        eps.place(clamp01((m.clientY - r.top) / r.height), m.shiftKey)
      }
      const up = () => { c.removeEventListener('pointermove', move); c.removeEventListener('pointerup', up) }
      c.addEventListener('pointermove', move)
      c.addEventListener('pointerup', up)
    })
  }

  sync(f: Frame, span: number, k: number, eps: number) {
    const key = `${span},${k},${eps}`
    if (key !== this.key && !this.busy) {
      this.busy = true
      api.fieldSlice(span, k, eps, FIELD_W)
        .then((c) => { this.curve = c; this.key = key; this.painted = '' })
        .finally(() => { this.busy = false })
    }
    const look = f.voices.map((v) => `${v.p}/${v.q}${v.held ? 'h' : ''}:${Math.round(v.env * 16)}`).join()
    if (look === this.painted || !this.curve.length) return
    this.painted = look
    this.paint(f, span)
  }

  private paint(f: Frame, span: number) {
    const { g, curve } = this
    const y = (t: number) => FIELD_H - 2 - t * (FIELD_H - 6)
    g.clearRect(0, 0, FIELD_W, FIELD_H)
    g.fillStyle = C.f_low
    for (let o = 1; o < span; o++) for (let d = 0; d < FIELD_H; d += 4) g.fillRect(Math.round((o / span) * FIELD_W), d, 1, 2)

    g.beginPath()
    g.moveTo(0, FIELD_H)
    curve.forEach((t, i) => g.lineTo(i + 0.5, y(t)))
    g.lineTo(FIELD_W, FIELD_H)
    g.closePath()
    g.fillStyle = SHADES[3]
    g.fill()
    g.beginPath()
    curve.forEach((t, i) => (i ? g.lineTo(i + 0.5, y(t)) : g.moveTo(i + 0.5, y(t))))
    g.strokeStyle = C.b_med
    g.lineWidth = 1
    g.stroke()

    for (const v of f.voices) {
      if (!v.q || v.p < v.q) continue
      const x = (Math.log2(v.p / v.q) / span) * FIELD_W
      if (x >= FIELD_W) continue
      const h = Math.max(4, v.env * FIELD_H)
      g.fillStyle = v.held ? C.f_med : C.b_inv
      g.fillRect(Math.min(FIELD_W - 2, x), FIELD_H - h, 2, h)
    }
  }
}
