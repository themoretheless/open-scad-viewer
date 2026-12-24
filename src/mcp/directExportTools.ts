import type { McpServer } from '@modelcontextprotocol/server'
import { z } from 'zod/v4'
import type { DirectBody, DirectDocument } from '../app/directModeling'
import { DOCUMENT_LENGTH_UNITS, documentUnit } from '../app/documentUnits'
import type { MeshData } from '../core/mesh'
import type { ExportSceneMesh } from '../exchange/meshExportAdapter'
import {
  MESH_EXPORT_FORMATS,
  exportMeshFormatCompressed,
  meshExportBase64,
  type MeshExportFormat,
} from '../exchange/meshExportFormats'
import { meshFormatDeclaresUnit } from '../exchange/meshFormats'
import { warmGeometryKernel } from '../kernel/geometry/kernel'
import { inspectNurbsMesh, type NurbsMesh } from '../kernel/geometry/tessellation'
import { solidMaterialRgb } from '../kernel/solidMaterial'
import { toolOutputSchema } from './createServer/officialToolInputSchema'
import { errorResult, textResult } from './createServer/persistedFailureStatus'
import { ensureRawSourceLoader } from './ensureRawSourceLoader'
import { InvalidToolInputError } from './publicError'
import { RUSH_GRAPH_PREVIEW_TRIANGLE_LIMIT, renderRushGraphPreviews } from './rushGraphPreview'

const DIRECT_EXPORT_FORMATS = ['step', ...MESH_EXPORT_FORMATS] as const
const IDENTITY_TRANSFORM = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])
const annotations = { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false }

async function parseValidatedDirectDocument(raw: string): Promise<DirectDocument> {
  ensureRawSourceLoader()
  await warmGeometryKernel()
  const { parseDirectDocument } = await import('../app/directModeling')
  try {
    return parseDirectDocument(raw)
  } catch (error) {
    throw new InvalidToolInputError(error instanceof Error ? error.message : 'Invalid DirectDocument JSON.')
  }
}

function bodyToPreviewMesh(body: DirectBody): Pick<MeshData, 'vertices' | 'indices' | 'transform'> {
  const pos = body.mesh.positions
  const idx = Uint32Array.from(body.mesh.indices)
  const vertexCount = Math.floor(pos.length / 3)
  const vertices = new Float32Array(vertexCount * 6)
  for (let i = 0; i < vertexCount; i++) {
    vertices[i * 6] = pos[i * 3]!
    vertices[i * 6 + 1] = pos[i * 3 + 1]!
    vertices[i * 6 + 2] = pos[i * 3 + 2]!
    vertices[i * 6 + 5] = 1
  }
  for (let t = 0; t + 2 < idx.length; t += 3) {
    const i0 = idx[t]! * 6
    const i1 = idx[t + 1]! * 6
    const i2 = idx[t + 2]! * 6
    const ax = vertices[i1]! - vertices[i0]!
    const ay = vertices[i1 + 1]! - vertices[i0 + 1]!
    const az = vertices[i1 + 2]! - vertices[i0 + 2]!
    const bx = vertices[i2]! - vertices[i0]!
    const by = vertices[i2 + 1]! - vertices[i0 + 1]!
    const bz = vertices[i2 + 2]! - vertices[i0 + 2]!
    const nx = ay * bz - az * by
    const ny = az * bx - ax * bz
    const nz = ax * by - ay * bx
    const len = Math.hypot(nx, ny, nz) || 1
    for (const base of [i0, i1, i2]) {
      vertices[base + 3] = nx / len
      vertices[base + 4] = ny / len
      vertices[base + 5] = nz / len
    }
  }
  return { vertices, indices: idx, transform: IDENTITY_TRANSFORM }
}

function buildDirectExportSceneMesh(doc: DirectDocument): ExportSceneMesh {
  const parts: NurbsMesh[] = []
  const partMeta: NonNullable<ExportSceneMesh['partMeta']> = []
  let totalScalars = 0
  let totalIndices = 0
  for (const body of doc.bodies) {
    if (body.mesh.indices.length === 0) continue
    const positions = Float64Array.from(body.mesh.positions)
    const indices = Uint32Array.from(body.mesh.indices)
    parts.push({ positions, indices, report: inspectNurbsMesh(positions, indices) })
    const rgb = body.material ? solidMaterialRgb(body.material.color) : undefined
    partMeta.push({
      name: body.name || body.id,
      ...(body.group ? { groupKey: body.group, groupName: body.group } : {}),
      ...(rgb ? { color: [rgb[0], rgb[1], rgb[2], body.material?.opacity ?? 1] as const } : {}),
    })
    totalScalars += positions.length
    totalIndices += indices.length
  }
  if (parts.length === 0) {
    throw new InvalidToolInputError('DirectDocument contains no non-empty body meshes to export.', {
      code: 'invalid_geometry',
    })
  }
  const mergedPositions = new Float64Array(totalScalars)
  const mergedIndices = new Uint32Array(totalIndices)
  let posOffset = 0
  let idxOffset = 0
  for (const part of parts) {
    const vertexBase = Math.floor(posOffset / 3)
    mergedPositions.set(part.positions, posOffset)
    posOffset += part.positions.length
    for (let i = 0; i < part.indices.length; i++) {
      mergedIndices[idxOffset + i] = part.indices[i]! + vertexBase
    }
    idxOffset += part.indices.length
  }
  return {
    positions: mergedPositions,
    indices: mergedIndices,
    report: inspectNurbsMesh(mergedPositions, mergedIndices),
    parts,
    partMeta,
    title: 'Direct Model',
  }
}

function computeDocumentBounds(bodies: readonly DirectBody[]): [number, number, number, number, number, number] | null {
  let minX = Infinity
  let minY = Infinity
  let minZ = Infinity
  let maxX = -Infinity
  let maxY = -Infinity
  let maxZ = -Infinity
  for (const body of bodies) {
    const p = body.mesh.positions
    for (let i = 0; i + 2 < p.length; i += 3) {
      const x = p[i]!
      const y = p[i + 1]!
      const z = p[i + 2]!
      if (x < minX) minX = x
      if (y < minY) minY = y
      if (z < minZ) minZ = z
      if (x > maxX) maxX = x
      if (y > maxY) maxY = y
      if (z > maxZ) maxZ = z
    }
  }
  return Number.isFinite(minX) ? [minX, minY, minZ, maxX, maxY, maxZ] : null
}

function registerDirectExportTool(server: McpServer): void {
  server.registerTool(
    'direct_export',
    {
      title: 'Export DirectDocument to STEP AP242 or printing mesh',
      description:
        'Export a serialized Solid DirectDocument to ISO 10303-21 STEP (preserving nested groups, instances, and colours) or STL/3MF/OBJ/PLY/OFF/AMF with an embedded MCP resource. STEP, STL, OBJ, PLY and OFF use the document unit; 3MF and AMF are in millimetres.',
      inputSchema: z
        .object({
          document: z
            .string()
            .min(2)
            .max(16 * 1024 * 1024),
          format: z.enum(DIRECT_EXPORT_FORMATS),
          include_step_text: z.boolean().optional(),
        })
        .strict(),
      outputSchema: toolOutputSchema(
        z.object({
          format: z.enum(DIRECT_EXPORT_FORMATS),
          units: z.enum(DOCUMENT_LENGTH_UNITS),
          mime_type: z.string(),
          extension: z.string(),
          byte_length: z.number().int().nonnegative(),
          body_count: z.number().int().nonnegative(),
          group_count: z.number().int().nonnegative(),
          triangle_count: z.number().int().nonnegative(),
          step_text: z.string().optional(),
        }),
      ),
      annotations,
    },
    async input => {
      try {
        const doc = await parseValidatedDirectDocument(input.document)
        const triangleCount = doc.bodies.reduce((sum, b) => sum + Math.floor(b.mesh.indices.length / 3), 0)
        const groupCount = (doc.groups ?? []).length
        if (input.format === 'step') {
          const { exportSolidStepAssembly } = await import('../kernel/solidStepAssembly')
          let stepText: string
          try {
            stepText = await exportSolidStepAssembly(doc)
          } catch (error) {
            throw new InvalidToolInputError(error instanceof Error ? error.message : 'Direct STEP export failed.', {
              code: 'invalid_geometry',
            })
          }
          const bytes = Buffer.from(stepText, 'utf8')
          const structured = {
            format: 'step' as const,
            units: documentUnit(doc),
            mime_type: 'model/step',
            extension: 'step',
            byte_length: bytes.byteLength,
            body_count: doc.bodies.length,
            group_count: groupCount,
            triangle_count: triangleCount,
            ...(input.include_step_text ? { step_text: stepText } : {}),
          }
          return {
            structuredContent: structured,
            content: [
              { type: 'text' as const, text: JSON.stringify(structured) },
              {
                type: 'resource' as const,
                resource: {
                  uri: 'direct://export/document.step',
                  mimeType: 'model/step',
                  blob: meshExportBase64(bytes),
                },
              },
            ],
          }
        }
        const sceneMesh = buildDirectExportSceneMesh(doc)
        const artifact = await exportMeshFormatCompressed(
          sceneMesh,
          input.format as MeshExportFormat,
          documentUnit(doc),
        )
        const structured = {
          format: input.format,
          units: meshFormatDeclaresUnit(input.format as MeshExportFormat) ? ('mm' as const) : documentUnit(doc),
          mime_type: artifact.mimeType,
          extension: artifact.extension,
          byte_length: artifact.data.byteLength,
          body_count: doc.bodies.length,
          group_count: groupCount,
          triangle_count: triangleCount,
        }
        return {
          structuredContent: structured,
          content: [
            { type: 'text' as const, text: JSON.stringify(structured) },
            {
              type: 'resource' as const,
              resource: {
                uri: `direct://export/document.${artifact.extension}`,
                mimeType: artifact.mimeType,
                blob: meshExportBase64(artifact.data),
              },
            },
          ],
        }
      } catch (error) {
        return errorResult(error)
      }
    },
  )
}

function registerDirectReportTool(server: McpServer): void {
  server.registerTool(
    'direct_report',
    {
      title: 'Render DirectDocument views and geometry summary',
      description:
        'Validate a Solid DirectDocument, compute bounding box and topology totals, and render front, top, and isometric 192x192 PNG previews.',
      inputSchema: z
        .object({
          document: z
            .string()
            .min(2)
            .max(16 * 1024 * 1024),
        })
        .strict(),
      outputSchema: toolOutputSchema(
        z.object({
          units: z.enum(['mm', 'cm', 'm', 'in']),
          body_count: z.number().int().nonnegative(),
          brep_body_count: z.number().int().nonnegative(),
          group_count: z.number().int().nonnegative(),
          triangle_count: z.number().int().nonnegative(),
          bounds: z.tuple([z.number(), z.number(), z.number(), z.number(), z.number(), z.number()]).nullable(),
          views: z.array(z.enum(['front', 'top', 'isometric'])),
        }),
      ),
      annotations,
    },
    async input => {
      try {
        const doc = await parseValidatedDirectDocument(input.document)
        const nonEmpty = doc.bodies.filter(b => b.mesh.indices.length > 0)
        const triangleCount = nonEmpty.reduce((sum, b) => sum + Math.floor(b.mesh.indices.length / 3), 0)
        if (triangleCount > RUSH_GRAPH_PREVIEW_TRIANGLE_LIMIT) {
          throw new InvalidToolInputError(
            `DirectDocument preview triangle limit (${RUSH_GRAPH_PREVIEW_TRIANGLE_LIMIT}) exceeded.`,
          )
        }
        const previews = nonEmpty.length > 0 ? renderRushGraphPreviews(nonEmpty.map(bodyToPreviewMesh)) : []
        const structured = {
          units: doc.units ?? 'mm',
          body_count: doc.bodies.length,
          brep_body_count: doc.bodies.filter(b => Boolean(b.brep)).length,
          group_count: (doc.groups ?? []).length,
          triangle_count: triangleCount,
          bounds: computeDocumentBounds(nonEmpty),
          views: previews.map(v => v.view),
        }
        if (previews.length === 0) return textResult(structured)
        return {
          structuredContent: structured,
          content: [
            { type: 'text' as const, text: JSON.stringify(structured) },
            ...previews.map(view => ({
              type: 'image' as const,
              mimeType: 'image/png',
              data: view.png.toString('base64'),
            })),
          ],
        }
      } catch (error) {
        return errorResult(error)
      }
    },
  )
}

export function registerDirectExportTools(server: McpServer): void {
  registerDirectExportTool(server)
  registerDirectReportTool(server)
}
