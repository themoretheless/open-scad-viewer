import { escapeXml, export3mfWithFiles } from './meshExportFormats'

type Surface = Parameters<typeof export3mfWithFiles>[0]

export interface SlicerPlan {
  name: string
  /** The axis of the body along which the layers stack up. */
  up: 'x' | 'y' | 'z'
  /** Share of the inside filled with plastic; zero prints the part solid. */
  density: number
  /** Thickness of walls, bottom and top. */
  wallMm: number
}

/** Line widths of the usual 0.4 mm nozzle: the outer wall and those inside. */
const OUTER_MM = 0.42
const INNER_MM = 0.45

/** The fewest walls that are at least this thick. */
export function wallCount(wallMm: number): number {
  return 1 + Math.max(0, Math.ceil((wallMm - OUTER_MM) / INNER_MM - 1e-6))
}

/** Stands the part on the table with its layers along Z; a turn, so the part is not mirrored. */
export function standing(mesh: Surface, up: SlicerPlan['up']) {
  const first = { x: 1, y: 2, z: 0 }[up]
  const positions = Array.from(mesh.positions, (_, i) => mesh.positions[i - (i % 3) + ((first + i) % 3)]!)
  for (let axis = 0; axis < 3; axis++) {
    let low = Infinity
    for (let i = axis; i < positions.length; i += 3) low = Math.min(low, positions[i]!)
    for (let i = axis; i < positions.length; i += 3) positions[i]! -= low
  }
  return { positions, indices: mesh.indices }
}

const metadata = (settings: Record<string, string>, type = '') =>
  Object.entries(settings)
    .map(([key, value]) => `<metadata ${type}key="${key}" value="${escapeXml(value)}"/>`)
    .join('')

/**
 * The part with its print settings, which slicers keep on the object whatever profile is
 * chosen: `model_settings.config` for Bambu Studio and OrcaSlicer, `Slic3r_PE_model.config`
 * for PrusaSlicer. A program that knows neither opens the part alone.
 */
export function exportForSlicer(mesh: Surface, plan: SlicerPlan) {
  const solid = !plan.density
  const density = solid ? '100%' : `${Math.round(plan.density * 100)}%`
  const walls = String(wallCount(plan.wallMm))
  const thickness = String(plan.wallMm)
  const name = plan.name
  const bambu = metadata({
    name,
    sparse_infill_density: density,
    sparse_infill_pattern: solid ? 'zig-zag' : 'gyroid',
    wall_loops: walls,
    top_shell_thickness: thickness,
    bottom_shell_thickness: thickness,
  })
  const prusa = metadata(
    {
      name,
      fill_density: density,
      fill_pattern: solid ? 'rectilinear' : 'gyroid',
      perimeters: walls,
      top_solid_min_thickness: thickness,
      bottom_solid_min_thickness: thickness,
    },
    'type="object" ',
  )
  const last = mesh.indices.length / 3 - 1
  const file = (content: string) => `<?xml version="1.0" encoding="UTF-8"?><config>${content}</config>`
  return export3mfWithFiles(standing(mesh, plan.up), id => [
    { path: 'Metadata/model_settings.config', text: file(`<object id="${id}">${bambu}</object>`) },
    {
      path: 'Metadata/Slic3r_PE_model.config',
      text: file(`<object id="${id}" instances_count="1">${prusa}<volume firstid="0" lastid="${last}"/></object>`),
    },
  ])
}
