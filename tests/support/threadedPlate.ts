import type { DirectBody } from '../../src/app/directModeling'
import { tessellateNurbsBrep } from '../../src/kernel/geometry/brep'
import { directHistory, type DirectState, type DrilledHoleEdit } from '../../src/kernel/geometry/brep/directEdit'

const top = ({ model }: DirectState) =>
  model.faces.findIndex(face => face.surface.controlPoints.flat().every(point => Math.abs(point[2]! - 12) < 1e-9))
/** A hole of 6.8 mm in the top face at height 12, with an M8×1.25 thread unless changed. */
export const drill = (state: DirectState, id: string, x: number, change: Partial<DrilledHoleEdit> = {}) =>
  directHistory({
    action: 'commit',
    document: state.document,
    change: {
      type: 'append',
      id,
      edit: {
        kind: 'hole',
        face: top(state),
        centerMm: [x, 10, 12],
        diameterMm: 6.8,
        through: true,
        depthMm: 9,
        head: 'none',
        headDiameterMm: 12,
        headDepthMm: 3,
        headAngleDeg: 90,
        pointAngleDeg: 118,
        thread: { form: 'designation', diameterMm: 8, pitchMm: 1.25, left: false, depthMm: null },
        ...change,
      },
    },
  })
export const bodyOf = ({ model, document }: DirectState): DirectBody => {
  const { positions, indices } = tessellateNurbsBrep(model, 8)
  return { id: 'plate', name: 'Пластина', brep: model, mesh: { positions, indices }, directJournal: document }
}
/** A plate with two through M8 threads and a blind left-hand M6 one. */
export function threadedPlate(): DirectState {
  let state = directHistory({ action: 'create', model: { kind: 'block', min: [0, 0, 0], max: [60, 20, 12] } })
  state = drill(state, 'a', 10)
  state = drill(state, 'b', 30)
  const thread = { form: 'designation', diameterMm: 6, pitchMm: 1, left: true, depthMm: 7 } as const
  return drill(state, 'c', 50, { through: false, diameterMm: 5, thread })
}
