// Builds chord maps for the clock, which can't stop for the tens of
// milliseconds a big one takes. Mirrors the builder thread in src-tauri/src/main.rs.
import type { MapReply, MapRequest } from './protocol'
import { loadLux } from './wasm'

const lux = loadLux()

self.onmessage = async (e: MessageEvent<{ port: MessagePort }>) => {
  const port = e.data.port
  const l = await lux
  let want: MapRequest | undefined
  let busy = false
  const next = () => {
    if (busy || !want) return
    const r = want
    want = undefined
    busy = true
    const n = l.x.map_build(r.w, r.h, r.span, r.k, r.eps)
    const buf = l.bytes(n).buffer as ArrayBuffer
    port.postMessage({ id: r.id, buf } satisfies MapReply, [buf])
    busy = false
    // Only the newest request matters while a knob is being turned.
    setTimeout(next, 0)
  }
  port.onmessage = (m: MessageEvent<MapRequest>) => {
    want = m.data
    setTimeout(next, 40)
  }
}
