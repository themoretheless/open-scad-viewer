/**
 * Parametric round storage cup / Spiral Vase blank generator for the in-app
 * "Part generators" panel. The generated document is a self-contained OpenSCAD
 * source that stays compatible with the default viewer profile
 * (`openscad-viewer-subset@1`): modules + rotate_extrude, no user functions or
 * list comprehensions.
 *
 * The canonical model lives in `examples/cup-vase-mode.scad`; the generator
 * overrides its parameter assignments, so the example and the app cannot drift.
 */
import cupTemplate from '../../examples/cup-vase-mode.scad?raw'

export const CUP_DEFAULTS = Object.freeze({
  vase_mode: true,
  bottom_diameter: 72,
  top_diameter: 80,
  height: 65,
  bottom_thickness: 2.8,
  wall_thickness: 1,
  base_chamfer: 2.5,
  floor_fillet: 4,
  rim_round: 1,
  barrel: 0,
  profile_steps: 12,
  segments: 96,
})

export interface CupParams {
  readonly vase_mode: boolean
  readonly bottom_diameter: number
  readonly top_diameter: number
  readonly height: number
  readonly bottom_thickness: number
  readonly wall_thickness: number
  readonly base_chamfer: number
  readonly floor_fillet: number
  readonly rim_round: number
  readonly barrel: number
  readonly profile_steps: number
  readonly segments: number
}

type NumericCupKey = Exclude<keyof CupParams, 'vase_mode'>

const LIMITS: Readonly<Record<NumericCupKey, readonly [number, number]>> = Object.freeze({
  bottom_diameter: [40, 160],
  top_diameter: [40, 180],
  height: [25, 180],
  bottom_thickness: [0.8, 8],
  wall_thickness: [0.8, 5],
  base_chamfer: [0, 12],
  floor_fillet: [0, 15],
  rim_round: [0, 6],
  barrel: [-10, 10],
  profile_steps: [8, 48],
  segments: [24, 192],
})

const NUMERIC_KEYS = Object.keys(LIMITS) as NumericCupKey[]

function asRecord(input: unknown): Readonly<Record<string, unknown>> {
  return input !== null && typeof input === 'object' && !Array.isArray(input)
    ? (input as Readonly<Record<string, unknown>>)
    : {}
}

function normalizeBoolean(value: unknown, fallback: boolean): boolean {
  if (typeof value === 'boolean') return value
  if (value === 1 || value === 'true' || value === '1') return true
  if (value === 0 || value === 'false' || value === '0') return false
  return fallback
}

function normalizeNumber(value: unknown, fallback: number, minimum: number, maximum: number): number {
  const numeric =
    typeof value === 'number' ? value : typeof value === 'string' && value.trim() !== '' ? Number(value) : Number.NaN
  if (!Number.isFinite(numeric)) return fallback
  return Math.min(maximum, Math.max(minimum, numeric))
}

export function normalizeCupParams(input: unknown = CUP_DEFAULTS): CupParams {
  const record = asRecord(input)
  const params = { vase_mode: normalizeBoolean(record.vase_mode, CUP_DEFAULTS.vase_mode) } as Record<
    string,
    number | boolean
  >
  for (const key of NUMERIC_KEYS) {
    const [minimum, maximum] = LIMITS[key]
    params[key] = normalizeNumber(record[key], CUP_DEFAULTS[key], minimum, maximum)
  }
  return params as unknown as CupParams
}

function formatNumber(value: number): string {
  const rounded = Number(value.toFixed(4))
  return Number.isInteger(rounded) ? String(rounded) : String(rounded)
}

function setParameter(source: string, key: keyof CupParams, value: string): string {
  const pattern = new RegExp(`^(\\s*${key}\\s*=\\s*)([^;]*)(;)`, 'm')
  if (!pattern.test(source)) throw new Error(`cup template is missing parameter \`${key}\``)
  return source.replace(pattern, `$1${value}$3`)
}

/** Build a complete OpenSCAD document for the cup with the requested parameters. */
export function generateCupScad(input: unknown = CUP_DEFAULTS): string {
  const params = normalizeCupParams(input)
  let source = cupTemplate
  source = setParameter(source, 'vase_mode', String(params.vase_mode))
  for (const key of NUMERIC_KEYS) {
    source = setParameter(source, key, formatNumber(params[key] as number))
  }
  return source
}
