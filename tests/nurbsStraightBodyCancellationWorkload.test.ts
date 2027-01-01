import { readNativeGeometryData } from '../src/kernel/nativeGeometrySnapshot'
import { expect, it, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbsAsync } from '../src/language/rushGraphNurbsKernel'
import { readSweepBodyBoundaryViewportEvidence } from '../src/kernel/sweepViewportEvidence'
import { inspectProgressiveSweepSolidAdmission } from '../src/kernel/sweepSolidAdmission'

// About 10 s on a desktop and 25 to 39 s on a hosted runner.
vi.setConfig({ testTimeout: 120_000 })

it.each([
  { file: 'progressive-hollow-boundary.r', faces: 514 },
  { file: 'progressive-unsegmented-hollow-boundary.r', faces: 578 },
])('qualifies a valid larger native cancellation body for $file', async ({ file, faces }) => {
  const original = readFileSync(`examples/rush/${file}`, 'utf8')
  const source = original.replace('initial_sections: 3,max_sections: 3', 'initial_sections: 65,max_sections: 65')
  expect(source).not.toBe(original)
  const built = await buildOwnNurbsAsync(compileRushFrontend(source).document, {
    action: 'build',
    display: { segments: 2, subdivisionLevels: 0 },
  })
  if (!built.nativeGeometry) throw Error('Missing valid native cancellation body')
  expect(readSweepBodyBoundaryViewportEvidence(built.nativeGeometry)).toMatchObject({
    continuousBound: true,
    withinBudget: true,
    budget: 0.01,
  })
  const model = readNativeGeometryData(built.nativeGeometry).geometry,
    saved = JSON.stringify(model)
  expect(model.faces).toHaveLength(faces)
  expect(inspectProgressiveSweepSolidAdmission(built.nativeGeometry, model)).toMatchObject({
    solidGeometryCertified: true,
    allFacesInjective: true,
    allPairsClassified: true,
    nextPair: null,
    nesting: { rolesConsistent: true },
  })
  expect(JSON.stringify(model)).toBe(saved)
})
