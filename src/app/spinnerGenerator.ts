/**
 * Thin TypeScript wrapper delegating `@rush/1` herringbone planetary spinner
 * generation (Variant 1 & Variant 2 Safe) and parameter suggestions to the
 * unified Rust `mechanical_core::generators` kernel.
 */
import { getSolidKernelSync } from '../forma/solidActions.mjs'

export const SPINNER_DEFAULTS = {
  inner_radius: 30.845,
  outer_radius: 32,
  hole: 44,
  gap: 0.05,
  height: 10,
  helix: 35,
}

export const SPINNER_SAFE_DEFAULTS = {
  hole: 38,
  inner_rim: 0.6,
  outer_rim: 0.6,
  gap: 0.25,
  height: 6,
  helix: 35,
}

export interface SpinnerParameterSuggestion {
  title: string
  description: string
  changes: Record<string, number>
}

function serializeInput(input: unknown): string {
  if (!input || typeof input !== 'object' || Array.isArray(input)) {
    throw new Error('Expected spinner parameter object')
  }
  const obj = input as Record<string, unknown>
  for (const [k, v] of Object.entries(obj)) {
    if (typeof v === 'number' && !Number.isFinite(v)) {
      throw new Error(`Parameter \`${k}\` must be finite`)
    }
  }
  return JSON.stringify(obj)
}

export function generateSpinner(input: unknown = SPINNER_DEFAULTS): string {
  return getSolidKernelSync().generateSpinner(serializeInput(input))
}

export function generateSpinnerSafe(input: unknown = SPINNER_SAFE_DEFAULTS): string {
  return getSolidKernelSync().generateSpinnerSafe(serializeInput(input))
}

export function computeSpinnerParameterSuggestions(
  changedName: string,
  params: Readonly<Record<string, number | boolean | string>>,
): SpinnerParameterSuggestion[] {
  const clean: Record<string, unknown> = {}
  for (const [k, v] of Object.entries(params)) {
    if (typeof v === 'number' && !Number.isFinite(v)) continue
    clean[k] = v
  }
  return JSON.parse(
    getSolidKernelSync().computeSpinnerSuggestionsJson(changedName, JSON.stringify(clean)),
  ) as SpinnerParameterSuggestion[]
}
