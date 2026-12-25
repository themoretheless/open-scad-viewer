import type { DirectDocument } from './directModeling'
import { displayQuantity, lengthUnitText } from './documentQuantity'
import type { DocumentLengthUnit } from './documentUnits'
import { inspectCadPairs } from '../kernel/cadInspection'
import { measureSolidMassProperties } from '../kernel/solidMeasurements'

export const MAX_PINNED_MEASUREMENTS = 64

export interface PinnedMeasurement {
  readonly id: string
  readonly kind: 'clearance'
  readonly bodyA: string
  readonly bodyB: string
  readonly label?: string
}

export interface EvaluatedPinnedMeasurement {
  readonly id: string
  readonly bodyA: string
  readonly bodyB: string
  readonly status: 'ok' | 'missing'
  readonly unit: DocumentLengthUnit
  readonly gapMm?: number
  readonly displayGap?: string
  readonly totalVolumeMm3?: number
  readonly boundsA?: { min: [number, number, number]; max: [number, number, number] }
  readonly boundsB?: { min: [number, number, number]; max: [number, number, number] }
}

/** Validate persisted pinned measurement descriptors before admitting them into a document. */
export function isValidPinnedMeasurements(value: unknown): value is PinnedMeasurement[] {
  if (!Array.isArray(value) || value.length > MAX_PINNED_MEASUREMENTS) return false
  const seen = new Set<string>()
  for (const item of value) {
    if (!item || typeof item !== 'object') return false
    const entry = item as Record<string, unknown>
    if (
      typeof entry.id !== 'string' ||
      !entry.id.trim() ||
      entry.id.length > 64 ||
      seen.has(entry.id) ||
      entry.kind !== 'clearance' ||
      typeof entry.bodyA !== 'string' ||
      !entry.bodyA.length ||
      typeof entry.bodyB !== 'string' ||
      !entry.bodyB.length ||
      entry.bodyA === entry.bodyB
    )
      return false
    if (entry.label !== undefined && (typeof entry.label !== 'string' || entry.label.length > 120)) return false
    seen.add(entry.id)
  }
  return true
}

/** Attach a persistent clearance measurement between two distinct body occurrences. */
export function pinClearanceMeasurement(
  document: DirectDocument,
  bodyA: string,
  bodyB: string,
  label?: string,
): { document: DirectDocument; measurement: PinnedMeasurement } {
  if (bodyA === bodyB) throw Error('Select two distinct bodies for a pinned clearance measurement.')
  const hasA = document.bodies.some(body => body.id === bodyA)
  const hasB = document.bodies.some(body => body.id === bodyB)
  if (!hasA || !hasB) throw Error('Pinned measurement bodies must exist in the document.')
  const existing = document.pinnedMeasurements ?? []
  const duplicate = existing.find(
    m =>
      m.kind === 'clearance' && ((m.bodyA === bodyA && m.bodyB === bodyB) || (m.bodyA === bodyB && m.bodyB === bodyA)),
  )
  if (duplicate) return { document, measurement: duplicate }
  if (existing.length >= MAX_PINNED_MEASUREMENTS) throw Error('Too many pinned measurements.')
  const measurement: PinnedMeasurement = {
    id: crypto.randomUUID(),
    kind: 'clearance',
    bodyA,
    bodyB,
    ...(label !== undefined ? { label } : {}),
  }
  return {
    document: { ...document, pinnedMeasurements: [...existing, measurement] },
    measurement,
  }
}

/** Remove a pinned measurement by ID, omitting the key when none remain. */
export function unpinMeasurement(document: DirectDocument, id: string): DirectDocument {
  const remaining = (document.pinnedMeasurements ?? []).filter(item => item.id !== id)
  if (remaining.length) return { ...document, pinnedMeasurements: remaining }
  const next: DirectDocument = { ...document }
  delete next.pinnedMeasurements
  return next
}

/** Format a gap length in millimetres for display in the requested document unit. */
export function formatPinnedGap(gapMm: number, unit: DocumentLengthUnit): string {
  return `${displayQuantity(Number(gapMm.toPrecision(8)), 'length', unit)} ${lengthUnitText(unit, false)}`
}

/** Evaluate a pinned clearance measurement against current document geometry and units. */
export function evaluatePinnedMeasurement(
  document: DirectDocument,
  measurement: PinnedMeasurement,
): EvaluatedPinnedMeasurement {
  const unit: DocumentLengthUnit = document.units ?? 'mm'
  const a = document.bodies.find(body => body.id === measurement.bodyA)
  const b = document.bodies.find(body => body.id === measurement.bodyB)
  if (!a || !b) {
    return {
      id: measurement.id,
      bodyA: measurement.bodyA,
      bodyB: measurement.bodyB,
      status: 'missing',
      unit,
    }
  }
  const report = inspectCadPairs([a, b])[0]
  if (!report) throw Error('Pair clearance inspection returned no report.')
  const massA = measureSolidMassProperties(a)
  const massB = measureSolidMassProperties(b)
  const gapMm = report.gapMm
  return {
    id: measurement.id,
    bodyA: measurement.bodyA,
    bodyB: measurement.bodyB,
    status: 'ok',
    unit,
    gapMm,
    displayGap: formatPinnedGap(gapMm, unit),
    totalVolumeMm3: massA.volumeMm3 + massB.volumeMm3,
    boundsA: massA.bounds,
    boundsB: massB.bounds,
  }
}
