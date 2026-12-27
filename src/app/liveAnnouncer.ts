/** What a live region says now. */
interface Message {
  text: string
  /** Only the numbers differ from what was read last: a counter that still runs. */
  running: boolean
  since: number
  changed: number
}

export interface LiveAnnouncerOptions<Region> {
  /** Reads one short text aloud. */
  speak: (text: string) => void
  /** Whether the region still shows its message; what has gone is not read. */
  isShown: (region: Region) => boolean
  /** Names the messages that did not fit, for example "and 4 more". */
  more: (count: number) => string
  now?: () => number
}

/** A message waits until its region has been quiet for this long… */
export const QUIET_MS = 600
/** …but not longer than this while words change, and this while only numbers run. */
export const WORDS_MS = 3000
export const NUMBERS_MS = 15000
/** Time between two texts; messages that come meanwhile are read together. */
export const GAP_MS = 1500
/** The same words are not read again within this time. */
export const REPEAT_MS = 5000
export const MAX_MESSAGE_CHARS = 160
export const MAX_MESSAGES = 3

/**
 * One voice for all status regions of the page.
 *
 * Each region reports here instead of speaking on its own. The screen reader then hears one short text after things
 * settle: the latest message of each region, at most `MAX_MESSAGES` of them, and never what is no longer on the screen.
 */
export class LiveAnnouncer<Region extends object> {
  private readonly pending = new Map<Region, Message>()
  private readonly lastRead = new WeakMap<Region, string>()
  private readonly recent = new Map<string, number>()
  private readonly now: () => number
  private timer: ReturnType<typeof setTimeout> | undefined
  private spokenAt = -Infinity

  constructor(private readonly options: LiveAnnouncerOptions<Region>) {
    this.now = options.now ?? Date.now
  }

  /** The region shows another text; an empty one, or the one just read, leaves nothing to say. */
  report(region: Region, text: string): void {
    const words = shortened(text)
    const last = this.lastRead.get(region)
    if (!words || words === last) this.pending.delete(region)
    else {
      const now = this.now()
      const running = last !== undefined && withoutNumbers(last) === withoutNumbers(words)
      const since = this.pending.get(region)?.since ?? now
      this.pending.set(region, { text: words, running, since, changed: now })
    }
    this.schedule()
  }

  stop(): void {
    clearTimeout(this.timer)
  }

  private schedule(): void {
    this.stop()
    if (!this.pending.size) return
    const first = Math.min(...[...this.pending.values()].map(readyAt))
    this.timer = setTimeout(() => this.read(), Math.max(first, this.spokenAt + GAP_MS) - this.now())
  }

  private read(): void {
    const now = this.now()
    for (const [text, at] of this.recent) if (now - at >= REPEAT_MS) this.recent.delete(text)
    const texts: string[] = []
    for (const [region, message] of this.pending) {
      if (readyAt(message) > now) continue
      this.pending.delete(region)
      if (!this.options.isShown(region)) continue
      this.lastRead.set(region, message.text)
      if (this.recent.has(message.text)) continue
      this.recent.set(message.text, now)
      texts.push(message.text)
    }
    const rest = texts.length - MAX_MESSAGES
    if (rest > 0) texts.splice(MAX_MESSAGES, rest, this.options.more(rest))
    if (texts.length) {
      this.spokenAt = now
      this.options.speak(texts.map(text => (/[.!?…:]$/.test(text) ? text : `${text}.`)).join(' '))
    }
    this.schedule()
  }
}

const readyAt = ({ running, since, changed }: Message) =>
  Math.min(changed + QUIET_MS, since + (running ? NUMBERS_MS : WORDS_MS))

const withoutNumbers = (text: string) => text.replace(/[\d\s.,:/%−-]+/g, '#')

/** One line of bounded length, cut between words. */
function shortened(text: string): string {
  const line = text.replace(/\s+/g, ' ').trim()
  if (line.length <= MAX_MESSAGE_CHARS) return line
  const space = line.lastIndexOf(' ', MAX_MESSAGE_CHARS - 1)
  return `${line.slice(0, space > MAX_MESSAGE_CHARS / 2 ? space : MAX_MESSAGE_CHARS - 1).trimEnd()}…`
}
