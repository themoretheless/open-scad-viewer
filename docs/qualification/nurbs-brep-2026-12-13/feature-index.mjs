// The Markdown feature plan is the only list of tasks. Rebuild the local,
// read-only viewer and the spreadsheet export from the repository root.
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const directory = dirname(fileURLToPath(import.meta.url))
const root = resolve(directory, '../../..')
const plan = resolve(root, 'docs/design/nurbs-feature-delivery-2026-12-13.md')
const output = resolve(root, 'output/qualification/nurbs-brep-2026-12-13')
const states = ['Проверено', 'Частично', 'Отказ', 'Потеря', 'В очереди']
const link = /\[([^\]]+)\]\(([^)]+)\)/g
const plain = text => text.replace(link, '$1').replaceAll('`', '')
const ids = (prefix, n) => Array.from({length:n}, (_, i) => prefix + String(i + 1).padStart(2, '0'))

function sources(input, prefix) {
  const values = []
  for (const code of input.split(', ').filter(Boolean)) {
    const [lo, hi = lo] = code.split('–')
    for (const part of [lo, hi]) assert(new RegExp('^' + prefix + '[0-9]{2}$').test(part), part)
    assert(+lo.slice(prefix.length) <= +hi.slice(prefix.length), code)
    for (let i = +lo.slice(prefix.length); i <= +hi.slice(prefix.length); i++) values.push(prefix + String(i).padStart(2, '0'))
  }
  return values
}

export function parseFeatures(markdown) {
  const rows = new Map(), families = new Map(), groups = []
  let group
  for (const line of markdown.split('\n')) {
    const heading = line.match(/^## (\d+)\. (.+) · (P[012])$/)
    if (heading) {
      group = { number: heading[1], title: heading[2], priority: heading[3] }
      groups.push(group)
    }
    if (!line.startsWith('| T')) continue
    const [id, ...fields] = line.split('|').slice(1, -1).map(field => field.trim())
    if (/^T\d{2}$/.test(id)) {
      assert(!families.has(id) && fields.length === 4, id)
      const [rhino, shapr, plasticity, kernel] = fields
      families.set(id, { rhino, shapr, plasticity, kernel, codes: [
        ...sources(rhino, 'R'), ...sources(shapr, 'S'), ...sources(kernel, 'K'),
        ...sources(plasticity.split(', ').filter(code => code.startsWith('G-')).join(', '), 'G-')] })
      continue
    }
    assert(group && /^T\d{2}\.\d+$/.test(id) && !rows.has(id), 'Duplicate or invalid task ' + id)
    const [feature, implementation, dependencies, acceptance, state] = fields
    assert(fields.length === 5 && fields.every(Boolean) && states.includes(state), id)
    const needs = dependencies === '—' ? [] : dependencies.split(', ')
    assert.equal(needs.length, new Set(needs).size, id)
    const links = Array.from(implementation.matchAll(link), ([, text, target]) => {
      const path = resolve(dirname(plan), target)
      assert(!relative(root, path).startsWith('..') && existsSync(path), target)
      return [text, relative(output, path).replaceAll('\\', '/')]
    })
    assert(links.length, 'Missing code link ' + id)
    rows.set(id, {id, ...group, feature: plain(feature), implementation: plain(implementation),
      links, needs, acceptance: plain(acceptance), state, enables: []})
  }
  const familyIds = ids('T', 11)
  assert.deepEqual([...families.keys()].sort(), familyIds)
  assert.deepEqual([...new Set([...rows.keys()].map(id => id.split('.')[0]))].sort(), familyIds)
  const codes = [...new Set([...families.values()].flatMap(family => family.codes))]
  assert.deepEqual(codes.sort(), [...ids('G-', 5), ...ids('K', 15), ...ids('R', 12), ...ids('S', 24)])
  const visiting = new Set(), seen = new Set()
  function visit(id) {
    if (seen.has(id)) return
    assert(rows.has(id), 'Unknown dependency ' + id)
    assert(!visiting.has(id), 'Dependency cycle at ' + id)
    visiting.add(id)
    const task = rows.get(id)
    task.references = families.get(id.split('.')[0])
    for (const dep of task.needs) {
      visit(dep)
      rows.get(dep).enables.push(id)
    }
    task.pending = task.needs.filter(dep => rows.get(dep).state !== states[0])
    assert(!task.pending.length || task.state !== states[0], 'Premature completion ' + id)
    visiting.delete(id)
    seen.add(id)
  }
  for (const id of rows.keys()) visit(id)
  assert(groups.every(g => [...rows.values()].some(r => r.number === g.number)))
  return {rows:[...rows.values()], groups, states}
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const data = parseFeatures(readFileSync(plan, 'utf8'))
  const template = readFileSync(resolve(directory, 'feature-template.html'), 'utf8')
  const file = resolve(output, 'features.html')
  assert.equal(template.split('<!--PLAN-->').length, 2)
  mkdirSync(output, {recursive:true})
  writeFileSync(file, template.replace('<!--PLAN-->', () => JSON.stringify(data).replaceAll('<', '\\u003c')))
  const csv = [['Задача','Приоритет','Группа','Состояние','Функция','Реализация','Зависит от','Открывает',
    'Приёмка','Rhino','Shapr3D','Plasticity','Parasolid','Код']]
  for (const r of data.rows) {
    const f = r.references
    csv.push([r.id,r.priority,r.title,r.state,r.feature,r.implementation,r.needs.join(', '),r.enables.join(', '),
      r.acceptance,f.rhino,f.shapr,f.plasticity,f.kernel,r.links.map(([,path])=>relative(root,resolve(output,path))).join(', ')])
  }
  const cell = value => '"' + value.replaceAll('"','""') + '"'
  writeFileSync(resolve(output, 'features.csv'), '\uFEFF' + csv.map(line => line.map(cell).join(',')).join('\r\n') + '\r\n')
  console.log(file, data.rows.length, 'tasks', Object.fromEntries(states.map(s => [s,data.rows.filter(r=>r.state===s).length])))
}
