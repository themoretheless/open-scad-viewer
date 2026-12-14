// Rebuild a chain of declared freeform operations from the original surfaces.
// Do not infer a carrier, or a clipping side, from a displayed B-rep.
import type { ResolvedRushGraphNurbs } from '../rushGraphNurbs'
import { buildRuledRegions, sliceRuledRegions, type RuledRule, type RuledFootprint } from '../../kernel/geometry/brep'
import type { NurbsSurface } from '../../kernel/nurbsSurface'

type Node = ResolvedRushGraphNurbs['nodes'][number]
type Root = Extract<
  Node,
  { op: 'brep_ruled_ellipse' | 'brep_ruled_trim' | 'brep_ruled_between' | 'brep_ruled_boolean' | 'brep_ruled_slice' }
>

export function evaluateRuledRegions(
  root: Root,
  nodes: ReadonlyMap<string, Node>,
  surface: (id: string) => NurbsSurface,
  maxWork: number,
) {
  const surfaces: NurbsSurface[] = []
  const rules: RuledRule[] = []
  const footprints: RuledFootprint[] = []
  const sheets = new Map<string, number>()
  const steps = new Map<string, number>()
  const visiting = new Set<string>()
  let tolerance: number | undefined
  function chart(id: string) {
    const known = sheets.get(id)
    if (known !== undefined) return known
    if (surfaces.length >= 16) throw Error('Freeform composition requires at most 16 original surfaces')
    const index = surfaces.push(surface(id)) - 1
    sheets.set(id, index)
    return index
  }
  function step(operation: RuledRule['operation'], first: number, second: number) {
    if (rules.length >= 64) throw Error('Freeform composition exceeds 64 operations')
    return rules.push({ operation, first, second }) - 1
  }
  function build(id: string): number {
    const known = steps.get(id)
    if (known !== undefined) return known
    if (visiting.has(id) || visiting.size >= 64) throw Error('Cyclic or excessively deep freeform expression')
    visiting.add(id)
    const n = nodes.get(id)
    let index: number
    switch (n?.op) {
      case 'brep_ruled_solid':
      case 'brep_ruled_between': {
        if (tolerance !== undefined && n.tolerance_mm !== tolerance)
          throw Error('Freeform operands require the same tolerance')
        tolerance = n.tolerance_mm
        const side = n.op === 'brep_ruled_between' ? n.side : 'both'
        const op = side === 'both' ? 'between' : side === 'above' ? 'betweenAbove' : 'betweenBelow'
        index = step(op, chart(n.inputs[0]), chart(n.inputs[1]))
        break
      }
      case 'brep_ruled_ellipse':
      case 'brep_ruled_trim': {
        const stock = build(n.inputs[0])
        if (footprints.length >= 16) throw Error('Freeform composition exceeds 16 footprints')
        const ref = chart(n.inputs[1])
        const profile =
          footprints.push(
            n.op === 'brep_ruled_ellipse'
              ? { surface: ref, center: n.center_uv, axisU: n.axis_u_uv, axisV: n.axis_v_uv }
              : { surface: ref, outer: n.outer, holes: n.holes },
          ) - 1
        const trimmed = step('trim', stock, profile)
        index = n.part === 'remove' ? step('difference', stock, trimmed) : trimmed
        break
      }
      case 'brep_ruled_slice': {
        if (n.part === 'inside' || n.part === 'outside')
          throw Error('The cutting sheet is open and cannot serve as solid material')
        index = step(n.part === 'above' ? 'clipAbove' : 'clipBelow', build(n.inputs[0]), chart(n.inputs[1]))
        break
      }
      case 'brep_ruled_boolean': {
        index = build(n.inputs[0]!)
        for (const input of n.inputs.slice(1)) index = step(n.operation, index, build(input))
        break
      }
      default:
        throw Error('Expected an original freeform construction at ' + id)
    }
    steps.set(id, index)
    visiting.delete(id)
    return index
  }
  if (root.op === 'brep_ruled_slice' && (root.part === 'inside' || root.part === 'outside')) {
    build(root.inputs[0])
    const result = sliceRuledRegions(surfaces, rules, surface(root.inputs[1]), tolerance, maxWork, footprints)
    const { regions, curves, partition } = result
    return {
      model: result[root.part],
      report: {
        regions,
        curves,
        partition,
        part: root.part,
        rules,
        footprints,
        surfaceIds: [...sheets.keys(), root.inputs[1]],
      },
    }
  }
  build(root.id)
  const { model, ...report } = buildRuledRegions(surfaces, rules, tolerance, maxWork, footprints)
  return { model, report: { ...report, rules, footprints, surfaceIds: [...sheets.keys()] } }
}
