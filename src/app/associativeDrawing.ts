import type { DirectDocument } from './directModeling'
import { displayQuantity, lengthUnitText } from './documentQuantity'
import { isDocumentLengthUnit, type DocumentLengthUnit } from './documentUnits'
import {
  captureFaceSelection,
  resolveFaceSelection,
  type FaceLineageEvent,
  type PersistentFaceRef,
} from './persistentFaceSelection'
import { cylindricalDiameter } from '../kernel/cylindricalDiameter'
import {
  createDrawingViews,
  type DrawingAnnotation,
  type DrawingViewName,
  type DrawingViewsResult,
} from '../kernel/drawingViews'

const VALID_VIEWS = new Set<DrawingViewName>(['front', 'top', 'right', 'iso'])

export interface AssociativeDimensionSpec {
  readonly id: string
  readonly kind: 'diameter'
  readonly binding: PersistentFaceRef
  readonly lastKnownMm: number
  readonly label?: string
}

export interface EvaluatedDrawingDimension {
  readonly id: string
  readonly binding: PersistentFaceRef
  readonly semantic: {
    readonly kind: 'diameter'
    readonly valueMm: number | null
    readonly status: 'resolved' | 'lost'
    readonly reason?: string
    readonly resolvedFaceId?: string
  }
  readonly display: {
    readonly text: string
    readonly unit: DocumentLengthUnit
    readonly lost: boolean
  }
}

export interface SavedDrawingView {
  readonly version: 1
  readonly bodyId: string
  readonly title: string
  readonly views: readonly DrawingViewName[]
  readonly section?: { readonly view: DrawingViewName; readonly offset: number; readonly spacing?: number }
  readonly unit: DocumentLengthUnit
  readonly scale?: number
  readonly dimensions: readonly AssociativeDimensionSpec[]
}

export interface EvaluatedDrawingView {
  readonly drawing: DrawingViewsResult
  readonly dimensions: readonly EvaluatedDrawingDimension[]
  readonly scale: number
  readonly unit: DocumentLengthUnit
}

function formatDiameter(valueMm: number, unit: DocumentLengthUnit): string {
  return `Ø${displayQuantity(Number(valueMm.toPrecision(8)), 'length', unit)} ${lengthUnitText(unit, false)}`
}

/** Create a saved drawing view separating persistent face bindings from semantic and display values. */
export function createSavedDrawingView(
  document: DirectDocument,
  bodyId: string,
  options: {
    title?: string
    views?: readonly DrawingViewName[]
    section?: { readonly view: DrawingViewName; readonly offset: number; readonly spacing?: number }
    unit?: DocumentLengthUnit
    scale?: number
    diameterFaceIndices: readonly number[]
  },
): SavedDrawingView {
  const body = document.bodies.find(item => item.id === bodyId)
  if (!body?.brep) throw Error(`B-rep body not found: ${bodyId}`)
  const dimensions: AssociativeDimensionSpec[] = options.diameterFaceIndices.map((faceIndex, index) => {
    const face = body.brep!.faces[faceIndex]
    const diameterMm = face ? cylindricalDiameter(face.surface) : undefined
    if (diameterMm === undefined) {
      throw Error(`Face ${faceIndex} on body ${bodyId} is not a cylindrical diameter face.`)
    }
    return {
      id: `dim-${index + 1}`,
      kind: 'diameter',
      binding: captureFaceSelection(document, bodyId, faceIndex),
      lastKnownMm: diameterMm,
      label: `Bore ${index + 1}`,
    }
  })
  return {
    version: 1,
    bodyId,
    title: options.title ?? body.name,
    views: options.views ?? ['front', 'top', 'iso'],
    ...(options.section ? { section: { ...options.section } } : {}),
    unit: options.unit ?? document.units ?? 'mm',
    ...(options.scale !== undefined ? { scale: options.scale } : {}),
    dimensions,
  }
}

export function serializeSavedDrawingView(view: SavedDrawingView): string {
  return JSON.stringify(view)
}

export function parseSavedDrawingView(raw: string): SavedDrawingView {
  const parsed: unknown = JSON.parse(raw)
  if (!parsed || typeof parsed !== 'object') throw Error('Invalid saved drawing view.')
  const v = parsed as Record<string, unknown>
  if (v.version !== 1 || typeof v.bodyId !== 'string' || typeof v.title !== 'string') {
    throw Error('Unsupported saved drawing view header.')
  }
  if (!isDocumentLengthUnit(v.unit)) throw Error('Invalid drawing unit.')
  if (!Array.isArray(v.views) || !v.views.length || !v.views.every(x => VALID_VIEWS.has(x as DrawingViewName))) {
    throw Error('Invalid drawing views list.')
  }
  if (v.scale !== undefined && (typeof v.scale !== 'number' || !Number.isFinite(v.scale) || v.scale <= 0)) {
    throw Error('Invalid drawing scale.')
  }
  if (v.section !== undefined) {
    const s = v.section as Record<string, unknown>
    if (
      !s ||
      typeof s !== 'object' ||
      !VALID_VIEWS.has(s.view as DrawingViewName) ||
      typeof s.offset !== 'number' ||
      !Number.isFinite(s.offset) ||
      (s.spacing !== undefined && (typeof s.spacing !== 'number' || !Number.isFinite(s.spacing) || s.spacing <= 0))
    ) {
      throw Error('Invalid drawing section.')
    }
  }
  if (!Array.isArray(v.dimensions)) throw Error('Invalid drawing dimensions.')
  for (const item of v.dimensions) {
    const d = item as Record<string, unknown>
    const b = d?.binding as Record<string, unknown> | undefined
    if (
      !d ||
      typeof d.id !== 'string' ||
      d.kind !== 'diameter' ||
      typeof d.lastKnownMm !== 'number' ||
      !Number.isFinite(d.lastKnownMm) ||
      !b ||
      typeof b.bodyId !== 'string' ||
      typeof b.faceId !== 'string' ||
      !Array.isArray(b.occurrencePath) ||
      !b.occurrencePath.every(part => typeof part === 'string')
    ) {
      throw Error('Invalid associative dimension entry.')
    }
  }
  return parsed as SavedDrawingView
}

/** Re-evaluate a saved drawing view against the current document, marking lost bindings explicitly. */
export function evaluateSavedDrawingView(
  document: DirectDocument,
  saved: SavedDrawingView,
  lineage: readonly FaceLineageEvent[] = [],
): EvaluatedDrawingView {
  const body = document.bodies.find(item => item.id === saved.bodyId)
  if (!body) throw Error(`Drawing body not found: ${saved.bodyId}`)
  const dimensions: EvaluatedDrawingDimension[] = saved.dimensions.map(spec => {
    const resolution = resolveFaceSelection(document, spec.binding, lineage)
    if (resolution.status !== 'resolved') {
      return {
        id: spec.id,
        binding: spec.binding,
        semantic: { kind: 'diameter', valueMm: null, status: 'lost', reason: resolution.reason },
        display: {
          text: `${formatDiameter(spec.lastKnownMm, saved.unit)} [LOST: ${resolution.reason}]`,
          unit: saved.unit,
          lost: true,
        },
      }
    }
    const face = body.brep?.faces[resolution.faceIndex]
    const valueMm = face ? cylindricalDiameter(face.surface) : undefined
    if (valueMm === undefined) {
      return {
        id: spec.id,
        binding: spec.binding,
        semantic: { kind: 'diameter', valueMm: null, status: 'lost', reason: 'not-cylindrical' },
        display: {
          text: `${formatDiameter(spec.lastKnownMm, saved.unit)} [LOST: not-cylindrical]`,
          unit: saved.unit,
          lost: true,
        },
      }
    }
    return {
      id: spec.id,
      binding: spec.binding,
      semantic: {
        kind: 'diameter',
        valueMm,
        status: 'resolved',
        resolvedFaceId: resolution.faceId,
      },
      display: { text: formatDiameter(valueMm, saved.unit), unit: saved.unit, lost: false },
    }
  })

  const annotations: DrawingAnnotation[] = dimensions.map((dim, i) => ({
    id: dim.id,
    label: saved.dimensions[i]!.label ?? dim.id,
    semanticValueMm: dim.semantic.valueMm,
    displayText: dim.display.text,
    bindingStatus: dim.semantic.status,
    ...(dim.semantic.reason ? { bindingReason: dim.semantic.reason } : {}),
  }))

  const drawing = createDrawingViews(
    { positions: body.mesh.positions, indices: body.mesh.indices },
    {
      views: [...saved.views],
      ...(saved.section ? { section: { ...saved.section } } : {}),
      title: saved.title,
      unit: saved.unit,
      ...(saved.scale !== undefined ? { scale: saved.scale } : {}),
      annotations,
    },
  )
  return { drawing, dimensions, scale: drawing.scale, unit: drawing.unit }
}
