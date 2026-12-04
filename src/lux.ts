import type { VoiceInfo } from './bridge'

const TAU = Math.PI * 2

const STEPS = 512
const RANGE = 64 // table entries per unit of energy

function ramp(colour: (t: number) => [number, number, number]) {
  const r = new Uint8Array(STEPS), g = new Uint8Array(STEPS), b = new Uint8Array(STEPS)
  for (let i = 0; i < STEPS; i++) {
    const [x, y, z] = colour(1 - Math.exp(-i / RANGE))
    r[i] = x; g[i] = y; b[i] = z
  }
  return [r, g, b]
}
// Black through teal to white, and black to orange.
const TEAL = ramp((t) => [(114 + 141 * t ** 3) * t, (222 + 33 * t ** 3) * t, (194 + 61 * t ** 3) * t])
const AMBER = ramp((t) => [255 * t, 181 * t, 69 * t])

/** An accumulation buffer with two inks, cooling every frame like a CRT. */
class Phosphor {
  a: Float32Array
  b: Float32Array
  private g: CanvasRenderingContext2D
  private img: ImageData
  constructor(canvas: HTMLCanvasElement, private size: number, private decay: number) {
    canvas.width = canvas.height = size
    this.a = new Float32Array(size * size)
    this.b = new Float32Array(size * size)
    this.g = canvas.getContext('2d', { alpha: false })!
    this.img = this.g.createImageData(size, size)
  }
  plot(ink: Float32Array, x: number, y: number, e: number) {
    const px = ((x + 1) * 0.5 * this.size) | 0
    const py = ((1 - y) * 0.5 * this.size) | 0
    if (px >= 0 && py >= 0 && px < this.size && py < this.size) ink[py * this.size + px] += e
  }
  flush() {
    const { a, b, decay } = this
    const d = this.img.data
    for (let i = 0, j = 0; i < a.length; i++, j += 4) {
      const ta = Math.min(STEPS - 1, (a[i] * RANGE) | 0)
      const tb = Math.min(STEPS - 1, (b[i] * RANGE) | 0)
      d[j] = Math.min(255, TEAL[0][ta] + AMBER[0][tb])
      d[j + 1] = Math.min(255, TEAL[1][ta] + AMBER[1][tb])
      d[j + 2] = Math.min(255, TEAL[2][ta] + AMBER[2][tb])
      d[j + 3] = 255
      // Flush to zero: floats that fade forever become slow denormals.
      a[i] = a[i] < 0.004 ? 0 : a[i] * decay
      b[i] = b[i] < 0.004 ? 0 : b[i] * decay
    }
    this.g.putImageData(this.img, 0, 0)
  }
}

/** Closest fraction by continued fraction, denominator at most `limit`. */
export function rational(x: number, limit: number): [number, number] {
  let [h0, k0, h1, k1] = [0, 1, 1, 0]
  let v = x
  for (let i = 0; i < 24; i++) {
    const a = Math.floor(v)
    const [h2, k2] = [a * h1 + h0, a * k1 + k0]
    if (k2 > limit) break
    ;[h0, k0, h1, k1] = [h1, k1, h2, k2]
    const frac = v - a
    if (frac < 1e-9) break
    v = 1 / frac
  }
  return [h1, k1]
}

/**
 * One panel for both readings of the same chords. The harmonoscope (teal) draws
 * the sum of two hands e^(i theta) and e^(i rho theta). That sum is twice the
 * midpoint of the chord joining them, and those chords (amber) make the caustic.
 */
export class LuxView {
  private ph: Phosphor
  private gain = 1
  private seed = 1
  constructor(canvas: HTMLCanvasElement) { this.ph = new Phosphor(canvas, 220, 0.62) }

  private rnd() {
    this.seed = (this.seed * 1664525 + 1013904223) >>> 0
    return this.seed / 4294967296
  }

  scope(samples: Int16Array) {
    const { ph } = this
    let peak = 0
    for (const v of samples) peak = Math.max(peak, Math.abs(v))
    if (peak > 0) this.gain += ((0.86 * 32768) / peak - this.gain) * 0.08
    this.gain = Math.min(this.gain, 12)
    const s = this.gain / 32768
    for (let i = 2; i < samples.length; i += 2) {
      const [x0, y0, x1, y1] = [samples[i - 2] * s, samples[i - 1] * s, samples[i] * s, samples[i + 1] * s]
      const steps = Math.min(10, Math.ceil(Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0)) * 110))
      for (let n = 0; n < steps; n++) {
        const t = n / steps
        ph.plot(ph.a, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, 0.7)
      }
    }
  }

  private family(rho: number, turn: number) {
    const [p, q] = rational(rho, 32)
    const exact = p / q
    const chords = 240
    for (let i = 0; i < chords; i++) {
      const th = (TAU * q * i) / chords
      const [ax, ay] = [Math.cos(th), Math.sin(th)]
      const [bx, by] = [Math.cos(th * exact + turn), Math.sin(th * exact + turn)]
      for (let n = 0; n < 10; n++) {
        const t = this.rnd()
        this.ph.plot(this.ph.b, (ax + (bx - ax) * t) * 0.94, (ay + (by - ay) * t) * 0.94, 0.24)
      }
    }
  }

  /** Returns the ratio of the loudest two tones, drawn as a caustic. */
  caustic(voices: VoiceInfo[], now: number) {
    const loud = voices.filter((v) => v.env > 0.02).sort((a, b) => Number(b.held) - Number(a.held) || b.env - a.env).slice(0, 2)
    if (loud.length < 2) return ''
    const [a, b] = loud[0].freq < loud[1].freq ? [loud[0], loud[1]] : [loud[1], loud[0]]
    const rho = b.freq / a.freq
    const [p, q] = rational(rho, 32)
    // What is left after the nearest exact ratio is what turns the figure.
    this.family(rho, (TAU * (b.freq - (a.freq * p) / q) * now) / 1000)
    return `${p}/${q}`
  }

  flush() { this.ph.flush() }
}
