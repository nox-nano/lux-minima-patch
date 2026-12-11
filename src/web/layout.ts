// The browser build plays nox and lux into other software over MIDI, so the
// window loses vox: its knobs, its mixer strip, its voices and recording.
// What's left is laid out simply: a bar of the few things used all the time,
// the grid, and everything else in windows that float over it.
import { api, type Frame, type ParamDef } from '../bridge'
import type { Panel } from '../vox'
import { Colours } from './colours'
import { motion } from './api'
import { type Midi, ROLES } from './midi'
import { Keyboard } from './range'
import { Windows } from './windows'

/** lux knobs that only shape vox's sound. */
const VOX_ONLY = ['dry', 'wid', '>vox']

const KEYS = [
  ['space', 'play, pause'],
  ['shift+space', 'hold or run the video or camera, the grid plays on'],
  ['0-7', 'draw a colour (no source)'],
  ['8', 'draw a drum'],
  ['. backspace', 'erase'],
  ['arrows', 'move the cursor'],
  ['shift+arrows, drag', 'select a block'],
  ['ctrl+c x v', 'copy, cut, paste'],
  ['< >', 'bpm'],
  ['ctrl+o', 'open a picture or video'],
  ['tab, ctrl+k', 'commands, such as colours or save:name'],
  ['ctrl+p', 'all notes off'],
  ['esc', 'close the top window, or give the arrows to the settings'],
]

export interface WebUi {
  sync(f: Frame, hover: [number, number] | undefined, now: number): void
  /** Opens a window by name. False if there is none. */
  open(name: string): boolean
  closeTop(): boolean
}

export function webLayout(knobs: Panel, midi: Midi, defs: ParamDef[], hint: (s: string) => void, repaint: () => void): WebUi {
  document.body.classList.add('web')
  knobs.hide((d: ParamDef) => d.group === 'out' || /^c\d$/.test(d.group) || VOX_ONLY.includes(d.name))
  const index = Object.fromEntries(defs.map((d, i) => [d.name, i]))
  const app = document.querySelector('#app')!
  const windows = new Windows(document.body)
  const control = (name: string) => (knobs.control(name) ?? knobs.extra(name)).el
  const div = (cls: string, ...children: HTMLElement[]) => {
    const d = document.createElement('div')
    d.className = cls
    d.append(...children)
    return d
  }
  const heading = (text: string) => {
    const h = document.createElement('h3')
    h.textContent = text
    return h
  }
  const sliders = (...names: string[]) => div('stack', ...names.map(control))

  // The bar.
  const bar = document.createElement('nav')
  bar.id = 'bar'
  const button = (text: string, help: string, act: () => void) => {
    const a = document.createElement('a')
    a.textContent = text
    a.addEventListener('click', act)
    a.addEventListener('pointerenter', () => hint(help))
    a.addEventListener('pointerleave', () => hint(''))
    return a
  }
  let playing = true
  const play = button('pause', 'play or pause (space)', () => api.play(!playing))
  play.className = 'play'
  const click = (sel: string) => () => document.querySelector<HTMLElement>(sel)?.click()
  const transport = div('group-bar', play, control('bpm'))
  const video = button('pause video', 'hold the video or camera on its picture; the grid keeps playing (shift+space)', () => motion.toggle())
  video.className = 'video'
  const sources = div('group-bar', video, button('open', 'open a picture or video (or drop one on the window)', click('#open')), button('cam', 'read the camera', click('#cam')), button('stop', 'close the source and go back to drawing', click('#stop')))
  const tabs = div('group-bar tabs')
  bar.append(transport, sources, tabs)
  app.prepend(bar)

  const tab = (name: string, title: string, help: string) => {
    const a = button(title, help, () => windows.toggle(name))
    a.dataset.window = name
    tabs.append(a)
  }
  windows.onChange((name, open) => tabs.querySelector(`[data-window="${name}"]`)?.classList.toggle('on', open))

  // Colours.
  const grey = control('grey.s')
  grey.querySelector('.label')!.textContent = 'grey'
  const colours = new Colours(index, grey, hint, repaint)
  windows.make('colours', 'colours', 392).body.append(colours.el)
  tab('colours', 'colours', 'where each colour range begins, what it plays and how it looks')

  // Range.
  const keyboard = new Keyboard(index.base, hint)
  windows.make('range', 'range', 430).body.append(
    keyboard.el,
    div('columns', div('', heading('pitch'), sliders('base', 'scale', 'octs')), div('', heading('velocity'), sliders('vmin', 'vmax')), div('', heading('notes'), sliders('gate', 'poly'))),
  )
  tab('range', 'range', 'the notes and velocities the grid plays')

  // Source.
  const sourceFigure = document.querySelector('aside figure:nth-of-type(2)') as HTMLElement
  windows.make('source', 'source', 260).body.append(sourceFigure, sliders('rows', 'thr', 'read'))
  tab('source', 'source', 'the picture, and how it is read into the grid')

  // Lux.
  const luxFigure = document.querySelector('aside figure:first-of-type') as HTMLElement
  windows.make('lux', 'lux', 260).body.append(luxFigure, knobs.fieldEl, div('row faders', ...['snap', 'span', 'shu', 'shv'].map(control)))
  tab('lux', 'lux', 'the chord plane: how notes become chords')

  // The automaton.
  windows.make('auto', 'automaton', 260).body.append(sliders('auto', 'm', 'n', 't', 'c', 'dice'))
  tab('auto', 'auto', 'the wave automaton that can run the grid')

  // MIDI ports.
  const figure = document.createElement('figure')
  figure.id = 'midi'
  const rows = ROLES.map(({ role, label, input }) => {
    const row = document.createElement('label')
    const name = document.createElement('span')
    name.textContent = label
    const select = document.createElement('select')
    select.addEventListener('change', () => midi.choose(role, select.value))
    row.append(name, select)
    figure.append(row)
    return { role, input, select }
  })
  const note = document.createElement('p')
  figure.append(note)
  windows.make('midi', 'midi', 260).body.append(figure, sliders('>lux'))
  tab('midi', 'midi', 'which ports nox and lux play through')

  // Keys.
  const keys = document.createElement('dl')
  keys.className = 'keys'
  for (const [k, v] of KEYS) {
    const dt = document.createElement('dt')
    dt.textContent = k
    const dd = document.createElement('dd')
    dd.textContent = v
    keys.append(dt, dd)
  }
  windows.make('keys', 'keys', 340).body.append(keys)
  tab('keys', '?', 'keys')

  const fill = () => {
    for (const { role, input, select } of rows) {
      const names = midi.ports(input).map((p) => p.name ?? '')
      const chosen = midi.choice(role)
      const options = ['', ...names]
      if (chosen && !names.includes(chosen)) options.push(chosen)
      select.replaceChildren(...options.map((n) => {
        const o = document.createElement('option')
        o.value = n
        o.textContent = n === '' ? 'none' : names.includes(n) ? n : `${n} (gone)`
        return o
      }))
      select.value = chosen
    }
    const problem = midi.problems[0] ?? (midi.ports(false).length ? '' : 'no ports: enable the IAC Driver in Audio MIDI Setup')
    note.textContent = problem
    tabs.querySelector('[data-window="midi"]')?.classList.toggle('warn', !!problem)
  }
  midi.onChange(fill)
  fill()

  const val = (f: Frame, name: string) => f.values[index[name]]
  return {
    sync(f, hover, now) {
      playing = f.playing
      const word = f.playing ? 'pause' : 'play'
      if (play.textContent !== word) play.textContent = word
      const m = motion.get()
      video.style.display = m === 'none' ? 'none' : ''
      const vword = m === 'held' ? 'play video' : 'pause video'
      if (video.textContent !== vword) video.textContent = vword
      video.classList.toggle('on', m === 'held')
      if (windows.isOpen('colours')) colours.sync(f, hover, val(f, 'grey.s'))
      if (windows.isOpen('range')) keyboard.sync(f, val(f, 'base'), Math.round(val(f, 'scale')), Math.round(val(f, 'octs')), now)
    },
    open: (name) => windows.open(name),
    closeTop: () => colours.closePicker() || windows.closeTop(),
  }
}
