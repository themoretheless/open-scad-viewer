/** Selection modes for named edges and control points; they need exact geometry in the scene. */
import { computed, watch, type ComputedRef, type Ref } from 'svet'
import type { MeshData } from '../core/mesh'
import { hasNativePart } from '../core/nativeTopology'
import type { SelectionMode } from '../render/rendererContracts'

export interface NativePartModes {
  readonly edge: boolean
  readonly controlPoint: boolean
}

export function useNativePartModes(
  sceneMeshes: ComputedRef<MeshData[]>,
  selectionMode: Ref<SelectionMode>,
  setSelectionMode: (mode: SelectionMode) => void,
) {
  const partModes = computed<NativePartModes>(() => ({
    edge: sceneMeshes.value.some(mesh => hasNativePart(mesh.nativeGeometry, 'edge')),
    controlPoint: sceneMeshes.value.some(mesh => hasNativePart(mesh.nativeGeometry, 'control-point')),
  }))
  // A scene without such parts leaves nothing to choose in their mode.
  watch(partModes, ({ edge, controlPoint }) => {
    const mode = selectionMode.value
    if ((mode === 'edge' && !edge) || (mode === 'control-point' && !controlPoint)) setSelectionMode('face')
  })
  return partModes
}
