import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { createHash } from 'node:crypto'
import { resolve } from 'node:path'
export const root = fileURLToPath(new URL('../', import.meta.url))
export const digest = data => createHash('sha256').update(data).digest('hex')
export const figures = JSON.parse(readFileSync(resolve(root, 'docs/design/nurbs-catalog.json'), 'utf8')).figures
export const referenceIds = [
  1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 28, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 48, 51, 52, 53, 55, 56,
  57, 58, 59, 64, 65, 66, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113,
]
export const constructionIds = [
  11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 29, 46, 47, 49, 50, 54, 60, 61, 62, 63, 68, 69,
  70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 91, 93, 95, 96, 97, 98, 99,
]
export function referenceCases(ids = referenceIds) {
  return ids.flatMap(index => {
    const fig = figures.find(x => x.id === 'NURBS-' + String(index).padStart(4, '0'))
    if (!fig) throw Error('Unknown NURBS entry ' + index)
    const files = fig.evidence.filter(path => path.startsWith('examples/rush/') && path.endsWith('.r'))
    if (!files.length) throw Error('No authored example for ' + fig.id)
    return files.map((file, i) => {
      const source = readFileSync(resolve(root, file), 'utf8')
      const curve = index < 30 || [74, 101, 103, 107, 108, 109].includes(index)
      return { curve, index, id: fig.id, key: fig.id + (i ? '-' + (i + 1) : ''), file, source, sha256: digest(source) }
    })
  })
}
