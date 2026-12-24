import {
  checkMeshToolRequest,
  formatMeshToolNotice,
  MESH_TOOL_LABELS,
  type MeshToolRequest,
} from '../../../kernel/meshToolOptions'
import type { MeshCommandsContext } from './meshCommandsContext'

/** Runs one mesh tool on the selected object: a changed shape replaces it, a measurement is only reported. */
export function createMeshToolCommand(context: MeshCommandsContext) {
  return async function applyMeshTool(request: MeshToolRequest, otherId = '') {
    const object = context.selected.value
    if (!object || context.meshTaskPending.value) return
    context.error.value = ''
    context.repairNotice.value = ''
    const locale = context.ru.value ? 'ru' : 'en',
      name = MESH_TOOL_LABELS[request.tool][locale],
      snapshot = context.document.value
    const fail = (caught: unknown) => {
      const reason = caught instanceof Error ? caught.message : String(caught)
      context.error.value = `${name}: ${reason} ${context.label('Документ не изменён.', 'Document was not changed.')}`
    }
    try {
      checkMeshToolRequest(request)
    } catch (caught) {
      fail(caught)
      return
    }
    const other = context.history.document.objects.find(o => o.id === otherId)
    await context.runMeshTask(
      { kind: 'meshTool', mesh: object.mesh, request, ...(other ? { other: other.mesh } : {}) },
      result => {
        if (context.document.value !== snapshot || context.selection.value !== object.id) return
        const [first, ...rest] = result.meshes
        if (first) {
          const d = context.history.document
          const index = d.objects.findIndex(o => o.id === object.id)
          const current = d.objects[index]!
          d.objects[index] = { ...current, mesh: first }
          for (const mesh of rest)
            d.objects.push({
              id: `mesh-${Date.now().toString(36)}`,
              name: `${current.name} part`,
              mesh,
              visible: true,
            })
          context.commit(d, name)
          context.selectedVerts.value = []
          context.selectedFaces.value = []
          context.selectedEdges.value = []
        }
        context.repairNotice.value =
          `${formatMeshToolNotice(request.tool, result.facts, locale)} ${context.repairNotice.value}`.trim()
      },
      fail,
    )
  }
}
