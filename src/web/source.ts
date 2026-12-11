// Pictures for nox from the browser: the camera, an image or a video. Each is
// drawn into a canvas the size of the grid times SUB, cropped to cover it, as
// ffmpeg does on the desktop (src-tauri/src/source.rs), and the pixels go to
// the clock, which cuts them into cells.

const SUB = 4
const FPS = 12
const IMAGES = /^image\//
const FIRST_PICTURE_MS = 6000

type Media =
  | { kind: 'image'; el: HTMLImageElement; url: string }
  | { kind: 'video'; el: HTMLVideoElement; url?: string; stream?: MediaStream }

export class Source {
  private media?: Media
  private timer?: number
  /** A video or camera held on its picture while the sequencer runs on. */
  private held = false
  private canvas = document.createElement('canvas')
  private g = this.canvas.getContext('2d', { willReadFrequently: true })!

  constructor(
    private send: (rgba: ArrayBuffer, w: number, h: number) => void,
    private sourceOn: (on: boolean) => void,
    private size: () => [number, number],
  ) {}

  async openFile(file: File) {
    if (IMAGES.test(file.type)) {
      const url = URL.createObjectURL(file)
      const el = new Image()
      el.src = url
      try { await el.decode() } catch { URL.revokeObjectURL(url); throw new Error(`could not read ${file.name} as an image`) }
      this.begin({ kind: 'image', el, url })
    } else if (file.type.startsWith('video/') || /\.(mp4|mov|webm|mkv|m4v)$/i.test(file.name)) {
      const url = URL.createObjectURL(file)
      const el = this.video()
      el.src = url
      el.loop = true
      await this.playing(el, `could not play ${file.name} in this browser`, () => URL.revokeObjectURL(url))
      this.begin({ kind: 'video', el, url })
    } else {
      throw new Error(`${file.name} is not an image or a video`)
    }
  }

  async openCamera() {
    if (!navigator.mediaDevices?.getUserMedia) throw new Error('this browser gives no camera access (it needs https)')
    let stream: MediaStream
    try {
      stream = await navigator.mediaDevices.getUserMedia({ video: { width: { ideal: 640 }, height: { ideal: 480 } }, audio: false })
    } catch (e) {
      throw new Error(`no camera: ${e instanceof Error ? e.message : e}`)
    }
    const el = this.video()
    el.srcObject = stream
    await this.playing(el, 'the camera sent no picture', () => stream.getTracks().forEach((t) => t.stop()))
    this.begin({ kind: 'video', el, stream })
  }

  stop() {
    this.halt()
    this.sourceOn(false)
  }

  /** Read again at a new grid size. */
  restart() {
    if (!this.media) return
    this.sourceOn(true)
    this.grab()
  }

  private video() {
    const el = document.createElement('video')
    el.muted = true
    el.playsInline = true
    return el
  }

  private async playing(el: HTMLVideoElement, problem: string, undo: () => void) {
    try {
      await Promise.race([
        (async () => {
          await el.play()
          if (el.readyState < 2) await new Promise((ok) => el.addEventListener('loadeddata', ok, { once: true }))
        })(),
        new Promise((_, no) => setTimeout(() => no(new Error('timed out')), FIRST_PICTURE_MS)),
      ])
    } catch {
      el.pause()
      undo()
      throw new Error(problem)
    }
  }

  private begin(m: Media) {
    this.halt()
    this.media = m
    this.sourceOn(true)
    this.grab()
    this.run()
  }

  private run() {
    window.clearInterval(this.timer)
    if (this.media?.kind === 'video') this.timer = window.setInterval(() => this.grab(), 1000 / FPS)
  }

  /** 'none' for no source or a still image, else whether the picture moves. */
  get motion(): 'none' | 'playing' | 'held' {
    if (this.media?.kind !== 'video') return 'none'
    return this.held ? 'held' : 'playing'
  }

  /** Holds a video (or the camera) on its current picture, or lets it move again. The grid keeps playing either way. */
  toggleMotion() {
    const m = this.media
    if (m?.kind !== 'video') return
    this.held = !this.held
    if (this.held) {
      window.clearInterval(this.timer)
      if (!m.stream) m.el.pause()
    } else {
      if (!m.stream) m.el.play().catch(() => {})
      this.run()
    }
  }

  private halt() {
    window.clearInterval(this.timer)
    this.held = false
    const m = this.media
    this.media = undefined
    if (!m) return
    if (m.kind === 'video') {
      m.el.pause()
      m.stream?.getTracks().forEach((t) => t.stop())
      m.el.srcObject = null
    }
    if (m.url) URL.revokeObjectURL(m.url)
  }

  private grab() {
    const m = this.media
    if (!m) return
    const [vw, vh] = m.kind === 'image' ? [m.el.naturalWidth, m.el.naturalHeight] : [m.el.videoWidth, m.el.videoHeight]
    if (!vw || !vh) return
    const [w, h] = this.size()
    const [cw, ch] = [w * SUB, h * SUB]
    if (this.canvas.width !== cw || this.canvas.height !== ch) {
      this.canvas.width = cw
      this.canvas.height = ch
    }
    const scale = Math.max(cw / vw, ch / vh)
    const [dw, dh] = [vw * scale, vh * scale]
    this.g.imageSmoothingQuality = 'high'
    this.g.drawImage(m.el, (cw - dw) / 2, (ch - dh) / 2, dw, dh)
    const rgba = this.g.getImageData(0, 0, cw, ch).data.buffer as ArrayBuffer
    this.send(rgba, w, h)
  }
}
