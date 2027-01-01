import { shallowRef, type Ref } from 'svet'
import type { DirectBody, DirectDocument } from '../../app/directModeling'
import { priorEditKey } from '../../app/directJournal'
import { canEdit } from './directEditForm'
import type { DirectEditPreview } from '../../kernel/directEditPreview'
import type { RetainedFeaturePreview } from '../../kernel/retainedFeature'
import { eligibleFeatureBody } from './featurePresets'
import type { SurfaceBodyPreview, SurfaceBodyWire } from '../../kernel/surfaceBodyPreview'

type Commit = (
  build: () => DirectDocument | undefined,
  after: (document: DirectDocument) => void,
  error: (message: string) => void,
  signal: AbortSignal,
) => Promise<boolean>

/** Submit through the document parser, retaining the selection and inputs until it succeeds. */
export function useSurfaceBody(
  document: Ref<DirectDocument>,
  commit: Commit,
  select: (id: string) => void,
  show: () => void,
) {
  const surfaceBodyDisplay = shallowRef<SurfaceBodyWire>([])
  function showSurfaceBody(lines: SurfaceBodyWire) {
    surfaceBodyDisplay.value = lines
    if (lines.length) show()
  }
  async function addSurfaceBody(result: SurfaceBodyPreview, name: string, signal: AbortSignal) {
    const brep = result.type === 'graph' ? result.snapshot.model : result.skin.model
    const mesh = result.mesh
    if (!brep?.bodies.length || !mesh || signal.aborted) return false
    if (result.type === 'patch' && !result.skin.solidGeometryCertified) return false
    return addBody({ name, mesh, brep }, signal)
  }
  const addMeshBody = (mesh: DirectBody['mesh'], name: string) => addBody({ name, mesh }, new AbortController().signal)
  const addExactBody = (body: Required<Pick<DirectBody, 'mesh' | 'brep'>>, name: string) =>
    addBody({ name, mesh: body.mesh, brep: body.brep }, new AbortController().signal)
  async function addBody(body: Omit<DirectBody, 'id'>, signal: AbortSignal) {
    const base = document.value
    const id = crypto.randomUUID()
    let reason = ''
    const saved = await commit(
      () => {
        if (document.value !== base || signal.aborted) return
        return { ...base, bodies: [...base.bodies, { ...body, id }] }
      },
      () => select(id),
      message => {
        reason = message
      },
      signal,
    )
    if (!saved && reason) throw Error(reason)
    return saved
  }
  const featureDisplay = shallowRef<SurfaceBodyWire>([])
  function showFeature(lines: SurfaceBodyWire) {
    featureDisplay.value = lines
    if (lines.length) show()
  }
  const directEditDisplay = shallowRef<SurfaceBodyWire>([])
  function showDirectEdit(lines: SurfaceBodyWire) {
    directEditDisplay.value = lines
    if (lines.length) show()
  }
  async function saveFeature(p: RetainedFeaturePreview | DirectEditPreview, name: string, signal: AbortSignal) {
    if (signal.aborted || ('analysis' in p && p.analysis !== null)) return false
    const base = document.value
    const id = p.targetId ?? crypto.randomUUID()
    let reason = ''
    const saved = await commit(
      () => {
        if (document.value !== base || signal.aborted) return
        const change = {
          brep: p.model,
          mesh: p.mesh,
          ...('history' in p ? { featureHistory: p.history } : { directJournal: p.document }),
        }
        if (!p.targetId) return { ...base, bodies: [...base.bodies, { ...change, id, name }] }
        const old = base.bodies.find(b => b.id === id)
        if ('history' in p) {
          if (!eligibleFeatureBody(old)) return
        } else if (!canEdit(old) || priorEditKey(old.brep, old.directJournal) !== p.prior) return
        return { ...base, bodies: base.bodies.map(b => (b.id === id ? { ...b, ...change } : b)) }
      },
      () => select(id),
      message => {
        reason = message
      },
      signal,
    )
    if (!saved && reason) throw Error(reason)
    return saved
  }
  return {
    surfaceBodyDisplay,
    showSurfaceBody,
    addSurfaceBody,
    addMeshBody,
    addExactBody,
    featureDisplay,
    showFeature,
    saveFeature,
    directEditDisplay,
    showDirectEdit,
  }
}
