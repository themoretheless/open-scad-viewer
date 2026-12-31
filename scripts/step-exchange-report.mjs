// What the kernel reads from STEP files of other systems and what it writes back, file by file.
//
//   cd crates && cargo run --release -p cad-step --example exchange_report -- <files> <out>
//   node scripts/step-exchange-report.mjs <files> <out> <report.json> <report.md>
//
// Files are named by their hash: the corpus itself is not kept in the repository.
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const [corpus, out, jsonPath, markdownPath] = process.argv.slice(2)
if (!markdownPath) throw Error('usage: step-exchange-report.mjs <files> <out> <report.json> <report.md>')
const RELATIVE = 1e-4
const { files } = JSON.parse(readFileSync(join(out, 'read.json'), 'utf8'))

/** Whether the stated volume, area and centroid are those of the body: "matches", "none" or what differs. */
function validation(value, held) {
  if (!value) return held ? 'not read' : 'none'
  if (value.errors.refused) return `not compared: ${value.errors.refused}`
  const wrong = value.errors.filter(row => row.relativeError > RELATIVE)
  if (!wrong.length) return 'matches'
  return wrong.map(row => `${row.property} off by ${Number((row.relativeError * 100).toPrecision(2))} %`).join(', ')
}

const rows = files.map(row => {
  const bytes = readFileSync(join(corpus, row.file))
  const sha256 = createHash('sha256').update(bytes).digest('hex')
  const stated = validation(row.scene?.validation, row.held.validationProperties)
  const written =
    row.copy &&
    (row.copy.refused
      ? `refused: ${row.copy.refused}`
      : row.copy.validation
        ? validation(row.copy.validation, 1)
        : 'states nothing')
  return { file: row.file, sha256, bytes: bytes.length, ...row, stated, written }
})
writeFileSync(jsonPath, JSON.stringify({ tolerance: RELATIVE, files: rows }, null, 1) + '\n')

const cell = value => String(value ?? '').replaceAll('|', '\\|')
const share = (read, held) => (held ? `${read} / ${held}` : '0')
const lines = rows.map(row => {
  const start = [row.file, row.sha256.slice(0, 12)]
  if (row.stage !== 'read') return [...start, '', `refused: ${row.message}`, '', '', '', '', '', '', '']
  const pmi = row.pmi.refused ? { tolerances: 'refused', datums: 'refused', dimensions: 'refused' } : row.pmi
  return [
    ...start,
    row.protocol,
    `${row.bodies} / ${row.faces}`,
    row.stated,
    share(row.scene.colours ?? 0, row.held.styledItems),
    share(pmi.tolerances, row.held.tolerances),
    share(pmi.datums, row.held.datums),
    share(pmi.dimensions, row.held.dimensions),
    share(0, row.held.persistentIds),
    row.written,
  ]
})
const head = [
  'File', 'SHA-256', 'Protocol', 'Solids / faces', 'Volume, area, centroid', 'Colours / styled items',
  'Tolerances', 'Datums', 'Dimensions', 'Persistent ids', 'Our copy',
] // prettier-ignore
const table = [head, head.map(() => '---'), ...lines].map(row => `| ${row.map(cell).join(' | ')} |`)
writeFileSync(markdownPath, table.join('\n') + '\n')
console.log(`${rows.length} files, ${rows.filter(row => row.stated === 'matches').length} agree with the stated values`)
