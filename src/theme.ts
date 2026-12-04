export const C = {
  background: '#000000', f_high: '#ffffff', f_med: '#777777', f_low: '#444444', f_inv: '#000000',
  b_high: '#eeeeee', b_med: '#72dec2', b_low: '#444444', b_inv: '#ffb545',
}

/** The chord plane, valley to peak. Index 8 and 9 are only reached by the read head. */
export const SHADES = ['#000000', '#03100e', '#061a17', '#0a2722', '#0f3630', '#17483f', '#225f53', '#32796b', '#3f8c7d', '#4f9f8f']

/** Dim, middle and bright, for colour ranges red orange yellow green cyan blue violet grey, then the drums. */
export const CHANNELS: string[][] = [
  ['#8a3030', '#d24545', '#ff6a6a'],
  ['#8a5a22', '#d48a33', '#ffae5a'],
  ['#857a22', '#cdbb33', '#fbe65c'],
  ['#2f8535', '#45c44f', '#74f07c'],
  ['#268583', '#39c7c4', '#6af2ef'],
  ['#3a58a0', '#5582e8', '#86a9ff'],
  ['#74429a', '#a862dd', '#cc90ff'],
  ['#777777', '#b0b0b0', '#ffffff'],
  ['#8a3a66', '#d45a9a', '#ff86c0'],
]

/** Size a canvas for the display and leave the context in CSS pixels. */
export function fit(canvas: HTMLCanvasElement, g: CanvasRenderingContext2D, w: number, h: number) {
  const r = window.devicePixelRatio || 1
  canvas.width = Math.round(w * r)
  canvas.height = Math.round(h * r)
  canvas.style.width = `${w}px`
  canvas.style.height = `${h}px`
  g.setTransform(r, 0, 0, r, 0, 0)
}
