import { strict as assert } from 'node:assert'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { constructionIds, digest, referenceCases } from './nurbs-qualification.mjs'

export const command = 'node scripts/qualify-nurbs.mjs'
export const artifact = 'docs/qualification/nurbs-reference-v1/receipt.json'
export const campaigns = [
  { command, artifact, ids: undefined },
  {
    command: command + ' --construction',
    artifact: 'docs/qualification/nurbs-construction-v1/receipt.json',
    ids: constructionIds,
  },
]
export const gates = ['native', 'json', 'wasm', 'typescript', 'rush', 'editor', 'geometry', 'export']
export const fileHash = path => digest(readFileSync(path))
const read = (folder, file) => JSON.parse(readFileSync(resolve(folder, file), 'utf8'))
const hex = /^[a-f0-9]{64}$/
const count = n => Number.isSafeInteger(n) && n > 0
const bounded = (n, high) => Number.isFinite(n) && n >= 0 && n <= high

/** Validate the immutable evidence against the current authored examples.
 * A changed example, missing second variant or swapped screenshot invalidates
 * the recorded check, even if all eight status flags still say passed. */
export function checkReceipt(folder, report = read(folder, 'receipt.json'), campaign = campaigns[0]) {
  const cases = referenceCases(campaign.ids)
  assert.equal(report.version, 1)
  assert.equal(report.command, campaign.command)
  assert.equal(report.mode, 'development')
  assert.match(report.browser, /^\d+\./)
  assert.match(report.occt, /^\d+\./)
  for (const name of ['geometry', 'language', 'native']) assert.match(report.hashes[name], hex)
  assert.equal(report.sheets.length, Math.ceil(cases.length / 12))
  report.sheets.forEach(({ file, sha256 }, i) => {
    assert.equal(file, 'review-' + (i + 1) + '.jpg')
    assert.equal(fileHash(resolve(folder, file)), sha256)
  })
  assert.deepEqual(
    report.rows.map(r => r.key),
    cases.map(r => r.key),
  )
  for (const [i, f] of cases.entries()) {
    const r = report.rows[i]
    for (const name of ['id', 'file']) assert.equal(r[name], f[name], f.key)
    assert.equal(r.source, f.sha256, f.key)
    for (const name of ['source', 'document', 'geometry', 'step', 'screenshot']) assert.match(r[name], hex)
    for (const name of ['triangles', 'samples', 'occtSamples', 'poles', 'items'])
      assert(count(r[name]), f.key + ' ' + name)
    assert.equal(r.kind, f.curve ? 'curves' : 'surfaces', f.key)
    assert(bounded(r.nativeDelta, 2e-12), f.key + ' native')
    assert(bounded(r.maxDistanceMm, 1e-9), f.key + ' OCCT')
    assert(r.operation && r.root && Number.isFinite(r.areaMm2) && r.areaMm2 > 0, f.key)
    assert.equal(r.sheet, 1 + Math.floor(i / 12))
  }
  return new Set(report.rows.map(r => r.id))
}

export function assembleReceipt(folder, hashes, host, campaign = campaigns[0]) {
  const cases = referenceCases(campaign.ids)
  const editor = read(folder, 'editor.json')
  const independent = read(folder, 'occt.json')
  assert.equal(editor.geometry, hashes.geometry)
  assert.equal(editor.language, hashes.language)
  const keys = cases.map(f => f.key)
  assert.deepEqual(
    editor.rows.map(x => x.key),
    keys,
  )
  assert.deepEqual(
    independent.rows.map(x => x.key),
    keys,
  )
  const rows = cases.map(({ id, key, file, sha256 }, i) => {
    const basis = read(folder, key + '/metrics.json')
    const shot = editor.rows[i]
    const occt = independent.rows[i]
    for (const record of [basis, shot]) {
      assert.equal(record.id, id)
      assert.equal(record.key, key)
      assert.equal(record.file, file)
    }
    assert.equal(basis.source, sha256)
    assert.equal(shot.sourceSha256, sha256)
    assert.equal(shot.status, 'succeeded')
    assert.equal(shot.quality, 'full')
    assert.equal(shot.execution.evidence, 'runtime')
    assert.equal(shot.execution.kernelFingerprint, 'sha256:' + hashes.geometry)
    assert.equal(shot.execution.engineKey, 'local-cad-mesh')
    assert.equal(shot.execution.automaticFallback, false)
    assert.equal(shot.triangles, basis.triangles)
    assert.equal(shot.screenshot, fileHash(resolve(folder, key + '.png')))
    assert.equal(basis.geometry, fileHash(resolve(folder, key, 'geometry.json')))
    assert.equal(basis.step, fileHash(resolve(folder, key, 'model.step')))
    assert.equal(occt.step, basis.step)
    assert.equal(basis.report.protocol, 'AP242')
    assert.equal(basis.report.solid, false)
    assert.equal(basis.report.mmPerUnit, 1)
    assert.equal(basis.report.controlPoints, occt.poles)
    assert.equal(basis.report.count, occt.items)
    const { report, ...stats } = basis
    return {
      ...stats,
      kind: report.kind,
      items: occt.items,
      poles: occt.poles,
      occtSamples: occt.samples,
      maxDistanceMm: occt.maxDistanceMm,
      areaMm2: shot.area,
      sheet: 1 + Math.floor(i / 12),
      screenshot: shot.screenshot,
    }
  })
  const sheets = Array.from({ length: Math.ceil(rows.length / 12) }, (_, i) => {
    const file = 'review-' + (i + 1) + '.jpg'
    return { file, sha256: fileHash(resolve(folder, file)) }
  })
  const receipt = {
    version: 1,
    command: campaign.command,
    host,
    hashes,
    mode: editor.mode,
    browser: editor.browser,
    viewport: editor.viewport,
    occt: independent.occt,
    sheets,
    rows,
  }
  checkReceipt(folder, receipt, campaign)
  return receipt
}
