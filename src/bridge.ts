import { type Api } from './frame'
import { tauriApi } from './tauri-api'
import { webApi } from './web/api'

export * from './frame'

/** The desktop app talks to Rust through Tauri; the web build runs the engine in workers. */
export const api: Api = import.meta.env.MODE === 'web' ? webApi : tauriApi
