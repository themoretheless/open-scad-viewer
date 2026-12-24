import { quoted } from './solidStepStrings'
import { exportMaterializedSolidStepAssembly } from './materializedSolidStepAssembly'
import { orderDirectGroups, validateDirectGroupHierarchy } from '../app/directGroupHierarchy'
import { identityGroupPlacement } from '../app/directGroupPlacement'
import { isIdentityPlacement, isRigidPlacement } from '../app/placementRelations'
import type { DirectDocument } from '../app/directModeling'
import type { NurbsBrep } from './geometry/brep/core'
import { drawingJournals } from './drawingThreads'
import { solidMaterialRgb } from './solidMaterial'

/** Products from the native writer, including variants created by baking scale. */
function bodiesBySharedProduct(text: string, bodies: DirectDocument['bodies']) {
  const productByFormation = new Map(
    [...text.matchAll(/^#(\d+)=PRODUCT_DEFINITION_FORMATION\('1','',#(\d+)\)/gm)].map(([, formation, product]) => [
      formation,
      product,
    ]),
  )
  const productByDefinition = new Map(
    [...text.matchAll(/^#(\d+)=PRODUCT_DEFINITION\('design','',#(\d+),#/gm)].map(([, definition, formation]) => [
      definition,
      productByFormation.get(formation),
    ]),
  )
  const byProduct = new Map<string, DirectDocument['bodies'][number]>()
  for (const [, index, definition] of text.matchAll(
    /^#\d+=NEXT_ASSEMBLY_USAGE_OCCURRENCE\('gear-occurrence-(\d+)','Gear occurrence \d+','',#\d+,#(\d+),/gm,
  )) {
    const product = productByDefinition.get(definition)
    const body = bodies[Number(index)]
    if (product && body && (!byProduct.has(product) || !body.instance)) byProduct.set(product, body)
  }
  return byProduct
}

/** Attach Solid identifiers to the native writer's flat assembly records. */
function labelSharedAssembly(text: string, bodies: DirectDocument['bodies']) {
  const byProduct = bodiesBySharedProduct(text, bodies)
  return text.replace(
    /^(#(\d+)=)(?:PRODUCT\('(?:model|gear-\d+)','(?:model|Gear \d+)'|PRODUCT\('planet-set','Planet gear set'|NEXT_ASSEMBLY_USAGE_OCCURRENCE\('gear-occurrence-(\d+)','Gear occurrence \d+')/gm,
    (record, prefix: string, product: string, occurrence: string | undefined) => {
      if (occurrence !== undefined) {
        const body = bodies[Number(occurrence)]!
        return prefix + `NEXT_ASSEMBLY_USAGE_OCCURRENCE(${quoted(body.id)},${quoted(body.name)}`
      }
      if (record.includes("'planet-set'")) return prefix + "PRODUCT('solid-scene','Solid scene'"
      const body = byProduct.get(product)
      return body ? prefix + `PRODUCT(${quoted(body.id)},${quoted(body.name)}` : record
    },
  )
}

/** Current Solid hierarchy: root → groups → bodies, including all hidden bodies.
 * Sketches/curves/surfaces are refused rather than silently omitted.
 */
export async function writeStepAssembly(
  snapshot: DirectDocument,
  currentBody: (body: DirectDocument['bodies'][number]) => NurbsBrep,
): Promise<string> {
  if (snapshot.sourceBodies?.length)
    throw Error('STEP assembly cannot yet transfer exact source Body restrictions. Keep the native document.')
  if (!snapshot.bodies.length) throw Error('STEP assembly requires at least one body.')
  if (new Set(snapshot.bodies.map(body => body.id)).size !== snapshot.bodies.length)
    throw Error('STEP assembly requires unique body IDs.')
  if (snapshot.sketches.length || snapshot.curves?.length || snapshot.surfaces?.length)
    throw Object.assign(
      Error(
        'STEP assembly currently requires a body-only document. Export sketches separately as SVG and remove auxiliary curves/surfaces from a copy.',
      ),
      { code: 'DIRECT_STEP_ASSEMBLY_CONTENT' },
    )
  const missing = snapshot.bodies.filter(body => !body.brep && !body.exactFullRound)
  if (missing.length) throw Error(`STEP assembly requires exact B-rep geometry: ${missing.map(b => b.name).join(', ')}`)
  for (const body of snapshot.bodies) {
    if (!body.exactFullRound) continue
    body.brep = currentBody(body)
    delete body.exactFullRound
  }
  const { exportDirectStepV9, exportSharedStepAssembly } = await import('./cadNurbsStep')
  const { stepThreads } = await import('./stepThreads')
  const journals = new Map(drawingJournals(snapshot, snapshot.bodies).map(row => [row.bodyId, row]))
  const attributesOf = (body: DirectDocument['bodies'][number]) => stepThreads(journals.get(body.id), body.brep!)
  validateDirectGroupHierarchy(snapshot.groups ?? [])
  // Parents first: the native writer places each group in the frame of an earlier one.
  const groupNames = orderDirectGroups(
    new Set([
      ...(snapshot.groups ?? []).map(group => group.name),
      ...snapshot.bodies.flatMap(body => (body.group ? [body.group] : [])),
    ]),
    snapshot.groups,
  ).map(group => group.name)
  const saved = new Map((snapshot.groups ?? []).map(group => [group.name, group]))
  const framed = (snapshot.groups ?? []).some(group => group.matrix && !isIdentityPlacement(group.matrix))
  if (framed || snapshot.bodies.some(body => body.instance)) {
    const definitions = snapshot.bodies.filter(body => !body.instance)
    const indices = new Map(definitions.map((body, i) => [body.id, i]))
    const identity = identityGroupPlacement()
    const placements = snapshot.bodies.map(body => ({
      definition: indices.get(body.instance?.sourceId ?? body.id) ?? -1,
      transform: body.instance?.matrix ?? identity,
    }))
    let shared: string | undefined
    try {
      const materialCount = snapshot.bodies.filter(body => body.material).length
      const hierarchy =
        groupNames.length || materialCount
          ? {
              groups: groupNames,
              groupParents: groupNames.map(name => {
                const parent = saved.get(name)?.parent
                return parent === undefined ? null : groupNames.indexOf(parent)
              }),
              // A scaled or sheared frame has no STEP form; its content keeps world positions.
              groupPlacements: groupNames.map(name => {
                const matrix = saved.get(name)?.matrix
                return matrix && isRigidPlacement(matrix) ? matrix : identity
              }),
              ...(materialCount > 0 && {
                colours: snapshot.bodies.map(({ material }) =>
                  material ? { name: material.name, rgb: solidMaterialRgb(material.color) } : null,
                ),
              }),
              parents: snapshot.bodies.map(body => (body.group ? groupNames.indexOf(body.group) : null)),
            }
          : undefined
      const text = exportSharedStepAssembly(
        definitions.map(body => body.brep!),
        placements,
        hierarchy,
        snapshot.units,
        definitions.map(attributesOf),
      )
      // Older kernels accept unknown request fields and can return a flat assembly.
      const retainsColours =
        !materialCount || (text.match(/^#\d+=PRESENTATION_STYLE_BY_CONTEXT\(/gm)?.length ?? 0) === materialCount
      if (
        retainsColours &&
        (!hierarchy || (text.match(/^#\d+=PRODUCT\('group-\d+',/gm)?.length ?? 0) === groupNames.length)
      )
        shared = text
    } catch {
      // Open shells, shear and other unsupported placements can still export
      // through the independently materialized current bodies below.
    }
    if (shared) {
      const labeledGroups = shared.replace(
        /^(#\d+=(?:PRODUCT|NEXT_ASSEMBLY_USAGE_OCCURRENCE)\()'group-(\d+)'/gm,
        (_, prefix: string, index: string) => prefix + quoted('group:' + groupNames[Number(index)]),
      )
      return labelSharedAssembly(labeledGroups, snapshot.bodies)
    }
  }
  return exportMaterializedSolidStepAssembly(snapshot, groupNames, exportDirectStepV9, attributesOf)
}
