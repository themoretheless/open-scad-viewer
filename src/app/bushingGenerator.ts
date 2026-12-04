/**
 * Thin TypeScript wrapper delegating threaded bushing / modular tube ("мама–папа")
 * generation, validation, and FDM suggestions to the unified Rust `mechanical_core::generators` kernel.
 */
import { getSolidKernelSync } from '../forma/solidActions.mjs'

export interface BushingParameterSuggestion {
  title: string
  description: string
  changes: Record<string, number>
}

export const BUSHING_DEFAULTS = {
  thread_mode: 3,
  auto_thread_std: true,
  fdm_thread_angle: true,
  length: 40,
  thread_section_length: 10,
  inner_diameter: 12,
  inner_pitch: 1.5,
  inner_starts: 1,
  inner_left_handed: false,
  inner_thread_depth: 0,
  outer_diameter: 22,
  outer_pitch: 1.5,
  outer_starts: 1,
  outer_left_handed: false,
  outer_shape: 0,
  wrench_flat_depth: 1.2,
  knurl_count: 16,
  knurl_depth: 0.5,
  flange: false,
  flange_diameter: 30,
  flange_thickness: 3,
  flange_shape: 0,
  flange_holes: 0,
  flange_hole_diameter: 3.2,
  blind_bottom: 0,
  chamfer: 0.8,
  clearance: 0.22,
  cross_hole_diameter: 0,
  cross_hole_z: 0,
  split_slot_width: 0,
  segments: 36,
}

export type BushingOptions = typeof BUSHING_DEFAULTS

function serializeInput(input: unknown): string {
  if (!input || typeof input !== 'object' || Array.isArray(input)) {
    throw new Error('Expected bushing parameter object')
  }
  const obj = input as Record<string, unknown>
  for (const [k, v] of Object.entries(obj)) {
    if (typeof v === 'number' && !Number.isFinite(v)) {
      throw new Error(`Parameter \`${k}\` must be finite`)
    }
  }
  return JSON.stringify(obj)
}

export function standardMetricPitch(diameter: number): number {
  return getSolidKernelSync().standardMetricPitch(diameter)
}

export function fdmRadialClearance(diameter: number): number {
  return getSolidKernelSync().fdmRadialClearance(diameter)
}

export function computeBushingParameterSuggestions(
  changedKey: string,
  rawValues: Record<string, number | boolean | string>,
): BushingParameterSuggestion[] {
  const clean: Record<string, unknown> = {}
  for (const [k, v] of Object.entries(rawValues)) {
    if (typeof v === 'number' && !Number.isFinite(v)) return []
    clean[k] = v
  }
  return JSON.parse(
    getSolidKernelSync().computeBushingSuggestionsJson(changedKey, JSON.stringify(clean)),
  ) as BushingParameterSuggestion[]
}

export function generateBushing(input: unknown = BUSHING_DEFAULTS): string {
  return getSolidKernelSync().generateBushing(serializeInput(input))
}
