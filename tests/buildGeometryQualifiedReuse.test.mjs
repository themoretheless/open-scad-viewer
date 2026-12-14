import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtempSync, mkdirSync, rmSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import test from 'node:test'
import {
  REQUIRED_OUTPUTS,
  canMaterializeQualifiedKernels,
  computeInputDigest,
  outputsSnapshot,
} from '../scripts/build-geometry.mjs'

const sha256 = value => createHash('sha256').update(value).digest('hex')

test('canMaterializeQualifiedKernels preserves qualified runtime artifact unless candidate build is explicitly requested', () => {
  const root = mkdtempSync(join(tmpdir(), 'osv-build-geometry-reuse-'))
  try {
    const wasmBytes = Buffer.from([0, 97, 115, 109, 1, 0, 0, 0])
    const wasmHash = sha256(wasmBytes)

    const write = (rel, content) => {
      const full = join(root, rel)
      mkdirSync(dirname(full), { recursive: true })
      writeFileSync(full, content)
    }

    write('crates/brep-core/tests/practical_diagnostics.rs', '// modified rust test\n')
    write(
      'src/core/currentRuntimeGeometryEvidence.ts',
      `export const CURRENT_RUNTIME_GEOMETRY_EVIDENCE = Object.freeze({\n  "wasmSha256": "${wasmHash}"\n} as const)\n`,
    )
    write(`docs/qualification/artifacts/geometry-${wasmHash}.wasm`, wasmBytes)
    write('public/wasm/geometry-kernel.wasm', Buffer.from('drifted-local-candidate'))
    write('public/wasm/language-kernel.wasm', wasmBytes)
    write('public/wasm/photogrammetry.wasm', wasmBytes)

    // Even when public/wasm/geometry-kernel.wasm drifted or Rust tests were edited,
    // normal pre* hooks remain eligible to self-heal from the archived qualified WASM.
    assert.equal(canMaterializeQualifiedKernels(root), true)
    assert.equal(canMaterializeQualifiedKernels(root, { force: true }), false)

    // Unrelated crate edits do not invalidate the materialized-qualified input digest.
    const digestBefore = computeInputDigest(root, { materializeQualified: true })
    write('crates/brep-core/tests/practical_diagnostics.rs', '// another rust test edit\n')
    const digestAfter = computeInputDigest(root, { materializeQualified: true })
    assert.equal(digestAfter, digestBefore)

    // Active candidate-recording marker forces a source build.
    write('output/qualification/geometry-source-before.json', '{}\n')
    assert.equal(canMaterializeQualifiedKernels(root), false)
    rmSync(join(root, 'output'), { recursive: true, force: true })
    assert.equal(canMaterializeQualifiedKernels(root), true)

    // The checked-in TypeScript evidence uses an unquoted property name.
    write(
      'src/core/currentRuntimeGeometryEvidence.ts',
      `export const evidence = { wasmSha256: '${wasmHash}' } as const`,
    )
    assert.equal(canMaterializeQualifiedKernels(root), true)

    // Corrupted or missing archived artifact refuses materialization.
    write(`docs/qualification/artifacts/geometry-${wasmHash}.wasm`, Buffer.from('corrupt'))
    assert.equal(canMaterializeQualifiedKernels(root), false)
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
})

test('outputsSnapshot hashes content rather than mtimes so identical repackaging hits the fast stamp', () => {
  const root = mkdtempSync(join(tmpdir(), 'osv-build-geometry-snapshot-'))
  try {
    for (const rel of REQUIRED_OUTPUTS) {
      const full = join(root, rel)
      mkdirSync(dirname(full), { recursive: true })
      writeFileSync(full, `payload:${rel}`)
    }
    const before = outputsSnapshot(root)
    assert.ok(before)

    const target = join(root, 'public/wasm/geometry-kernel.wasm')
    const future = new Date(Date.now() + 60_000)
    utimesSync(target, future, future)
    const afterTouch = outputsSnapshot(root)
    assert.deepEqual(afterTouch, before)

    writeFileSync(target, 'payload:changed')
    const afterChange = outputsSnapshot(root)
    assert.notDeepEqual(afterChange, before)
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
})
