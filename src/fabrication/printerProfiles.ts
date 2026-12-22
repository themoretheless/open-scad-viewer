import ender3 from '../../crates/gcode-core/profiles/creality-ender3-v2.printer?raw'
import mk3s from '../../crates/gcode-core/profiles/prusa-mk3s.printer?raw'
import voron from '../../crates/gcode-core/profiles/voron-2.4-350.printer?raw'
import railcore from '../../crates/gcode-core/profiles/railcore-ii-300zl.printer?raw'
import {
  GCODE_FLAVORS,
  type GcodeFlavor,
  type JobSettingsInput,
  type ToolpathSettingsInput,
} from '../kernel/geometry/polygon'

type Vec3 = readonly [number, number, number]
export interface PrinterMachine {
  readonly id: string
  readonly name: string
  /** Printable volume from the origin, mm. */
  readonly bedSizeMm: Vec3
  readonly toolpath: Pick<
    Required<ToolpathSettingsInput>,
    'layerHeightMm' | 'lineWidthMm' | 'feedrateMmS' | 'travelFeedrateMmS' | 'filamentDiameterMm'
  >
  readonly job: Pick<
    Required<JobSettingsInput>,
    | 'nozzleTempC'
    | 'bedTempC'
    | 'retractLengthMm'
    | 'retractFeedrateMmS'
    | 'unretractFeedrateMmS'
    | 'retractMinTravelMm'
    | 'fanSpeed'
  > & { readonly flavor: GcodeFlavor }
}

/**
 * Reads the `key = value` profiles that `gcode-core` embeds and validates; the app takes the
 * numbers from the same files. The start and end commands of a machine are left out on purpose:
 * the job writes its start template before homing and heating, where they would be unsafe.
 */
export function parsePrinterMachine(source: string): PrinterMachine {
  const values = new Map<string, string>()
  for (const raw of source.split('\n')) {
    const line = raw.trim()
    if (!line || line.startsWith('#')) continue
    const at = line.indexOf('=')
    if (at < 0) throw new Error('Profile lines must be `key = value`.')
    values.set(line.slice(0, at).trim(), line.slice(at + 1).trim())
  }
  const text = (key: string) => {
    const value = values.get(key)
    if (!value) throw new Error(`Printer profile has no ${key}.`)
    return value
  }
  const number = (key: string) => {
    const value = Number(text(key))
    if (!Number.isFinite(value) || value < 0) throw new Error(`Printer profile has an invalid ${key}.`)
    return value
  }
  const flavor = GCODE_FLAVORS.find(name => name === text('flavor'))
  if (!flavor) throw new Error('Printer profile has an unknown flavor.')
  return {
    id: text('id'),
    name: text('name'),
    bedSizeMm: [number('bed_x_mm'), number('bed_y_mm'), number('bed_z_mm')],
    toolpath: {
      layerHeightMm: number('layer_height_mm'),
      lineWidthMm: number('line_width_mm'),
      feedrateMmS: number('print_speed_mm_s'),
      travelFeedrateMmS: number('travel_speed_mm_s'),
      filamentDiameterMm: number('filament_diameter_mm'),
    },
    job: {
      nozzleTempC: number('nozzle_temp_c'),
      bedTempC: number('bed_temp_c'),
      retractLengthMm: number('retract_length_mm'),
      retractFeedrateMmS: number('retract_speed_mm_s'),
      unretractFeedrateMmS: number('retract_speed_mm_s'),
      retractMinTravelMm: number('retract_min_travel_mm'),
      fanSpeed: number('fan_speed'),
      flavor,
    },
  }
}

export const PRINTER_MACHINES: readonly PrinterMachine[] = [ender3, mk3s, voron, railcore].map(parsePrinterMachine)

export interface BedPlacement {
  /** Row-major affine transform with the placement applied. */
  readonly transform: Float32Array
  readonly zMin: number
  readonly zMax: number
}

/** Moves the sliced part to the middle of the bed, its lowest sliced level onto the bed. */
export function placeOnBed(
  transform: Float32Array,
  bounds: { readonly min: Vec3; readonly max: Vec3 },
  zMin: number,
  zMax: number,
  machine: PrinterMachine,
): BedPlacement {
  const moved = new Float32Array(transform)
  for (const axis of [0, 1] as const)
    moved[axis * 4 + 3]! += machine.bedSizeMm[axis] / 2 - (bounds.min[axis] + bounds.max[axis]) / 2
  moved[11]! -= zMin
  return { transform: moved, zMin: 0, zMax: zMax - zMin }
}

/** The first axis along which the part does not fit the machine, or null when it fits. */
export function outsideBed(
  bounds: { readonly min: Vec3; readonly max: Vec3 },
  zMin: number,
  zMax: number,
  machine: PrinterMachine,
  placed: boolean,
): { axis: 'X' | 'Y' | 'Z'; sizeMm: number; bedMm: number } | null {
  const ranges = [
    [bounds.min[0], bounds.max[0]],
    [bounds.min[1], bounds.max[1]],
    [zMin, zMax],
  ] as const
  for (const [i, [low, high]] of ranges.entries()) {
    const bedMm = machine.bedSizeMm[i]!
    if (high - low > bedMm || (!placed && (low < 0 || high > bedMm)))
      return { axis: (['X', 'Y', 'Z'] as const)[i]!, sizeMm: high - low, bedMm }
  }
  return null
}
