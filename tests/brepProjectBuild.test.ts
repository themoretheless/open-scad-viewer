import { beforeAll, describe, expect, it } from 'vitest'
import { sourceSpansFit } from '../src/app/buildCoordinator/sourceSpansFit'
import { GeometryBuildEngine } from '../src/kernel/geometryBuildEngine'
import type { GeometryWorkerEvent } from '../src/kernel/geometryWorkerProtocol'
import { isGeometryEvaluationResultPayload } from '../src/kernel/geometryWorkerProtocol'

const engine = new GeometryBuildEngine()
const request = { quality: 'preview', purpose: 'preview' } as const
const HEADER = '// @language openscad-viewer/brep-1\n'
const LONG = `// ${'a library longer than the model '.repeat(8)}\n`
beforeAll(() => engine.initializeSource(`${HEADER}cube(1);`, request), 120000)

const build = (main: string, files: Record<string, string>, libraryPaths: string[] = []) =>
  engine.buildSource(HEADER + main, {
    ...request,
    project: {
      entrypoint: 'main.scad',
      files: Object.entries(files).map(([path, source]) => ({ path, source })),
      libraryPaths,
    },
  })

describe('B-rep build of a project', () => {
  it('builds modules, functions and variables of other files as exact bodies', async () => {
    const files = {
      'parts/box.scad': `${LONG}include <size.scad>\nmodule box() cube([size, twice(size), 1]);`,
      'parts/size.scad': 'size = 3;\nfunction twice(x) = 2 * x;',
      'libs/peg.scad': 'module peg(h) { cube([1, 1, h]); }',
    }
    const main =
      'include <parts/box.scad>\nuse <peg.scad>\nbox();\ntranslate([10, 0, 0]) peg(5);\ntranslate([20, 0, 0]) cube(2);'
    const { result, execution } = await build(main, files, ['libs'])
    expect(execution.engineClass).toBe('brep')
    expect(result.volume).toBeCloseTo(18 + 5 + 8, 9)
    expect(result.meshes.map(mesh => mesh.nativeGeometry?.kind)).toEqual(['brep', 'brep', 'brep'])
    expect(isGeometryEvaluationResultPayload(result)).toBe(true)
    const source = HEADER + main
    expect(
      sourceSpansFit(source, { status: 'succeeded', meshes: result.meshes } as unknown as GeometryWorkerEvent),
    ).toBe(true)
    const places = result.meshes.map(({ provenance: [run] }) => run!.source && source.slice(run!.source.start))
    expect(places[0]).toBeNull()
    expect(places[2]).toMatch(/^(translate\(\[20|cube\(2\))/)
  })

  it('gives the same body as the same source in one file', async () => {
    const part = 'module part() { difference() { cube(4); translate([1, 1, -1]) cube([2, 2, 6]); } }'
    const split = await build('use <part.scad>\npart();', { 'part.scad': LONG + part })
    const joined = await engine.buildSource(`${HEADER}${part}\npart();`, request)
    expect(split.result.volume).toBeCloseTo(48, 9)
    expect(split.result.meshes[0]!.geometryAssetId).toBe(joined.result.meshes[0]!.geometryAssetId)
  })

  it('places a mistake in its own file and names a missing one', async () => {
    await expect(build('use <part.scad>\npart();', { 'part.scad': `${LONG}module part() cube(missing_fn(1));` }))
      .rejects //
      .toMatchObject({ path: 'part.scad', line: 2 })
    await expect(build('use <gone.scad>\ncube(1);', {})).rejects.toMatchObject({ code: 'E_PROJECT_DEPENDENCY_MISSING' })
    await expect(build('cube(missing_fn(1));', {})).rejects.toMatchObject({ line: 2 })
  })
})
