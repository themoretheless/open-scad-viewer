import type { StepPmiLayout, StepPmiReport, StepPmiRequest, StepPmiResult } from './cadStepPmi'
import { stepPmi } from './cadStepPmi'
import { importDirectStepV10, type DirectStepV10Import } from './cadNurbsStep'
import { importLargeStepAssembly } from './cadStepRouting'
import { tessellateNurbsBrep, type NurbsBrep } from './geometry/brep/core'
import { preflightStepInput } from '../language/parserInputBudgets'

export interface StepPmiMesh {
  positions: number[]
  indices: number[]
  owners: number[]
}
/** `shared`: an assembly beyond one model, whose repeated parts were read once. */
export type StepPmiReply = StepPmiResult & { mesh?: StepPmiMesh; shared?: true }

/** Display is optional. An unavailable mesh never invalidates the STEP graph. */
function pickingMesh(model: NurbsBrep, faceIds: readonly string[]): { mesh?: StepPmiMesh } {
  if (model.faces.length > 512 || model.edges.length > 4096) return {}
  try {
    const { positions, indices, topologyFaceIds: ids } = tessellateNurbsBrep(model, 6)
    if (!ids?.length || ids.length * 3 !== indices.length || ids.length > 6000) return {}
    const index = new Map(faceIds.map((id, i) => [id, i]))
    const owners = ids.map(id => index.get(id) ?? -1)
    // Never bind by mesh order.
    return owners.includes(-1)
      ? {}
      : { mesh: { positions: Array.from(positions), indices: Array.from(indices), owners } }
  } catch {
    return {}
  }
}

function largeAssembly(text: string): StepPmiReply | undefined {
  const { retainedModel, pmi } = importLargeStepAssembly(text) ?? {}
  const faceIds = retainedModel?.topologyIds?.faces
  if (!pmi || !retainedModel || !faceIds) return
  const {
    tolerances = [],
    datumFeatures = [],
    dimensions = [],
    presentationPolylines = [],
    diagnostics = [],
  } = pmi.pmi ?? {}
  const status = pmi.error
    ? 'unresolved'
    : tolerances.length || datumFeatures.length || dimensions.length
      ? 'semantic'
      : presentationPolylines.length
        ? 'presentation-only'
        : diagnostics.length
          ? 'unresolved'
          : 'empty'
  return {
    report: {
      schema: 'step-bound-pmi/1',
      graphIdentity: '',
      status,
      units: 'mm',
      faceIds: [...faceIds],
      pmi: pmi.pmi,
      error: pmi.error,
      permitsTopologyChange: false,
    },
    text: null,
    shared: true,
    ...pickingMesh(retainedModel, faceIds),
  }
}

function readDocument(text: string) {
  try {
    return importDirectStepV10(text)
  } catch (error) {
    const large = (error as { code?: string }).code === 'BREP_RESOURCE_LIMIT' && largeAssembly(text)
    if (!large) throw error
    return large
  }
}
export function runStepPmi(request: StepPmiRequest): StepPmiReply {
  if (request.action !== 'read') return stepPmi(request)
  preflightStepInput(request.text)
  const read = readDocument(request.text)
  if ('shared' in read) return read
  const { pmi: report, model, document } = read as DirectStepV10Import
  if (!report || report.graphIdentity !== document.graphIdentity) throw Error('Missing STEP annotation report')
  return { report, text: null, ...pickingMesh(model, report.faceIds) }
}

type Point = [number, number, number]
export type Projection = 'iso' | 'xy' | 'xz' | 'yz'
function project([x, y, z]: Point, mode: Projection) {
  switch (mode) {
    case 'xy':
      return [x, -y, z]
    case 'xz':
      return [x, -z, -y]
    case 'yz':
      return [y, -z, x]
    default:
      return [(x - y) * Math.SQRT1_2, (x + y - 2 * z) / Math.sqrt(6), x + y + z]
  }
}
function sample(m: StepPmiMesh, k: number): Point {
  return [m.positions[k * 3]!, m.positions[k * 3 + 1]!, m.positions[k * 3 + 2]!]
}

/** Display-only orthographic projection. Each selectable triangle inherits
 * the persistent face ID supplied by the tessellator. */
export function pmiDrawing(
  report: StepPmiReport,
  mesh: StepPmiMesh | undefined,
  mode: Projection,
  withLabels: boolean,
) {
  let xmin = Infinity,
    ymin = Infinity,
    xmax = -Infinity,
    ymax = -Infinity
  const map = (p: Point) => {
    const [x, y, d] = project(p, mode) as Point
    xmin = Math.min(xmin, x)
    ymin = Math.min(ymin, y)
    xmax = Math.max(xmax, x)
    ymax = Math.max(ymax, y)
    return { x, y, d }
  }
  const pts = mesh ? Array.from({ length: mesh.positions.length / 3 }, (_, i) => map(sample(mesh, i))) : []
  const areas =
    mesh?.owners
      .map((face, i) => {
        const [a, b, c] = [0, 1, 2].map(j => pts[mesh.indices[3 * i + j]!]!) as [
          (typeof pts)[number],
          (typeof pts)[number],
          (typeof pts)[number],
        ]
        return {
          i,
          face,
          d: a.d + b.d + c.d,
          path: 'M' + a.x + ' ' + a.y + 'L' + b.x + ' ' + b.y + ' ' + c.x + ' ' + c.y + 'Z',
        }
      })
      .sort((a, b) => a.d - b.d) ?? []
  const lines = withLabels
    ? (report.pmi?.presentationPolylines ?? []).slice(0, 4096).map(l => ({
        id: l.sourceEntity,
        points: l.points
          .map(p => {
            const { x, y } = map(p)
            return x + ',' + y
          })
          .join(' '),
      }))
    : []
  const size = Math.max(xmax - xmin, ymax - ymin, 1e-6)
  if (![xmin, ymin, xmax, ymax, size].every(Number.isFinite)) return null
  const pad = size * 0.05
  return { areas, lines, box: [xmin - pad, ymin - pad, xmax - xmin + 2 * pad, ymax - ymin + 2 * pad].join(' ') }
}

export interface PmiBindingStatus {
  readonly entity: number
  readonly role: 'tolerance' | 'datum'
  readonly faceId: string
  readonly bound: boolean
  readonly hasPresentation: boolean
}

/** Distinguish geometric face bindings, graphical presentation and semantic PMI entries. */
export function inspectPmiBindings(report: StepPmiReport): {
  readonly entries: readonly PmiBindingStatus[]
  readonly lost: readonly PmiBindingStatus[]
} {
  const knownFaces = new Set(report.faceIds)
  const presented = new Set(
    (report.pmi?.presentationPolylines ?? [])
      .map(line => line.semanticEntity)
      .filter((entity): entity is number => entity !== null),
  )
  const entries: PmiBindingStatus[] = []
  if (report.pmi) {
    for (const tolerance of report.pmi.tolerances) {
      entries.push({
        entity: tolerance.entity,
        role: 'tolerance',
        faceId: tolerance.faceId,
        bound: knownFaces.has(tolerance.faceId),
        hasPresentation: presented.has(tolerance.entity),
      })
    }
    for (const datum of report.pmi.datumFeatures) {
      entries.push({
        entity: datum.entity,
        role: 'datum',
        faceId: datum.faceId,
        bound: knownFaces.has(datum.faceId),
        hasPresentation: presented.has(datum.entity),
      })
    }
  }
  return { entries, lost: entries.filter(entry => !entry.bound) }
}

/** Suggested leader anchors are mesh nodes. The author may edit each
 * coordinate before requesting a labelled copy. */
export function suggestStepLayouts(report: StepPmiReport, mesh: StepPmiMesh, height: number): StepPmiLayout[] {
  if (!report.pmi || !Number.isFinite(height) || height <= 0) return []
  const byId = new Map<string, Point>()
  let x = -Infinity,
    y = Infinity,
    z = -Infinity
  for (let i = 0; i < mesh.indices.length; i++) {
    const pt = sample(mesh, mesh.indices[i]!)
    const id = report.faceIds[mesh.owners[Math.floor(i / 3)]!]!
    if ((byId.get(id)?.[0] ?? -Infinity) < pt[0]) byId.set(id, pt)
    x = Math.max(x, pt[0])
    y = Math.min(y, pt[1])
    z = Math.max(z, pt[2])
  }
  const records = [...report.pmi.tolerances, ...report.pmi.datumFeatures]
  if (records.some(r => !byId.has(r.faceId))) return []
  return records.map((r, i) => ({
    entity: r.entity,
    anchorMm: [...byId.get(r.faceId)!],
    frameOriginMm: [x + 4 * height, y + 3 * height * i, z],
  }))
}
