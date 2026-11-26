import type { MeshData } from '../core/mesh'
import { compileOpenSCAD } from '../language/openscadCompiler'
import { directBodiesScad } from './directBodiesScad'
import type { DirectDocument } from './directModeling'
import { sceneBody } from '../kernel/meshFlatten'
const sameNumbers = (a: ArrayLike<number>, b: ArrayLike<number>) =>
  a.length === b.length && Array.from(a).every((value, index) => Object.is(value, b[index]))
const sameMesh = (
  a: { positions: ArrayLike<number>; indices: ArrayLike<number> },
  b: { positions: ArrayLike<number>; indices: ArrayLike<number> } | undefined,
) => !!b && sameNumbers(a.positions, b.positions) && sameNumbers(a.indices, b.indices)
/** Replace only authored top-level calls owning changed bodies; keep declarations/comments intact. */
export function patchMainSource(source: string, meshes: MeshData[], result: DirectDocument): string {
  const roots = compileOpenSCAD(source).filter(s => s.type === 'call')
  const ownership = meshes.map(mesh => {
    const refs = mesh.provenance.map(r => r.source).filter(r => r !== null)
    const candidates = roots.filter(root => refs.length > 0 && refs.every(r => r.start >= root.p && r.end <= root.end))
    return candidates.length === 1 ? candidates[0] : null
  })
  const old = meshes.map(sceneBody),
    byId = new Map(result.bodies.map(b => [b.id, b]))
  const changed = old.map((b, i) => ({ b, i })).filter(({ b }) => !sameMesh(b.mesh, byId.get(b.id)?.mesh))
  const affected = new Set(
    changed.map(({ i }) => {
      const root = ownership[i]
      if (!root)
        throw Error(
          'Cannot safely map this body to a source expression. Export the result instead of replacing unrelated source.',
        )
      return root
    }),
  )
  const edits = [...affected]
    .map(root => ({
      start: root.p,
      end: root.end,
      text: directBodiesScad({
        version: 1,
        sketches: [],
        bodies: old
          .filter((_, i) => ownership[i] === root)
          .flatMap(b => {
            const next = byId.get(b.id)
            return next ? [next] : []
          }),
      }),
    }))
    .sort((a, b) => b.start - a.start)
  let output = source
  for (const edit of edits) output = output.slice(0, edit.start) + edit.text + output.slice(edit.end)
  const added = result.bodies.filter(b => !old.some(o => o.id === b.id))
  if (added.length) output += '\n' + directBodiesScad({ version: 1, sketches: [], bodies: added })
  return output
}
const TRANSLATE_PREFIX_RE =
  /^(\s*)translate\s*\(\s*\[\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*\]\s*\)\s*/
const roundCoord = (n: number) => Number(n.toFixed(4))
/**
 * When every selected mesh maps cleanly to a standalone top-level OpenSCAD call (and no
 * unselected mesh shares those calls), wrap or update `translate([dx, dy, dz])` without
 * destroying parametric expressions; returns `null` for loop/conditional/Rush scenes.
 */
export function wrapMoveInOpenScadSource(
  source: string,
  meshes: readonly MeshData[],
  indices: readonly number[],
  delta: readonly [number, number, number],
): string | null {
  const [dx, dy, dz] = delta
  if (!indices.length || (!dx && !dy && !dz)) return null
  let roots: ReturnType<typeof compileOpenSCAD>
  try {
    roots = compileOpenSCAD(source).filter(s => s.type === 'call')
  } catch {
    return null
  }
  if (!roots.length) return null
  const ownership = meshes.map(mesh => {
    const refs = mesh.provenance.map(r => r.source).filter((r): r is NonNullable<typeof r> => r !== null)
    const candidates = roots.filter(root => refs.length > 0 && refs.every(r => r.start >= root.p && r.end <= root.end))
    return candidates.length === 1 ? candidates[0]! : null
  })
  const selectedSet = new Set(indices)
  const targetRoots = new Set<NonNullable<(typeof ownership)[number]>>()
  for (const i of selectedSet) {
    const root = ownership[i]
    if (!root) return null
    targetRoots.add(root)
  }
  for (let i = 0; i < meshes.length; i++) {
    if (!selectedSet.has(i) && ownership[i] && targetRoots.has(ownership[i]!)) return null
  }
  const edits = [...targetRoots]
    .map(root => {
      const original = source.slice(root.p, root.end)
      const match = TRANSLATE_PREFIX_RE.exec(original)
      if (match) {
        const nx = roundCoord(Number(match[2]) + dx)
        const ny = roundCoord(Number(match[3]) + dy)
        const nz = roundCoord(Number(match[4]) + dz)
        const rest = original.slice(match[0].length)
        return {
          start: root.p,
          end: root.end,
          text: !nx && !ny && !nz ? `${match[1]}${rest}` : `${match[1]}translate([${nx}, ${ny}, ${nz}]) ${rest}`,
        }
      }
      const leading = /^\s*/.exec(original)?.[0] ?? ''
      return {
        start: root.p,
        end: root.end,
        text: `${leading}translate([${roundCoord(dx)}, ${roundCoord(dy)}, ${roundCoord(dz)}]) ${original.slice(leading.length)}`,
      }
    })
    .sort((a, b) => b.start - a.start)
  let output = source
  for (const edit of edits) output = output.slice(0, edit.start) + edit.text + output.slice(edit.end)
  return output
}
export interface SourceEdit {
  before: string
  after: string
}
export interface SourceHistory {
  past: SourceEdit[]
  future: SourceEdit[]
}
export function restoreSourceHistory(text: string | null, current: string): SourceHistory {
  try {
    const d = JSON.parse(text ?? '')
    if (!Array.isArray(d.past) || !Array.isArray(d.future) || JSON.stringify(d).length > 2_000_000) throw Error()
    const valid = (v: unknown): v is SourceEdit =>
      !!v && typeof (v as SourceEdit).before === 'string' && typeof (v as SourceEdit).after === 'string'
    if (!d.past.every(valid) || !d.future.every(valid)) throw Error()
    if (
      d.past.some((e: SourceEdit, i: number) => i > 0 && d.past[i - 1].after !== e.before) ||
      d.future.some((e: SourceEdit, i: number) => i > 0 && d.future[i - 1].before !== e.after)
    )
      throw Error()
    if ((d.past.length && d.past.at(-1).after !== current) || (d.future.length && d.future.at(-1).before !== current))
      throw Error()
    return d
  } catch {
    return { past: [], future: [] }
  }
}
export function boundedSourceHistory(d: SourceHistory): SourceHistory {
  const out = { past: [...d.past], future: [...d.future] }
  while (out.past.length + out.future.length > 80 || JSON.stringify(out).length > 2_000_000) {
    if (out.past.length) out.past.shift()
    else if (out.future.length) out.future.shift()
    else break
  }
  return out
}
