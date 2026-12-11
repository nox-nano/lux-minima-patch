// The engine's clock in a browser. There is no sound here, so nothing ticks
// the engine for us: this worker runs it a little ahead of the wall clock and
// stamps every MIDI message with the time it falls due, so the window can hand
// it to Web MIDI to send on time however busy the page is.
// The parameter logic mirrors App in src-tauri/src/main.rs.
import type { ParamDef } from '../frame'
import type { FromClock, MapReply, ToClock } from './protocol'
import { loadLux } from './wasm'

const SAMPLE_RATE = 48_000
const BLOCK = 128
/** How far ahead of the wall clock the engine runs. Also the added latency. */
const AHEAD_MS = 40
const TICK_MS = 5
const FRAME_MS = 33
/** A stall longer than this (a sleeping laptop) restarts the clock instead of catching up. */
const RESYNC_MS = 500

const post = (m: FromClock, transfer: Transferable[] = []) => (self as unknown as Worker).postMessage(m, transfer)

async function start() {
  const lux = await loadLux()
  const x = lux.x
  x.engine_new(SAMPLE_RATE)
  const defs = lux.json<ParamDef[]>(x.params_json())
  const at = (name: string) => defs.findIndex((d) => d.name === name)
  const ROWS = at('rows'), K = at('k'), EPS = at('eps'), SPAN = at('span')
  const clamp = (i: number, v: number) => {
    const d = defs[i]
    const c = Math.min(d.max, Math.max(d.min, v))
    return d.step > 0 ? Math.round(c / d.step) * d.step : c
  }
  const rows = defs[ROWS].default
  const spec = { w: rows * 2, h: rows, span: defs[SPAN].default, k: defs[K].default, eps: defs[EPS].default }

  // The last picture, read again when the colour ranges move: a still image
  // is only sent once.
  let picture: { rgba: Uint8Array; w: number; h: number } | undefined
  const readPicture = () => {
    if (picture && picture.w === spec.w && picture.h === spec.h) lux.with(picture.rgba, (p, n) => x.engine_picture(p, n, picture!.w, picture!.h))
  }

  let maps: MessagePort | undefined
  let mapId = 0
  const requestMap = () => maps?.postMessage({ id: ++mapId, ...spec })

  const resize = (w: number, h: number) => {
    x.engine_command(4, w, h, 0, 0)
    spec.w = w
    spec.h = h
    requestMap()
    post({ t: 'size', w, h })
  }
  const setParam = (id: number, value: number) => {
    if (!(id >= 0 && id < defs.length)) return
    x.engine_command(5, id, 0, 0, value)
    const v = clamp(id, value)
    if (id === ROWS) resize(v * 2, v)
    else if (defs[id].group === 'hue') readPicture()
    else if (id === K || id === EPS || id === SPAN) {
      if (id === K) spec.k = v
      else if (id === EPS) spec.eps = v
      else spec.span = v
      requestMap()
    }
  }

  const handle = (m: ToClock) => {
    switch (m.t) {
      case 'maps':
        maps = m.port
        maps.onmessage = (e: MessageEvent<MapReply>) => {
          if (e.data.id === mapId) lux.with(new Uint8Array(e.data.buf), (p, n) => x.engine_set_map(p, n))
        }
        requestMap()
        break
      case 'param': setParam(m.id, m.v); break
      case 'cells': for (const [cx, cy, g] of m.cells) x.engine_command(0, cx, cy, g, 0); break
      case 'clear': x.engine_command(3, 0, 0, 0, 0); break
      case 'play': x.engine_command(6, m.on ? 1 : 0, 0, 0, 0); break
      case 'panic': x.engine_command(7, 0, 0, 0, 0); break
      case 'resize': resize(Math.min(128, Math.max(4, m.w | 0)), Math.min(64, Math.max(4, m.h | 0))); break
      case 'midi': x.engine_midi(0, m.status, m.d1, m.d2); break
      case 'source':
        if (m.on) x.engine_source_start()
        else { x.engine_source_stop(); picture = undefined }
        break
      case 'picture':
        picture = { rgba: new Uint8Array(m.rgba), w: m.w, h: m.h }
        readPicture()
        break
      case 'patch': {
        // Mirrors App::apply_patch: sizes and the map follow the parameters.
        const d = new DataView(m.commands)
        for (let o = 0; o + 12 <= d.byteLength; o += 12) {
          const [kind, a, b, c] = [d.getUint8(o), d.getUint8(o + 1), d.getUint8(o + 2), d.getUint8(o + 3)]
          const v = d.getFloat64(o + 4, true)
          if (kind === 5) setParam(a, v)
          else if (kind === 4) resize(a, b)
          else x.engine_command(kind, a, b, c, v)
        }
        break
      }
      case 'save': post({ t: 'saved', id: m.id, text: lux.text(x.engine_save()) }); break
    }
  }

  const now = () => performance.timeOrigin + performance.now()
  let origin = now()
  let rendered = 0
  let lastFrame = 0
  setInterval(() => {
    const t = now()
    const due = (s: number) => origin + (s / SAMPLE_RATE) * 1000
    if (t - due(rendered) > RESYNC_MS) origin = t - (rendered / SAMPLE_RATE) * 1000
    const events: number[] = []
    while (due(rendered) < t + AHEAD_MS) {
      const n = x.engine_render(BLOCK)
      if (n) {
        const b = lux.bytes(n * 4)
        const when = due(rendered)
        for (let i = 0; i < n; i++) events.push(when, b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3])
      }
      rendered += BLOCK
    }
    if (events.length) {
      const ev = new Float64Array(events)
      post({ t: 'notes', events: ev }, [ev.buffer])
    }
    if (t - lastFrame >= FRAME_MS) {
      lastFrame = t
      const buf = lux.bytes(x.engine_frame()).buffer as ArrayBuffer
      post({ t: 'frame', buf }, [buf])
    }
  }, TICK_MS)

  return handle
}

const ready = start().catch((e) => {
  post({ t: 'error', message: String(e) })
  throw e
})
self.onmessage = async (e: MessageEvent<ToClock>) => (await ready)(e.data)
