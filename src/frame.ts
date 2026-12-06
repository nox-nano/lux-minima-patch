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

/** A source the user picked or dropped, and the read that has started. */
export interface Opened { name: string; reading: Promise<unknown> }

/** What the window needs from the engine: the desktop app or the browser. */
export interface Api {
  kind: 'desktop' | 'web'
  params(): Promise<ParamDef[]>
  subscribe(paramCount: number, onFrame: (f: Frame) => void): Promise<unknown>
  midiProblems(): Promise<string[]>
  fieldSlice(span: number, k: number, eps: number, n: number): Promise<number[]>
  /** Asks for an image or video and starts reading it. Undefined if cancelled. */
  chooseSource(): Promise<Opened | undefined>
  /** Reads whatever is dropped on the window. */
  onDropSource(opened: (o: Opened) => void): void
  openSource(path: string): Promise<unknown>
  openCamera(): Promise<unknown>
  stopSource(): Promise<unknown>
  setParam(id: number, value: number): Promise<unknown>
  setCells(cells: [number, number, number][]): Promise<unknown>
  clear(): Promise<unknown>
  play(on: boolean): Promise<unknown>
  panic(): Promise<unknown>
  resize(w: number, h: number): Promise<unknown>
  save(name: string): Promise<string>
  load(name: string): Promise<string>
  patches(): Promise<string[]>
  record(on: boolean): Promise<string>
}
