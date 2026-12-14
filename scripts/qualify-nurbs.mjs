// Recreate the evidence in an isolated folder. Status changes and inspection
// of the contact sheets are separate, deliberate steps.
import { strict as assert } from 'node:assert'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { root } from './nurbs-qualification.mjs'
import { assembleReceipt, campaigns, fileHash } from './nurbs-receipt.mjs'

const requested = process.argv.slice(2)
if (requested.length > 1 || (requested.length && requested[0] !== '--construction'))
  throw Error('Use node scripts/qualify-nurbs.mjs [--construction]')
const campaign = campaigns[requested.length]
const base = resolve(root, 'crates/target/nurbs-qualification')
mkdirSync(base, { recursive: true })
const folder = mkdtempSync(join(base, 'run-'))
console.log('NURBS evidence', folder)
const candidate = (name, variable) =>
  resolve(root, process.env[variable] || 'crates/target/wasm32-unknown-unknown/release/' + name + '-candidate.wasm')
const geometry = candidate('geometry', 'OSV_CAD_CANDIDATE')
const language = candidate('language', 'OSV_LANGUAGE_CANDIDATE')
const python =
  process.env.OSV_CAD_PYTHON ||
  resolve(root, '.venv-cad-step', process.platform === 'win32' ? 'Scripts/python.exe' : 'bin/python')
const env = {
  ...process.env,
  OSV_NURBS_SERIES: campaign.ids ? 'construction' : 'reference',
  CAD_NURBS_QUALIFICATION: folder,
  OSV_CAD_CANDIDATE: geometry,
  OSV_LANGUAGE_CANDIDATE: language,
  PYTHONDONTWRITEBYTECODE: '1',
}
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, env, stdio: 'inherit' })
run('cargo', [
  'build',
  '--locked',
  '--manifest-path',
  'crates/Cargo.toml',
  '--target-dir',
  'crates/target',
  '-p',
  'geometry-bridge',
  '--example',
  'inspect-request',
])
const native = resolve(
  root,
  'crates/target/debug/examples/inspect-request' + (process.platform === 'win32' ? '.exe' : ''),
)
const identity = () => ({ geometry: fileHash(geometry), language: fileHash(language), native: fileHash(native) })
const hashes = identity()
run(process.execPath, [
  'node_modules/vitest/vitest.mjs',
  'run',
  '--config',
  'vitest.cad-candidate.config.mjs',
  'tests/nurbsCatalog.cad-candidate.ts',
  'tests/nurbsSurfaceDisplay.test.ts',
  'tests/runtimePreview.cad-candidate.ts',
])
run(python, ['scripts/verify-cad-splines-occt.py', folder])
run(process.execPath, ['scripts/qualify-nurbs-editor.mjs', folder, ...(campaign.ids ?? []).map(String)])
assert.deepEqual(hashes, identity(), 'The CAD binaries changed during verification')
const host = {
  platform: process.platform,
  arch: process.arch,
  node: process.version,
  rust: execFileSync('rustc', ['--version'], { cwd: root, encoding: 'utf8' }).trim(),
}
const receipt = assembleReceipt(folder, hashes, host, campaign)
const path = resolve(folder, 'receipt.json')
writeFileSync(path, JSON.stringify(receipt, null, 2) + '\n')
console.log('NURBS checks passed for', receipt.rows.length, 'examples. Inspect the contact sheets alongside', path)
