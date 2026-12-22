import { geometryAssetId } from '../../core/scene'
import type { MeshData, MeshProvenanceRun } from '../../core/mesh'
import { identity } from '../../kernel/geometry/math3d'
import { AbortedError } from '../openscadErrors'
import { createBrepRecordingKernelOps } from '../../kernel/solid/brepRecorder'
import { evaluationError } from '../openScadStableExpressionEval'
import {
  CooperativeCheckpoint,
  isExclusiveView,
  MAX_TRIANGLES,
  type EvalContext,
  type ParseOptions,
  type ParseResult,
  type Shape3D,
} from '../../parser/types'

type ExactRoot = NonNullable<ParseResult['exactSolids']>['roots'][number]

/** Analyse every solid and publish its mesh, provenance and totals, yielding between heavy steps. */
export async function extractSceneMeshes(
  solids: readonly Shape3D[],
  ctx: EvalContext,
  options: ParseOptions,
  control: CooperativeCheckpoint,
  exactRecorder: ReturnType<typeof createBrepRecordingKernelOps> | null,
): Promise<{ meshes: MeshData[]; volume: number; surfaceArea: number; exactRoots: ExactRoot[] }> {
  const meshes: MeshData[] = []
  let volume = 0
  let surfaceArea = 0
  let triangleCount = 0
  const exactRoots: ExactRoot[] = []
  for (const [index, shape] of solids.entries()) {
    if (options.shouldAbort?.()) throw new AbortedError()
    // Resolved here, while the handle is still alive and before its mesh is extracted.
    if (exactRecorder) {
      const name = `Body ${index + 1}`
      const resolved = exactRecorder.recording.resolve(shape.geometry)
      exactRoots.push('id' in resolved ? { name, id: resolved.id } : { name, inexact: resolved.inexact })
    }
    const analysis =
      options.shouldAbort || options.onYield
        ? await ctx.kernel.analyzeSolidCooperatively(shape.geometry, async () => {
            control.poll()
            await control.yieldIfDue()
          })
        : ctx.kernel.analyzeSolid(shape.geometry)
    volume += analysis.volume
    surfaceArea += analysis.surfaceArea
    const mesh = analysis.mesh
    await control.yieldIfDue()
    triangleCount += mesh.numTri
    if (triangleCount > MAX_TRIANGLES)
      evaluationError(ctx, 0, `Rendered model exceeds ${MAX_TRIANGLES.toLocaleString()} triangles`)
    if (mesh.numProp < 6) evaluationError(ctx, 0, 'Geometry kernel did not produce normals')
    let vertices: Float32Array
    if (
      mesh.numProp === 6 &&
      mesh.vertProperties instanceof Float32Array &&
      isExclusiveView(mesh.vertProperties, mesh.numVert * 6)
    ) {
      // The kernel copied this array out for this analysis alone; publish it
      // without another copy. The Worker protocol requires exclusive buffers.
      vertices = mesh.vertProperties
    } else {
      vertices = new Float32Array(mesh.numVert * 6)
      for (let vertex = 0; vertex < mesh.numVert; vertex++) {
        const sourceOffset = vertex * mesh.numProp
        const targetOffset = vertex * 6
        for (let channel = 0; channel < 6; channel++)
          vertices[targetOffset + channel] = mesh.vertProperties[sourceOffset + channel]!
        if ((vertex & 0x3fff) === 0x3fff) await control.yieldIfDue()
      }
    }
    const indices = isExclusiveView(mesh.triVerts, mesh.triVerts.length)
      ? mesh.triVerts
      : new Uint32Array(mesh.triVerts)
    const { bvh, semanticEdges } = analysis
    const provenance: MeshProvenanceRun[] = []
    for (let run = 0; run < mesh.runOriginalID.length; run++) {
      const triangleStart = (mesh.runIndex[run] ?? 0) / 3
      const triangleEnd = (mesh.runIndex[run + 1] ?? mesh.triVerts.length) / 3
      if (triangleEnd <= triangleStart) continue
      const originalId = mesh.runOriginalID[run]!
      provenance.push({
        triangleStart,
        triangleEnd,
        source: ctx.sourceReferences.get(originalId) ?? null,
        backside: ((mesh.runFlags[run] ?? 0) & 1) !== 0,
      })
      if ((run & 0x1fff) === 0x1fff) await control.yieldIfDue()
    }
    if (provenance.length === 0 && mesh.numTri > 0) {
      provenance.push({ triangleStart: 0, triangleEnd: mesh.numTri, source: null, backside: false })
    }
    meshes.push({
      entityId: shape.entityId,
      geometryAssetId: geometryAssetId(vertices, indices),
      vertices,
      indices,
      bvh,
      edgeIndices: semanticEdges.indices,
      color: [...shape.color],
      transform: identity(),
      faceIds: isExclusiveView(mesh.faceID, mesh.faceID.length) ? mesh.faceID : new Uint32Array(mesh.faceID),
      provenance,
      topology: semanticEdges.diagnostics,
    })
    await control.yieldIfDue()
  }
  return { meshes, volume, surfaceArea, exactRoots }
}
