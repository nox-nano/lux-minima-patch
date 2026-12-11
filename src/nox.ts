import type { Frame } from './bridge'
import { C, CHANNELS, fit, SHADES } from './theme'

const code = (s: string) => s.charCodeAt(0)
const [DOT, ZERO, ONE, WALL, DICE, EAR, SUN] = ['.', '0', '1', '#', '?', ':', '@'].map(code)
const isClock = (g: number) => g >= 65 && g <= 90
const digit = (g: number) => (g >= 49 && g <= 57 ? g - 48 : g >= 97 && g <= 122 ? g - 87 : -1)
const mix = (a: number[], b: number[], t: number) => `rgb(${a.map((v, i) => Math.round(v + (b[i] - v) * t)).join(',')})`

const ATLAS_COLS = 40
const ATLAS_ROWS = 24
const SELECTED = '#1f4a40'

/**
 * The grid: the chord plane shaded underneath, with the input on top. Every
 * look a cell can have is rendered once into an atlas, and only cells whose
 * look changed are redrawn.
 */
export class NoxView {
  x = 0; y = 0; sw = 0; sh = 0
  cursor = true
  private g: CanvasRenderingContext2D
  private mg: CanvasRenderingContext2D
  private size = 16
  private flash = new Float64Array(0)
  private shown = new Int32Array(0)
  private cores = new Uint8Array(0)
  private tail: string[] = []
  private tailKey = ''
  private lastTick = -1
  private w = 0; private h = 0
  private atlas = document.createElement('canvas')
  private ag = this.atlas.getContext('2d')!
  private sprites = new Map<string, number>()
  private scale = 1

  constructor(private canvas: HTMLCanvasElement, private marks: HTMLCanvasElement, private host: HTMLElement) {
    this.g = canvas.getContext('2d', { alpha: false })!
    this.mg = marks.getContext('2d')!
    new ResizeObserver(() => this.layout()).observe(host)
  }

  private layout() {
    if (!this.w) return
    const box = this.host.getBoundingClientRect()
    this.size = Math.max(4, Math.min(Math.floor(box.width / this.w), Math.floor(box.height / this.h)))
    const [cw, ch] = [this.size * this.w, this.size * this.h]
    fit(this.canvas, this.g, cw, ch)
    fit(this.marks, this.mg, cw, ch)
    this.g.imageSmoothingEnabled = false
    this.scale = window.devicePixelRatio || 1
    this.atlas.width = Math.ceil(ATLAS_COLS * this.size * this.scale)
    this.atlas.height = Math.ceil(ATLAS_ROWS * this.size * this.scale)
    this.ag.setTransform(this.scale, 0, 0, this.scale, 0, 0)
    this.ag.font = `500 ${Math.round(this.size * 0.78)}px 'JetBrains Mono', monospace`
    this.ag.textBaseline = 'middle'
    this.ag.textAlign = 'center'
    this.sprites.clear()
    this.shown.fill(-1)
  }

  /** Draw every cell again, as after the colours change. */
  repaint() { this.sprites.clear(); this.shown.fill(-1) }

  cellAt(px: number, py: number): [number, number] {
    const r = this.canvas.getBoundingClientRect()
    return [Math.floor((px - r.left) / this.size), Math.floor((py - r.top) / this.size)]
  }

  private orbit(m: number, n: number) {
    const key = `${m},${n}`
    if (key === this.tailKey) return
    this.tailKey = key
    const order = this.walk(m, n)
    this.tail = []
    order.forEach((s, i) => { this.tail[s] = mix([114, 222, 194], [80, 90, 90], i / Math.max(1, order.length - 1)) })
    this.shown.fill(-1)
  }

  private walk(m: number, n: number) {
    const out: number[] = []
    const seen = new Set<number>()
    for (let s = 1 % n; s !== 0 && !seen.has(s); s = (s * m) % n) { seen.add(s); out.push(s) }
    return out
  }

  orbitText(m: number, n: number) {
    return this.walk(m, n).map((v) => v.toString(36)).join('')
  }

  private blit(cx: number, cy: number, text: string, fg: string, bg: string) {
    const { size, scale } = this
    const key = `${text}|${fg}|${bg}`
    let i = this.sprites.get(key)
    if (i === undefined) {
      if (this.sprites.size >= ATLAS_COLS * ATLAS_ROWS) { this.sprites.clear(); this.shown.fill(-1) }
      i = this.sprites.size
      this.sprites.set(key, i)
      const [sx, sy] = [(i % ATLAS_COLS) * size, Math.floor(i / ATLAS_COLS) * size]
      this.ag.fillStyle = bg
      this.ag.fillRect(sx, sy, size, size)
      if (text) {
        this.ag.fillStyle = fg
        this.ag.fillText(text, sx + size / 2, sy + size / 2 + 1)
      }
    }
    const [sx, sy] = [(i % ATLAS_COLS) * size * scale, Math.floor(i / ATLAS_COLS) * size * scale]
    this.g.drawImage(this.atlas, sx, sy, size * scale, size * scale, cx * size, cy * size, size, size)
  }

  draw(f: Frame, m: number, n: number, thr: number, sweep: boolean, automaton: boolean, now: number) {
    const count = f.w * f.h
    if (this.w !== f.w || this.h !== f.h) {
      this.w = f.w; this.h = f.h
      this.flash = new Float64Array(count)
      this.shown = new Int32Array(count)
      this.cores = new Uint8Array(count)
      this.layout()
    }
    this.x = Math.min(this.x, f.w - 1); this.y = Math.min(this.y, f.h - 1)
    this.orbit(m, n)
    if (f.tick !== this.lastTick) {
      this.lastTick = f.tick
      for (const p of f.played) this.flash[p.y * f.w + p.x] = now + 180
    }
    this.cores.fill(0)
    const running = automaton && !f.media
    if (running) for (const v of f.cores) {
      for (const [dx, dy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) this.cores[((v.y + dy) % f.h) * f.w + ((v.x + dx) % f.w)] = 1
    }
    const need = Math.ceil(thr * 31)
    const head = !running && sweep ? (f.tick + f.w - 1) % f.w : -1

    let touched = false
    for (let y = 0, i = 0; y < f.h; y++) {
      for (let x = 0; x < f.w; x++, i++) {
        const lit = this.flash[i] > now
        const isHead = x === head
        const sel = this.cursor && x >= this.x && x <= this.x + this.sw && y >= this.y && y <= this.y + this.sh && (this.sw > 0 || this.sh > 0)
        const cur = this.cursor && !f.media && x === this.x && y === this.y
        const s = f.shade[i]
        let look: number
        if (f.media) {
          const b = f.input[i]
          const on = (b & 31) >= need && (b & 31) > 0
          look = (on ? b + 1 : 0) | (+lit << 9) | (+isHead << 10) | (s << 16) | (1 << 24)
        } else {
          const c = f.grid[i]
          const fires = isClock(c) && f.tick % (c - 64) === 1 % (c - 64)
          look = c | (+lit << 8) | (+fires << 9) | (+sel << 10) | (+cur << 11) | (this.cores[i] << 12) | (+isHead << 13) | (s << 16) | (+automaton << 25)
        }
        if (look === this.shown[i]) continue
        this.shown[i] = look
        touched = true
        if (f.media) this.paintInput(x, y, f.input[i], need, lit, isHead, s)
        else this.paintGlyph(x, y, f.grid[i], lit, !!((look >> 9) & 1), sel, cur, s, isHead, automaton)
      }
    }
    if (touched && running) {
      const g = this.g
      g.lineWidth = 1
      for (const v of f.cores) {
        g.strokeStyle = v.charge > 0 ? C.b_inv : C.f_high
        g.strokeRect(v.x * this.size + 0.5, v.y * this.size + 0.5, this.size * 2 - 1, this.size * 2 - 1)
      }
    }
  }

  private ground(s: number, lit: boolean, head: boolean) {
    if (lit) return C.b_inv
    return SHADES[Math.min(SHADES.length - 1, (s & 7) + (head ? 2 : 0))]
  }

  private paintInput(x: number, y: number, b: number, need: number, lit: boolean, head: boolean, s: number) {
    const level = b & 31
    const on = level >= need && level > 0
    const peak = !!(s & 0x80)
    const bg = this.ground(s, lit, head)
    if (!on) return this.blit(x, y, peak ? '+' : '', C.f_low, bg)
    const ch = b >> 5
    const fg = lit ? C.f_inv : CHANNELS[ch][level > 22 ? 2 : level > 13 ? 1 : 0]
    this.blit(x, y, ch.toString(), fg, bg)
  }

  private paintGlyph(x: number, y: number, c: number, lit: boolean, fires: boolean, sel: boolean, cur: boolean, s: number, head: boolean, automaton: boolean) {
    const chr = String.fromCharCode(c)
    if (cur) return this.blit(x, y, c === DOT ? '@' : chr, C.f_inv, C.b_inv)
    const bg = sel ? SELECTED : this.ground(s, lit, head)
    if (!automaton && c >= ZERO && c <= ZERO + 8) this.blit(x, y, chr, lit ? C.f_inv : CHANNELS[c - ZERO][2], bg)
    else if (c === DOT) this.blit(x, y, s & 0x80 ? '+' : '', C.f_low, bg)
    else if (c === ONE) this.blit(x, y, '1', lit ? C.f_inv : C.b_inv, bg)
    else if (isClock(c)) this.blit(x, y, chr, C.f_inv, fires ? C.f_high : C.b_med)
    else if (c === WALL) this.blit(x, y, '#', C.f_med, bg)
    else if (c === DICE) this.blit(x, y, '?', C.b_med, bg)
    else if (c === EAR) this.blit(x, y, ':', lit ? C.f_inv : C.b_med, bg)
    else if (c === SUN) this.blit(x, y, '@', lit ? C.f_inv : C.b_inv, bg)
    else this.blit(x, y, chr, lit ? C.f_inv : this.tail[digit(c)] ?? C.f_low, bg)
  }

  /** Counters on the busiest peaks. */
  drawHits(f: Frame) {
    const g = this.mg
    const { size } = this
    g.clearRect(0, 0, size * f.w, size * f.h)
    g.font = "500 11px 'JetBrains Mono', monospace"
    g.textBaseline = 'middle'
    for (const h of f.hits) {
      const [cx, cy] = [(h.x + 0.5) * size, (h.y + 0.5) * size]
      g.fillStyle = C.b_inv
      g.fillRect(cx - 3, cy - 0.5, 7, 1)
      g.fillRect(cx - 0.5, cy - 3, 1, 7)
      const text = String(h.count)
      const tx = cx + 7
      g.fillStyle = 'rgba(0,0,0,.7)'
      g.fillRect(tx - 1, cy - 7, text.length * 7 + 2, 14)
      g.fillStyle = C.f_high
      g.fillText(text, tx, cy)
    }
  }
}
