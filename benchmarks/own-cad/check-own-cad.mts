import { readFileSync } from 'node:fs'
import { compileRushFrontend } from '../../src/language/rushFrontend'
import { parseOpenSCAD } from '../../src/language/openscadParser'

const { source } = compileRushFrontend(readFileSync('examples/skadis-box/skadis-dovetail.r', 'utf8'))
const start = performance.now()
const result = await parseOpenSCAD(source)
console.log(
  Math.round(performance.now() - start),
  result.volume,
  result.meshes.map(mesh => mesh.indices.length / 3),
)
