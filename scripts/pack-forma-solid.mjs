import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { deflateRawSync } from 'node:zlib'

const file = fileURLToPath(new URL('../src/generated/forma-solid/solid_bg.wasm', import.meta.url))

/** Keep the raw wasm-bindgen pair for Node and development. The production
 * browser and its workers fetch the same content-addressed binary asset. */
export function packFormaSolid() {
  return {
    name: 'osv-pack-forma-solid',
    apply: 'build',
    enforce: 'pre',
    transform(code, id) {
      if (!id.replaceAll('\\', '/').endsWith('/generated/forma-solid/solid.js')) return
      const url = /new URL\(['"]solid_bg\.wasm['"],\s*import\.meta\.url\)/g
      if (code.match(url)?.length !== 1) throw new Error('Unknown Forma Solid wasm-bindgen initializer')
      this.addWatchFile(file)
      const wasm = readFileSync(file)
      const size = Buffer.alloc(4)
      size.writeUInt32LE(wasm.length)
      const source = Buffer.concat([size, deflateRawSync(wasm, { level: 9 })])
      const ref = this.emitFile({ type: 'asset', name: 'forma-solid.bin', source })
      const sha256 = createHash('sha256').update(wasm).digest('hex')
      const identity = JSON.stringify({ byteLength: wasm.length, sha256 })
      const load = `await loadPackedWasm(import.meta.ROLLUP_FILE_URL_${ref}, ${source.length}, ${identity})`
      return `import { loadPackedWasm } from '../../kernel/loadPackedWasm.ts'\n` + code.replace(url, load)
    },
  }
}
