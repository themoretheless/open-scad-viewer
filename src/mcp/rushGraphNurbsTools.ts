import { MESH_EXPORT_FORMATS } from '../exchange/meshExportFormats'
import { z } from 'zod/v4'
import type { McpServer } from '@modelcontextprotocol/server'
import {
  rushGraphNurbsSchema,
  compileRushGraphNurbs,
  RUSH_GRAPH_NURBS_GUIDE,
  RUSH_GRAPH_NURBS_EXAMPLE,
  RUSH_GRAPH_NURBS_SURFACE_EXAMPLE,
} from '../language/rushGraphNurbs'
import { runCadKernel } from './cadKernel/runtime'
import { stepOutputs } from './cadKernel/stepSchemas'
import { runOwnNurbs } from './rushGraphNurbsRuntime'
import { renderRushGraphPreviews } from './rushGraphPreview'
import {
  rushNurbsBuildOutputSchema,
  rushNurbsCompileOutputSchema,
  rushNurbsEvaluateOutputSchema,
  rushNurbsExportOutputSchema,
  rushNurbsIntersectOutputSchema,
  rushNurbsLanguageOutputSchema,
  rushNurbsOffsetDeviationOutputSchema,
} from './rushOutputSchemas'

const annotations = { readOnlyHint: true, openWorldHint: false }

const text = (value: object, isError = false) => ({
  isError,
  structuredContent: value as Record<string, unknown>,
  content: [{ type: 'text' as const, text: JSON.stringify(value) }],
})

const failure = (error: unknown) =>
  text(
    {
      error: {
        code: 'NURBS_REQUEST_FAILED',
        message: error instanceof Error ? error.message : 'NURBS request failed.',
      },
    },
    true,
  )

export const ownNurbsLanguage = () => ({
  language: 'rush/nurbs-1',
  guide: RUSH_GRAPH_NURBS_GUIDE,
  schema: z.toJSONSchema(rushGraphNurbsSchema),
  example: RUSH_GRAPH_NURBS_EXAMPLE,
  surface_example: RUSH_GRAPH_NURBS_SURFACE_EXAMPLE,
})

function registerRushNurbsAuthoringTools(server: McpServer): void {
  server.registerResource(
    'rush-nurbs-language',
    'openscad://language/rush-nurbs-1',
    {
      description: 'Own rational NURBS language, mathematical operations, tessellation and limitations.',
      mimeType: 'application/json',
    },
    async uri => ({
      contents: [{ uri: uri.href, mimeType: 'application/json', text: JSON.stringify(ownNurbsLanguage()) }],
    }),
  )
  server.registerTool(
    'rush_nurbs_language',
    {
      description:
        'Read the own NURBS language schema and examples before modeling. No third-party NURBS kernel, B-rep or STEP provider.',
      inputSchema: z.object({}),
      outputSchema: rushNurbsLanguageOutputSchema,
      annotations,
    },
    async () => text(ownNurbsLanguage()),
  )
  server.registerTool(
    'rush_nurbs_compile',
    {
      description:
        'Validate the NURBS document graph and resolve parameters. Numeric spline and mesh validation runs in build/evaluate.',
      inputSchema: z.object({ document: rushGraphNurbsSchema }),
      outputSchema: rushNurbsCompileOutputSchema,
      annotations,
    },
    async input => {
      try {
        return text(compileRushGraphNurbs(input.document))
      } catch (error) {
        return failure(error)
      }
    },
  )
  server.registerTool(
    'rush_nurbs_offset_deviation',
    {
      description:
        'Check a saved surface node against the signed normal offset of a source surface node over their shared UV domain. Rust returns a continuous deviation bound, a mismatch witness or unresolved. This query does not modify the graph or authorize a solid.',
      inputSchema: z
        .object({
          document: rushGraphNurbsSchema,
          source: z.string().max(32),
          candidate: z.string().max(32),
          distance: z.number().finite(),
          tolerance: z.number().finite().positive(),
          maxCells: z.number().int().min(0).max(100000),
          maxDepth: z.number().int().min(0).max(40),
        })
        .strict(),
      outputSchema: rushNurbsOffsetDeviationOutputSchema,
      annotations,
    },
    async (input, context) => {
      try {
        const { document, ...offsetDeviation } = input
        const result = await runOwnNurbs(document, { action: 'evaluate', offsetDeviation }, context.mcpReq.signal)
        return text(result, !result.ok)
      } catch (error) {
        return failure(error)
      }
    },
  )
  server.registerTool(
    'rush_nurbs_evaluate',
    {
      description:
        'Evaluate own rational curve/surface coordinates and first/second derivatives. Inspect derivative_status and null normals/curvatures at singularities.',
      inputSchema: z.object({
        document: rushGraphNurbsSchema,
        evaluations: z
          .array(
            z.object({ node: z.string().max(32), u: z.number().finite(), v: z.number().finite().optional() }).strict(),
          )
          .min(1)
          .max(64),
      }),
      outputSchema: rushNurbsEvaluateOutputSchema,
      annotations,
    },
    async (input, context) => {
      try {
        const r = await runOwnNurbs(
          input.document,
          { action: 'evaluate', evaluations: input.evaluations },
          context.mcpReq.signal,
        )
        return text(r, !r.ok)
      } catch (error) {
        return failure(error)
      }
    },
  )
}

function registerRushNurbsExecutionTools(server: McpServer): void {
  server.registerTool(
    'rush_nurbs_build',
    {
      description:
        'Build with our own spline kernel. Return authoritative rational definitions, mesh topology and three PNG views for tessellated models. Mesh deviation is sampled, not a certified bound; self-intersection and printability remain unknown.',
      inputSchema: z.object({ document: rushGraphNurbsSchema }),
      outputSchema: rushNurbsBuildOutputSchema,
      annotations,
    },
    async (input, context) => {
      try {
        const result = await runOwnNurbs(input.document, { action: 'build' }, context.mcpReq.signal)
        if (!result.ok) return text(result, true)
        let images: ReturnType<typeof renderRushGraphPreviews> = [],
          imageError: string | null = null
        if ('mesh' in result && result.mesh && result.mesh.indices.length > 0) {
          try {
            const m = result.mesh,
              vertices = new Float32Array(m.positions.length * 2)
            for (let i = 0; i < m.positions.length / 3; i++) vertices.set(m.positions.slice(i * 3, i * 3 + 3), i * 6)
            images = renderRushGraphPreviews([
              {
                vertices,
                indices: new Uint32Array(m.indices),
                transform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
              },
            ])
          } catch (error) {
            imageError = error instanceof Error ? error.message : 'Preview unavailable'
          }
        }
        const { mesh: _mesh, ...report } = result as typeof result & {
          mesh?: unknown
        }
        const structured = {
          ...report,
          images_status: images.length ? 'rendered' : 'unavailable',
          image_error: imageError,
          views: images.map(i => i.view),
        }
        return {
          ...text(structured),
          content: [
            { type: 'text' as const, text: JSON.stringify(structured) },
            ...images.map(i => ({ type: 'image' as const, mimeType: 'image/png', data: i.png.toString('base64') })),
          ],
        }
      } catch (error) {
        return failure(error)
      }
    },
  )
  server.registerTool(
    'rush_nurbs_export',
    {
      description:
        'Export NURBS JSON, exact B-rep, 3D curve or untrimmed surface AP242 STEP, or mesh STL (ASCII/binary), 3MF, OBJ, PLY, OFF or AMF. STEP can use a terminal display tessellation’s exact source. Mesh conversion and discarding trim loops are forbidden. Printing formats require a closed oriented mesh. Mesh topology checks do not certify absence of self-intersections or printability.',
      inputSchema: z.object({
        document: rushGraphNurbsSchema,
        format: z.enum(['json', 'step', ...MESH_EXPORT_FORMATS]),
      }),
      outputSchema: rushNurbsExportOutputSchema,
      annotations,
    },
    async (input, context) => {
      try {
        const result = await runOwnNurbs(
          input.document,
          {
            action: 'export',
            format: input.format,
            ...(input.format === 'step' ? { prepareSplineStep: true as const } : {}),
          },
          context.mcpReq.signal,
        )
        if (!result.ok) return text(result, true)
        const { artifact, ...report } =
          'stepSplines' in result
            ? await writeSplineStep(result, context.mcpReq.signal)
            : 'artifact' in result && result.artifact
              ? result
              : missingArtifact()
        return {
          ...text(report),
          content: [
            { type: 'text' as const, text: JSON.stringify(report) },
            {
              type: 'resource' as const,
              resource: {
                uri: `rush://nurbs-export/${result.document_sha256}.${input.format === 'stl_binary' ? 'stl' : input.format}`,
                mimeType: artifact.mime_type,
                blob: 'text' in artifact ? Buffer.from(artifact.text).toString('base64') : artifact.base64,
              },
            },
          ],
        }
      } catch (error) {
        return failure(error)
      }
    },
  )
  server.registerTool(
    'rush_nurbs_intersect',
    {
      description:
        'Certified bounded NURBS curve/curve, curve/surface, or surface/surface intersection. SS returns BranchGraph/UV arrangement evidence with CoedgeTrim maps; Boolean mutation authority stays false.',
      inputSchema: z.object({
        mode: z.enum(['curve_curve', 'curve_surface', 'surface_surface']),
        first: z.record(z.string(), z.unknown()),
        second: z.record(z.string(), z.unknown()),
      }),
      outputSchema: rushNurbsIntersectOutputSchema,
      annotations,
    },
    async input => {
      try {
        const {
          intersectNurbsCurveCurveCertified,
          intersectNurbsCurveSurfaceCertified,
          intersectNurbsSurfaceSurfaceCertified,
        } = await import('../kernel/nurbsFoundation')
        if (input.mode === 'curve_curve') {
          return text(intersectNurbsCurveCurveCertified(input.first as never, input.second as never))
        }
        if (input.mode === 'curve_surface') {
          return text(intersectNurbsCurveSurfaceCertified(input.first as never, input.second as never))
        }
        return text(intersectNurbsSurfaceSurfaceCertified(input.first as never, input.second as never))
      } catch (error) {
        return failure(error)
      }
    },
  )
}

export function registerRushGraphNurbsTools(server: McpServer) {
  registerRushNurbsAuthoringTools(server)
  registerRushNurbsExecutionTools(server)
}

function missingArtifact(): never {
  throw new Error('Export artifact missing.')
}

async function writeSplineStep<T extends { stepSplines: unknown }>(result: T, signal?: AbortSignal) {
  const { stepSplines, ...base } = result
  const args = { geometry: stepSplines, units: 'mm', toleranceMm: 1e-7 }
  const { text } = stepOutputs.nurbs_export_step_splines.parse(
    await runCadKernel('nurbs_export_step_splines', args, signal),
  )
  if (Buffer.byteLength(text) > 4 * 1024 * 1024) throw new Error('STEP export exceeds 4 MiB.')
  return { ...base, artifact: { format: 'step', mime_type: 'model/step', extension: 'step', text } }
}
