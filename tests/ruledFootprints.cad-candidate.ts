import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { warmLanguageKernel } from '../src/language/languages/kernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'

beforeAll(async () => {
  await Promise.all([warmLanguageKernel(), warmGeometryKernel()])
})
for (const [example, method, solids] of [
  ['ruled-frame', 'trim', 1],
  ['ruled-frame', 'punch', 2],
  ['ruled-counterbore', 'trim', 1],
] as const)
  it('shows and exports ' + example + ' with ' + method, () => {
    const src = readFileSync('examples/rush/' + example + '.r', 'utf8').replace(
      'brep_ruled_trim',
      'brep_ruled_' + method,
    )
    const doc = compileRushFrontend(src).document
    const r = buildOwnNurbs(doc, { action: 'build' })
    if (!('mesh' in r) || !r.mesh) throw Error('Expected a closed trim display')
    expect(r.mesh.indices.length).toBeGreaterThan(0)
    const file = buildOwnNurbs(doc, { action: 'export', format: 'step' })
    if (!('artifact' in file) || !file.artifact || !('text' in file.artifact)) throw Error('Expected STEP')
    expect(file.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(solids)
  })
