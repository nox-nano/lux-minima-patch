import { Channel, invoke } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open as chooseFile } from '@tauri-apps/plugin-dialog'
import { type Api, type Frame, type ParamDef, parse } from './frame'

function toBuffer(m: unknown): ArrayBuffer {
  if (m instanceof ArrayBuffer) return m
  if (ArrayBuffer.isView(m)) return m.buffer.slice(m.byteOffset, m.byteOffset + m.byteLength) as ArrayBuffer
  // Some webviews deliver raw channel payloads as a plain number array.
  return new Uint8Array(m as number[]).buffer
}

const opened = (path: string) => ({ name: path.split('/').pop() ?? path, reading: invoke('open_source', { path }) })

export const tauriApi: Api = {
  kind: 'desktop',
  params: () => invoke<ParamDef[]>('params'),
  subscribe(paramCount: number, onFrame: (f: Frame) => void) {
    const channel = new Channel<unknown>()
    let prev: Frame | undefined
    channel.onmessage = (m) => { prev = parse(toBuffer(m), paramCount, prev); onFrame(prev) }
    return invoke('subscribe', { channel })
  },
  midiProblems: () => invoke<string[]>('midi_problems'),
  fieldSlice: (span: number, k: number, eps: number, n: number) => invoke<number[]>('field_slice', { span, k, eps, n }),
  async chooseSource() {
    const path = await chooseFile({ multiple: false, filters: [{ name: 'Image or video', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp', 'gif', 'tif', 'tiff', 'mp4', 'mkv', 'webm', 'mov', 'avi'] }] })
    return typeof path === 'string' ? opened(path) : undefined
  },
  onDropSource(handler) {
    getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === 'drop' && e.payload.paths[0]) handler(opened(e.payload.paths[0]))
    })
  },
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
