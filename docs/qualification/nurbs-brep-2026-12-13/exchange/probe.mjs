// Run from the project root with Node. Inputs are local, hash-bound CAD data.
// This probe counts import results and never infers conformance from an open file.
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, resolve } from 'node:path'
import { createServer } from 'vite'
import { cadCandidatePlugin } from '../../../../scripts/cad-candidate.mjs'

const [input, output, roundtripFolder] = process.argv.slice(2)
if (!input || !output) throw Error('Expected a parser-admission-only report and an output path')
const corpus = JSON.parse(readFileSync(input, 'utf8'))
if (corpus.semantics !== 'parser-admission-only') throw Error('Missing preflight report')
const sha = bytes => createHash('sha256').update(bytes).digest('hex')
const candidate = process.env.OSV_CAD_CANDIDATE || 'crates/target/wasm32-unknown-unknown/release/geometry-candidate.wasm'
if (roundtripFolder) mkdirSync(roundtripFolder, { recursive: false })
const result = {
  geometrySha256: sha(readFileSync(candidate)),
  semantics: roundtripFolder
    ? 'Local import, M1 strict offset and STEP geometry export. No UI or semantic conformance claim.'
    : 'Local import only. No external conformance, presentation, edit or export claim.',
  ...(roundtripFolder ? { languageSha256: sha(readFileSync(process.env.OSV_LANGUAGE_CANDIDATE ||
    'crates/target/wasm32-unknown-unknown/release/language-candidate.wasm')) } : {}),
  controls: [],
  files: [],
}
const server = await createServer({
  configFile: false,
  appType: 'custom',
  server: { middlewareMode: true, hmr: false, ws: false, watch: null },
  optimizeDeps: { noDiscovery: true },
  define: { __G1_SHARED_GEOMETRY_MODULE__: 'false' },
  plugins: [cadCandidatePlugin({ browserPreview: true })],
})
try {
  const { warmGeometryKernel } = await server.ssrLoadModule('/src/kernel/geometry/kernel.ts')
  const { importStepForWorkbench, inspectStepRoute, exportRetainedStepForWorkbench } = await server.ssrLoadModule('/src/kernel/cadStepRouting.ts')
  const { importDirectIgesV2 } = await server.ssrLoadModule('/src/kernel/cadIges.ts')
  await warmGeometryKernel()
  const massApi = roundtripFolder ? await server.ssrLoadModule('/src/kernel/geometry/brep/core.ts') : null
  const direct = roundtripFolder ? await server.ssrLoadModule('/src/kernel/geometry/brep/directEdit.ts') : null
  const splines = roundtripFolder ? await server.ssrLoadModule('/src/kernel/cadStepSplines.ts') : null
  function inspectTransfer(part, name, tryPlate = false) {
    const details = { retainedDocument: Boolean(part.retainedDocument) }
    const model = part.retainedModel
    if (!model) return { exportError: 'No retained model' }
    if (model.bodies.length) {
      try {
        const m = massApi.analyzeNurbsBrep(model)
        details.mass = { volumeMm3: m.signedVolumeMm3, centroidMm: m.centroid,
          estimateMm3: m.volumeErrorEstimateMm3, status: m.status, geometry: m.solidGeometryStatus }
      } catch (e) {
        details.massError = String(e?.message ?? e).slice(0, 300)
      }
    }
    if (tryPlate) {
      // M1 has just one nonplanar wall. Never use a constant face number.
      const faces = model.faces.flatMap(({ surface }, i) =>
        surface.degreeU > 1 || surface.degreeV > 1 ? [i] : [])
      if (faces.length !== 1) {
        details.edit = { error: 'Expected one higher-degree face', candidates: faces }
      } else {
        const request = { kind: 'offset', scope: 'strict', face: faces[0], distanceMm: 1 }
        let edited
        try {
          edited = direct.editBrepDirect(model, request)
        } catch (e) {
          details.edit = { request, code: e?.code ?? null, error: String(e?.message ?? e).slice(0, 360) }
        }
        // Export edited geometry independently. Do not reuse the old AP242 document.
        if (edited) details.edit = { request, result: inspectTransfer({ retainedModel: edited.model }, name + '.D10') }
      }
    }
    let text
    try {
      text = exportRetainedStepForWorkbench(model, part.retainedDocument).text
    } catch (e) {
      return { ...details, exportError: String(e?.message ?? e).slice(0, 300) }
    }
    const filename = name + '.returned.step'
    writeFileSync(resolve(roundtripFolder, filename), text, { flag: 'wx' })
    details.exported = { name: filename, sha256: sha(text), bytes: Buffer.byteLength(text) }
    try {
      const copy = importStepForWorkbench(text)
      details.reopened = { route: copy.report.route, retained: copy.report.retained,
        faces: copy.retainedModel?.faces.length ?? null, bodies: copy.retainedModel?.bodies.length ?? null }
    } catch (e) {
      details.reopenError = String(e?.message ?? e).slice(0, 300)
    }
    return details
  }
  function probe(path, format, expectedHash, transferCase = false) {
    const bytes = readFileSync(resolve(path))
    const row = { name: basename(path), bytes: bytes.length, sha256: sha(bytes), format }
    if (expectedHash && row.sha256 !== expectedHash) throw Error('Input changed ' + row.name)
    const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes)
    let stage = 'route'
    try {
      if (format === 'iges') {
        row.route = 'iges-interchange/2'
        stage = 'import'
        const { model, ignoredMetadata } = importDirectIgesV2(text)
        return { ...row, status: 'read', bodies: model.bodies.length, faces: model.faces.length, ignoredMetadata }
      }
      row.route = inspectStepRoute(text)
      stage = 'import'
      const part = importStepForWorkbench(text)
      stage = 'returned-artifact'
      const transfer = roundtripFolder && expectedHash ? inspectTransfer(part, row.name,
        transferCase && row.name.startsWith('M1-before-')) : undefined
      return {
        ...(transfer ? { transfer } : {}),
        ...row, status: 'read', retained: part.report.retained,
        bodies: part.retainedModel?.bodies.length ?? null, faces: part.retainedModel?.faces.length ?? null,
        displayBodies: part.bodies.length,
        semanticConformance: part.report.semanticConformance.status,
        pmi: part.pmi?.status ?? null, metadataLoss: part.report.metadataLoss,
      }
    } catch (e) {
      if (stage === 'returned-artifact') throw e
      if (transferCase && splines && row.name === 'M6-sections-guides.step') {
        try {
          row.splineRoute = splines.importStepSplines(text).report
        } catch (fallbackError) {
          row.splineError = String(fallbackError?.message ?? fallbackError).slice(0, 360)
        }
      }
      return {
        ...row, status: 'failed', stage, code: e?.code ?? null, error: String(e?.message ?? e).slice(0, 360),
      }
    }
  }
  for (const file of ['sphere-ap203', 'torus-ap214', 'inclined-bore-ap242']) {
    const row = probe('crates/cad-step/tests/fixtures/' + file + '.step', 'step')
    result.controls.push(row)
    if (!row.retained || !row.faces || !row.displayBodies) throw Error('Control failed ' + JSON.stringify(row))
  }
  for (const file of ['boundary-pair', 'split-rational-edge']) {
    const row = probe('tests/fixtures/rush-iges/' + file + '.igs', 'iges')
    result.controls.push(row)
    if (!row.faces) throw Error('IGES control failed ' + JSON.stringify(row))
  }
  const seen = new Set()
  for (const source of corpus.sources) {
    for (const file of source.files) {
      if (!['step', 'iges'].includes(file.format) || seen.has(file.sha256)) continue
      seen.add(file.sha256)
      const row = { source: source.id, preflight: file.status, ...probe(file.path, file.format, file.sha256, source.id === 'transfer-models') }
      result.files.push(row)
      console.log(row.name, row.status, row.error ?? row.faces)
    }
  }
} finally {
  await server.close()
}
writeFileSync(output, JSON.stringify(result, null, 2) + '\n')
function transferFailed(t) {
  return !t?.exported || !t.reopened?.retained || Boolean(t.exportError || t.reopenError)
}
if (result.files.some(row => row.status === 'failed' ||
    (roundtripFolder && row.format === 'step' && (transferFailed(row.transfer) ||
      (row.transfer?.edit && transferFailed(row.transfer.edit.result)) ||
      (row.transfer?.massError && row.name !== 'M2-torus-plane.step'))))) process.exitCode = 1
