import '@fontsource/jetbrains-mono/500.css'
import './style.css'
import { api, type Frame, type Opened, type ParamDef } from './bridge'
import { LuxView } from './lux'
import { NoxView } from './nox'
import { Panel, Picture, Strip, VoiceList } from './vox'
import { midi, motion } from './web/api'
import { type WebUi, webLayout } from './web/layout'

const $ = <T extends HTMLElement>(s: string) => document.querySelector(s) as T
const GLYPHS = /^[.#?:@1-9a-zA-Z]$/
const DIGITS = /^[.0-8]$/

async function main() {
  await document.fonts.load("500 12px 'JetBrains Mono'")
  const defs: ParamDef[] = await api.params()
  const index = Object.fromEntries(defs.map((d, i) => [d.name, i]))

  let hintText = ''
  const nox = new NoxView($<HTMLCanvasElement>('#grid'), $<HTMLCanvasElement>('#marks'), $('#host'))
  const lux = new LuxView($<HTMLCanvasElement>('#scope'))
  const knobs = new Panel($('#knobs'), defs, (s) => { hintText = s })
  const strip = new Strip($<HTMLCanvasElement>('#strip'), index, knobs)
  const voices = new VoiceList($<HTMLCanvasElement>('#voices'))
  const picture = new Picture($<HTMLCanvasElement>('#picture'))
  const web = import.meta.env.MODE === 'web'
  const ui: WebUi | undefined = web ? webLayout(knobs, midi, defs, (s) => { hintText = s }, () => nox.repaint()) : undefined

  let frame: Frame | undefined
  let pending: Int16Array[] = []
  let pictureDirty = false
  let hover: [number, number] | undefined
  let hadMedia = false
  let message = web
    ? 'type 0-8 to draw, or drop a picture. space plays. colours, range and midi are in the bar above.'
    : 'type 0-8 to draw, or drop a picture. esc gives the arrows to the knobs. tab for commands.'

  await api.subscribe(defs.length, (f) => {
    frame = f
    pending.push(f.scope)
    if (pending.length > 2) pending.shift()
    pictureDirty ||= f.pictureChanged
  })

  api.midiProblems().then((p) => { if (p.length) say(`midi: ${p.join('; ')}`) }, () => {})
  const val = (name: string) => frame!.values[index[name]]
  const automaton = () => val('auto') > 0.5
  const say = (s: string) => { message = s }
  const fail = (e: unknown) => say(String(e))

  const status = $('#status')
  const rec = $('#rec')
  const chord = $('#chord')
  // Writing to the DOM forces layout, even when the text is the same.
  const text = (el: HTMLElement, s: string) => { if (el.textContent !== s) el.textContent = s }
  const chordAt = (f: Frame, x: number, y: number) => {
    const i = (y * f.w + x) * 3
    return `${f.chords[i]}:${f.chords[i + 1]}:${f.chords[i + 2]}`
  }

  const FRAME_MS = 1000 / 30 - 2
  let last = 0
  let count = 0
  let ratio = ''

  function loop(now: number) {
    requestAnimationFrame(loop)
    if (!frame || now - last < FRAME_MS) return
    last = now
    count++
    const f = frame
    nox.draw(f, val('m'), val('n'), val('thr'), val('read') < 0.5, automaton(), now)
    if (pending.length) {
      for (const s of pending) lux.scope(s)
      pending = []
    }
    if (count % 2 === 0) ratio = lux.caustic(f.voices, now)
    lux.flush()
    if (pictureDirty) { pictureDirty = false; picture.draw(f) }
    if (hadMedia && !f.media) picture.clear(f)
    hadMedia = f.media
    if (count % 3 === 0) {
      knobs.sync(f)
      ui?.sync(f, hover, now)
      strip.draw(f, index)
      voices.draw(f)
      nox.drawHits(f)
      text(chord, ratio)
      rec.classList.toggle('on', f.recording)
      const at = hover && hover[0] < f.w && hover[1] < f.h ? `${chordAt(f, hover[0], hover[1])}  ` : ''
      text(status, hintText || `${f.w}x${f.h}  ${at}${f.playing ? '' : 'paused  '}${Math.round(val('bpm'))}bpm  ${f.media || !automaton() ? '' : `x->${val('m')}x mod ${val('n')}: ${nox.orbitText(val('m'), val('n'))}  `}${message}`)
    }
  }
  requestAnimationFrame(loop)

  const reading = (o: Opened) => { say(`reading ${o.name}`); o.reading.catch(fail) }
  const openFile = (path: string) => reading({ name: path.split('/').pop() ?? path, reading: api.openSource(path) })
  const pick = async () => { const o = await api.chooseSource(); if (o) reading(o) }
  const camera = () => api.openCamera().then(() => say('reading camera'), fail)
  const stop = () => { api.stopSource(); say('back to the grid') }
  $('#open').addEventListener('click', pick)
  $('#cam').addEventListener('click', camera)
  $('#stop').addEventListener('click', stop)
  api.onDropSource(reading)

  // Writing to the grid (whenever no source is open).
  const each = (fn: (x: number, y: number) => [number, number, number] | null) => {
    const cells: [number, number, number][] = []
    for (let y = nox.y; y <= nox.y + nox.sh; y++) for (let x = nox.x; x <= nox.x + nox.sw; x++) {
      const c = fn(x, y)
      if (c) cells.push(c)
    }
    if (cells.length) api.setCells(cells)
  }
  const write = (g: string) => each((x, y) => [x, y, g.charCodeAt(0)])
  let clip: { w: number; h: number; cells: number[] } | undefined
  const copy = () => {
    if (!frame) return
    const f = frame
    clip = { w: nox.sw + 1, h: nox.sh + 1, cells: [] }
    for (let y = nox.y; y <= nox.y + nox.sh; y++) for (let x = nox.x; x <= nox.x + nox.sw; x++) clip.cells.push(f.grid[y * f.w + x])
  }
  const paste = () => {
    if (!clip) return
    const cells: [number, number, number][] = []
    clip.cells.forEach((g, i) => cells.push([nox.x + (i % clip!.w), nox.y + Math.floor(i / clip!.w), g]))
    api.setCells(cells)
  }

  // Commander.
  const box = $('#commander')
  const input = $<HTMLInputElement>('#commander input')
  const setRec = (on: boolean) => api.record(on).then((p) => say(on ? `recording ${p}` : `saved ${p}`), fail)
  const openPrompt = (s = '') => { box.classList.add('open'); input.value = s; input.focus() }
  const close = () => { box.classList.remove('open'); input.blur() }

  function run(line: string) {
    for (const part of line.split(';').map((s) => s.trim()).filter(Boolean)) {
      const colon = part.search(/[:\s]/)
      const k = colon < 0 ? part : part.slice(0, colon)
      const v = colon < 0 ? '' : part.slice(colon + 1).trim()
      if (k in index && v !== '') api.setParam(index[k], parseFloat(v))
      else if (k === 'src') openFile(v)
      else if (k === 'cam') camera()
      else if (k === 'stop') stop()
      else if (k === 'load') api.load(v).then(say, fail)
      else if (k === 'save') api.save(v).then((p) => say(`saved ${p}`), fail)
      else if (k === 'patches') api.patches().then((l) => say(l.join(' ')), fail)
      else if (k === 'clear') api.clear()
      else if (k === 'rec') setRec(!frame?.recording)
      else if (k === 'panic') api.panic()
      else if (k === 'midi') say(web ? 'choose ports on the right: nox out and lux out go to Ableton through an IAC bus, lux in plays lux from it' : 'ports: lux-minima nox out, lux in, lux out, vox in. >lux and >vox are the cables inside')
      else if (k === 'size') { const [w, h] = v.split('x').map(Number); api.resize(w, h) }
      else if (ui?.open(k === 'colors' ? 'colours' : k)) continue
      else say(`unknown: ${part}`)
    }
  }
  input.addEventListener('keydown', (e) => {
    e.stopPropagation()
    if (e.key === 'Enter') { run(input.value); close() }
    else if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); close() }
  })

  // With no source, arrows and digits belong to the grid cursor, and esc hands
  // them to the knobs. With a source, they always belong to the knobs.
  window.addEventListener('keydown', (e) => {
    if (!frame) return
    // Menus and colour pickers in the windows keep their own keys.
    if (e.target instanceof HTMLSelectElement || e.target instanceof HTMLInputElement) return
    const f = frame
    const ctrl = e.ctrlKey || e.metaKey
    const dirs: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }
    if (e.key in dirs) {
      e.preventDefault()
      const [dx, dy] = dirs[e.key]
      if (f.media || !nox.cursor) {
        if (dx) knobs.move(dx)
        else knobs.step(-dy, e.shiftKey)
        return
      }
      const leap = e.altKey ? 4 : 1
      if (e.shiftKey) {
        nox.sw = Math.max(0, Math.min(f.w - 1 - nox.x, nox.sw + dx * leap))
        nox.sh = Math.max(0, Math.min(f.h - 1 - nox.y, nox.sh + dy * leap))
      } else {
        nox.x = Math.max(0, Math.min(f.w - 1, nox.x + dx * leap))
        nox.y = Math.max(0, Math.min(f.h - 1, nox.y + dy * leap))
        nox.sw = nox.sh = 0
      }
      return
    }
    if (ctrl) {
      const k = e.key.toLowerCase()
      const actions: Record<string, () => void> = {
        k: () => openPrompt(), r: () => setRec(!f.recording), s: () => openPrompt('save:'), o: pick,
        c: copy, x: () => { copy(); write('.') }, v: paste, p: () => api.panic(), n: () => api.clear(),
      }
      if (actions[k]) { e.preventDefault(); actions[k]() }
      return
    }
    if (e.key === 'Tab') { e.preventDefault(); openPrompt() }
    else if (e.key === ' ' && e.shiftKey && web) { e.preventDefault(); motion.toggle() }
    else if (e.key === ' ') { e.preventDefault(); api.play(!f.playing) }
    else if (e.key === 'Escape') { if (ui?.closeTop()) return; if (!f.media) { nox.cursor = !nox.cursor; nox.sw = nox.sh = 0; say(nox.cursor ? 'arrows move the cursor' : 'arrows turn knobs') } }
    else if (e.key === '>') api.setParam(index.bpm, val('bpm') + 1)
    else if (e.key === '<') api.setParam(index.bpm, val('bpm') - 1)
    else if ((f.media || !nox.cursor) && /^[0-8]$/.test(e.key)) knobs.setChannel(Number(e.key))
    else if ((f.media || !nox.cursor) && e.key === 'm') strip.toggle(knobs.channel)
    else if (f.media || !nox.cursor) return
    else if (e.key === 'Backspace' || e.key === 'Delete' || (automaton() && e.key === '0')) write('.')
    else if ((automaton() ? GLYPHS : DIGITS).test(e.key)) write(e.key)
  })

  const grid = $('#grid')
  grid.addEventListener('pointermove', (e) => { hover = nox.cellAt(e.clientX, e.clientY) })
  grid.addEventListener('pointerleave', () => { hover = undefined })
  grid.addEventListener('pointerdown', (e) => {
    if (!frame || frame.media) return
    const f = frame
    nox.cursor = true
    const clamp = ([x, y]: [number, number]): [number, number] => [Math.max(0, Math.min(f.w - 1, x)), Math.max(0, Math.min(f.h - 1, y))]
    const start = clamp(nox.cellAt(e.clientX, e.clientY))
    const move = (m: PointerEvent) => {
      const at = clamp(nox.cellAt(m.clientX, m.clientY))
      nox.x = Math.min(start[0], at[0]); nox.y = Math.min(start[1], at[1])
      nox.sw = Math.abs(start[0] - at[0]); nox.sh = Math.abs(start[1] - at[1])
    }
    move(e)
    const up = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up) }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', up)
  })
  rec.addEventListener('click', () => setRec(!frame?.recording))
}

main()
