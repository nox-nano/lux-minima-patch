// A colour picker of our own for the colours window. It shows the source as
// nox sees it, one colour per cell, and takes the colour clicked: there, or on
// the grid itself while it is open. With no source it offers a palette.
import type { Frame } from '../bridge'
import { C, fit } from '../theme'
import { HUES } from '../vox'
import { hueOf, rangeOf } from './colours'

const W = 288
const PALETTE_H = 144

const hex2 = (n: number) => Math.round(n).toString(16).padStart(2, '0')
export const toHex = (r: number, g: number, b: number) => `#${hex2(r)}${hex2(g)}${hex2(b)}`

function hsl(h: number, s: number, l: number): [number, number, number] {
  const k = (n: number) => (n + h / 30) % 12
  const a = s * Math.min(l, 1 - l)
  const f = (n: number) => l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)))
  return [f(0) * 255, f(8) * 255, f(4) * 255]
}

/** The palette's colour at (x, y) in 0..1: hue across, light to dark down, greys along the bottom. */
function paletteAt(x: number, y: number): [number, number, number] {
  if (y > 0.88) { const v = x * 255; return [v, v, v] }
  return hsl(x * 360, 0.85, 0.8 - (y / 0.88) * 0.65)
}

export class Picker {
  el = document.createElement('div')
  private canvas = document.createElement('canvas')
  private g: CanvasRenderingContext2D
  private title = document.createElement('div')
  private chip = document.createElement('span')
  private info = document.createElement('span')
  private modes: HTMLAnchorElement[] = []
  private mode: 'picture' | 'palette' = 'picture'
  private frame?: Frame
  private shownPicture?: Uint8Array
  private h = PALETTE_H
  private done?: (hex: string | undefined) => void
  private current = ''
  private starts: number[] = []
  /** The grid cell under the cursor, kept up to date by the colours window. */
  hover?: [number, number]

  constructor() {
    this.el.className = 'picker'
    this.g = this.canvas.getContext('2d')!
    const head = document.createElement('div')
    head.className = 'picker-head'
    const close = document.createElement('a')
    close.textContent = 'x'
    close.addEventListener('click', () => this.close())
    head.append(this.title, close)

    const modes = document.createElement('div')
    modes.className = 'links'
    for (const m of ['picture', 'palette'] as const) {
      const a = document.createElement('a')
      a.textContent = m
      a.addEventListener('click', () => { this.mode = m; this.shownPicture = undefined; this.draw() })
      modes.append(a)
      this.modes.push(a)
    }
    const reset = document.createElement('a')
    reset.textContent = 'standard'
    reset.title = 'the colour it had at first'
    reset.addEventListener('click', () => this.pick(undefined))
    modes.append(reset)

    const foot = document.createElement('div')
    foot.className = 'picker-foot'
    this.chip.className = 'chip'
    foot.append(this.chip, this.info)
    this.el.append(head, modes, this.canvas, foot)

    const at = (e: PointerEvent): [number, number] => {
      const r = this.canvas.getBoundingClientRect()
      return [Math.max(0, Math.min(0.999, (e.clientX - r.left) / r.width)), Math.max(0, Math.min(0.999, (e.clientY - r.top) / r.height))]
    }
    this.canvas.addEventListener('pointermove', (e) => this.preview(this.colourAt(...at(e))))
    this.canvas.addEventListener('pointerleave', () => this.preview(undefined))
    this.canvas.addEventListener('click', (e) => { const c = this.colourAt(...at(e)); if (c) this.pick(c) })

    // While open, a click on the grid takes that cell's colour from the source.
    document.querySelector('#grid')?.addEventListener('pointerdown', (e) => {
      const f = this.frame
      if (!this.isOpen || !f?.media || !this.hover) return
      const [x, y] = this.hover
      if (x >= f.w || y >= f.h) return
      e.stopImmediatePropagation()
      const i = (y * f.w + x) * 3
      this.pick(toHex(f.picture[i], f.picture[i + 1], f.picture[i + 2]))
    }, { capture: true })
  }

  get isOpen() { return this.el.classList.contains('open') }

  /** Opens just below `anchor` for the range called `name`, drawn now in `current`. */
  open(anchor: HTMLElement, name: string, current: string, starts: number[], done: (hex: string | undefined) => void) {
    this.done = done
    this.current = current
    this.starts = starts
    this.title.textContent = `${name}: pick from the source or the grid`
    this.mode = this.frame?.media ? 'picture' : 'palette'
    this.shownPicture = undefined
    this.el.classList.add('open')
    anchor.after(this.el)
    this.draw()
    this.preview(undefined)
  }

  close() {
    this.el.classList.remove('open')
    this.done = undefined
  }

  private pick(hex: string | undefined) {
    this.done?.(hex)
    this.close()
  }

  sync(f: Frame, starts: number[]) {
    this.frame = f
    this.starts = starts
    if (this.isOpen && this.mode === 'picture' && f.picture !== this.shownPicture) this.draw()
  }

  private colourAt(x: number, y: number): string | undefined {
    const f = this.frame
    if (this.mode === 'palette') return toHex(...paletteAt(x, y))
    if (!f?.media) return undefined
    const i = (Math.floor(y * f.h) * f.w + Math.floor(x * f.w)) * 3
    return toHex(f.picture[i], f.picture[i + 1], f.picture[i + 2])
  }

  private preview(hex: string | undefined) {
    const c = hex ?? this.current
    this.chip.style.background = c
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16))
    const [h, s] = hueOf(r, g, b)
    const range = s < 0.2 ? 'grey' : HUES[rangeOf(h, this.starts)]
    this.info.textContent = `${c}  ${Math.round(h)}°  in ${range}${hex ? '' : ' (now)'}`
  }

  private draw() {
    const f = this.frame
    this.modes.forEach((a) => a.classList.toggle('on', a.textContent === this.mode))
    const h = this.mode === 'picture' && f?.media ? Math.round((W * f.h) / f.w) : PALETTE_H
    if (h !== this.h || !this.canvas.width) { this.h = h; fit(this.canvas, this.g, W, h) }
    const g = this.g
    g.clearRect(0, 0, W, h)
    if (this.mode === 'palette') {
      const step = 4
      for (let x = 0; x < W; x += step) for (let y = 0; y < h; y += step) {
        g.fillStyle = toHex(...paletteAt(x / W, y / h))
        g.fillRect(x, y, step, step)
      }
      return
    }
    if (!f?.media) {
      g.fillStyle = C.f_low
      g.font = "500 11px 'JetBrains Mono', monospace"
      g.textBaseline = 'middle'
      g.fillText('no source: open a picture, or use the palette', 8, h / 2)
      return
    }
    this.shownPicture = f.picture
    const [cw, ch] = [W / f.w, h / f.h]
    for (let y = 0; y < f.h; y++) for (let x = 0; x < f.w; x++) {
      const i = (y * f.w + x) * 3
      g.fillStyle = toHex(f.picture[i], f.picture[i + 1], f.picture[i + 2])
      g.fillRect(Math.floor(x * cw), Math.floor(y * ch), Math.ceil(cw), Math.ceil(ch))
    }
  }
}
