import { describe, expect, it } from 'vitest'
import { diagnosticFromBuildError } from '../src/language/editorDiagnostics'
import { AbortedError, OpenSCADParseError, parseOpenSCAD } from '../src/language/openscadParser'
import { RushProgramError, rushProgramFailure, rushTextError } from '../src/language/rushErrors'
import { RushGraphCheckError } from '../src/language/rushGraphChecks'

const refused = (source: string) =>
  parseOpenSCAD(source).then(
    () => null,
    (error: unknown) => error,
  )

describe('what stops a Rush program', () => {
  it.each([
    ['a name', '// @rush/1\nshow missing\n', 'text', 2, 'Rush line 2: Unknown name missing'],
    ['the grammar', '// @rush/1\n\nshow box(1mm,\n', 'text', 4, 'Rush line 4: Unexpected end of source'],
    ['a size', '// @rush/1\nshow box(10mm, 10mm, 0mm)\n', 'text', 2, 'Rush line 2: Box dimensions must be positive.'],
    [
      'a unit of an exact shape',
      '// @rush/1\npin = brep_cylinder(18deg, 8mm)\nshow pin.brep_tessellate(8)\n',
      'text',
      2,
      'Rush line 2, radius: Expected length^1 angle^0',
    ],
    [
      'an assertion of a value',
      '// @rush/1\nparam gap = 1mm\nassert(gap > 2mm).message("Gap is too small")\nshow box(1mm,1mm,1mm)\n',
      'text',
      3,
      'Rush line 3: Gap is too small',
    ],
    [
      'a check of the model',
      '// @rush/1\nbody = box(1mm,1mm,1mm)\nassert body.hasBodies(2)\nshow body\n',
      'geometry',
      3,
      'Rush line 3: Geometry assertions: assert check failed: hasBodies expected 2, got 1',
    ],
    [
      'an exact round',
      '// @rush/1\nbase = brep_box([0,0,0],[10,10,10])\nsoft = base.brep_fillet([0],30mm)\nshow soft.brep_tessellate(8)\n',
      'geometry',
      3,
      'Rush line 3: The size runs past a face beside the edge or into an opening in it; choose a smaller one',
    ],
    [
      'a shape with no picture',
      '// @rush/1\nshow nurbs_curve(1,[0,0,1,1],[[0,0,0],[1,0,0]],[1,1])\n',
      'geometry',
      null,
      'This geometry needs an explicit display conversion',
    ],
  ])('is told to its author: %s', async (_name, source, stage, line, words) => {
    const error = await refused(source)
    expect(error).toBeInstanceOf(RushProgramError)
    expect(error).toMatchObject({ name: 'RushProgramError', stage, line, message: expect.stringContaining(words) })
  })

  it('points at the statement, not into the OpenSCAD text made from it', async () => {
    const source = '// @rush/1\nsegments 128\nshow repeat(64, i => sphere(1mm).translate([i*3mm,0,0]))\n'
    const error = await refused(source)
    expect(error).toMatchObject({
      stage: 'geometry',
      line: 3,
      message: 'Rush line 3: Geometry kernel: Mesh exceeds the polygon resource budget.',
      cause: expect.any(OpenSCADParseError),
    })
    // The generated text is longer than the program: its place used to lie behind the end of the program.
    expect(((error as Error).cause as OpenSCADParseError).start).toBeGreaterThan(source.length)
  })

  it('leaves cancelling and faults of the application alone', async () => {
    await expect(
      parseOpenSCAD('// @rush/1\nshow box(1mm,1mm,1mm)\n', { shouldAbort: () => true }),
    ).rejects.toBeInstanceOf(AbortedError)
    expect(rushProgramFailure('geometry', new DOMException('stop', 'AbortError'))).toBeInstanceOf(AbortedError)
    const fault = new TypeError('x is undefined')
    expect(rushProgramFailure('geometry', fault)).toBe(fault)
    const wrapped = new Error('Node a: x is undefined', { cause: fault })
    expect(rushProgramFailure('geometry', wrapped)).toBe(wrapped)
    const trap = new WebAssembly.RuntimeError('unreachable')
    expect(rushProgramFailure('text', trap)).toBe(trap)
    const known = new RushProgramError('text', 'known')
    expect(rushProgramFailure('geometry', known)).toBe(known)
  })

  it('names the failed checks only, with what was measured', () => {
    const check = { check: 'width', expected: 10, tolerance: 0.1, message: 'Lid does not fit' }
    expect(
      new RushGraphCheckError([
        { ...check, id: 'a', actual: 10, status: 'passed' },
        { ...check, id: 'b', actual: 12, status: 'failed' },
        { ...check, id: 'c', actual: null, status: 'unknown', reason: 'Target unavailable' },
      ]).message,
    ).toBe(
      'Geometry assertions: Lid does not fit: width expected 10 ± 0.1, got 12; ' +
        'Lid does not fit: width expected 10 ± 0.1, not measured (Target unavailable)',
    )
  })

  it('marks its statement in the editor', () => {
    const source = '// @rush/1\r\n  show missing \r\nx = 1'
    const { name, message, line } = rushTextError('Rush line 2: Unknown name missing')
    const mark = diagnosticFromBuildError(source, { name, message, line: line! })
    expect(mark).toMatchObject({ line: 2, column: 3, message })
    expect(source.slice(mark!.start, mark!.end)).toBe('show missing')
    expect(diagnosticFromBuildError(source, { name, message })).toBeNull()
    expect(diagnosticFromBuildError(source, { name, message, line: 9 })).toBeNull()
  })
})
