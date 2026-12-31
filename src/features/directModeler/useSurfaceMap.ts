import { computed, ref, shallowRef, watch, type Ref } from 'svet'
import type { Point2 } from '../../app/directModeling'
import { projectDirectPoint, type OrbitCamera } from '../../app/directModelingTools'
import { pickDirectMeshHits } from '../../app/directPicking'
import {
  surfaceMapFaces,
  surfaceMapPoint,
  surfaceRange,
  type SurfaceMap,
  type SurfaceProbe,
  type SurfaceQuantity,
  type SurfaceRange,
} from '../../app/surfaceMap'
import type { SolidBrepToolOptions } from '../../kernel/solidBrepTool'
import { CpuOrbitScene } from '../../render/cpuOrbitScene'

interface Options {
  camera: Ref<OrbitCamera>
  selection: Ref<string>
  document: Ref<unknown>
  busy: Ref<boolean>
  run: (options: Extract<SolidBrepToolOptions, { kind: 'surfaceMap' | 'surfaceProbe' }>) => void
}
/** Colours of the exact curvature or slope over the selected body. */
export function useSurfaceMap({ camera, selection, document, busy, run }: Options) {
  const surfaceMap = shallowRef<SurfaceMap | null>(null)
  const surfaceProbe = shallowRef<SurfaceProbe | null>(null)
  const surfaceKind = ref<SurfaceQuantity>('curvature')
  const surfaceLimits = ref<SurfaceRange | null>(null)
  let direction: [number, number, number] = [0, 0, 1]
  const hideSurfaceMap = () => {
    surfaceMap.value = surfaceProbe.value = null
  }
  watch([selection, document], hideSurfaceMap)
  watch(surfaceKind, () => {
    surfaceLimits.value = null
  })
  const surfaceShown = computed<SurfaceRange>(
    () => surfaceLimits.value ?? (surfaceMap.value ? surfaceRange(surfaceMap.value, surfaceKind.value) : [-1, 1]),
  )
  const scene = computed(() =>
    surfaceMap.value
      ? new CpuOrbitScene(surfaceMapFaces(surfaceMap.value, surfaceKind.value, surfaceShown.value), null)
      : null,
  )
  const surfaceFrame = computed(() => {
    if (!scene.value) return null
    const axes = [
      [1, 0, 0],
      [0, 1, 0],
      [0, 0, 1],
    ].map(axis => projectDirectPoint(axis, camera.value))
    const row = (k: 0 | 1 | 2) => axes.map(axis => axis[k])
    return scene.value.frame([row(0), row(1), row(2)])
  })
  function showSurfaceMap(way: [number, number, number], segments: number) {
    direction = way
    surfaceProbe.value = null
    run({ kind: 'surfaceMap', id: selection.value, direction, segments })
  }
  /** Ask the exact numbers under a click; the click goes on as usual. */
  function probeSurfaceMap(at: Point2) {
    const map = surfaceMap.value
    const hit = map && pickDirectMeshHits(at, camera.value, [{ id: selection.value, mesh: map }])[0]
    if (!map || !hit) return
    const near = surfaceMapPoint(map, hit.triangle, at, p => projectDirectPoint(p, camera.value))
    run({ kind: 'surfaceProbe', id: selection.value, face: map.faces[hit.triangle]!, near, direction })
  }
  /** A press that ends where it began asks; one that moves turns the view. The gesture ends first. */
  function probeOnClick(press: PointerEvent, at: Point2) {
    if (!surfaceMap.value) return
    const ended = (e: PointerEvent) => {
      if (e.pointerId !== press.pointerId) return
      window.removeEventListener('pointerup', ended)
      window.removeEventListener('pointercancel', ended)
      const moved = Math.hypot(e.clientX - press.clientX, e.clientY - press.clientY)
      if (e.type === 'pointerup' && moved < 4)
        setTimeout(() => {
          if (!busy.value) probeSurfaceMap(at)
        })
    }
    window.addEventListener('pointerup', ended)
    window.addEventListener('pointercancel', ended)
  }
  return {
    surfaceMap,
    surfaceProbe,
    surfaceKind,
    surfaceLimits,
    surfaceShown,
    surfaceFrame,
    showSurfaceMap,
    hideSurfaceMap,
    probeSurfaceMap,
    probeOnClick,
  }
}
