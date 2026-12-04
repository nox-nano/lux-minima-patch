import { Channel, invoke } from '@tauri-apps/api/core'

export interface ParamDef { name: string; group: string; min: number; max: number; default: number; step: number; log: boolean; help: string }
export interface VoiceInfo { freq: number; env: number; p: number; q: number; held: boolean; channel: number }
export interface Played { x: number; y: number; channel: number }
export interface Core { x: number; y: number; charge: number }
export interface Hit { x: number; y: number; count: number }
export interface Frame {
  tick: number; w: number; h: number; playing: boolean; recording: boolean; orbitLen: number; media: boolean
  scope: Int16Array; voices: VoiceInfo[]; played: Played[]; cores: Core[]; hits: Hit[]
  grid: Uint8Array; input: Uint8Array; shade: Uint8Array; chords: Uint8Array; picture: Uint8Array; values: Float32Array
  pictureChanged: boolean; peak: [number, number]
}

const HAS_GRID = 1, HAS_MAP = 2, HAS_VALUES = 4, HAS_INPUT = 8, HAS_PICTURE = 16

/**
 * Mirrors Encoder::encode in crates/lux-core/src/snapshot.rs. Sections that
 * didn't change are absent, and the previous frame's copy is carried forward.
 */
export function parse(buf: ArrayBuffer, paramCount: number, prev?: Frame): Frame {
  const d = new DataView(buf)
  const u8 = new Uint8Array(buf)
  const tick = d.getUint32(0, true)
  const [w, h, playing, recording] = [u8[4], u8[5], u8[6] === 1, u8[7] === 1]
  const nScope = d.getUint16(8, true)
  const [orbitLen, nVoices, nPlayed, nCores] = [u8[10], u8[11], u8[12], u8[13]]
  const [flags, media, nHits] = [u8[14], u8[15] === 1, u8[16]]
  const peak: [number, number] = [d.getFloat32(18, true), d.getFloat32(22, true)]
  let o = 26

  const scope = new Int16Array(nScope * 2)
  for (let i = 0; i < scope.length; i++, o += 2) scope[i] = d.getInt16(o, true)

  const voices: VoiceInfo[] = []
  for (let i = 0; i < nVoices; i++, o += 16) {
    voices.push({ freq: d.getFloat32(o, true), env: d.getFloat32(o + 4, true), p: d.getUint16(o + 8, true), q: d.getUint16(o + 10, true), held: u8[o + 12] === 1, channel: u8[o + 13] })
  }
  const played: Played[] = []
  for (let i = 0; i < nPlayed; i++, o += 4) played.push({ x: u8[o], y: u8[o + 1], channel: u8[o + 2] })
  const cores: Core[] = []
  for (let i = 0; i < nCores; i++, o += 4) cores.push({ x: u8[o], y: u8[o + 1], charge: d.getInt8(o + 2) })
  const hits: Hit[] = []
  for (let i = 0; i < nHits; i++, o += 4) hits.push({ x: u8[o], y: u8[o + 1], count: d.getUint16(o + 2, true) })

  const cells = w * h
  const section = (flag: number, size: number, old: Uint8Array | undefined) => {
    if (flags & flag) { const s = u8.slice(o, o + size); o += size; return s }
    return old && old.length === size ? old : new Uint8Array(size)
  }
  const grid = section(HAS_GRID, cells, prev?.grid)
  const input = section(HAS_INPUT, cells, prev?.input)
  const shade = section(HAS_MAP, cells, prev?.shade)
  const chords = section(HAS_MAP, cells * 3, prev?.chords)
  const picture = section(HAS_PICTURE, cells * 3, prev?.picture)
  let values = prev?.values ?? new Float32Array(paramCount)
  if (flags & HAS_VALUES) {
    values = new Float32Array(paramCount)
    for (let i = 0; i < paramCount; i++, o += 4) values[i] = d.getFloat32(o, true)
  }
  return { tick, w, h, playing, recording, orbitLen, media, scope, voices, played, cores, hits, grid, input, shade, chords, picture, values, pictureChanged: !!(flags & HAS_PICTURE), peak }
}

function toBuffer(m: unknown): ArrayBuffer {
  if (m instanceof ArrayBuffer) return m
  if (ArrayBuffer.isView(m)) return m.buffer.slice(m.byteOffset, m.byteOffset + m.byteLength) as ArrayBuffer
  // Some webviews deliver raw channel payloads as a plain number array.
  return new Uint8Array(m as number[]).buffer
}

export const api = {
  params: () => invoke<ParamDef[]>('params'),
  subscribe(paramCount: number, onFrame: (f: Frame) => void) {
    const channel = new Channel<unknown>()
    let prev: Frame | undefined
    channel.onmessage = (m) => { prev = parse(toBuffer(m), paramCount, prev); onFrame(prev) }
    return invoke('subscribe', { channel })
  },
  midiProblems: () => invoke<string[]>('midi_problems'),
  fieldSlice: (span: number, k: number, eps: number, n: number) => invoke<number[]>('field_slice', { span, k, eps, n }),
  openSource: (path: string) => invoke('open_source', { path }),
  openCamera: () => invoke('open_camera'),
  stopSource: () => invoke('stop_source'),
  setParam: (id: number, value: number) => invoke('set_param', { id, value }),
  setCells: (cells: [number, number, number][]) => invoke('set_cells', { cells }),
  clear: () => invoke('clear'),
  play: (on: boolean) => invoke('play', { on }),
  panic: () => invoke('panic'),
  resize: (w: number, h: number) => invoke('resize', { w, h }),
  save: (name: string) => invoke<string>('save', { name }),
  load: (name: string) => invoke<string>('load', { name }),
  patches: () => invoke<string[]>('patches'),
  record: (on: boolean) => invoke<string>('record', { on }),
}
