// Resolve the *complete* public path, not just the last name. A module
// may re-export a private implementation or a type from another crate.
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync, existsSync } from 'node:fs'
import { resolve, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const file = resolve(root, 'docs/design/nurbs-catalog.json')
const catalog = JSON.parse(readFileSync(file, 'utf8'))
const reuse = process.env.OSV_CATALOG_RUSTDOC
const dir = resolve(reuse || resolve(root, 'crates/target/doc'))
const libraries = new Map()
const supported = new Set([
  'nurbs_core',
  'nurbs_numerics',
  'nurbs_foundation',
  'nurbs_geometry',
  'nurbs_intersect',
  'brep_core',
  'brep_topology',
  'cad_step',
  'geometry_bridge',
])
function load(crate) {
  if (libraries.has(crate)) return libraries.get(crate)
  if (!supported.has(crate)) throw Error('Unknown catalog crate ' + crate)
  const json = resolve(dir, crate + '.json')
  if (!reuse)
    execFileSync(
      'cargo',
      [
        'rustdoc',
        '--manifest-path',
        'crates/Cargo.toml',
        '--locked',
        '--target-dir',
        resolve(dir, '..'),
        '-p',
        crate.replaceAll('_', '-'),
        '--lib',
        '--',
        '-Zunstable-options',
        '--document-hidden-items',
        '--output-format',
        'json',
      ],
      { cwd: root, stdio: 'inherit' },
    )
  const { root: entry, index, paths } = JSON.parse(readFileSync(json, 'utf8'))
  if (index[entry]?.name !== crate) throw Error('Wrong rustdoc crate ' + json)
  // Retain only the exports instead of pinning every signature, blanket
  // impl and documentation block in memory across all the packages.
  const nodes = new Map()
  const add = (out, name, id) => {
    if (id == null || !name) return
    if (!out.has(name)) out.set(name, new Set())
    out.get(name).add(id)
  }
  for (const { id, name, inner, span, crate_id } of Object.values(index)) {
    if (crate_id !== 0) continue
    if (inner.function && span) {
      const path = relative(root, resolve(root, 'crates', span.filename)).replaceAll('\\', '/')
      nodes.set(id, { name, path, line: span.begin[0] })
      continue
    }
    const type = inner.struct ?? inner.enum ?? inner.union
    if (!inner.module && !type && !inner.type_alias) continue
    const children = new Map(),
      globs = []
    for (const childId of inner.module?.items ?? []) {
      const child = index[childId]
      if (child?.visibility !== 'public') continue
      const imp = child.inner.use
      if (imp?.is_glob) {
        if (imp.id != null) globs.push(imp.id)
      } else if (imp) add(children, imp.name, imp.id)
      else add(children, child.name, child.id)
    }
    for (const implId of type?.impls ?? []) {
      const impl = index[implId]?.inner.impl
      if (!impl || impl.trait) continue
      for (const methodId of impl.items) {
        const method = index[methodId]
        if (method?.visibility === 'public' && method.inner.function) add(children, method.name, method.id)
      }
    }
    const underlying = inner.type_alias?.type?.resolved_path?.id
    if (underlying != null) globs.push(underlying)
    nodes.set(id, { name, children, globs })
  }
  for (const [id, p] of Object.entries(paths)) {
    if (p.crate_id !== 0 && supported.has(p.path[0])) nodes.set(Number(id), { external: p.path })
  }
  const result = { entry, nodes }
  libraries.set(crate, result)
  return result
}

function search(crate, id, keys, seen = new Set()) {
  const { entry, nodes } = load(crate)
  id ??= entry
  const tag = crate + '#' + id + '::' + keys.join('::')
  if (seen.has(tag) || seen.size > 2048) return []
  seen.add(tag)
  const node = nodes.get(id)
  if (!node) return []
  if (node.external) {
    const [dest, ...path] = node.external
    return search(dest, null, [...path, ...keys], seen)
  }
  if (!keys.length) return node.path ? [node] : []
  if (!node.children) return []
  const [key, ...rest] = keys
  const explicit = node.children.get(key)
  if (explicit) return [...explicit].flatMap(next => search(crate, next, rest, seen))
  return node.globs.flatMap(next => search(crate, next, keys, seen))
}

const missing = [],
  wrong = [],
  updated = []
let checked = 0
for (const row of catalog.figures) {
  if (row.status === 'planned') continue
  const [crate, ...names] = row.nativeApi.split('::')
  const targets = search(crate, null, names)
  if (targets.length !== 1) {
    missing.push({ id: row.id, api: row.nativeApi, matches: targets.length })
    continue
  }
  const [{ path, line, name }] = targets
  if (!path.startsWith('crates/') || !path.endsWith('.rs') || !existsSync(resolve(root, path))) {
    missing.push({ id: row.id, api: row.nativeApi, path })
    continue
  }
  checked++
  if (!row.evidence.includes(path)) {
    if (!process.argv.includes('--fix-evidence')) wrong.push({ id: row.id, api: row.nativeApi, path, line, name })
    else {
      const insert = row.evidence.findIndex(p => !p.endsWith('.rs') || p.includes('/tests/'))
      row.evidence.splice(insert === -1 ? row.evidence.length : insert, 0, path)
      updated.push(row.id)
    }
  }
}
if (updated.length) writeFileSync(file, JSON.stringify(catalog, null, 2) + '\n')
console.log(
  JSON.stringify({ checked, crates: [...libraries.keys()], updated: updated.length, missing, wrong }, null, 2),
)
if (wrong.length || missing.length) process.exitCode = 1
