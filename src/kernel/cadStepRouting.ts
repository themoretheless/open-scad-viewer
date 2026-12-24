import { importFacetedStep, importTessellatedStepV10, type StepTessellatedPresentation } from './cadStep'
import { DirectInputError } from '../i18n/kernelErrors'
import {
  exportDirectStepV9,
  exportDirectStepV10,
  importDirectStepV10,
  importDirectStepScene,
  type DirectStepV10Document,
  type DirectStepSceneTree,
  type DirectStepDisplay,
  type DirectStepSceneProduct,
  type StepRgba,
} from './cadNurbsStep'
import { uncheckedStepConformance, type StepSemanticConformance } from './cadStepConformance'
import { tessellateNurbsBrep, type NurbsBrep } from './geometry/brep'
import { inspectNurbsBrep } from './geometry/brep'
import type { DirectBody } from '../app/directModeling'
import type { DocumentLengthUnit } from '../app/documentUnits'
import { storageGet, storageRemove, storageSet } from '../core/safeStorage'
import type { CachedStepLod0Import } from '../exchange/stepLod0Cache'
import { importProtocolGeometry, retainedName, retainedRoute, type RetainedRoute } from './stepProtocolGeometry'
import { scanStepPart21 } from '../language/parserInputBudgets'
import {
  isStepReplica,
  readStepReplica,
  replicaDiagnostics,
  retainedPreview,
  replicaCacheKeys,
} from './stepReplicaDisplay'

export type StepRoute = RetainedRoute | 'faceted-brep' | 'tessellated-shape' | 'semantic-csg' | 'unsupported-product'
export interface StepCapabilityReport {
  route: StepRoute
  retained: boolean
  trimRepairs?: import('./cadAnalyticStep').CadTrimRepair[]
  refusalBoundary: string[]
  identityLoss: string[]
  metadataLoss: string[]
  definitionIdentities: string[]
  occurrenceIdentities: string[]
  productHierarchy: string[]
  externalReferences: string[]
  semanticConformance: StepSemanticConformance
  sceneTree?: DirectStepSceneTree
  display?: DirectStepDisplay
  /** XDE product records are the authoritative product subset of sceneTree. */
  xde?: DirectStepSceneProduct[]
  lod0CacheKey?: string
  lod0ShellCacheKeys?: string[]
}
export interface RoutedStepImport {
  pmi?: import('./cadStepPmi').StepPmiReport
  bodies: DirectBody[]
  retainedModel?: NurbsBrep
  retainedDocument?: DirectStepV10Document | undefined
  tessellatedPresentation?: StepTessellatedPresentation[]
  sceneTree?: DirectStepSceneTree | undefined
  display?: DirectStepDisplay | undefined
  xde?: DirectStepSceneProduct[] | undefined
  lod0?: CachedStepLod0Import | undefined
  report: StepCapabilityReport
}
const RETAINED_STEP_KEY = 'open-scad-viewer.retained-step-v1'
export const MAX_RETAINED_STEP_STORE_BYTES = 16 * 1024 * 1024
interface RetainedStepRecord {
  version: 1 | 2
  model: NurbsBrep
  document?: DirectStepV10Document
  preview: { positions: number[]; indices: number[] }
  report: StepCapabilityReport
}
const UTF8_ENCODER = new TextEncoder()
const utf8Bytes = (text: string) => UTF8_ENCODER.encode(text).byteLength
export const retainedStepStoreAcceptsEncodedBytes = (text: string) => utf8Bytes(text) <= MAX_RETAINED_STEP_STORE_BYTES
const validRecord = (value: unknown): value is RetainedStepRecord => {
  if (!value || typeof value !== 'object') return false
  const v = (value as RetainedStepRecord).version
  if (v !== 1 && v !== 2) return false
  const record = value as RetainedStepRecord
  try {
    inspectNurbsBrep(record.model)
    return (
      Array.isArray(record.preview?.positions) &&
      Array.isArray(record.preview?.indices) &&
      record.preview.positions.length <= 150_000 &&
      record.preview.indices.length <= 150_000
    )
  } catch {
    return false
  }
}
const decodeRecord = (text: string | null): RetainedStepRecord | undefined => {
  if (!text || !retainedStepStoreAcceptsEncodedBytes(text)) return
  try {
    const value = JSON.parse(text) as RetainedStepRecord
    if (value?.report)
      for (const field of [
        'definitionIdentities',
        'occurrenceIdentities',
        'productHierarchy',
        'externalReferences',
      ] as const)
        value.report[field] ??= []
    if (value?.report) value.report.semanticConformance = uncheckedStepConformance()
    return validRecord(value) ? value : undefined
  } catch {
    return
  }
}

// Route on entity declarations. Names, comments and descriptions are not product roots.
function stepProducts(text: string) {
  const { entities, schemas } = scanStepPart21(text)
  const types = new Set(entities.map(e => e.type))
  const has = (...names: string[]) => names.some(name => types.has(name))
  const retained = has(
    'ADVANCED_BREP_SHAPE_REPRESENTATION',
    'MANIFOLD_SURFACE_SHAPE_REPRESENTATION',
    'GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION',
  )
  const exact = has('ADVANCED_FACE', 'MANIFOLD_SOLID_BREP', 'BREP_WITH_VOIDS', 'CURVE_BOUNDED_SURFACE')
  const tessellated = has('TESSELLATED_SHAPE_REPRESENTATION') || Array.from(types).some(isStepReplica)
  const route = (): StepRoute => {
    if (retained && exact) return retainedRoute(schemas)
    if (tessellated) return 'tessellated-shape'
    if (has('FACETED_BREP', 'FACETED_BREP_SHAPE_REPRESENTATION')) return 'faceted-brep'
    if (
      has(
        'CSG_SOLID',
        'CONSTRUCTIVE_SOLID_GEOMETRY_REPRESENTATION',
        'BOOLEAN_RESULT',
        'BLOCK',
        'RIGHT_CIRCULAR_CYLINDER',
      )
    )
      return 'semantic-csg'
    return retained ? retainedRoute(schemas) : 'unsupported-product'
  }
  return { route: route(), tessellated, external: has('DOCUMENT_FILE') }
}

export function inspectStepRoute(text: string): StepRoute {
  return stepProducts(text).route
}

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error))
const unique = (values: string[]) => [...new Set(values)]
const sceneMetadataLoss = (scene: DirectStepSceneTree) => [
  ...scene.unsupported.presentation.map(
    item =>
      `Unsupported STEP presentation ${item.code}${item.entity === null ? '' : ` #${item.entity}`}: ${item.detail}`,
  ),
  ...scene.unsupported.xde.map(
    item => `Unsupported STEP XDE ${item.code}${item.entity === null ? '' : ` #${item.entity}`}: ${item.detail}`,
  ),
]
const color = (rgba: StepRgba | null) => {
  if (!rgba) return
  const channel = (value: number) =>
    Math.max(0, Math.min(255, Math.round(value)))
      .toString(16)
      .padStart(2, '0')
  return `#${channel(rgba[0])}${channel(rgba[1])}${channel(rgba[2])}`
}
const applySceneToBody = (
  body: DirectBody,
  scene: DirectStepSceneTree,
  display: DirectStepDisplay,
  lod?: CachedStepLod0Import,
) => {
  const product = scene.products.length === 1 ? scene.products[0] : undefined
  const name =
    product?.name.trim() ||
    product?.shapeName?.trim() ||
    (lod?.lod0Shells.length === 1 ? lod.lod0Shells[0]!.name.trim() : '')
  // The default label of the translator describes the program, not the part.
  if (name && !name.startsWith('Open CASCADE STEP translator')) body.name = name.slice(0, 100)
  const bodyColors = display.bodies.map(item => item.rgba).filter((rgba): rgba is StepRgba => !!rgba)
  const firstBodyColor = bodyColors[0]
  const unambiguousBodyColor =
    firstBodyColor && bodyColors.every(rgba => rgba.every((channel, index) => channel === firstBodyColor[index]))
      ? firstBodyColor
      : undefined
  const rgba = unambiguousBodyColor ?? product?.display.rgba ?? null
  const hex = color(rgba)
  if (hex)
    body.material = {
      name: product?.material?.trim().slice(0, 100) || 'STEP product',
      color: hex,
      ...(rgba && rgba[3] < 255 ? { opacity: rgba[3] / 255 } : {}),
    }
  // Face display records remain in report.display; DirectBody/renderer material is per-body only.
}

/** Product names, colours and the assembly tree of an AP203 or AP214 file. */
function withScene(imported: RoutedStepImport, text: string): RoutedStepImport {
  try {
    const { sceneTree, display } = importDirectStepScene(text)
    applySceneToBody(imported.bodies[0]!, sceneTree, display)
    imported.report.metadataLoss = unique([...imported.report.metadataLoss, ...sceneMetadataLoss(sceneTree)])
    Object.assign(imported, { sceneTree, display })
    Object.assign(imported.report, { sceneTree, display })
  } catch (error) {
    imported.report.metadataLoss.push(`STEP scene metadata unavailable: ${errorText(error)}`)
  }
  return imported
}

/** Content-aware workbench import. The retained model remains authoritative; the mesh is preview-only. */
export function importStepForWorkbench(text: string): RoutedStepImport {
  const { route, tessellated, external } = stepProducts(text)
  if (route === 'faceted-brep')
    return {
      bodies: importFacetedStep(text),
      report: {
        route,
        retained: false,
        refusalBoundary: ['analytic surfaces', 'void shells', 'assemblies'],
        identityLoss: ['all STEP topology identity'],
        metadataLoss: ['all product and presentation metadata'],
        definitionIdentities: [],
        occurrenceIdentities: [],
        productHierarchy: [],
        externalReferences: [],
        semanticConformance: uncheckedStepConformance(),
      },
    }
  if (route === 'tessellated-shape') {
    const imported = importTessellatedStepV10(text)
    return {
      bodies: imported.bodies,
      tessellatedPresentation: imported.presentation,
      ...(imported.lod0 ? { lod0: imported.lod0 } : {}),
      report: {
        route,
        retained: false,
        refusalBoundary: ['analytic B-rep', 'procedural/CSG evaluation'],
        identityLoss: [],
        metadataLoss: imported.metadataLoss,
        ...(imported.lod0 ? replicaCacheKeys(imported.lod0) : {}),
        definitionIdentities: [],
        occurrenceIdentities: [],
        productHierarchy: [],
        externalReferences: [],
        semanticConformance: uncheckedStepConformance(),
      },
    }
  }
  if (route === 'semantic-csg')
    throw Error(
      'STEP product route semantic-csg is recognized, but this procedural entity set has no explicit semantic evaluator; no mesh relabeling was performed.',
    )
  if (route === 'unsupported-product')
    throw new DirectInputError(
      'STEP_UNSUPPORTED_ROOT',
      'STEP product root is outside retained B-rep, faceted B-rep, tessellated shape, and recognized semantic CSG routes.',
    )
  if (external) {
    throw Error(
      'Retained STEP import contains external references; resolve them through an explicitly authorized resolver before workbench import.',
    )
  }
  if (route !== 'retained-ap242-brep') return withScene(importProtocolGeometry(text, route), text)
  const imported = importDirectStepV10(text)
  const metadataLoss = [...imported.document.metadataLoss]
  if (imported.pmi?.error) metadataLoss.push('STEP PMI could not be resolved. ' + imported.pmi.error.message)
  for (const note of imported.pmi?.pmi?.diagnostics ?? []) {
    if (['UnsupportedPresentation', 'AmbiguousFaceBinding', 'UnreadAttribute'].includes(note.kind))
      metadataLoss.push(note.message)
  }
  let sceneTree: DirectStepSceneTree | undefined,
    display: DirectStepDisplay | undefined,
    xde: DirectStepSceneProduct[] | undefined
  try {
    const scene = importDirectStepScene(text)
    sceneTree = scene.sceneTree
    display = scene.display
    xde = scene.sceneTree.products
    metadataLoss.push(...scene.report.metadataLoss, ...sceneMetadataLoss(scene.sceneTree))
  } catch (error) {
    metadataLoss.push(`STEP scene/XDE metadata unavailable: ${errorText(error)}`)
  }
  let lod0: CachedStepLod0Import | undefined, mesh: DirectBody['mesh'] | undefined
  if (tessellated) {
    try {
      const candidate = readStepReplica(text)
      metadataLoss.push(...replicaDiagnostics(candidate))
      mesh = retainedPreview(candidate, imported)
      lod0 = candidate
    } catch (error) {
      metadataLoss.push(`AP242 LOD-0 display unavailable; exact B-rep was tessellated instead: ${errorText(error)}`)
    }
  }
  mesh ??= (() => {
    const preview = tessellateNurbsBrep(imported.model, 8)
    return { positions: preview.positions, indices: preview.indices }
  })()
  const body: DirectBody = { id: crypto.randomUUID(), name: 'Retained AP242 STEP', brep: imported.model, mesh }
  if (sceneTree && display) applySceneToBody(body, sceneTree, display, lod0)
  return {
    retainedModel: imported.model,
    bodies: [body],
    report: {
      route,
      retained: true,
      refusalBoundary: [
        'unresolved/untrusted external references',
        'singular transforms',
        'assembly graph beyond configured budgets',
      ],
      identityLoss: [],
      metadataLoss: unique(metadataLoss),
      ...(imported.document.trimRepairs?.length ? { trimRepairs: imported.document.trimRepairs } : {}),
      definitionIdentities: imported.document.definitionIdentities,
      occurrenceIdentities: imported.document.occurrenceIdentities,
      productHierarchy: imported.document.productHierarchy,
      externalReferences: [],
      semanticConformance: uncheckedStepConformance(),
      ...(sceneTree
        ? { sceneTree, ...(display !== undefined ? { display } : {}), ...(xde !== undefined ? { xde } : {}) }
        : {}),
      ...(lod0 ? replicaCacheKeys(lod0) : {}),
    },
    retainedDocument: imported.document,
    ...(imported.pmi ? { pmi: imported.pmi } : {}),
    sceneTree,
    display,
    xde,
    lod0,
  }
}

/** A retained source document keeps its authored units; a bare model is written in `units`. */
export function exportRetainedStepForWorkbench(
  model: NurbsBrep,
  document?: DirectStepV10Document,
  units?: DocumentLengthUnit,
) {
  return document ? exportDirectStepV10(document) : exportDirectStepV9(model, units)
}

const sameArrayValues = (a: ArrayLike<number>, b: ArrayLike<number>): boolean => {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) if (!Object.is(a[i], b[i])) return false
  return true
}

let retainedRecord = decodeRecord(storageGet(RETAINED_STEP_KEY))
export const retainedStepSession = {
  get: () => retainedRecord?.model,
  body: (candidate: DirectBody): DirectBody => {
    const record = retainedRecord
    if (!record) return candidate
    return sameArrayValues(candidate.mesh.positions, record.preview.positions) &&
      sameArrayValues(candidate.mesh.indices, record.preview.indices)
      ? { ...candidate, name: retainedName(record.report.route), brep: record.model }
      : candidate
  },
  set: (model: NurbsBrep | undefined, report?: StepCapabilityReport, document?: DirectStepV10Document) => {
    if (!model) {
      retainedRecord = undefined
      storageRemove(RETAINED_STEP_KEY)
      return false
    }
    inspectNurbsBrep(model)
    const preview = tessellateNurbsBrep(model, 8)
    // The export writes the source document, not the model, so an edited model must drop it.
    const retainedDocument =
      document ??
      (retainedRecord && JSON.stringify(retainedRecord.model) === JSON.stringify(model)
        ? retainedRecord.document
        : undefined)
    const record: RetainedStepRecord = {
      version: 2,
      model,
      ...(retainedDocument !== undefined ? { document: retainedDocument } : {}),
      preview: { positions: Array.from(preview.positions), indices: Array.from(preview.indices) },
      report: report ??
        retainedRecord?.report ?? {
          route: 'retained-ap242-brep',
          retained: true,
          refusalBoundary: [],
          identityLoss: [],
          metadataLoss: [],
          definitionIdentities: [],
          occurrenceIdentities: [],
          productHierarchy: [],
          externalReferences: [],
          semanticConformance: uncheckedStepConformance(),
        },
    }
    const encoded = JSON.stringify(record)
    if (!retainedStepStoreAcceptsEncodedBytes(encoded))
      throw Error('Retained STEP document exceeds 16 MiB durable-store boundary.')
    if (!storageSet(RETAINED_STEP_KEY, encoded)) throw Error('Retained STEP could not be saved durably.')
    retainedRecord = record
    return true
  },
  reload: () => {
    retainedRecord = decodeRecord(storageGet(RETAINED_STEP_KEY))
    return retainedRecord?.model
  },
  report: () => retainedRecord?.report,
  document: () => retainedRecord?.document,
  clear: () => {
    retainedRecord = undefined
    return storageRemove(RETAINED_STEP_KEY)
  },
}
