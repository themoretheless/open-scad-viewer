import { readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { createConnection } from 'node:net'
import type { McpServer } from '@modelcontextprotocol/server'
import { z } from 'zod/v4'
import { errorResult, textResult } from './createServer/persistedFailureStatus'
import { InvalidToolInputError } from './publicError'

interface Action {
  parameter?: string
  type?: string | [string, ...string[]]
}
const actions: Record<string, Action> = JSON.parse(
  readFileSync(new URL('../../forma-studio/project/commands/actions.json', import.meta.url), 'utf8'),
)

async function invoke(action: string, args: unknown[], signal: AbortSignal) {
  const socketPath = process.env.OPENSCAD_NATIVE_EDITOR_SOCK || join(homedir(), '.openscad-viewer', 'native.sock')
  return new Promise<Record<string, unknown>>((resolve, reject) => {
    const socket = createConnection({ path: socketPath, signal })
    const chunks: Buffer[] = []
    let bytes = 0
    socket.setTimeout(60_000, () => socket.destroy(new Error('Native editor timed out')))
    socket.on('connect', () => socket.write(JSON.stringify({ action, args }) + '\n'))
    socket.on('data', (chunk: Buffer) => {
      bytes += chunk.length
      if (bytes > 32 * 1024 * 1024) socket.destroy(new Error('Native editor response exceeds 32 MiB'))
      else chunks.push(chunk)
    })
    socket.on('error', reject)
    socket.on('end', () => {
      socket.destroy()
      try {
        const reply = JSON.parse(Buffer.concat(chunks).toString('utf8'))
        if (reply.error) throw new InvalidToolInputError(reply.error)
        resolve(reply.result)
      } catch (error) {
        reject(error)
      }
    })
  })
}

// The MCP server, Code Mode discovery and the generated OpenCLI spec use this registration.
export function registerNativeEditorTools(server: McpServer) {
  const viewSize = z
    .object({ width: z.number().int().min(1).max(4096), height: z.number().int().min(1).max(4096) })
    .strict()
  for (const [action, spec] of Object.entries(actions)) {
    const parameter = spec.parameter
    const value = Array.isArray(spec.type)
      ? z.enum(spec.type)
      : spec.type === 'plane'
        ? z
            .object({
              origin: z.tuple([z.number(), z.number(), z.number()]),
              normal: z.tuple([z.number(), z.number(), z.number()]),
            })
            .strict()
        : spec.type === 'bodySide'
          ? z.object({ index: z.number().int().nonnegative(), side: z.enum(['near', 'far']) }).strict()
          : spec.type === 'bodyIndices'
            ? z.array(z.number().int().nonnegative())
            : spec.type === 'profileChoice'
              ? z.object({ index: z.number().int().nonnegative(), enabled: z.boolean() }).strict()
              : spec.type === 'sketchPick'
                ? z.object({ index: z.number().int().nonnegative(), point: z.tuple([z.number(), z.number()]) }).strict()
                : spec.type === 'bodyMaterial'
                  ? z
                      .object({
                        name: z.string().min(1).max(100),
                        color: z.string().regex(/^#[0-9a-f]{6}$/i),
                        metallic: z.number().min(0).max(1).optional(),
                        roughness: z.number().min(0).max(1).optional(),
                        opacity: z.number().min(0).max(1).optional(),
                      })
                      .strict()
                  : spec.type === 'sweepField'
                    ? z
                        .object({
                          field: z.enum([
                            'sections',
                            'deviation',
                            'pathTolerance',
                            'twist',
                            'normalX',
                            'normalY',
                            'normalZ',
                          ]),
                          text: z.string().max(128),
                        })
                        .strict()
                    : spec.type === 'slotDraftField'
                      ? z
                          .object({
                            field: z.enum(['ax', 'ay', 'bx', 'by', 'width', 'length']),
                            text: z.string().max(256),
                          })
                          .strict()
                      : spec.type === 'rectangle'
                        ? z
                            .object({
                              origin: z.tuple([z.number(), z.number()]),
                              size: z.tuple([z.number(), z.number()]),
                            })
                            .strict()
                        : spec.type === 'slotDimensions'
                          ? z
                              .object({
                                length: z.number().positive().optional(),
                                width: z.number().min(0.02).max(1e6).optional(),
                              })
                              .strict()
                              .refine(v => v.length !== undefined || v.width !== undefined)
                          : spec.type === 'nurbsCurveObject'
                            ? z
                                .object({
                                  id: z.string().min(1).max(256),
                                  name: z.string().min(1).max(256),
                                  curve: z
                                    .object({
                                      degree: z.number().int().positive(),
                                      knots: z.array(z.number()),
                                      controlPoints: z.array(z.tuple([z.number(), z.number(), z.number()])),
                                      weights: z.array(z.number().positive()),
                                      periodic: z.boolean().optional(),
                                    })
                                    .strict(),
                                })
                                .strict()
                            : spec.type === 'nurbsControlPoint'
                              ? z
                                  .object({
                                    u: z.number().int().nonnegative(),
                                    v: z.number().int().nonnegative(),
                                    point: z.tuple([z.number(), z.number(), z.number()]),
                                    weight: z.number().positive().max(1e6).optional(),
                                  })
                                  .strict()
                              : spec.type === 'sceneObject'
                                ? z.string().regex(/^(sketch|body|nurbs)-[0-9]+$/)
                                : spec.type === 'slotWidth'
                                  ? z.number().min(0.02).max(1e6)
                                  : spec.type === 'faceIndices'
                                    ? z.array(z.number().int().nonnegative())
                                    : spec.type === 'finiteNumber'
                                      ? z.number().finite()
                                      : spec.type === 'revolveAngle'
                                        ? z
                                            .number()
                                            .min(-360)
                                            .max(360)
                                            .refine(n => n !== 0)
                                        : spec.type === 'revolveSegments'
                                          ? z.number().int().min(8).max(128)
                                          : spec.type === 'height'
                                            ? z.number().refine(height => Math.abs(height) >= 0.00001)
                                            : spec.type === 'viewSize'
                                              ? viewSize
                                              : spec.type === 'splitterPointer'
                                                ? viewSize.extend({ x: z.number() })
                                                : spec.type === 'sketchGesture'
                                                  ? viewSize.extend({
                                                      points: z
                                                        .array(z.tuple([z.number(), z.number()]))
                                                        .min(2)
                                                        .max(512),
                                                      closed: z.boolean().optional(),
                                                    })
                                                  : spec.type === 'workbench'
                                                    ? z
                                                        .object({
                                                          width: z.number().nonnegative(),
                                                          height: z.number().nonnegative(),
                                                          split: z.number().min(0).max(100),
                                                          dockOpen: z.boolean(),
                                                          sketchPane: z.boolean(),
                                                          commandActive: z.boolean(),
                                                        })
                                                        .strict()
                                                    : spec.type === 'offset'
                                                      ? z.number().refine(distance => Math.abs(distance) >= 0.001)
                                                      : spec.type === 'sceneTransform'
                                                        ? z
                                                            .object({
                                                              delta: z.tuple([z.number(), z.number(), z.number()]),
                                                              angle: z.number(),
                                                              scale: z.number().min(0.001),
                                                            })
                                                            .strict()
                                                        : spec.type === 'sketchTransform'
                                                          ? z
                                                              .object({
                                                                delta: z.tuple([z.number(), z.number()]),
                                                                angle: z.number(),
                                                                scale: z.number().positive(),
                                                                pivot: z.tuple([z.number(), z.number()]).optional(),
                                                              })
                                                              .strict()
                                                          : spec.type === 'polyline'
                                                            ? z
                                                                .object({
                                                                  points: z
                                                                    .array(z.tuple([z.number(), z.number()]))
                                                                    .min(2)
                                                                    .max(512),
                                                                  closed: z.boolean(),
                                                                })
                                                                .strict()
                                                            : spec.type === 'point'
                                                              ? z.tuple([z.number(), z.number()])
                                                              : spec.type === 'points'
                                                                ? z.array(z.tuple([z.number(), z.number()])).length(2)
                                                                : spec.type === 'number'
                                                                  ? z.number().positive()
                                                                  : spec.type === 'boolean'
                                                                    ? z.boolean()
                                                                    : spec.type === 'integer'
                                                                      ? z.number().int().nonnegative()
                                                                      : z.string().max(250_000)
    const schema = z.object(parameter ? { [parameter]: value } : {}).strict()
    const name = action.replace(/[A-Z]/g, c => '_' + c.toLowerCase())
    server.registerTool(
      'editor_native_' + name,
      {
        description: `Run ${action} in the running Solid Rust action service.`,
        inputSchema: schema,
        annotations: {
          readOnlyHint: [
            'inspect',
            'exportStl',
            'exportMesh',
            'workbenchLayout',
            'inspectCommandPanel',
            'renderWorkspace',
            'renderWindow',
          ].includes(action),
        },
      },
      async (input, context) => {
        try {
          const result = await invoke(action, parameter ? [input[parameter]] : [], context.mcpReq.signal)
          if (action === 'renderWindow' && typeof result.data === 'string') {
            const { data, ...metadata } = result
            const info = textResult(metadata)
            return { ...info, content: [...info.content, { type: 'image' as const, mimeType: 'image/png', data }] }
          }
          return textResult(result)
        } catch (error) {
          return errorResult(error)
        }
      },
    )
  }
}
