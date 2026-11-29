import {
  createBrepCylinder,
  createBrepSphere,
  booleanNurbsBrep,
  analyzeNurbsBrep,
  transformNurbsBrep,
} from '../src/kernel/geometry/brep'

const started = Date.now()
const log = (label: string) => console.log(label, ((Date.now() - started) / 1000).toFixed(3))
const a = createBrepCylinder(3, 10)
const b = transformNurbsBrep(createBrepSphere(2), [
  [1, 0, 0, 2.5],
  [0, 1, 0, 0.4],
  [0, 0, 1, 5],
  [0, 0, 0, 1],
])
log('inputs')
for (const op of ['union', 'difference', 'intersection'] as const) {
  const result = booleanNurbsBrep(a, b, op)
  log(op)
  const report = analyzeNurbsBrep(result, 1e-5, 2_000_000)
  console.log(op, report.status, report.evaluations, report.signedVolumeMm3)
  log(`${op} mass`)
}
