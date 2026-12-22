import { describe, expect, it } from 'vitest'
import type { DirectDocument } from '../src/app/directModeling'
import { applySolidSceneEdit, isSolidSceneEdit, type SolidSceneEditOptions } from '../src/kernel/solidSceneEdit'
import { prepareDocumentCommit } from '../src/features/directModeler/prepareDocumentCommit'
import { presentKernelError } from '../src/i18n/kernelErrors'

const seed: DirectDocument = {
  version: 1,
  sketches: [],
  bodies: [{ id: 'seed', name: 'Seed', mesh: { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2] } }],
}
const edit = (document: DirectDocument, id: string, livePattern: SolidSceneEditOptions['livePattern']) =>
  applySolidSceneEdit(document, {
    operation: 'live-pattern',
    id,
    ids: [id],
    createdId: '',
    x: 0,
    y: 0,
    z: 0,
    axis: 'z',
    angle: 0,
    scale: 1,
    livePattern,
  })
const offsets = (document: DirectDocument) =>
  document.bodies.filter(b => b.instance?.pattern).map(b => b.instance!.matrix.slice(0, 3).map(row => row[3]))

describe('C3 live array', () => {
  it('is a scene edit that stores grid parameters on the source and expands linked members', () => {
    expect(isSolidSceneEdit('live-pattern')).toBe(true)
    const grid = edit(seed, 'seed', { kind: 'grid', rows: 2, columns: 3, spacing: [15, 25] })
    expect(grid.bodies.find(b => b.id === 'seed')!.livePattern).toEqual({
      kind: 'grid',
      rows: 2,
      columns: 3,
      spacing: [15, 25],
    })
    expect(offsets(grid)).toEqual([
      [15, 0, 0],
      [30, 0, 0],
      [0, 25, 0],
      [15, 25, 0],
      [30, 25, 0],
    ])
    expect(seed.bodies).toHaveLength(1)
  })

  it('edits the parameters later and removes the array with null', () => {
    const grid = edit(seed, 'seed', { kind: 'grid', rows: 2, columns: 3, spacing: [15, 25] })
    const radial = edit(grid, 'seed', { kind: 'radial', count: 4, axis: 'z', center: [10, 0, 0] })
    expect(radial.bodies.filter(b => b.instance?.pattern)).toHaveLength(3)
    expect(radial.bodies.find(b => b.id === 'seed')!.livePattern?.kind).toBe('radial')
    const removed = edit(radial, 'seed', null)
    expect(removed.bodies).toHaveLength(1)
    expect(removed.bodies[0]!.livePattern).toBeUndefined()
  })

  it('refuses an invalid count with the patternCount field and the source as target', () => {
    let caught: unknown
    try {
      edit(seed, 'seed', { kind: 'grid', rows: 1, columns: 1, spacing: [1, 1] })
    } catch (e) {
      caught = e
    }
    expect(caught).toMatchObject({ code: 'DIRECT_PATTERN_GRID', field: 'patternCount' })
    const presented = presentKernelError(caught, 'ru')
    expect(presented.field).toBe('patternCount')
    expect(presented.targetIds).toEqual(['seed'])
    expect(() => edit(seed, 'seed', { kind: 'radial', count: 999, axis: 'z', center: [0, 0, 0] })).toThrow(
      expect.objectContaining({ code: 'DIRECT_PATTERN_RADIAL' }),
    )
  })
})

describe('a single copy of a live array', () => {
  const grid = () => edit(seed, 'seed', { kind: 'grid', rows: 1, columns: 4, spacing: [10, 10] })
  const scene = (document: DirectDocument, operation: SolidSceneEditOptions['operation'], ids: string[], x = 0) =>
    applySolidSceneEdit(document, {
      operation,
      id: ids[0]!,
      ids,
      createdId: '',
      x,
      y: 0,
      z: 0,
      axis: 'z',
      angle: 0,
      scale: 1,
    })
  const left = (document: DirectDocument) =>
    Object.fromEntries(document.bodies.map(b => [b.id, Math.min(...[0, 3, 6].map(i => b.mesh.positions[i]!))]))

  it('becomes independent while the array turns into ordinary linked copies', () => {
    const before = grid(),
      after = scene(before, 'instance-detach', ['seed:pattern:2'])
    expect(left(after)).toEqual(left(before))
    expect(after.bodies.map(b => b.instance?.sourceId)).toEqual([undefined, 'seed', undefined, 'seed'])
    expect(after.bodies.some(b => b.livePattern || b.instance?.pattern)).toBe(false)
    // The rest still follows its source; the released copy does not.
    const moved = scene(after, 'transform', ['seed:pattern:2'], -100)
    expect(left(moved)).toEqual({ ...left(before), 'seed:pattern:2': -80 })
  })

  it('is not moved silently: the array would build it again', () => {
    const move = () => scene(grid(), 'transform', ['seed:pattern:2'], 5)
    expect(move).toThrow(expect.objectContaining({ code: 'DIRECT_PATTERN_MEMBER', targetIds: ['seed:pattern:2'] }))
    expect(() => scene(grid(), 'instance-transform', ['seed:pattern:2'], 5)).toThrow(
      expect.objectContaining({ code: 'DIRECT_PATTERN_MEMBER' }),
    )
    const shown = presentKernelError({ code: 'DIRECT_PATTERN_MEMBER', message: 'raw' }, 'ru').message
    expect(shown).toContain('Сделать независимым')
  })

  it('lets the source take a new array after its former copies were released', () => {
    const again = edit(scene(grid(), 'instance-detach', ['seed:pattern:1']), 'seed', {
      kind: 'grid',
      rows: 1,
      columns: 3,
      spacing: [50, 50],
    })
    expect(new Set(again.bodies.map(b => b.id)).size).toBe(6)
    expect(again.bodies.filter(b => b.instance?.pattern)).toHaveLength(2)
  })

  it('is not deleted silently either', () => {
    const before = grid()
    const without = (id: string, livePattern = before.bodies[0]!.livePattern) => ({
      ...before,
      bodies: before.bodies
        .filter(b => b.id !== id)
        .map(b => (b.id === 'seed' ? { ...b, ...(livePattern ? { livePattern } : {}) } : b)),
    })
    const commit = (next: DirectDocument) => prepareDocumentCommit(next, before, [], [], '', 'edit', (_ru, en) => en)
    expect(() => commit(without('seed:pattern:3'))).toThrow('belongs to a live array')
    expect(() =>
      commit(without('seed:pattern:3', { kind: 'grid', rows: 1, columns: 3, spacing: [10, 10] })),
    ).not.toThrow()
  })
})
