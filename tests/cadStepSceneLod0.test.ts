import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { DirectStepLod0Import, DirectStepSceneImport } from '../src/kernel/cadNurbsStep'
import { parseDirectDocument } from '../src/app/directModeling'
import { stringifyMeshJson } from '../src/exchange/meshJson'

const { bridge, tessellate } = vi.hoisted(() => ({
  bridge: vi.fn<(op: string, args: { text: string }) => unknown>(),
  tessellate: vi.fn(() => {
    throw Error('exact tessellation must not be used for mixed LOD-0')
  }),
}))
vi.mock('../src/kernel/geometry/kernel', async importOriginal => ({
  ...(await importOriginal<typeof import('../src/kernel/geometry/kernel')>()),
  callGeometryRust: bridge,
}))
vi.mock('../src/kernel/geometry/brep', async importOriginal => ({
  ...(await importOriginal<typeof import('../src/kernel/geometry/brep')>()),
  displayImportedBrep: tessellate,
}))

import { importDirectStepLod0, importDirectStepScene } from '../src/kernel/cadNurbsStep'
import { importStepForWorkbench, inspectStepRoute } from '../src/kernel/cadStepRouting'
import { stepLod0Cache } from '../src/exchange/stepLod0Cache'

const model = {
  bodies: [{ outerShell: 0, innerShells: [] }],
  vertices: [{ point: [0, 0, 0] }, { point: [2, 0, 0] }, { point: [0, 3, 0] }],
  edges: [],
  loops: [],
  faces: [],
  shells: [],
  topologyIds: { bodies: ['body-1'] },
}
const document = {
  source: 'original',
  graphIdentity: 'graph',
  definitionIdentities: ['definition'],
  occurrenceIdentities: ['occurrence'],
  productHierarchy: [],
  operatorIdentities: [],
  metadataLoss: ['v10-loss'],
}
const scene: DirectStepSceneImport = {
  model: model as never,
  certificate: { capability: 'step-interchange/9', complete: true, notes: [] },
  report: {
    identity: { preserved: true, source: 'test', preservedCount: 1, createdCount: 0, lostCount: 0 },
    ignoredEntities: [],
    instanceCount: 1,
    reachableCount: 1,
    metadataLoss: ['scene-loss'],
  },
  sceneTree: {
    kind: 'stepScene',
    products: [
      {
        entity: 42,
        id: 'part-42',
        name: 'Корпус δ',
        description: '',
        shapeName: 'Основная форма',
        appliedNames: [],
        material: 'Сталь 09Г2С',
        densityKgPerM3: 7850,
        validation: { volumeMm3: 24, surfaceAreaMm2: 52 },
        validationDiagnostics: [],
        display: { rgba: [0, 0, 255, 255], layers: ['Product layer'] },
        bodies: [
          {
            bodyIndex: 0,
            topologyBodyId: 'body-1',
            display: { rgba: [0, 255, 0, 255], layers: ['Body layer'] },
            faces: [
              { faceIndex: 0, topologyFaceId: 'face-1', display: { rgba: [255, 0, 0, 255], layers: ['Face layer'] } },
            ],
          },
        ],
      },
    ],
    unsupported: { presentation: [], xde: [] },
  },
  display: {
    products: [{ productEntity: 42, rgba: [0, 0, 255, 255], layers: ['Product layer'] }],
    bodies: [
      { bodyIndex: 0, topologyBodyId: 'body-1', productEntity: 42, rgba: [0, 255, 0, 255], layers: ['Body layer'] },
    ],
    faces: [
      {
        faceIndex: 0,
        topologyFaceId: 'face-1',
        bodyIndex: 0,
        productEntity: 42,
        rgba: [255, 0, 0, 255],
        layers: ['Face layer'],
      },
    ],
  },
}
const lod0: DirectStepLod0Import = {
  source: 'step-ap242-tessellated',
  cacheKey: 'a'.repeat(64),
  cacheReady: true,
  requiresRetessellation: false,
  exactGeometryAuthoritative: true,
  exactBrepEntityIds: [4],
  diagnostics: [{ code: 'drift-not-assessed', severity: 'warning', entityId: 3, message: 'drift unavailable' }],
  schemaDiagnostics: [],
  lod0Shells: [
    {
      shellEntityId: 3,
      name: 'shell',
      source: 'step-ap242-tessellated',
      cacheKey: 'b'.repeat(64),
      mesh: { positions: [0, 0, 0, 2, 0, 0, 0, 3, 0], indices: [0, 1, 2] },
      triangleCount: 1,
      vertexCount: 3,
      bounds: { min: [0, 0, 0], max: [2, 3, 0] },
      exactBrepEntityIds: [4],
      declaredTolerance: null,
      drift: { status: 'not-assessed', hausdorffCertified: false },
      diagnostics: [],
    },
  ],
}
const mixed =
  'ISO-10303-21;DATA;#1=ADVANCED_BREP_SHAPE_REPRESENTATION();#2=MANIFOLD_SOLID_BREP();#3=TESSELLATED_SHELL();ENDSEC;END-ISO-10303-21;'
const pureTessellated = `ISO-10303-21;
HEADER;FILE_DESCRIPTION(('tessellated'),'2;1');FILE_NAME('t.step','',(''),(''),'','','');FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));ENDSEC;
DATA;#1=CARTESIAN_POINT_LIST_3D('',((0.,0.,0.),(1.,0.,0.),(0.,1.,0.)));
#2=TRIANGULATED_FACE_SET('',#1,3,$,.F.,((1,2,3)),$);
#3=TESSELLATED_SHAPE_REPRESENTATION('',(#2),$);ENDSEC;END-ISO-10303-21;`

const values = new Map<string, string>()
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, value)
    },
    removeItem: (key: string) => {
      values.delete(key)
    },
    key: (index: number) => [...values.keys()][index] ?? null,
    get length() {
      return values.size
    },
  },
})

beforeEach(() => {
  bridge.mockReset()
  tessellate.mockClear()
  stepLod0Cache.clear()
  bridge.mockImplementation(op => {
    if (op === 'brep_nurbs_import_step_v10')
      return { model, document, scene, certificate: { capability: 'step-interchange/10', complete: true, notes: [] } }
    if (op === 'brep_nurbs_import_step_scene') return scene
    if (op === 'brep_nurbs_import_step_lod0') return lod0
    throw Error(`unexpected op ${op}`)
  })
})

describe('STEP scene and baked LOD-0 frontend integration', () => {
  it('exposes typed synchronous scene and LOD-0 wrappers', () => {
    expect(importDirectStepScene('scene')).toBe(scene)
    expect(importDirectStepLod0('lod')).toBe(lod0)
    expect(bridge.mock.calls.map(call => call[0])).toEqual([
      'brep_nurbs_import_step_scene',
      'brep_nurbs_import_step_lod0',
    ])
  })

  it('keeps mixed exact+tessellated AP242 retained and uses cached LOD-0 directly', () => {
    const first = importStepForWorkbench(mixed)
    expect(inspectStepRoute(mixed)).toBe('retained-ap242-brep')
    expect(first.report.retained).toBe(true)
    expect(first.retainedModel).toBe(model)
    expect(first.bodies[0].brep).toBe(model)
    expect(Array.from(first.bodies[0].mesh.positions)).toEqual(lod0.lod0Shells[0].mesh.positions)
    expect(first.bodies[0]).toMatchObject({ name: 'Корпус δ', material: { name: 'Сталь 09Г2С', color: '#00ff00' } })
    expect(first.report.display?.faces[0]?.rgba).toEqual([255, 0, 0, 255])
    expect(first.report.metadataLoss).toEqual(expect.arrayContaining(['v10-loss']))
    expect(first.report.metadataLoss.some(item => item.includes('drift-not-assessed'))).toBe(true)
    expect(tessellate).not.toHaveBeenCalled()

    // The scene comes with the document: the model is not built a second time.
    expect(bridge.mock.calls.map(call => call[0])).not.toContain('brep_nurbs_import_step_scene')

    const second = importStepForWorkbench(mixed)
    expect(second.lod0?.lod0Shells[0]).toBe(first.lod0?.lod0Shells[0])
    expect(bridge.mock.calls.filter(call => call[0] === 'brep_nurbs_import_step_lod0')).toHaveLength(1)
    stepLod0Cache.reload()
    expect(stepLod0Cache.get('b'.repeat(64))).toBeDefined()
    expect(stepLod0Cache.getDocument(mixed)).toBeDefined()
    expect(importStepForWorkbench(mixed).lod0?.cacheKey).toBe(lod0.cacheKey)
    expect(bridge.mock.calls.filter(call => call[0] === 'brep_nurbs_import_step_lod0')).toHaveLength(1)
  })

  it('keeps the pure tessellated route unchanged', () => {
    const routed = importStepForWorkbench(pureTessellated)
    expect(routed.report).toMatchObject({ route: 'tessellated-shape', retained: false })
    expect(routed.retainedModel).toBeUndefined()
    expect(routed.lod0).toBeUndefined()
    expect(Array.from(routed.bodies[0].mesh.indices)).toEqual([0, 1, 2])
    expect(bridge).not.toHaveBeenCalled()
  })

  it('persists sceneTree/display/XDE through DirectDocument validation and keeps old reports compatible', () => {
    const routed = importStepForWorkbench(mixed)
    const step = routed.report
    const mesh = { positions: [0, 0, 0, 2, 0, 0, 0, 3, 0], indices: [0, 1, 2] }
    const parsed = parseDirectDocument(
      stringifyMeshJson({
        version: 1,
        sketches: [],
        bodies: [{ ...routed.bodies[0], brep: undefined, mesh }],
        interchange: { step },
      }),
    )
    expect(parsed.interchange?.step?.sceneTree?.products[0]?.name).toBe('Корпус δ')
    expect(parsed.interchange?.step?.display?.faces[0]?.rgba).toEqual([255, 0, 0, 255])
    expect(parsed.interchange?.step?.xde?.[0]?.densityKgPerM3).toBe(7850)
    expect(parsed.interchange?.step?.lod0ShellCacheKeys).toEqual(['b'.repeat(64)])
    const legacy = { ...step }
    delete legacy.sceneTree
    delete legacy.display
    delete legacy.xde
    delete legacy.lod0CacheKey
    delete legacy.lod0ShellCacheKeys
    expect(() =>
      parseDirectDocument(stringifyMeshJson({ version: 1, sketches: [], bodies: [], interchange: { step: legacy } })),
    ).not.toThrow()
    expect(() =>
      parseDirectDocument(
        stringifyMeshJson({
          version: 1,
          sketches: [],
          bodies: [],
          interchange: { step: { ...step, sceneTree: { kind: 'wrong' } } },
        }),
      ),
    ).toThrow('Invalid interchange metadata')
  })

  it('retains exact import and reports optional scene failure as metadata loss', () => {
    tessellate.mockReturnValueOnce({
      positions: Float64Array.from(lod0.lod0Shells[0].mesh.positions),
      indices: Uint32Array.from(lod0.lod0Shells[0].mesh.indices),
      faceIds: [],
      topologyFaceIds: [],
    } as never)
    bridge.mockImplementation(op => {
      if (op === 'brep_nurbs_import_step_v10')
        return {
          model,
          document,
          scene: { error: 'unsupported scene' },
          certificate: { capability: 'step-interchange/10', complete: true, notes: [] },
        }
      if (op === 'brep_nurbs_import_step_lod0') return lod0
      throw Error(`unexpected op ${op}`)
    })
    const routed = importStepForWorkbench(mixed)
    expect(routed.retainedModel).toBe(model)
    expect(routed.sceneTree).toBeUndefined()
    expect(routed.report.metadataLoss).toContain('STEP scene/XDE metadata unavailable: unsupported scene')
    expect(Array.from(routed.bodies[0].mesh.positions)).toEqual(lod0.lod0Shells[0].mesh.positions)
    expect(tessellate).not.toHaveBeenCalled()
  })
})

describe('AP242 preview identity and cache validation', () => {
  it.each(['missing', 'ambiguous', 'duplicated', 'wrong offset', 'occurrence transform', 'incomplete body set'])(
    'falls back to exact tessellation for %s',
    issue => {
      const candidate = structuredClone(lod0)
      const s = candidate.lod0Shells[0]!
      const exact = structuredClone(model)
      const doc = structuredClone(document)
      switch (issue) {
        case 'missing':
          s.exactBrepEntityIds = []
          break
        case 'ambiguous':
          s.exactBrepEntityIds = [4, 9]
          break
        case 'duplicated':
          candidate.exactBrepEntityIds.push(7)
          exact.bodies.push({ outerShell: 1, innerShells: [] })
          candidate.lod0Shells.push({ ...s, cacheKey: 'c'.repeat(64), shellEntityId: 7 })
          break
        case 'wrong offset':
          s.mesh.positions[1] = 11
          break
        case 'occurrence transform':
          doc.operatorIdentities.push('transform' as never)
          break
        case 'incomplete body set':
          exact.bodies.push({ outerShell: 1, innerShells: [] })
          break
      }
      bridge.mockImplementation(op =>
        op === 'brep_nurbs_import_step_v10' ? { model: exact, document: doc, scene } : candidate,
      )
      const preview = {
        positions: Float64Array.from(lod0.lod0Shells[0]!.mesh.positions),
        indices: Uint32Array.of(0, 1, 2),
      }
      tessellate.mockReturnValueOnce(preview as never)
      const routed = importStepForWorkbench(mixed)
      expect(routed.lod0).toBeUndefined()
      expect(routed.report.lod0CacheKey).toBeUndefined()
      expect(routed.report.metadataLoss.join(' ')).toContain('exact B-rep was tessellated')
      expect(routed.bodies[0]?.brep).toBe(exact)
      expect(routed.bodies[0]?.mesh).toEqual(preview)
      expect(tessellate).toHaveBeenCalledOnce()
    },
  )

  it('validates all facet ranges, normals and triangle ownership before modifying any cache entry', () => {
    const payload = structuredClone(lod0)
    const base = payload.lod0Shells[0]!
    const facet = {
      entityId: 42,
      coordinatesEntityId: 43,
      geometricLink: null,
      name: 'a',
      vertexStart: 0,
      vertexCount: 3,
      triangleStart: 0,
      triangleCount: 1,
      normals: [],
    }
    const other = {
      ...structuredClone(base),
      shellEntityId: 6,
      cacheKey: 'd'.repeat(64),
      sourceKind: 'solid' as const,
      linkedEntityId: 4,
      faces: [facet],
    }
    payload.lod0Shells.push(other)
    for (const bad of [
      { vertexStart: 1 },
      { triangleCount: 2 },
      { normals: [[0, 0, 0]] },
      {
        normals: [
          [0, 0, 1],
          [0, 1, 0],
        ],
      },
      { vertexCount: 0 },
    ]) {
      const copy = structuredClone(payload)
      Object.assign(copy.lod0Shells[1]!.faces![0]!, bad)
      expect(() => stepLod0Cache.putDocument(mixed, copy)).toThrow(/payload/)
      expect(stepLod0Cache.stats().entries).toBe(0)
      expect(values.size).toBe(0)
    }
    const split = structuredClone(payload)
    const s = split.lod0Shells[1]!
    s.vertexCount = 6
    s.triangleCount = 2
    s.mesh.positions.push(...s.mesh.positions)
    s.mesh.indices.push(0, 4, 5)
    s.faces!.push({ ...facet, entityId: 44, vertexStart: 3, triangleStart: 1 })
    expect(() => stepLod0Cache.putDocument(mixed, split)).toThrow(/payload/)
    s.mesh.indices[3] = 3
    expect(stepLod0Cache.putDocument(mixed, split).lod0Shells).toHaveLength(2)
  })

  it('keeps the newest durable source and rejects a changed coordinate after reload', () => {
    const big = '1'.repeat(300000)
    stepLod0Cache.putDocument(big, lod0)
    const next = structuredClone(lod0)
    next.cacheKey = '4'.repeat(64)
    next.lod0Shells[0]!.cacheKey = '3'.repeat(64)
    const recent = big + '2'
    stepLod0Cache.putDocument(recent, next)
    stepLod0Cache.reload()
    expect(stepLod0Cache.getDocument(big)).toBeUndefined()
    expect(stepLod0Cache.getDocument(recent)?.cacheKey).toBe(next.cacheKey)
    const entry = [...values.keys()].find(k => k.endsWith('3'.repeat(64)))!
    const raw = values.get(entry)!
    const changed = raw.replace('"positions":[0,0,0', '"positions":[0,0,1')
    expect(changed).not.toBe(raw)
    values.set(entry, changed)
    stepLod0Cache.reload()
    expect(stepLod0Cache.getDocument(recent)).toBeUndefined()
  })

  it('ignores quoted names and comments while routing surface sheets and mesh sets', () => {
    const prefix = "#1=PRODUCT('TESSELLATED_SHELL(''any'')','DOCUMENT_FILE()','',());/*#9=CSG_SOLID();*/"
    expect(inspectStepRoute(prefix)).toBe('unsupported-product')
    expect(inspectStepRoute(prefix + '#2=COMPLEX_TRIANGULATED_SURFACE_SET();')).toBe('tessellated-shape')
    expect(
      inspectStepRoute(
        prefix +
          '#2=CURVE_BOUNDED_SURFACE();#3=GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION();#4=TESSELLATED_SOLID();',
      ),
    ).toBe('retained-ap242-brep')
  })
})
