import { runCadKernel } from './cadKernel/runtime'
import { validFullRoundExchange } from '../kernel/mainSolidProtocol/results/retainedCad'
import { DOCUMENT_LENGTH_UNITS, type DocumentLengthUnit } from '../app/documentUnits'
import type { McpServer } from '@modelcontextprotocol/server'
import { z } from 'zod/v4'
import { meshExportBase64 } from '../exchange/meshExportFormats'
import { warmGeometryKernel } from '../kernel/geometry/kernel'
import { brepSourceInputSchema, resolveBrepFromInput } from './brepInputHelper'
import { toolOutputSchema } from './createServer/officialToolInputSchema'
import { errorResult, textResult } from './createServer/persistedFailureStatus'
import { ensureRawSourceLoader } from './ensureRawSourceLoader'
import { InvalidToolInputError } from './publicError'

const annotations = { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false }

const certificateSchema = z.object({
  capability: z.string(),
  complete: z.boolean(),
  notes: z.array(z.string()),
})

const identitySchema = z.object({
  preserved: z.boolean(),
  source: z.string(),
  preserved_count: z.number().int().nonnegative(),
  created_count: z.number().int().nonnegative(),
  lost_count: z.number().int().nonnegative(),
})

function countStepPattern(stepText: string, pattern: RegExp): number {
  return stepText.match(pattern)?.length ?? 0
}

export async function stepTextToDirectDocumentJson(stepText: string): Promise<string> {
  ensureRawSourceLoader()
  await warmGeometryKernel()
  const [{ emptyDirectDocument, serializeDirectDocument }, { importStepForWorkbench }] = await Promise.all([
    import('../app/directModeling'),
    import('../kernel/cadStepRouting'),
  ])
  const imported = importStepForWorkbench(stepText)
  const doc = {
    ...emptyDirectDocument(),
    bodies: imported.bodies,
  }
  return serializeDirectDocument(doc)
}

function makeStepResourceResult(structured: Record<string, unknown>, stepText: string, includeResource: boolean) {
  if (!includeResource) return textResult(structured)
  return {
    structuredContent: structured,
    content: [
      { type: 'text' as const, text: JSON.stringify(structured) },
      {
        type: 'resource' as const,
        resource: {
          uri: 'cad://step-export/model.step',
          mimeType: 'model/step',
          blob: meshExportBase64(Buffer.from(stepText, 'utf8')),
        },
      },
    ],
  }
}

async function exportDirectDocumentStep(
  documentJson: string,
  includeResource: boolean,
  units?: DocumentLengthUnit,
  signal?: AbortSignal,
) {
  ensureRawSourceLoader()
  await warmGeometryKernel()
  const [{ parseDirectDocument }, { exportSolidStepAssembly }] = await Promise.all([
    import('../app/directModeling'),
    import('../kernel/solidStepAssembly'),
  ])
  let parsed
  try {
    parsed = parseDirectDocument(documentJson)
  } catch (error) {
    throw new InvalidToolInputError(error instanceof Error ? error.message : 'Invalid DirectDocument JSON.')
  }
  let stepText: string
  const notes: string[] = []
  try {
    // MCP can use the native replay even while the browser is running an older qualified kernel.
    // Only the parsed exchange copy receives the rounded supports.
    for (const body of parsed.bodies) {
      if (!body.exactFullRound) continue
      if (body.brep) throw new Error('Ambiguous exact Full Round body.')
      const { history } = body.exactFullRound
      const result = await runCadKernel('brep_full_round', { action: 'exchange', history, maxCells: 100_000 }, signal)
      if (!validFullRoundExchange(result, history.cursor)) throw new Error('Invalid Full Round exchange geometry.')
      body.brep = result.model
      delete body.exactFullRound
      notes.push(
        `Full Round ${body.id} at revision ${result.cursor} uses binary64 supports with rounding error at most ${result.supportErrorUpperMm} mm. Edit history stays in the native document.`,
      )
    }
    stepText = await exportSolidStepAssembly(units ? { ...parsed, units } : parsed, signal)
  } catch (error) {
    throw new InvalidToolInputError(error instanceof Error ? error.message : 'Solid STEP assembly export failed.', {
      code: 'invalid_geometry',
    })
  }
  const structured = {
    mode: 'solid-assembly' as const,
    certificate: {
      capability: 'step-interchange/solid-assembly-v9',
      complete: true,
      notes,
    },
    identity: null,
    entity_count: countStepPattern(stepText, /^#\d+=/gm),
    product_count: countStepPattern(stepText, /^#\d+=PRODUCT\(/gm),
    byte_length: Buffer.byteLength(stepText, 'utf8'),
    step_text: stepText,
  }
  return makeStepResourceResult(structured, stepText, includeResource)
}

async function exportBrepModelStep(
  modelInput: z.infer<typeof brepSourceInputSchema>,
  includeResource: boolean,
  units?: DocumentLengthUnit,
) {
  ensureRawSourceLoader()
  await warmGeometryKernel()
  const [{ exportDirectStepV9 }, brep] = await Promise.all([
    import('../kernel/cadNurbsStep'),
    resolveBrepFromInput(modelInput),
  ])
  const exported = exportDirectStepV9(brep, units)
  const stepText = exported.text
  const structured = {
    mode: 'brep-v9' as const,
    certificate: {
      capability: exported.certificate.capability,
      complete: exported.certificate.complete,
      notes: [...exported.certificate.notes],
    },
    identity: {
      preserved: exported.identity.preserved,
      source: exported.identity.source,
      preserved_count: exported.identity.preservedCount,
      created_count: exported.identity.createdCount,
      lost_count: exported.identity.lostCount,
    },
    entity_count: countStepPattern(stepText, /^#\d+=/gm),
    product_count: Math.max(1, countStepPattern(stepText, /^#\d+=PRODUCT\(/gm)),
    byte_length: Buffer.byteLength(stepText, 'utf8'),
    step_text: stepText,
  }
  return makeStepResourceResult(structured, stepText, includeResource)
}

export function registerCadExportStepTool(server: McpServer): void {
  server.registerTool(
    'cad_export_step',
    {
      title: 'Export exact B-rep solid or DirectDocument assembly to STEP AP242',
      description:
        'Export either an exact NURBS B-rep solid (`model`: rush/nurbs-1 document/source, STEP, or IGES) or a Solid `direct_document` JSON (preserving nested groups, occurrences, shared instances, and colours) to ISO 10303-21 STEP.',
      inputSchema: z
        .object({
          model: brepSourceInputSchema.optional(),
          direct_document: z
            .string()
            .min(2)
            .max(16 * 1024 * 1024)
            .optional(),
          units: z
            .enum(DOCUMENT_LENGTH_UNITS)
            .optional()
            .describe('File length unit. Defaults to the document unit or mm for a standalone model.'),
          include_resource: z.boolean().optional(),
        })
        .strict(),
      outputSchema: toolOutputSchema(
        z.object({
          mode: z.enum(['brep-v9', 'solid-assembly']),
          certificate: certificateSchema,
          identity: identitySchema.nullable(),
          entity_count: z.number().int().nonnegative(),
          product_count: z.number().int().nonnegative(),
          byte_length: z.number().int().nonnegative(),
          step_text: z.string(),
        }),
      ),
      annotations,
    },
    async (input, context) => {
      try {
        const hasModel = input.model !== undefined
        const hasDirect = input.direct_document !== undefined
        if (hasModel === hasDirect) {
          throw new InvalidToolInputError('Provide exactly one of "model" or "direct_document" for cad_export_step.')
        }
        const includeResource = input.include_resource === true
        if (input.direct_document !== undefined) {
          return await exportDirectDocumentStep(
            input.direct_document,
            includeResource,
            input.units,
            context.mcpReq.signal,
          )
        }
        return await exportBrepModelStep(input.model!, includeResource, input.units)
      } catch (error) {
        return errorResult(
          error instanceof InvalidToolInputError
            ? error
            : new InvalidToolInputError(error instanceof Error ? error.message : 'STEP export failed.', {
                code: 'invalid_geometry',
              }),
        )
      }
    },
  )
}
