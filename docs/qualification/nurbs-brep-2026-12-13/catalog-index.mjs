// Rebuild the local documentation index from the catalogue and the dated review plan.
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs'
import { resolve, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gates } from '../../../scripts/nurbs-receipt.mjs'

const directory = dirname(fileURLToPath(import.meta.url))
const root = resolve(directory, '../../..')
const catalog = JSON.parse(readFileSync(resolve(root, 'docs/design/nurbs-catalog.json'), 'utf8'))
const queue = readFileSync(resolve(root, 'docs/design/nurbs-brep-catalog-queue-2026-12-13.md'), 'utf8')
const plans = []
const owners = new Map()
let section = 0
for (const line of queue.split('\n')) {
  const heading = line.match(/^## (\d+)\./)
  if (heading) section = Number(heading[1])
  if (section < 2 || section > 6 || !line.startsWith('| ')) continue
  const [range, topic, check] = line.split('|').slice(1, -1).map(field => field.trim())
  if (!/^\d/.test(range)) continue
  const group = 'АБВГД'[section - 2]
  for (const part of range.split(',')) {
    const match = part.replace(/\s/g, '').match(/^(\d+)(?:–(\d+))?$/)
    if (!match) throw Error('Invalid range ' + range)
    const start = Number(match[1]), end = Number(match[2] ?? match[1])
    for (let n = start; n <= end; n++) {
      if (owners.has(n)) throw Error('Overlapping review groups for ' + n)
      owners.set(n, plans.length)
    }
  }
  plans.push([group, range, section === 6 ? '' : topic, check])
}
const entries = catalog.figures.map(figure => {
  const n = Number(figure.id.replace('NURBS-', ''))
  const receipt = gates.every(gate => {
    const q = figure.qualification?.[gate]
    return q?.passed && q.command && q.artifact && existsSync(resolve(root, q.artifact))
  })
  const accepted = figure.status === 'qualified' && receipt && !figure.remainingQualification?.length
  if (!accepted && !owners.has(n)) throw Error('Missing review group for ' + figure.id)
  const proof = Array.from(new Set(Object.values(figure.qualification ?? {}).map(q => q.artifact).filter(Boolean)))
  const links = [...new Set([...proof, ...figure.evidence.filter(p => p.endsWith('.rs') || p.endsWith('.r'))])]
  return [n, figure.name, figure.nativeApi, accepted ? 0 : receipt ? 1 : 2,
    accepted ? -1 : owners.get(n), figure.remainingQualification ?? [], links.slice(0, 4)]
})
if (entries.length !== catalog.targetCount || new Set(entries.map(x => x[0])).size !== entries.length)
  throw Error('Incomplete or duplicate catalogue entries')
const html = readFileSync(resolve(directory, 'catalog-template.html'), 'utf8')
const output = resolve(root, 'output/qualification/nurbs-brep-2026-12-13/catalog.html')
mkdirSync(dirname(output), { recursive: true })
const data = JSON.stringify({ plans, entries }).replaceAll('<', '\\u003c')
writeFileSync(output, html.replace('<!--CATALOG-->', () => data))
console.log(output)
