/** Window to clock. */
export type ToClock =
  | { t: 'maps'; port: MessagePort }
  | { t: 'param'; id: number; v: number }
  | { t: 'cells'; cells: [number, number, number][] }
  | { t: 'clear' }
  | { t: 'play'; on: boolean }
  | { t: 'panic' }
  | { t: 'resize'; w: number; h: number }
  | { t: 'midi'; status: number; d1: number; d2: number }
  | { t: 'source'; on: boolean }
  | { t: 'picture'; rgba: ArrayBuffer; w: number; h: number }
  | { t: 'patch'; commands: ArrayBuffer }
  | { t: 'save'; id: number }

/** Clock to window. */
export type FromClock =
  | { t: 'frame'; buf: ArrayBuffer }
  /** Five numbers a message: due time (ms since the epoch of performance.timeOrigin), port, status, data, data. */
  | { t: 'notes'; events: Float64Array }
  | { t: 'size'; w: number; h: number }
  | { t: 'saved'; id: number; text: string }
  | { t: 'error'; message: string }

/** Clock to map builder, and back. */
export interface MapRequest { id: number; w: number; h: number; span: number; k: number; eps: number }
export interface MapReply { id: number; buf: ArrayBuffer }
