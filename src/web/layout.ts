// The browser build plays nox and lux into other software over MIDI, so the
// window loses vox: its knobs, its mixer strip, its voices and recording. The
// vox panel's place goes to choosing MIDI ports.
import type { ParamDef } from '../frame'
import type { Panel } from '../vox'
import { type Midi, ROLES } from './midi'

/** lux knobs that only shape vox's sound. */
const VOX_ONLY = ['dry', 'wid', '>vox']

export function webLayout(knobs: Panel, midi: Midi) {
  document.body.classList.add('web')
  knobs.hide((d: ParamDef) => d.group === 'out' || /^c\d$/.test(d.group) || VOX_ONLY.includes(d.name))

  const figure = document.createElement('figure')
  figure.id = 'midi'
  const caption = document.createElement('figcaption')
  caption.textContent = 'midi'
  figure.append(caption)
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
  document.querySelector('#vox-figure')!.after(figure)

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
    note.textContent = midi.problems[0] ?? (midi.ports(false).length ? '' : 'no ports: enable the IAC Driver in Audio MIDI Setup')
  }
  midi.onChange(fill)
  fill()
  return fill
}
