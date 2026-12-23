import { describe, expect, it } from 'vitest'
import { compareDrafts, compareLines } from '../src/app/draftComparison'
import { createWorkspaceDocument } from '../src/app/workspaceDocument'
import {
  keepDraftCopy,
  listDraftCopies,
  removeDraftCopy,
  WORKSPACE_DRAFT_COPIES_KEY,
  WORKSPACE_DRAFT_COPIES_MAX,
} from '../src/app/workspaceDraftCopies'

function storageOf(limit = Infinity) {
  const values = new Map<string, string>()
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem(key: string, value: string) {
      if (value.length > limit) throw new Error('quota')
      values.set(key, value)
    },
  }
}
const draft = (source: string, projectFiles: { path: string; source: string }[] = []) =>
  createWorkspaceDocument(source, { fileName: 'main.scad', projectFiles })
const sources = (storage: ReturnType<typeof storageOf>) => listDraftCopies(storage).map(copy => copy.document.source)

describe('drafts put aside', () => {
  it('keeps the last ones, newest first, and deletes one', () => {
    const storage = storageOf()
    for (let i = 0; i < 8; i++) expect(keepDraftCopy(storage, draft(`cube(${i});`), 100 + i)).toBe(true)
    expect(sources(storage)).toEqual(['cube(7);', 'cube(6);', 'cube(5);', 'cube(4);', 'cube(3);'])
    expect(listDraftCopies(storage)).toHaveLength(WORKSPACE_DRAFT_COPIES_MAX)
    removeDraftCopy(storage, listDraftCopies(storage)[1]!.id)
    expect(sources(storage)).toEqual(['cube(7);', 'cube(5);', 'cube(4);', 'cube(3);'])
  })

  it('gives up old copies when the storage is full and never keeps a broken one', () => {
    const storage = storageOf(1000)
    for (const name of ['a', 'b', 'c']) expect(keepDraftCopy(storage, draft(`// ${name.repeat(300)}`))).toBe(true)
    expect(sources(storage)[0]).toContain('ccc')
    expect(sources(storage).length).toBeLessThan(3)
    expect(keepDraftCopy(storage, draft(`// ${'d'.repeat(2000)}`))).toBe(false)
    expect(sources(storage)[0]).toContain('ccc')
    storage.setItem(WORKSPACE_DRAFT_COPIES_KEY, '[{"id":"x","keptAt":1,"document":{}},null]')
    expect(listDraftCopies(storage)).toEqual([])
    storage.setItem(WORKSPACE_DRAFT_COPIES_KEY, '{broken')
    expect(listDraftCopies(storage)).toEqual([])
  })
})

describe('comparison of drafts', () => {
  const text = (lines: ReturnType<typeof compareLines>) =>
    lines.map(line => ({ same: ' ', removed: '-', added: '+' })[line.kind] + line.text)

  it('finds the changed lines and rebuilds both versions', () => {
    expect(text(compareLines('a\nb\nc\nd', 'a\nx\nc\nd\ne'))).toEqual([' a', '-b', '+x', ' c', ' d', '+e'])
    for (const [before, after] of [
      ['a\na\nb', 'a\nb\na'],
      ['', 'x'],
      ['1\n2\n3\n4\n5', '5\n4\n3\n2\n1'],
      [
        Array.from({ length: 2100 }, (_, i) => `a${i}`).join('\n'),
        Array.from({ length: 2100 }, (_, i) => `b${i}`).join('\n'),
      ],
    ] as const) {
      const lines = compareLines(before, after)
      const without = (kind: string) => lines.filter(line => line.kind !== kind).map(line => line.text)
      expect(without('added').join('\n')).toBe(before)
      expect(without('removed').join('\n')).toBe(after)
    }
  })

  it('compares every file and skips the equal lines between changes', () => {
    const long = Array.from({ length: 20 }, (_, i) => `line ${i}`)
    const changed = long.map((line, i) => (i === 1 ? 'first' : i === 18 ? 'last' : line))
    const changes = compareDrafts(
      draft(long.join('\n'), [
        { path: 'gone.scad', source: 'a' },
        { path: 'same.scad', source: 's' },
      ]),
      draft(changed.join('\n'), [
        { path: 'same.scad', source: 's' },
        { path: 'new.scad', source: 'b' },
      ]),
    )
    expect(changes.map(change => [change.path, change.status])).toEqual([
      ['main.scad', 'changed'],
      ['gone.scad', 'removed'],
      ['new.scad', 'added'],
    ])
    expect(changes[0]!.lines.filter(line => line === null)).toHaveLength(1)
    expect(changes[0]!.lines.length).toBeLessThan(14)
  })
})
