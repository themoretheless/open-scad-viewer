import { computed, createSSRApp, h, nextTick, ref, renderToString, shallowRef } from 'svet'
import { describe, expect, it, vi } from 'vitest'
import type { InspectSelection } from '../src/components/cadPanels.types'
import InspectPanel from '../src/components/InspectPanel.svt'
import { useNativePartModes } from '../src/composables/useNativePartModes'
import type { UseViewportDisplayControlsOptions } from '../src/composables/useViewportDisplayControls'
import { useViewportInspection } from '../src/composables/useViewportInspection'
import type { MeshData } from '../src/core/mesh'
import type { NativeGeometryArtifact } from '../src/core/nativeGeometry'
import type { NativePart } from '../src/core/nativeTopology'
import { topoIdFromText } from '../src/core/topologyLineage'
import type { PickHit, SelectionMode } from '../src/render/rendererContracts'

const reference = { nodeId: 'part', revision: 'r', kind: 'brep' as const }
const edge: NativePart = {
  kind: 'edge',
  index: 3,
  reference: { ...reference, edgeId: topoIdFromText('edge', 'edge') },
  length: 1234.5678,
}
const point = (place: readonly [number, number] | null): NativePart => ({
  kind: 'control-point',
  index: 4,
  reference: { ...reference, controlPointId: topoIdFromText('point', 'control-point') },
  weight: 0.75,
  place,
})

const mesh = (kind?: NativeGeometryArtifact['kind']) =>
  ({
    vertices: new Float32Array([0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
    provenance: [],
    color: [1, 1, 1, 1],
    transform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    ...(kind ? { nativeGeometry: { kind } } : {}),
  }) as unknown as MeshData

describe('the modes for edges and control points', () => {
  it('are there when the scene has such parts, and are left when it loses them', async () => {
    const meshes = shallowRef([mesh()])
    const mode = ref<SelectionMode>('face')
    const change = vi.fn((next: SelectionMode) => (mode.value = next))
    const modes = useNativePartModes(
      computed(() => meshes.value),
      mode,
      change,
    )
    expect(modes.value).toEqual({ edge: false, controlPoint: false })
    meshes.value = [mesh(), mesh('brep')]
    await nextTick()
    expect(modes.value).toEqual({ edge: true, controlPoint: true })
    expect(change).not.toHaveBeenCalled()

    // A surface has a net of control points, but no named edges.
    mode.value = 'edge'
    meshes.value = [mesh('surface')]
    await nextTick()
    expect(modes.value).toEqual({ edge: false, controlPoint: true })
    expect(change).toHaveBeenLastCalledWith('face')

    mode.value = 'control-point'
    meshes.value = [mesh('sdf')]
    await nextTick()
    expect(change).toHaveBeenCalledTimes(2)
    expect(mode.value).toBe('face')
  })
})

describe('what is said about a chosen part', () => {
  /** The inspection of the second of two bodies. */
  function inspect(hit: Partial<PickHit> | null) {
    const meshes = [mesh(), mesh('brep')]
    return useViewportInspection({
      sceneMeshes: computed(() => meshes),
      meshVisibility: computed(() => [true, true]),
      renderedSource: ref(''),
      code: ref(''),
      selectedMesh: computed(() => 1),
      hoveredHit: computed(() => null),
      selectedHit: computed(() => hit && ({ meshIndex: 1, point: [1, 2, 3], ...hit } as PickHit)),
      measurement: computed(() => null),
      lang: ref('en'),
      translate: (key: string) => key,
    } as unknown as UseViewportDisplayControlsOptions)
  }

  it('names the part and leaves the normal to faces', () => {
    const chosen = inspect({ native: edge, normal: [0, 0, 1] })
    expect(chosen.currentInspection.value).toMatchObject({ part: edge, position: [1, 2, 3] })
    expect(chosen.currentInspection.value).not.toHaveProperty('normal')
    expect(chosen.selectedSummary.value).toBe('selected: object 2 / 2 · edge 1,234.568 mm')
    expect(inspect({ normal: [0, 0, 1] }).currentInspection.value).toMatchObject({ normal: [0, 0, 1] })
  })

  it('counts rows and columns from one, and does without them in a cage', () => {
    const several = { cycleCount: 3, cycleIndex: 0 }
    expect(inspect({ native: point([2, 5]), ...several }).selectedSummary.value).toBe(
      'selected: object 2 / 2 · controlPoint 2:5 · depthCandidate 1/3',
    )
    expect(inspect({ native: point(null) }).selectedSummary.value).toBe('selected: object 2 / 2 · controlPoint')
    expect(inspect(null).selectedSummary.value).toBe('selected: object 2 / 2')
  })

  const panel = (part: NativePart, locale: 'ru' | 'en') => {
    const selection: InspectSelection = { meshId: 1, meshName: 'Part', part }
    return renderToString(createSSRApp({ render: () => h(InspectPanel, { selection, locale }) }))
  }
  const row = (html: string, property: string) =>
    html
      .match(new RegExp(`data-inspect-property="${property}"[^>]*>(.*?)</div>`, 's'))?.[1]
      ?.replace(/<[^>]+>/g, ' ')
      .replace(/\s+/g, ' ')
      .trim()

  it.each([
    ['en', 'Edge length 1,234.568', 'Control point row 2, column 5', 'Weight 0.75'],
    ['ru', 'Длина ребра 1 234,568', 'Контрольная точка ряд 2, столбец 5', 'Вес 0,75'],
  ] as const)('shows the rows of the panel in %s', async (locale, length, place, weight) => {
    expect(row(await panel(edge, locale), 'edge')).toBe(length)
    const html = await panel(point([2, 5]), locale)
    expect([row(html, 'control-point'), row(html, 'weight'), row(html, 'edge')]).toEqual([place, weight, undefined])
    const cage = await panel(point(null), locale)
    expect([row(cage, 'control-point'), row(cage, 'weight')]).toEqual([undefined, weight])
  })
})
