import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  GAP_MS,
  LiveAnnouncer,
  MAX_MESSAGE_CHARS,
  NUMBERS_MS,
  QUIET_MS,
  REPEAT_MS,
  WORDS_MS,
} from '../src/app/liveAnnouncer'
import { regionText } from '../src/app/liveRegions'

/** What a screen reader would hear, with the second at which it was said. */
function setup() {
  const heard: { at: number; text: string }[] = []
  const hidden = new Set<object>()
  const start = Date.now()
  const announcer = new LiveAnnouncer<object>({
    speak: text => heard.push({ at: Date.now() - start, text }),
    isShown: region => !hidden.has(region),
    more: count => `And ${count} more`,
  })
  return { announcer, heard, hidden, texts: () => heard.map(({ text }) => text) }
}

describe('one voice for all status regions', () => {
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => void vi.useRealTimers())

  it('reads the state in which a region settles, not the steps to it', () => {
    const { announcer, heard } = setup()
    const build = {}
    for (const text of ['Building…', 'Ready: 3 bodies', 'Building…', 'Failed: unknown name', 'Building…']) {
      announcer.report(build, text)
      vi.advanceTimersByTime(200)
    }
    announcer.report(build, 'Ready: 4 bodies')
    expect(heard).toEqual([])
    vi.advanceTimersByTime(QUIET_MS)
    expect(heard).toEqual([{ at: 1000 + QUIET_MS, text: 'Ready: 4 bodies.' }])
    // A short rebuild with the same result has nothing new to tell.
    announcer.report(build, 'Building…')
    vi.advanceTimersByTime(200)
    announcer.report(build, 'Ready: 4 bodies')
    vi.advanceTimersByTime(60_000)
    expect(heard).toHaveLength(1)
  })

  it('names long work once it lasts, and then its result', () => {
    const { announcer, texts } = setup()
    const build = {}
    announcer.report(build, 'Building…')
    vi.advanceTimersByTime(4000)
    announcer.report(build, 'Ready')
    vi.advanceTimersByTime(4000)
    expect(texts()).toEqual(['Building…', 'Ready.'])
  })

  it('reads a running counter when it stops, or a few times a minute', () => {
    const { announcer, heard } = setup()
    const progress = {}
    for (let done = 0; done <= 300; done++) {
      announcer.report(progress, `Checking ${done} / 300`)
      vi.advanceTimersByTime(100)
    }
    vi.advanceTimersByTime(QUIET_MS)
    // 30 seconds of ten changes a second: the first words, one reminder and the end.
    expect(heard.map(({ at }) => at)).toEqual([WORDS_MS, WORDS_MS + NUMBERS_MS, 30_000 + QUIET_MS])
    expect(heard.at(-1)!.text).toBe('Checking 300 / 300.')
  })

  it('merges a burst, names what did not fit and leaves a pause before the next text', () => {
    const { announcer, heard } = setup()
    for (const text of ['Copied', 'Scene is saved', 'Two warnings', 'Snaps are ready', 'Edges are ready'])
      announcer.report({}, text)
    vi.advanceTimersByTime(QUIET_MS)
    announcer.report({}, 'Faces are ready')
    vi.advanceTimersByTime(10_000)
    expect(heard).toEqual([
      { at: QUIET_MS, text: 'Copied. Scene is saved. Two warnings. And 2 more.' },
      { at: QUIET_MS + GAP_MS, text: 'Faces are ready.' },
    ])
  })

  it('leaves out what has gone, what was cleared and what was just said', () => {
    const { announcer, hidden, texts } = setup()
    const gone = {}
    const cleared = {}
    announcer.report(gone, 'Preparing edges…')
    announcer.report(cleared, 'Preparing faces…')
    hidden.add(gone)
    announcer.report(cleared, ' ')
    vi.advanceTimersByTime(QUIET_MS)
    expect(texts()).toEqual([])
    // Two elements with one text, as a notice shown again: once within the window, again after it.
    announcer.report({}, 'Link copied')
    vi.advanceTimersByTime(QUIET_MS)
    announcer.report({}, 'Link copied')
    vi.advanceTimersByTime(QUIET_MS + GAP_MS)
    expect(texts()).toEqual(['Link copied.'])
    vi.advanceTimersByTime(REPEAT_MS)
    announcer.report({}, 'Link copied')
    vi.advanceTimersByTime(QUIET_MS)
    expect(texts()).toEqual(['Link copied.', 'Link copied.'])
  })

  it('cuts a long message between words', () => {
    const { announcer, texts } = setup()
    announcer.report({}, `Failed:\n  ${'outline crosses itself '.repeat(40)}`)
    vi.advanceTimersByTime(QUIET_MS)
    const [text] = texts()
    expect(text!.length).toBeLessThanOrEqual(MAX_MESSAGE_CHARS)
    expect(text).toMatch(/^Failed: outline crosses itself .*(outline|crosses|itself)…$/)
  })

  it('stops with the page', () => {
    const { announcer, texts } = setup()
    announcer.report({}, 'Saved')
    announcer.stop()
    vi.advanceTimersByTime(60_000)
    expect(texts()).toEqual([])
  })
})

describe('words of a status region', () => {
  const text = (value: string) => ({ nodeType: 3, nodeValue: value, childNodes: [] })
  const element = (kind: string, ...childNodes: unknown[]) => ({
    nodeType: 1,
    childNodes,
    matches: (selector: string) => selector.split(',').includes(kind),
  })

  it('leaves out buttons, pictures and the regions inside', () => {
    const region = element(
      '[role="status"]',
      element('progress'),
      text('Checking 3 / 7 '),
      element('button', text('Cancel')),
      element('b', text('edges')),
      element('[role="status"]', text('Saved')),
    )
    expect(
      regionText(region as unknown as Node)
        .replace(/\s+/g, ' ')
        .trim(),
    ).toBe('Checking 3 / 7 edges')
  })
})
