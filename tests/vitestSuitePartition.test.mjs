import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const root = resolve(fileURLToPath(new URL('..', import.meta.url)))
const PROJECTS = ['unit', 'direct-ui', 'heavy-cad', 'heavy-ui', 'system-integration', 'qualification-archive']

test('vitest projects form a complete, disjoint partition of tests/*.test.ts', () => {
  const onDisk = readdirSync(resolve(root, 'tests'))
    .filter(name => name.endsWith('.test.ts'))
    .map(name => `tests/${name}`)
    .sort()

  const res = spawnSync(process.execPath, [resolve(root, 'node_modules/vitest/vitest.mjs'), 'list', '--filesOnly'], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
  })
  assert.equal(res.status, 0, res.stderr)

  const seen = new Map()
  for (const rawLine of res.stdout.split(/\r?\n/u)) {
    const match = /^\[([^\]]+)\]\s+(tests\/.+\.test\.ts)$/u.exec(rawLine.trim())
    if (!match) continue
    const [, project, file] = match
    assert.ok(PROJECTS.includes(project), `Unexpected Vitest project "${project}" for ${file}`)
    assert.ok(!seen.has(file), `Duplicate suite ${file} in both "${seen.get(file)}" and "${project}"`)
    seen.set(file, project)
  }

  const missing = onDisk.filter(file => !seen.has(file))
  assert.deepEqual(missing, [], `Suites missing from Vitest projects: ${missing.join(', ')}`)
  assert.equal(seen.size, onDisk.length)
})
