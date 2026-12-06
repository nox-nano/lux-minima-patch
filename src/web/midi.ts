// Web MIDI. A browser can't open virtual ports the way the desktop app does,
// so each role is pointed at a port that already exists: an IAC bus to reach
// Ableton on the same Mac, or a device.

export type Role = 'nox' | 'lux' | 'luxIn'
export const ROLES: { role: Role; label: string; input: boolean }[] = [
  { role: 'nox', label: 'nox out', input: false },
  { role: 'lux', label: 'lux out', input: false },
  { role: 'luxIn', label: 'lux in', input: true },
]
const KEY = 'lux-minima/midi/'

/** Program change and channel pressure are two bytes long; Web MIDI refuses a stray third. */
function wire(status: number, d1: number, d2: number): number[] {
  const kind = status & 0xf0
  return kind === 0xc0 || kind === 0xd0 ? [status, d1] : [status, d1, d2]
}

export class Midi {
  problems: string[] = []
  private access?: MIDIAccess
  private chosen: Partial<Record<Role, string>> = {}
  private listeners: (() => void)[] = []

  constructor(private toLux: (status: number, d1: number, d2: number) => void) {}

  async start() {
    await this.open()
    this.listeners.forEach((f) => f())
  }

  private async open() {
    if (!('requestMIDIAccess' in navigator)) {
      this.problems.push('this browser has no Web MIDI: use Chrome, Brave or Edge')
      return
    }
    try {
      this.access = await navigator.requestMIDIAccess({ sysex: false })
    } catch (e) {
      this.problems.push(`MIDI was not allowed (${e instanceof Error ? e.message : e})`)
      return
    }
    for (const { role } of ROLES) {
      const saved = localStorage.getItem(KEY + role)
      if (saved !== null) this.chosen[role] = saved
    }
    // A first visit sends nox out and lux out to the first IAC bus, if there is one.
    const iac = this.ports(false).find((p) => /IAC/i.test(p.name ?? ''))
    if (iac && this.chosen.nox === undefined && this.chosen.lux === undefined) this.chosen.nox = this.chosen.lux = iac.name ?? ''
    this.access.onstatechange = () => { this.listen(); this.listeners.forEach((f) => f()) }
    this.listen()
  }

  /** Called when ports come and go. */
  onChange(f: () => void) { this.listeners.push(f) }

  ports(input: boolean): MIDIPort[] {
    if (!this.access) return []
    return [...(input ? this.access.inputs : this.access.outputs).values()]
  }

  choice(role: Role) { return this.chosen[role] ?? '' }

  choose(role: Role, name: string) {
    this.chosen[role] = name
    localStorage.setItem(KEY + role, name)
    this.listen()
  }

  private find<T extends MIDIPort>(role: Role, input: boolean): T | undefined {
    const name = this.chosen[role]
    return name ? (this.ports(input).find((p) => p.name === name) as T | undefined) : undefined
  }

  private listen() {
    for (const p of this.ports(true) as MIDIInput[]) p.onmidimessage = null
    const input = this.find<MIDIInput>('luxIn', true)
    if (input) {
      input.onmidimessage = (e) => {
        const b = e.data
        // Channel messages only, as on the desktop.
        if (b && b.length >= 1 && b[0] >= 0x80 && b[0] < 0xf0) this.toLux(b[0], b[1] ?? 0, b[2] ?? 0)
      }
    }
  }

  /** Sends what the clock played, each message at the time it falls due. */
  send(events: Float64Array) {
    const outs = [this.find<MIDIOutput>('nox', false), this.find<MIDIOutput>('lux', false)]
    for (let i = 0; i + 5 <= events.length; i += 5) {
      const out = outs[events[i + 1]]
      if (!out) continue
      const when = Math.max(0, events[i] - performance.timeOrigin)
      try { out.send(wire(events[i + 2], events[i + 3], events[i + 4]), when) } catch { /* a port that just went away */ }
    }
  }
}
