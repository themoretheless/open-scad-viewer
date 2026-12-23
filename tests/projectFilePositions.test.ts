import { beforeAll, describe, expect, it } from 'vitest'
import { sourceSpansFit } from '../src/app/buildCoordinator/sourceSpansFit'
import { GeometryBuildEngine } from '../src/kernel/geometryBuildEngine'
import type { GeometryWorkerEvent } from '../src/kernel/geometryWorkerProtocol'
import { diagnosticFromBuildError } from '../src/language/editorDiagnostics'
import type { OpenSCADParseError } from '../src/language/openscadErrors'

const engine = new GeometryBuildEngine()
const request = { quality: 'preview', purpose: 'preview' } as const
beforeAll(() => engine.initializeSource('cube(1);', request), 120000)

const MAIN = 'use <lib.scad>\npart();\ncube(2);'
const HEAD = `// ${'a library is often longer than the model that uses it '.repeat(4)}\n`
const files = (source: string) => [
  { path: 'unused.scad', source: '// nothing' },
  { path: 'lib.scad', source },
]
const build = (library: string, main = MAIN) =>
  engine.buildSource(main, { ...request, project: { entrypoint: 'main.scad', files: files(library) } })
const failure = async (library: string, main = MAIN) => {
  const caught = await build(library, main).then(
    () => null,
    (error: OpenSCADParseError) => error,
  )
  if (caught === null) throw new Error('the build must fail')
  return caught
}

describe('positions in the files of a project', () => {
  it('names only surfaces of the main document in its provenance', async () => {
    const sourcesOf = async (main: string) => {
      const { result } = await build(`${HEAD}module part() cube(3);`, main)
      const event = { status: 'succeeded', meshes: result.meshes } as unknown as GeometryWorkerEvent
      expect(sourceSpansFit(main, event)).toBe(true)
      return result.meshes.flatMap(mesh => mesh.provenance.map(run => run.source))
    }
    expect(await sourcesOf('use <lib.scad>\npart();')).toEqual([null])
    const own = 'use <lib.scad>\ncube(2);'
    expect((await sourcesOf(own)).map(source => own.slice(source!.start, source!.end))).toEqual(['cube(2);'])
  })

  it.each([
    ['a syntax error', 'module part() cube(10;', ';'],
    ['an unknown function', 'module part() cube(missing_fn(3));', 'missing_fn'],
    ['a failed assertion', 'module part() { a = 1; assert(a == 2, "no"); }', 'assert'],
  ])('places %s in the library', async (_name, body, at) => {
    const library = HEAD + body
    const error = await failure(library)
    expect(error).toMatchObject({ path: 'lib.scad', line: 2 })
    expect(error.message).toMatch(/^lib\.scad: Line 2, /)
    expect(error.message).toContain(body)
    const diagnostic = diagnosticFromBuildError(MAIN, error, files(library))!
    expect(diagnostic.path).toBe('lib.scad')
    expect(library.slice(diagnostic.start).startsWith(at)).toBe(true)
    const event = { status: 'failed', error } as unknown as GeometryWorkerEvent
    expect(sourceSpansFit(MAIN, event, files(library))).toBe(true)
    expect(sourceSpansFit(MAIN, event)).toBe(false)
  })

  it('keeps positions of the main document as they were', async () => {
    const error = await failure(`${HEAD}module part() cube(3);`, `${MAIN}\ncube(missing_fn(1));`)
    expect(error.path).toBeUndefined()
    expect(error).toMatchObject({ line: 4 })
    expect(error.message).toMatch(/^Line 4, /)
  })
})
