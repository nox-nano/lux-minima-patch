// The core, compiled from crates/lux-web. `bun run build:wasm` copies it here.
import wasmUrl from './lux_web.wasm?url'

interface Exports {
  memory: WebAssembly.Memory
  alloc(len: number): number
  dealloc(ptr: number, len: number): void
  out_ptr(): number
  params_json(): number
  demos_json(): number
  demo_text(ptr: number, len: number): number
  field_slice(span: number, k: number, eps: number, n: number): number
  map_build(w: number, h: number, span: number, k: number, eps: number): number
  patch_commands(ptr: number, len: number): number
  engine_new(sampleRate: number): void
  engine_command(kind: number, a: number, b: number, c: number, v: number): void
  engine_midi(port: number, status: number, d1: number, d2: number): void
  engine_set_map(ptr: number, len: number): number
  engine_render(frames: number): number
  engine_frame(): number
  engine_save(): number
  engine_source_start(): void
  engine_source_stop(): void
  engine_picture(ptr: number, len: number, w: number, h: number): number
}

export interface Lux {
  x: Exports
  /** A copy of the bytes the last call left in the shared buffer. */
  bytes(len: number): Uint8Array
  text(len: number): string
  json<T>(len: number): T
  /** Hands bytes in for the length of one call. */
  with<T>(data: Uint8Array, call: (ptr: number, len: number) => T): T
  withText<T>(s: string, call: (ptr: number, len: number) => T): T
}

let module: Promise<WebAssembly.Module> | undefined

async function compile() {
  const res = await fetch(wasmUrl)
  if (!res.ok) throw new Error(`could not load the engine (${res.status})`)
  return WebAssembly.compile(await res.arrayBuffer())
}

export async function loadLux(): Promise<Lux> {
  module ??= compile()
  const { exports } = await WebAssembly.instantiate(await module, {})
  const x = exports as unknown as Exports
  const decoder = new TextDecoder()
  const encoder = new TextEncoder()
  const lux: Lux = {
    x,
    bytes: (len) => new Uint8Array(x.memory.buffer, x.out_ptr(), len).slice(),
    text: (len) => decoder.decode(new Uint8Array(x.memory.buffer, x.out_ptr(), len)),
    json: (len) => JSON.parse(lux.text(len)),
    with(data, call) {
      const ptr = x.alloc(data.length)
      new Uint8Array(x.memory.buffer, ptr, data.length).set(data)
      try { return call(ptr, data.length) } finally { x.dealloc(ptr, data.length) }
    },
    withText: (s, call) => lux.with(encoder.encode(s), call),
  }
  return lux
}
