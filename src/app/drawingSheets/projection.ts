import type { ProjectedDrawingView } from '../../kernel/drawingSheetTypes'
import { callGeometryRust } from '../../kernel/geometry/kernel'

/** What hides the lines behind it: the surfaces of the bodies or their meshes. */
export type DrawingOcclusion = 'mesh' | 'brep'

/**
 * Projects the views of one sheet. Where the surfaces of the bodies take too long to ask, the meshes hide the lines of
 * this view and of all after it, and the sheet has to say so.
 */
export class SheetProjection {
  private readonly geometry = new Set<ProjectedDrawingView['occlusionGeometry']>()
  private toleranceMm = 0

  constructor(private occlusion: DrawingOcclusion) {}

  /** What hid the lines of all views so far. */
  get way(): ProjectedDrawingView['occlusionGeometry'] {
    const [only = this.occlusion, ...others] = this.geometry
    return others.length ? 'mixed' : only
  }

  /** Names that way and its coarsest tolerance. */
  note(say: (ru: string, en: string) => string): string {
    const way = {
      brep: say('Видимость по поверхностям', 'B-rep surfaces'),
      mixed: say('Видимость по поверхностям и сетке', 'B-rep surfaces and meshes'),
      mesh: say('Видимость по сетке', 'Mesh occlusion'),
    }[this.way]
    const digits = Math.max(0, 1 - Math.floor(Math.log10(this.toleranceMm)))
    const band = Number((Math.ceil(this.toleranceMm * 10 ** digits - 1e-9) / 10 ** digits).toFixed(digits))
    return `${way} · ${say('допуск', 'band')} ${band < 1e-4 ? band.toFixed(5) : band} ${say('мм', 'mm')}`
  }

  view(request: Record<string, unknown>): ProjectedDrawingView {
    const draw = () => {
      const view = callGeometryRust<ProjectedDrawingView>('cad_drawing_project', {
        ...request,
        occlusion: this.occlusion,
      })
      this.geometry.add(view.occlusionGeometry)
      this.toleranceMm = Math.max(this.toleranceMm, view.occlusionToleranceMm)
      return view
    }
    try {
      return draw()
    } catch (refusal) {
      const { code = '' } = refusal as { code?: string }
      if (this.occlusion === 'mesh' || !code.endsWith('RESOURCE_LIMIT')) throw refusal
      this.occlusion = 'mesh'
      return draw()
    }
  }
}
