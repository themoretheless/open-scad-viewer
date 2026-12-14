import { createHash, randomUUID } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { packGeometryKernel } from './pack-geometry-kernel.mjs'

const defaultRoot = fileURLToPath(new URL('../', import.meta.url))

export const REQUIRED_OUTPUTS = [
  'src/generated/vr-core/bytes.ts',
  'src/generated/wasm-brotli/bytes.ts',
  'src/generated/geometry-kernels/bytes.ts',
  'src/generated/geometry-kernels/identity.ts',
  'src/generated/geometry-kernels/kernel_bg.wasm',
  'src/generated/language-kernel/bytes.ts',
  'src/generated/language-kernel/identity.ts',
  'src/generated/language-kernel/kernel_bg.wasm',
  'src/generated/photogrammetry/bytes.ts',
  'src/generated/photogrammetry/kernel_bg.wasm',
  'src/generated/harfbuzz/bytes.ts',
  'public/wasm/geometry-kernel.wasm',
  'public/wasm/language-kernel.wasm',
  'public/wasm/photogrammetry.wasm',
]

const sha256 = bytes => createHash('sha256').update(bytes).digest('hex')

function walkInputs(root, dir, out) {
  if (!existsSync(dir)) return
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'target' || entry.name === '.git' || entry.name === 'node_modules') continue
    const full = resolve(dir, entry.name)
    if (entry.isDirectory()) walkInputs(root, full, out)
    else if (entry.isFile()) {
      const st = statSync(full)
      out.push(`${full.slice(root.length + 1)}:${st.size}:${Math.trunc(st.mtimeMs)}`)
    }
  }
}

export function readQualifiedWasmSha256(root = defaultRoot) {
  const evidencePath = resolve(root, 'src/core/currentRuntimeGeometryEvidence.ts')
  if (!existsSync(evidencePath)) return null
  const text = readFileSync(evidencePath, 'utf8')
  return /(?:["']wasmSha256["']|\bwasmSha256)\s*:\s*["']([0-9a-f]{64})["']/u.exec(text)?.[1] ?? null
}

/**
 * Runtime manifest admission (`qualifiedRuntimeManifestVersion`) fails closed on
 * any WASM digest outside `GEOMETRY_MANIFEST_ARCHIVE`. Local Rust candidate builds
 * therefore run only when explicitly requested (`--force`, `OSV_FORCE_GEOMETRY_BUILD=1`,
 * or an active `record-geometry-build-candidate.mjs` session); normal hooks
 * (`prebuild`, `pretest`, `pretypecheck`, `premcp`) materialize and self-heal the
 * archived qualified runtime artifact so Vite, MCP, and Vitest never drift.
 */
export function canMaterializeQualifiedKernels(root = defaultRoot, { force = false } = {}) {
  if (force) return false
  if (existsSync(resolve(root, 'output/qualification/geometry-source-before.json'))) return false
  const expectedSha = readQualifiedWasmSha256(root)
  if (!expectedSha) return false
  const archivedGeometry = resolve(root, `docs/qualification/artifacts/geometry-${expectedSha}.wasm`)
  const publicLanguage = resolve(root, 'public/wasm/language-kernel.wasm')
  const publicPhoto = resolve(root, 'public/wasm/photogrammetry.wasm')
  if (![archivedGeometry, publicLanguage, publicPhoto].every(existsSync)) return false
  return sha256(readFileSync(archivedGeometry)) === expectedSha
}

export function computeInputDigest(root = defaultRoot, { materializeQualified = false } = {}) {
  const entries = []
  if (materializeQualified) {
    walkInputs(root, resolve(root, 'crates/vr-core'), entries)
    walkInputs(root, resolve(root, 'crates/wasm-brotli'), entries)
    for (const rel of [
      'src/core/currentRuntimeGeometryEvidence.ts',
      'public/wasm/language-kernel.wasm',
      'public/wasm/photogrammetry.wasm',
      'package.json',
      'package-lock.json',
      'scripts/build-vr.mjs',
      'scripts/build-wasm-brotli.mjs',
      'scripts/materialize-qualification-kernels.mjs',
      'scripts/pack-geometry-kernel.mjs',
      'scripts/pack-language-kernel.mjs',
      'scripts/pack-photogrammetry.mjs',
      'scripts/pack-harfbuzz.mjs',
    ]) {
      const full = resolve(root, rel)
      if (existsSync(full)) {
        const st = statSync(full)
        entries.push(`${rel}:${st.size}:${Math.trunc(st.mtimeMs)}`)
      }
    }
  } else {
    walkInputs(root, resolve(root, 'crates'), entries)
    for (const rel of [
      'rust-toolchain.toml',
      'package.json',
      'package-lock.json',
      'scripts/build-vr.mjs',
      'scripts/build-wasm-brotli.mjs',
      'scripts/build-geometry-kernels.mjs',
      'scripts/build-language-kernel.mjs',
      'scripts/build-photogrammetry.mjs',
      'scripts/pack-geometry-kernel.mjs',
      'scripts/pack-language-kernel.mjs',
      'scripts/pack-photogrammetry.mjs',
      'scripts/pack-harfbuzz.mjs',
      'scripts/wasm-optimize.mjs',
      'scripts/compact-wasm-tables.mjs',
      'scripts/reproducible-cargo.mjs',
      'scripts/geometry-kernel-cargo.mjs',
    ]) {
      const full = resolve(root, rel)
      if (existsSync(full)) {
        const st = statSync(full)
        entries.push(`${rel}:${st.size}:${Math.trunc(st.mtimeMs)}`)
      }
    }
  }
  entries.sort()
  return sha256(entries.join('\n'))
}

export function outputsSnapshot(root = defaultRoot) {
  const out = {}
  for (const rel of REQUIRED_OUTPUTS) {
    const full = resolve(root, rel)
    if (!existsSync(full)) return null
    const st = statSync(full)
    if (!st.isFile() || st.size <= 0) return null
    out[rel] = `${st.size}:${sha256(readFileSync(full))}`
  }
  return out
}

export function runBuildGeometry(root = defaultRoot, argv = process.argv, env = process.env) {
  const stampPath = resolve(root, 'crates/target/.osv-build-geometry-stamp-v2.json')
  const force = argv.includes('--force') || env.OSV_FORCE_GEOMETRY_BUILD === '1'
  const materializeQualified = canMaterializeQualifiedKernels(root, { force })
  const expectedSha = materializeQualified ? readQualifiedWasmSha256(root) : null
  const inputDigest = computeInputDigest(root, { materializeQualified })
  const currentOutputs = outputsSnapshot(root)

  if (!force && currentOutputs && existsSync(stampPath)) {
    try {
      const saved = JSON.parse(readFileSync(stampPath, 'utf8'))
      const runtimeStillMatches =
        !expectedSha ||
        (currentOutputs['public/wasm/geometry-kernel.wasm']?.endsWith(`:${expectedSha}`) &&
          currentOutputs['src/generated/geometry-kernels/kernel_bg.wasm']?.endsWith(`:${expectedSha}`))
      if (
        runtimeStillMatches &&
        saved?.inputDigest === inputDigest &&
        saved?.outputs &&
        REQUIRED_OUTPUTS.every(rel => saved.outputs[rel] === currentOutputs[rel])
      ) {
        console.log('build:geometry: Rust/WASM inputs and packaged outputs unchanged (fast stamp hit)')
        return 'stamp-hit'
      }
    } catch {
      /* rebuild on unreadable stamp */
    }
  }

  if (materializeQualified && expectedSha) {
    const archived = readFileSync(resolve(root, `docs/qualification/artifacts/geometry-${expectedSha}.wasm`))
    const output = resolve(root, 'src/generated/geometry-kernels')
    const publicWasm = resolve(root, 'public/wasm')
    mkdirSync(output, { recursive: true })
    mkdirSync(publicWasm, { recursive: true })
    packGeometryKernel(archived, output, publicWasm)
  }

  const scripts = materializeQualified
    ? ['scripts/materialize-qualification-kernels.mjs']
    : [
        'scripts/build-vr.mjs',
        'scripts/build-geometry-kernels.mjs',
        'scripts/build-language-kernel.mjs',
        'scripts/build-photogrammetry.mjs',
        'scripts/pack-harfbuzz.mjs',
      ]

  for (const script of scripts) {
    const res = spawnSync(process.execPath, [resolve(root, script)], {
      cwd: root,
      stdio: 'inherit',
      env: { ...env, OSV_WASM_BROTLI_BUILT_IN_BATCH: '1' },
    })
    if (res.error) throw res.error
    if (res.status !== 0) process.exit(res.status ?? 1)
  }

  const publishedOutputs = outputsSnapshot(root)
  if (publishedOutputs) {
    const tmp = `${stampPath}.${process.pid}.${randomUUID()}.tmp`
    try {
      mkdirSync(resolve(root, 'crates/target'), { recursive: true })
      writeFileSync(tmp, JSON.stringify({ inputDigest, outputs: publishedOutputs }, null, 2) + '\n', { flag: 'wx' })
      renameSync(tmp, stampPath)
    } catch {
      rmSync(tmp, { force: true })
    }
  }
  return materializeQualified ? 'materialized-qualified' : 'compiled-local'
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  runBuildGeometry()
}
