import { expect, it } from 'vitest'
import { translate } from '../src/i18n/appStrings'
import { openScadWarningReason, presentBuildWarning } from '../src/i18n/kernelErrors'
import { isGeometryEvaluationResultPayload } from '../src/kernel/geometryWorkerProtocol'
import { GEOMETRY_WORKER_PAYLOAD_LIMITS } from '../src/kernel/geometryWorkerProtocol/limits'
import { publishedWarnings } from '../src/kernel/geometryWorkerProtocol/publishedWarnings'
import { parseOpenSCAD } from '../src/language/openscadParser'

const build = (source: string) => parseOpenSCAD(source, { languageProfile: 'openscad/stable-2021.01' })
const ru = (key: string) => translate('ru', key)

it('sends the code of every coded warning next to its text', async () => {
  const result = await build('echo("hi"); color("blurple") cube(1); rotate_extrude($fn=-3) translate([2,0]) square(1);')
  expect(result.warningCodes).toHaveLength(result.warnings.length)
  const codeOf = (text: RegExp) => result.warningCodes![result.warnings.findIndex(warning => text.test(warning))]
  expect(codeOf(/^ECHO/)).toBeNull()
  expect(codeOf(/blurple/)).toBe('OPENSCAD_COLOR_UNKNOWN')
  // The text alone cannot tell this code from the plain fragment warning.
  expect(codeOf(/^Negative \$fn/)).toBe('OPENSCAD_ROTATE_EXTRUDE_FRAGMENT_PARAMETER')
  expect(isGeometryEvaluationResultPayload(result)).toBe(true)
})

it('leaves the field out when no warning has a code', async () => {
  expect(await build('echo("hi"); cube(1);')).not.toHaveProperty('warningCodes')
})

it('prefers the sent code and falls back to the text', () => {
  const code = 'OPENSCAD_COLOR_UNKNOWN'
  expect(presentBuildWarning('reworded', ru, code)).toBe(`${ru('openScadWarning.color')} (${code}) reworded`)
  expect(presentBuildWarning('Unknown OpenSCAD color name: x', ru)).toContain(`(${code})`)
  expect(presentBuildWarning('ECHO: 1', ru, null)).toBe('ECHO: 1')
})

it('publishes a model that prints more than the protocol carries', async () => {
  const chatty = await build('cube(5); color("blurple") cube(1); for (i = [1:40]) echo(i);')
  expect(isGeometryEvaluationResultPayload(chatty)).toBe(false)
  const { warnings, warningCodes } = publishedWarnings(chatty)
  expect(isGeometryEvaluationResultPayload({ ...chatty, warnings, warningCodes })).toBe(true)
  expect(warnings).toHaveLength(GEOMETRY_WORKER_PAYLOAD_LIMITS.warnings)
  expect(warnings.at(-1)).toBe('10 more messages are not shown')
  expect(warningCodes!.filter(Boolean)).toEqual(['OPENSCAD_COLOR_UNKNOWN', 'OPENSCAD_MESSAGES_TRUNCATED'])
  expect(openScadWarningReason('OPENSCAD_MESSAGES_TRUNCATED')).toBe('messagesTruncated')
})

it('shortens a long line without splitting a character', async () => {
  const long = await build('cube(5); echo([for (i = [1:400]) i]);')
  expect(isGeometryEvaluationResultPayload(long)).toBe(false)
  expect(isGeometryEvaluationResultPayload({ ...long, ...publishedWarnings(long) })).toBe(true)
  const [line] = publishedWarnings({ warnings: ['a' + '😀'.repeat(400)] }).warnings
  expect(line!.length).toBeLessThanOrEqual(GEOMETRY_WORKER_PAYLOAD_LIMITS.warningCharacters)
  expect(line!.isWellFormed()).toBe(true)
})

it('rejects codes that do not line up with the texts', async () => {
  const result = await build('cube(1);')
  const check = (warningCodes: unknown) =>
    isGeometryEvaluationResultPayload({ ...result, warnings: ['x'], warningCodes })
  expect(check([null])).toBe(true)
  expect(check([])).toBe(false)
  expect(check(['lower case'])).toBe(false)
  expect(check([1])).toBe(false)
})

it.each([
  ['color("blurple") cube(1);', [0.26, 0.52, 0.96, 1]],
  ['color([2, 0, 0]) cube(1);', [1, 0, 0, 1]],
  ['color([0, 0, -1]) cube(1);', [0, 0, 0, 1]],
  ['color("red", 3) cube(1);', [1, 0, 0, 1]],
])('builds %s with a displayable color', async (source, color) => {
  const result = await build(source)
  expect(result.meshes.map(mesh => mesh.color)).toEqual([color])
  expect(isGeometryEvaluationResultPayload(result)).toBe(true)
})
