import { loadSolidActions } from '../forma/solidActions.mjs'
import type { MainSolidJob, MainSolidResults } from './mainSolidProtocol'

type SurfaceMatchArgs = Extract<MainSolidJob, { kind: 'surfaceMatch' }>['args']
type SeamPrepareArgs = Extract<MainSolidJob, { kind: 'seamPrepare' }>['args']

/** Runs the Solid kernel surface edit and returns a copy of the document with the edited surfaces replaced. */
export function editSolidSurfaces(prepare: false, ...args: SurfaceMatchArgs): Promise<MainSolidResults['surfaceMatch']>
export function editSolidSurfaces(prepare: true, ...args: SeamPrepareArgs): Promise<MainSolidResults['seamPrepare']>
export async function editSolidSurfaces(
  prepare: boolean,
  ...[document, reference, edited, options]: SurfaceMatchArgs | SeamPrepareArgs
): Promise<MainSolidResults['surfaceMatch'] | MainSolidResults['seamPrepare']> {
  const kernel = await loadSolidActions()
  const surfaces = (document.surfaces ?? []).filter(o => o.id === reference || o.id === edited)
  const input = surfaces.map(({ id, surface }) => ({ id, surface }))
  const result = JSON.parse(
    kernel.surfaceEdit(prepare, JSON.stringify(input), reference, edited, JSON.stringify(options)),
  )
  const next = structuredClone(document)
  for (const edit of result.edits) {
    const target = next.surfaces!.find(o => o.id === edit.id)!
    target.surface = edit.surface
  }
  return prepare
    ? { document: next, report: result.report, basis: result.basis }
    : { document: next, report: result.report, candidate: result.candidate }
}
