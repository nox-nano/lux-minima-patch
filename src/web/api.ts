// The browser's side of the bridge: the same calls the desktop makes to Rust,
// answered by the engine in two workers (clock.worker.ts, maps.worker.ts),
// Web MIDI, and the camera or a file through the browser.
// nox and lux only: vox's sound stays in the desktop app.
import { type Api, type Frame, type Opened, type ParamDef, parse } from '../frame'
import { Midi } from './midi'
import type { FromClock, ToClock } from './protocol'
import { Source } from './source'
import { type Lux, loadLux } from './wasm'

const PATCH_KEY = 'lux-minima/patch/'
const ACCEPT = 'image/*,video/*,.mp4,.mov,.webm,.mkv,.m4v'

let lux: Promise<Lux> | undefined
let clock: Worker | undefined
let size: [number, number] = [48, 24]
let onFrame: ((buf: ArrayBuffer) => void) | undefined
let saves = 0
const saving = new Map<number, (text: string) => void>()
let startup: string | undefined

const send = (m: ToClock, transfer: Transferable[] = []) => clock!.postMessage(m, transfer)

export const midi = new Midi((status, d1, d2) => send({ t: 'midi', status, d1, d2 }))
const source = new Source(
  (rgba, w, h) => send({ t: 'picture', rgba, w, h }, [rgba]),
  (on) => send({ t: 'source', on }),
  () => size,
)

function start() {
  if (lux) return lux
  lux = loadLux()
  clock = new Worker(new URL('./clock.worker.ts', import.meta.url), { type: 'module' })
  const maps = new Worker(new URL('./maps.worker.ts', import.meta.url), { type: 'module' })
  const link = new MessageChannel()
  maps.postMessage({ port: link.port2 }, [link.port2])
  send({ t: 'maps', port: link.port1 }, [link.port1])
  clock.onmessage = (e: MessageEvent<FromClock>) => {
    const m = e.data
    if (m.t === 'frame') onFrame?.(m.buf)
    else if (m.t === 'notes') midi.send(m.events)
    else if (m.t === 'size') { size = [m.w, m.h]; source.restart() }
    else if (m.t === 'saved') { saving.get(m.id)?.(m.text); saving.delete(m.id) }
    else if (m.t === 'error') startup = m.message
  }
  clock.onerror = (e) => { startup = e.message || 'the engine did not start' }
  midi.start()
  return lux
}

/** The browser's own control of a moving source: hold it or let it run, without stopping the sequencer. */
export const motion = {
  get: () => source.motion,
  toggle: () => source.toggleMotion(),
}

function readFile(file: File): Opened {
  return { name: file.name, reading: source.openFile(file) }
}

const storedPatches = () => Object.keys(localStorage).filter((k) => k.startsWith(PATCH_KEY)).map((k) => k.slice(PATCH_KEY.length))

export const webApi: Api = {
  kind: 'web',
  async params() {
    const l = await start()
    const defs = l.json<ParamDef[]>(l.x.params_json())
    const rows = defs.find((d) => d.name === 'rows')!.default
    size = [rows * 2, rows]
    return defs
  },
  async subscribe(paramCount: number, frame: (f: Frame) => void) {
    await start()
    let prev: Frame | undefined
    onFrame = (buf) => {
      prev = parse(buf, paramCount, prev)
      size = [prev.w, prev.h]
      frame(prev)
    }
  },
  async midiProblems() {
    await start()
    await new Promise((ok) => setTimeout(ok, 500))
    return startup ? [startup, ...midi.problems] : midi.problems
  },
  async fieldSlice(span: number, k: number, eps: number, n: number) {
    const l = await start()
    const bytes = l.bytes(l.x.field_slice(span, k, eps, n))
    return [...new Float32Array(bytes.buffer)]
  },
  chooseSource() {
    return new Promise<Opened | undefined>((ok) => {
      const input = document.createElement('input')
      input.type = 'file'
      input.accept = ACCEPT
      input.onchange = () => ok(input.files?.[0] ? readFile(input.files[0]) : undefined)
      input.oncancel = () => ok(undefined)
      input.click()
    })
  },
  onDropSource(opened: (o: Opened) => void) {
    window.addEventListener('dragover', (e) => e.preventDefault())
    window.addEventListener('drop', (e) => {
      e.preventDefault()
      const file = e.dataTransfer?.files[0]
      if (file) opened(readFile(file))
    })
  },
  openSource: async () => { throw new Error('in the browser, use open or drop a file on the window') },
  openCamera: () => source.openCamera(),
  stopSource: async () => source.stop(),
  setParam: async (id: number, v: number) => send({ t: 'param', id, v }),
  setCells: async (cells: [number, number, number][]) => send({ t: 'cells', cells }),
  clear: async () => send({ t: 'clear' }),
  play: async (on: boolean) => send({ t: 'play', on }),
  panic: async () => send({ t: 'panic' }),
  resize: async (w: number, h: number) => send({ t: 'resize', w, h }),
  async save(name: string) {
    if (!/^[A-Za-z0-9_-]+$/.test(name)) throw new Error(`bad patch name: ${name}`)
    const id = ++saves
    const text = await new Promise<string>((ok) => { saving.set(id, ok); send({ t: 'save', id }) })
    localStorage.setItem(PATCH_KEY + name, text)
    return `${name} in this browser`
  },
  async load(name: string) {
    const l = await start()
    const text = localStorage.getItem(PATCH_KEY + name) ?? l.text(l.withText(name, (p, n) => l.x.demo_text(p, n)))
    if (!text) throw new Error(`no patch named ${name}`)
    const commands = l.withText(text, (p, n) => l.bytes(l.x.patch_commands(p, n))).buffer as ArrayBuffer
    send({ t: 'patch', commands }, [commands])
    return `loaded ${name}`
  },
  async patches() {
    const l = await start()
    const demos = l.json<string[]>(l.x.demos_json())
    return [...demos, ...storedPatches().filter((n) => !demos.includes(n))]
  },
  record: async () => { throw new Error('recording is in the desktop app: the browser sends MIDI only') },
}
