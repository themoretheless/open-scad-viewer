// Rebuild the three Rush assemblies with the unpublished ABI. Reopen the
// emitted STEP files independently, retaining all inputs and measurements.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const base = resolve(root, 'crates/target/cad-spinner')
mkdirSync(base, { recursive: true })
const folder = mkdtempSync(join(base, 'run-'))
console.log('Spinner artifacts', folder)
const candidate = (name, variable) =>
  resolve(root, process.env[variable] || 'crates/target/wasm32-unknown-unknown/release/' + name + '-candidate.wasm')
const geometry = candidate('geometry', 'OSV_CAD_CANDIDATE')
const language = candidate('language', 'OSV_LANGUAGE_CANDIDATE')
const environment = {
  ...process.env,
  CAD_SPINNER_QUALIFICATION: folder,
  OSV_CAD_CANDIDATE: geometry,
  OSV_LANGUAGE_CANDIDATE: language,
  PYTHONDONTWRITEBYTECODE: '1',
}
const digest = path => createHash('sha256').update(readFileSync(path)).digest('hex')
const identity = () => ({
  geometry: digest(geometry),
  language: digest(language),
  source: digest(resolve(root, 'examples/rush/planetary-spinner.r')),
})
const hashes = identity()
const options = { cwd: root, env: environment }
execFileSync(
  process.execPath,
  [
    resolve(root, 'node_modules/vitest/vitest.mjs'),
    'run',
    '--config',
    'vitest.cad-candidate.config.mjs',
    'tests/planetaryAssembly.cad-candidate.ts',
  ],
  { ...options, stdio: 'inherit' },
)
const names = ['stock', 'recount', 'edited']
const python =
  process.env.OSV_CAD_PYTHON ||
  resolve(root, '.venv-cad-step', process.platform === 'win32' ? 'Scripts/python.exe' : 'bin/python')
const result = execFileSync(python, ['scripts/verify-cad-spinner-occt.py', ...names.map(n => join(folder, n))], {
  ...options,
  encoding: 'utf8',
})
if (JSON.stringify(identity()) !== JSON.stringify(hashes))
  throw Error('A candidate or its source changed during verification')
const report = {
  hashes,
  measurements: Object.fromEntries(
    names.map(n => [n, JSON.parse(readFileSync(join(folder, n, 'metrics.json'), 'utf8'))]),
  ),
  occt: JSON.parse(result),
}
const path = join(folder, 'report.json')
writeFileSync(path, JSON.stringify(report, null, 2) + '\n')
console.log('Independent assembly report', path)
