import { readFileSync } from 'node:fs'
import { decodeBase91 } from './wasm-base91.mjs'
import { fileURLToPath } from 'node:url'
/** Vite names modules with forward slashes on every platform. */
const modulePath = path => fileURLToPath(new URL(path, import.meta.url)).replaceAll('\\', '/')
const kernel = modulePath('../src/kernel/geometry/kernel.ts')
const required = modulePath('../src/kernel/geometry/kernelCompilationRequired.ts')

const lane = modulePath('../src/kernel/manifoldPlanQualificationWorkerLane.ts')
const hostCompiler = modulePath('../src/kernel/geometry/qualificationKernelCompilation.ts')
const generatedBytes = new URL('../src/generated/geometry-kernels/bytes.ts', import.meta.url)
const packId = 'virtual:qualification-geometry-pack'

/** The qualification Worker receives a verified immutable module. Its runtime
 * must not import or parse the embedded byte payload, including in Vite dev.
 * A production qualification build serves the verified host payload as a binary asset.
 */
export function qualificationKernelModuleDeliveryPlugin() {
  let building = false
  return {
    name: 'qualification-native-module-delivery',
    enforce: 'pre',
    configResolved(config) {
      building = config.command === 'build'
    },
    resolveId(source, importer) {
      if (source === packId) return '\0' + packId
      if (building && source === './geometry/kernelCompilation' && importer?.split('?')[0] === lane) return hostCompiler
      if (source === './kernelCompilation' && importer?.split('?')[0] === kernel) return required
    },
    load(id) {
      if (id !== '\0' + packId) return
      const literal = /^export default '([^']+)'$/m.exec(readFileSync(generatedBytes, 'utf8'))
      if (!literal) throw new Error('Unrecognized generated geometry kernel encoding')
      const source = decodeBase91(literal[1])
      const ref = this.emitFile({ type: 'asset', name: 'qualification-geometry.pack', source })
      return `export const packedLength = ${source.byteLength}; export default import.meta.ROLLUP_FILE_URL_${ref}`
    },
  }
}
