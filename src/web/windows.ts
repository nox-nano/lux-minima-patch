// Floating windows for the browser build. The grid stays in view behind them,
// so a change shows at once. Each can be dragged by its title and remembers
// where it was left.

const KEY = 'lux-minima/window/'

export interface Win { name: string; el: HTMLElement; body: HTMLElement }

export class Windows {
  private wins = new Map<string, Win>()
  private stack: string[] = []
  private z = 10
  private listeners: ((name: string, open: boolean) => void)[] = []

  constructor(private host: HTMLElement) {}

  /** Called when a window opens or closes, to light its button. */
  onChange(f: (name: string, open: boolean) => void) { this.listeners.push(f) }

  make(name: string, title: string, width: number): Win {
    const el = document.createElement('section')
    el.className = 'window'
    el.style.width = `${width}px`
    const head = document.createElement('header')
    const label = document.createElement('span')
    label.textContent = title
    const close = document.createElement('a')
    close.textContent = 'x'
    close.title = 'close (esc)'
    close.addEventListener('click', () => this.close(name))
    head.append(label, close)
    const body = document.createElement('div')
    body.className = 'body'
    el.append(head, body)
    this.host.append(el)

    const saved = localStorage.getItem(KEY + name)
    const [x, y] = saved ? saved.split(',').map(Number) : [window.innerWidth - width - 40 - this.wins.size * 48, 64 + this.wins.size * 40]
    this.place(el, x, y)
    el.addEventListener('pointerdown', () => this.raise(name))
    head.addEventListener('pointerdown', (e) => {
      if (e.target === close) return
      head.setPointerCapture(e.pointerId)
      const r = el.getBoundingClientRect()
      const [dx, dy] = [e.clientX - r.left, e.clientY - r.top]
      const move = (m: PointerEvent) => this.place(el, m.clientX - dx, m.clientY - dy)
      const up = () => {
        head.removeEventListener('pointermove', move)
        head.removeEventListener('pointerup', up)
        localStorage.setItem(KEY + name, `${parseInt(el.style.left)},${parseInt(el.style.top)}`)
      }
      head.addEventListener('pointermove', move)
      head.addEventListener('pointerup', up)
    })
    const w = { name, el, body }
    this.wins.set(name, w)
    return w
  }

  private place(el: HTMLElement, x: number, y: number) {
    const maxX = window.innerWidth - 80
    const maxY = window.innerHeight - 40
    el.style.left = `${Math.round(Math.max(0, Math.min(maxX, x)))}px`
    el.style.top = `${Math.round(Math.max(0, Math.min(maxY, y)))}px`
  }

  private raise(name: string) {
    const w = this.wins.get(name)
    if (!w) return
    w.el.style.zIndex = String(++this.z)
    this.stack = [...this.stack.filter((n) => n !== name), name]
  }

  has(name: string) { return this.wins.has(name) }
  isOpen(name: string) { return this.wins.get(name)?.el.classList.contains('open') ?? false }

  open(name: string) {
    const w = this.wins.get(name)
    if (!w) return false
    w.el.classList.add('open')
    // Pulled back into view if the browser window shrank since.
    this.place(w.el, parseInt(w.el.style.left), parseInt(w.el.style.top))
    this.raise(name)
    this.listeners.forEach((f) => f(name, true))
    return true
  }

  close(name: string) {
    const w = this.wins.get(name)
    if (!w) return
    w.el.classList.remove('open')
    this.stack = this.stack.filter((n) => n !== name)
    this.listeners.forEach((f) => f(name, false))
  }

  toggle(name: string) {
    if (this.isOpen(name)) this.close(name)
    else this.open(name)
  }

  /** Closes the window on top. False when none is open. */
  closeTop() {
    const top = this.stack[this.stack.length - 1]
    if (!top) return false
    this.close(top)
    return true
  }
}
