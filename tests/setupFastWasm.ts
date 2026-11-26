import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { vi } from 'vitest'

interface ProcessWasmCacheEntry {
  readonly sha256: string
  readonly byteLength: number
  readonly bytes: Uint8Array
}

const CACHE_KEY = Symbol.for('open-scad-viewer.vitest.wasmBytesCache.v2')
const hostGlobal = globalThis as typeof globalThis & {
  [CACHE_KEY]?: Map<string, ProcessWasmCacheEntry>
}
const processCache = (hostGlobal[CACHE_KEY] ??= new Map<string, ProcessWasmCacheEntry>())

function readVerifiedRawWasm(
  url: string,
  filePath: string,
  expected: { readonly sha256: string; readonly byteLength: number },
): Uint8Array | null {
  let cached = processCache.get(url)
  if (!cached) {
    if (!existsSync(filePath)) return null
    const raw = readFileSync(filePath)
    const sha256 = createHash('sha256').update(raw).digest('hex')
    const bytes = new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength)
    cached = { sha256, byteLength: bytes.byteLength, bytes }
    processCache.set(url, cached)
  }
  return cached.sha256 === expected.sha256 && cached.byteLength === expected.byteLength ? cached.bytes : null
}

// Fast-path SHA-256 in Node using OpenSSL while keeping src/core/sha256.ts untouched for Rollup chunk hashes.
vi.mock('../src/core/sha256', async importOriginal => {
  const actual = await importOriginal<typeof import('../src/core/sha256')>()
  return {
    ...actual,
    sha256Hex(input: string | Uint8Array): string {
      if (typeof input === 'string' ? input.length > 4096 : input.byteLength > 4096) {
        return createHash('sha256').update(input).digest('hex')
      }
      return actual.sha256Hex(input)
    },
  }
})

// Bypass parsing & Brotli-unpacking 8 MB of base118 text per isolated test file when the
// unmocked artifact identity matches the raw disk WASM. Tests that install an optional host
// compiler (`setOptionalWasmCompiler`) or mock `identity`/`bytes` keep exact original behavior.
vi.mock('../src/kernel/geometry/kernelCompilation', async importOriginal => {
  const geometryRawPath = fileURLToPath(new URL('../src/generated/geometry-kernels/kernel_bg.wasm', import.meta.url))
  let realmModule: WebAssembly.Module | undefined
  let realmSha256: string | undefined

  async function resolveDeps() {
    const [{ compileOptionalWasm }, { compileWasmArtifactSync }, { default: identity }] = await Promise.all([
      import('../src/kernel/wasmCompilation'),
      import('../src/kernel/wasmArtifact'),
      import('../src/generated/geometry-kernels/identity'),
    ])
    return { compileOptionalWasm, compileWasmArtifactSync, identity }
  }

  return {
    async compileGeometryKernelArtifact(): Promise<WebAssembly.Module> {
      const { compileOptionalWasm, compileWasmArtifactSync, identity } = await resolveDeps()
      const optional = await compileOptionalWasm('/wasm/geometry-kernel.wasm', identity)
      if (optional) return optional
      if (realmModule && realmSha256 === identity.sha256) return realmModule
      const raw = readVerifiedRawWasm('/wasm/geometry-kernel.wasm', geometryRawPath, identity)
      if (raw) {
        realmModule = compileWasmArtifactSync(raw, identity)
        realmSha256 = identity.sha256
        return realmModule
      }
      const actual = await importOriginal<typeof import('../src/kernel/geometry/kernelCompilation')>()
      return actual.compileGeometryKernelArtifact()
    },
    compileGeometryKernelArtifactSync(): WebAssembly.Module {
      // Synchronous callers use require-cached ESM bindings once loaded, or fall back on first sync call.
      if (realmModule) return realmModule
      // Note: identity and wasmArtifact are tiny synchronous modules; load them eagerly on module init below.
      return syncCompile()
    },
  }
})

// Pre-bind synchronous helpers for compileGeometryKernelArtifactSync without importing bytes.ts (~8 MB).
import { compileWasmArtifactSync } from '../src/kernel/wasmArtifact'
import defaultGeometryIdentity from '../src/generated/geometry-kernels/identity'
import { unpackBrotliWasmBase64 } from '../src/kernel/wasmBrotliPacking'

const geometryRawFile = fileURLToPath(new URL('../src/generated/geometry-kernels/kernel_bg.wasm', import.meta.url))
let syncCachedModule: WebAssembly.Module | undefined
let syncCachedSha: string | undefined

function syncCompile(): WebAssembly.Module {
  if (syncCachedModule && syncCachedSha === defaultGeometryIdentity.sha256) return syncCachedModule
  const raw = readVerifiedRawWasm('/wasm/geometry-kernel.wasm', geometryRawFile, defaultGeometryIdentity)
  if (raw) {
    syncCachedModule = compileWasmArtifactSync(raw, defaultGeometryIdentity)
    syncCachedSha = defaultGeometryIdentity.sha256
    return syncCachedModule
  }
  const packedText = readFileSync(
    fileURLToPath(new URL('../src/generated/geometry-kernels/bytes.ts', import.meta.url)),
    'utf8',
  )
  const start = packedText.indexOf("'") + 1
  const end = packedText.lastIndexOf("'")
  return compileWasmArtifactSync(unpackBrotliWasmBase64(packedText.slice(start, end)), defaultGeometryIdentity)
}
