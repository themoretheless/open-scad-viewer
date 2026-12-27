import type { DirectBody, DirectDocument, DirectGroup } from '../app/directModeling'
import { identityGroupPlacement } from '../app/directGroupPlacement'
import { composePlacements, isIdentityPlacement, relativePlacement } from '../app/placementRelations'
import { MAX_DIRECT_INSTANCES } from '../app/directModeling'
import type { RoutedStepImport } from './cadStepRouting'
import type { DirectStepAssemblyNode } from './cadNurbsStep'
import { displayImportedBrep, type NurbsBrep } from './geometry/brep'
import { kernelPart } from './geometry/kernelWatch'
import { callGeometryRust } from './geometry/kernel'

const MAX_GROUPS = 64
const MAX_INDEPENDENT = 200
export const GROUPS_DROPPED = `STEP assembly has more than ${MAX_GROUPS} groups;`

/** Names that a writer generated for the occurrence and that say less than the product name. */
const generated = (name: string) => !name || /^(?:NAUO|=>|NEXT_ASSEMBLY_USAGE_OCCURRENCE)|^\d+$/i.test(name)

function uniqueName(wanted: string, taken: Set<string>) {
  const base = wanted.slice(0, 100)
  let name = base
  for (let i = 2; taken.has(name); i++) name = `${base.slice(0, 90)} (${i})`
  taken.add(name)
  return name
}

export interface StepAssemblyParts {
  readonly bodies: DirectBody[]
  readonly groups: DirectGroup[]
  readonly notes: string[]
}

/**
 * Bodies, linked copies and groups of an imported assembly. Undefined when the file has no
 * assembly tree or its parts do not fit into one document; the import then stays one body.
 */
export function stepAssemblyParts(imported: RoutedStepImport, document: DirectDocument): StepAssemblyParts | undefined {
  const model = imported.retainedModel
  const nodes = imported.sceneTree?.assembly
  if (!model || !nodes || nodes.length < 2 || imported.lod0) return
  const owned = nodes.flatMap(node => node.bodies)
  // A large assembly names one model body from every occurrence of its part.
  const shared = imported.bodies.length === 0
  const distinct = new Set(owned).size
  if (distinct !== model.bodies.length || (!shared && distinct !== owned.length)) return

  const products = new Map(imported.sceneTree!.products.map(product => [product.entity, product]))
  const label = (node: DirectStepAssemblyNode) => {
    const product = node.productEntity === null ? undefined : products.get(node.productEntity)
    const name = node.name.trim()
    return (generated(name) ? product?.name.trim() || product?.shapeName?.trim() || name : name) || 'STEP'
  }
  const parents = new Set(nodes.map(node => node.parent))
  const world: number[][][] = []
  const groups: DirectGroup[] = []
  const names = new Set([
    ...(document.groups ?? []).map(group => group.name),
    ...document.bodies.flatMap(body => (body.group ? [body.group] : [])),
  ])
  // The group that holds the content of each node; the root is the document itself.
  const holder: (string | undefined)[] = []
  const bodies: DirectBody[] = []
  const owners: number[] = []
  nodes.forEach((node, index) => {
    const parent = node.parent
    world.push(parent === null ? identityGroupPlacement() : composePlacements(world[parent]!, node.placement))
    const outer = parent === null ? undefined : holder[parent]
    if (parent === null || (node.bodies.length === 1 && !parents.has(index))) {
      holder.push(outer)
    } else {
      const name = uniqueName(label(node), names)
      groups.push({
        name,
        source: '',
        ...(outer !== undefined ? { parent: outer } : {}),
        ...(isIdentityPlacement(node.placement) ? {} : { matrix: node.placement }),
      })
      holder.push(name)
    }
  })
  // One occurrence of each product stays independent: the one that carries the product's own name.
  // Of the parts that a large assembly shares, the one that stands where the model holds it.
  const definitionKey = (node: DirectStepAssemblyNode) =>
    shared ? node.bodies.join() : `${node.productEntity}/${node.bodies.length}`
  const independentNodes = new Map<string, number>()
  nodes.forEach((node, index) => {
    if ((node.productEntity === null && !shared) || !node.bodies.length) return
    const key = definitionKey(node)
    if (shared) {
      if (!node.repeated) independentNodes.set(key, index)
      return
    }
    const known = independentNodes.get(key)
    const own = (at: number) => label(nodes[at]!) === products.get(node.productEntity!)?.name.trim()
    if (known === undefined || (!own(known) && own(index))) independentNodes.set(key, index)
  })
  if (shared && nodes.some(node => node.bodies.length && !independentNodes.has(definitionKey(node)))) return
  const ids = nodes.map(node => node.bodies.map(() => crypto.randomUUID()))
  nodes.forEach((node, index) => {
    const product = node.productEntity === null ? undefined : products.get(node.productEntity)
    node.bodies.forEach((bodyIndex, position) => {
      const rgba = node.rgba ?? imported.display?.bodies[bodyIndex]?.rgba ?? product?.display.rgba
      const id = ids[index]![position]!
      const name = label(node) + (node.bodies.length > 1 ? ` ${position + 1}` : '')
      const source = independentNodes.get(definitionKey(node)) ?? index
      owners.push(bodyIndex)
      bodies.push({
        id,
        name: name.slice(0, 100),
        mesh: { positions: new Float64Array(), indices: new Uint32Array() },
        ...(holder[index] !== undefined ? { group: holder[index] } : {}),
        ...(rgba
          ? {
              material: {
                name: product?.material?.trim().slice(0, 100) || 'STEP product',
                color:
                  '#' +
                  rgba
                    .slice(0, 3)
                    .map(channel => channel.toString(16).padStart(2, '0'))
                    .join(''),
              },
            }
          : {}),
        ...(source !== index
          ? {
              instance: { sourceId: ids[source]![position]!, matrix: relativePlacement(world[source]!, world[index]!) },
            }
          : {}),
      })
    })
  })

  const linked = bodies.filter(body => body.instance).length
  const present = document.bodies.filter(body => body.instance).length
  const independent = document.sketches.length + document.bodies.length - present + bodies.length - linked
  if (independent > MAX_INDEPENDENT || present + linked > MAX_DIRECT_INSTANCES) return
  const notes: string[] = []
  if ((document.groups?.length ?? 0) + groups.length > MAX_GROUPS) {
    notes.push(`${GROUPS_DROPPED} its parts were imported without them.`)
    groups.length = 0
    for (const body of bodies) delete body.group
  }
  const independentBodies = bodies.flatMap((body, i) => (body.instance ? [] : [{ body, index: owners[i]! }]))
  const { models } = callGeometryRust<{ models: NurbsBrep[] }>('brep_extract_body', {
    model,
    bodyIndices: independentBodies.map(item => item.index),
  })
  const sources = new Map<string, DirectBody>()
  independentBodies.forEach(({ body }, i) => {
    const { positions, indices } = kernelPart(i / models.length, (i + 1) / models.length, () =>
      displayImportedBrep(models[i]!),
    )
    body.brep = models[i]!
    body.mesh = { positions, indices }
    sources.set(body.id, body)
  })
  // The link replaces this geometry with the placed copy when the document is resolved.
  for (const body of bodies) {
    if (!body.instance) continue
    const { brep, mesh } = sources.get(body.instance.sourceId)!
    body.brep = brep!
    body.mesh = mesh
  }
  return { bodies, groups, notes }
}
