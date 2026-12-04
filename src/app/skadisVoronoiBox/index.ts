/**
 * Thin TypeScript wrapper delegating all SKÅDIS & Voronoi + Inner Liner and
 * legacy organizer box generation, presets, layout, and validation to the
 * unified Rust `mechanical_core::generators` kernel via `solid_bg.wasm`.
 */
import { getSolidKernelSync } from '../../forma/solidActions.mjs'
import {
  BOX_DEFAULTS,
  isSkadisMount,
  SKADIS_CONSTANTS,
  SKADIS_VORONOI_BOX_DEFAULTS,
  type FloorLatticeMode,
  type LatticeMode,
  type LegacyBoxParams,
  type LinerGripMode,
  type LinerLayoutMode,
  type LinerUpperLayoutMode,
  type MountSystem,
  type SkadisLayoutInfo,
  type SkadisVoronoiBoxParams,
} from './schema'
import { SKADIS_VORONOI_PRESETS, type SkadisVoronoiPreset } from './presets'

export {
  BOX_DEFAULTS,
  isSkadisMount,
  SKADIS_CONSTANTS,
  SKADIS_VORONOI_BOX_DEFAULTS,
  SKADIS_VORONOI_PRESETS,
  type FloorLatticeMode,
  type LatticeMode,
  type LegacyBoxParams,
  type LinerGripMode,
  type LinerLayoutMode,
  type LinerUpperLayoutMode,
  type MountSystem,
  type SkadisLayoutInfo,
  type SkadisVoronoiBoxParams,
  type SkadisVoronoiPreset,
}

function serializeInput(input: unknown): string {
  if (!input || typeof input !== 'object' || Array.isArray(input)) {
    throw new Error('Expected generator parameter object')
  }
  const obj = input as Record<string, unknown>
  for (const [k, v] of Object.entries(obj)) {
    if (typeof v === 'number' && !Number.isFinite(v)) {
      throw new Error(`Parameter \`${k}\` must be finite`)
    }
  }
  return JSON.stringify(obj)
}

export function computeSkadisLayout(p: SkadisVoronoiBoxParams): SkadisLayoutInfo {
  return JSON.parse(getSolidKernelSync().computeSkadisLayoutJson(serializeInput(p))) as SkadisLayoutInfo
}

export function summarizeSkadisBox(p: SkadisVoronoiBoxParams, locale: 'ru' | 'en'): string {
  return getSolidKernelSync().summarizeSkadisBox(serializeInput(p), locale)
}

export function parseSkadisVoronoiBox(input: unknown = SKADIS_VORONOI_BOX_DEFAULTS): SkadisVoronoiBoxParams {
  return JSON.parse(getSolidKernelSync().parseSkadisVoronoiBoxJson(serializeInput(input))) as SkadisVoronoiBoxParams
}

export function parseLegacyBox(input: unknown = BOX_DEFAULTS): {
  legacy: LegacyBoxParams
  unified: SkadisVoronoiBoxParams
} {
  return JSON.parse(getSolidKernelSync().parseLegacyBoxJson(serializeInput(input))) as {
    legacy: LegacyBoxParams
    unified: SkadisVoronoiBoxParams
  }
}

/** Generate OpenSCAD source for the unified SKÅDIS & Voronoi box mechanism. */
export function generateSkadisVoronoiBox(
  input: unknown = SKADIS_VORONOI_BOX_DEFAULTS,
  locale: 'ru' | 'en' = 'ru',
): string {
  return getSolidKernelSync().generateSkadisVoronoiBox(serializeInput(input), locale)
}

/** Backward-compatible entry point used by legacy organizer box tests and ?generator=box. */
export function generateBox(input: unknown = BOX_DEFAULTS): string {
  return getSolidKernelSync().generateLegacyBox(serializeInput(input))
}
