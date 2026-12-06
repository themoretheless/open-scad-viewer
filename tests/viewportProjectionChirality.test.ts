import { describe, expect, it } from 'vitest'
import { ref } from 'svet'
import { createBoxMesh } from '../src/kernel/meshEditing'
import {
  createDirectProjector,
  defaultDirectCamera,
  directExtrusionTool,
  type OrbitCamera,
} from '../src/app/directModelingTools'
import { projectMeshModelerFaces } from '../src/app/meshModelerProjection'
import { createViewportOperations } from '../src/features/directModeler/useViewportLayerAndPolygons/viewportOperations'
import type { ViewportOperationsContext } from '../src/features/directModeler/useViewportLayerAndPolygons/viewportOperationsContext'

type Body = ReturnType<typeof directExtrusionTool>

const CAMERAS: OrbitCamera[] = [
  defaultDirectCamera(),
  { yaw: 0, pitch: 0 },
  { yaw: -1.1, pitch: 0.7 },
  { yaw: 2.4, pitch: -0.9 },
]

function operations(camera: OrbitCamera) {
  return createViewportOperations({
    displayVersion: ref(0),
    smoothDisplay: ref(false),
    gpuActive: ref(false),
    displayQueue: { get: () => undefined },
    options: {
      camera: ref(camera),
      cameraDragging: ref(false),
      previewingTransform: ref(false),
      heightDragging: ref(false),
      selectedIds: ref([]),
      previewBody: ref(null),
      kernelReady: ref(false),
    },
  } as unknown as ViewportOperationsContext)
}

function box(): Body {
  return { id: 'box', name: 'Box', mesh: createBoxMesh(), brep: { shells: [{ closed: true }] } } as unknown as Body
}

describe('viewport inline projection chirality', () => {
  it('matches the canonical orbit basis when no projector is supplied', () => {
    for (const camera of CAMERAS) {
      const ops = operations(camera),
        body = box(),
        mesh = body.mesh,
        project = createDirectProjector(camera)
      const polygons = ops.meshPolygons(body, 0)
      expect(polygons.length).toBeGreaterThan(0)
      for (const p of polygons) {
        const o = p.triangle * 3
        for (let k = 0; k < 3; k++) {
          const vi = mesh.indices[o + k]! * 3
          const expected = project([mesh.positions[vi]!, mesh.positions[vi + 1]!, mesh.positions[vi + 2]!])
          for (let axis = 0; axis < 3; axis++) expect(p.vertices[k]![axis]).toBeCloseTo(expected[axis]!, 10)
        }
        expect(p.shade).toBeCloseTo(ops.shadeFromNormal(p.normal, project), 10)
      }
    }
  })

  it('culls the same back faces as the mesh modeler throughout an orbit', () => {
    for (const camera of CAMERAS) {
      const ops = operations(camera),
        body = box()
      expect(ops.meshPolygons(body, 0).map(p => p.triangle)).toEqual(
        projectMeshModelerFaces(body.mesh, camera).map(f => f.face),
      )
    }
  })
})
