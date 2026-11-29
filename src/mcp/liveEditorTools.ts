import type { McpServer } from '@modelcontextprotocol/server'
import { registerNativeEditorTools } from './nativeEditorTools'
import { z } from 'zod/v4'
import {
  LOCAL_EDITOR_DEFAULT_PORT,
  LOCAL_EDITOR_HEADER,
  LOCAL_EDITOR_PATH,
  LOCAL_EDITOR_TIMEOUT_MS,
  isEditorPort,
  type EditorBridgeCommandReply,
  type EditorBridgeCommandRequest,
  type EditorTabStateSnapshot,
  type EditorViewportCapturePayload,
} from '../core/localEditorProtocol'
import { toolOutputSchema } from './createServer/officialToolInputSchema'
import { errorResult, textResult } from './createServer/persistedFailureStatus'

export type LiveEditorTransportStatus =
  | 'ok'
  | 'opened'
  | 'editor_blocked'
  | 'vite_ready_no_tab'
  | 'busy'
  | 'unconfirmed'
  | 'no_editor'
  | 'error'

const portSchema = z
  .number()
  .int()
  .min(1)
  .max(65_535)
  .optional()
  .describe('Local Vite editor port. Defaults to OPENSCAD_EDITOR_PORT or 5173.')

export function resolveEditorPort(explicitPort?: number): number {
  const port = explicitPort ?? Number(process.env.OPENSCAD_EDITOR_PORT ?? LOCAL_EDITOR_DEFAULT_PORT)
  if (!isEditorPort(port)) throw new TypeError('OPENSCAD_EDITOR_PORT must be a TCP port from 1 to 65535.')
  return port
}

async function fetchLocalEditorBridgeUrl(port: number, init: RequestInit): Promise<Response> {
  try {
    return await fetch(`http://127.0.0.1:${port}${LOCAL_EDITOR_PATH}`, init)
  } catch (firstError) {
    if (init.signal?.aborted || (firstError instanceof Error && firstError.name === 'TimeoutError')) {
      throw firstError
    }
    return await fetch(`http://localhost:${port}${LOCAL_EDITOR_PATH}`, init)
  }
}

export async function probeLocalEditorStatus(
  explicitPort?: number,
  signal?: AbortSignal,
): Promise<{ port: number; status: 'tab_ready' | 'vite_ready_no_tab' | 'busy' | 'unreachable' }> {
  const port = resolveEditorPort(explicitPort)
  const combinedSignal = signal ? AbortSignal.any([signal, AbortSignal.timeout(2_500)]) : AbortSignal.timeout(2_500)
  try {
    const response = await fetchLocalEditorBridgeUrl(port, {
      method: 'POST',
      redirect: 'error',
      headers: { [LOCAL_EDITOR_HEADER]: 'open', 'Content-Type': 'application/json' },
      body: '',
      signal: combinedSignal,
    })
    await response.body?.cancel()
    const status =
      response.headers.get(LOCAL_EDITOR_HEADER) !== 'bridge'
        ? 'unreachable'
        : response.status === 400
          ? 'tab_ready'
          : response.status === 412
            ? 'vite_ready_no_tab'
            : response.status === 409
              ? 'busy'
              : 'unreachable'
    return { port, status }
  } catch (error) {
    if (signal?.aborted) throw error
    return { port, status: 'unreachable' }
  }
}

export async function invokeLocalEditorCommand(
  request: EditorBridgeCommandRequest,
  explicitPort?: number,
  signal?: AbortSignal,
): Promise<{
  port: number
  status: LiveEditorTransportStatus
  message?: string
  state?: EditorTabStateSnapshot
  capture?: EditorViewportCapturePayload
  opened_format?: 'openscad' | 'rush' | 'direct' | 'step'
  file_name?: string
}> {
  const port = resolveEditorPort(explicitPort)
  const timeoutSignal = AbortSignal.timeout(LOCAL_EDITOR_TIMEOUT_MS + 1_500)
  const combinedSignal = signal ? AbortSignal.any([signal, timeoutSignal]) : timeoutSignal
  try {
    const response = await fetchLocalEditorBridgeUrl(port, {
      method: 'POST',
      redirect: 'error',
      headers: { [LOCAL_EDITOR_HEADER]: 'command', 'Content-Type': 'application/json' },
      body: JSON.stringify(request),
      signal: combinedSignal,
    })
    if (response.headers.get(LOCAL_EDITOR_HEADER) !== 'bridge') {
      await response.body?.cancel()
      return { port, status: 'no_editor' }
    }
    if (response.status === 412) {
      await response.body?.cancel()
      return { port, status: 'vite_ready_no_tab' }
    }
    if (response.status === 409) {
      await response.body?.cancel()
      return { port, status: 'busy' }
    }
    if (response.status === 504) {
      await response.body?.cancel()
      return { port, status: 'unconfirmed' }
    }
    const payload = (await response.json().catch(() => null)) as EditorBridgeCommandReply | null
    if (!payload) {
      return { port, status: response.status === 200 ? 'ok' : 'no_editor' }
    }
    return {
      port,
      status: payload.status,
      ...(payload.message !== undefined ? { message: payload.message } : {}),
      ...(payload.state !== undefined ? { state: payload.state } : {}),
      ...(payload.capture !== undefined ? { capture: payload.capture } : {}),
      ...(payload.opened_format !== undefined ? { opened_format: payload.opened_format } : {}),
      ...(payload.file_name !== undefined ? { file_name: payload.file_name } : {}),
    }
  } catch (error) {
    if (signal?.aborted) throw error
    return {
      port,
      status: error instanceof Error && error.name === 'TimeoutError' ? 'unconfirmed' : 'no_editor',
    }
  }
}

const stateSnapshotSchema = z.object({
  mode: z.enum(['code', 'solid', 'mesh']),
  editor_open: z.boolean(),
  file_name: z.string(),
  language: z.enum(['openscad', 'rush']),
  source_sha256: z.string(),
  source_length: z.number().int().nonnegative(),
  source: z.string().optional(),
  rendering: z.boolean(),
  rendered_quality: z.string(),
  error: z.string().nullable(),
  warnings: z.array(z.string()),
  mesh_count: z.number().int().nonnegative(),
  triangle_count: z.number().int().nonnegative(),
  volume: z.number(),
  surface_area: z.number(),
  selection: z.object({
    selected_mesh_index: z.number().int().nullable(),
    selected_indices: z.array(z.number().int()),
    isolated: z.boolean(),
    selected_hit: z.unknown(),
  }),
  solid: z.object({
    has_solid_draft: z.boolean(),
    body_count: z.number().int().nonnegative().nullable(),
    group_count: z.number().int().nonnegative().nullable(),
    sketch_count: z.number().int().nonnegative().nullable(),
  }),
  direct_document: z.string().optional(),
})

const transportStatusSchema = z.enum([
  'ok',
  'opened',
  'editor_blocked',
  'vite_ready_no_tab',
  'busy',
  'unconfirmed',
  'no_editor',
  'error',
])

function registerEditorInspectStateTool(server: McpServer): void {
  server.registerTool(
    'editor_inspect_state',
    {
      title: 'Inspect live browser editor state and selection',
      description:
        'Read the active mode (code/solid/mesh), file name, scene metrics, live viewport selection, and optional OpenSCAD/Rush source or Solid DirectDocument from an open local browser tab.',
      inputSchema: z
        .object({
          port: portSchema,
          include_source: z.boolean().default(false),
          include_direct_document: z.boolean().default(false),
        })
        .strict(),
      outputSchema: toolOutputSchema(
        z.object({
          port: z.number().int().min(1).max(65_535),
          status: transportStatusSchema,
          message: z.string().optional(),
          state: stateSnapshotSchema.nullable(),
        }),
      ),
      annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    },
    async (input, context) => {
      try {
        const res = await invokeLocalEditorCommand(
          {
            action: 'inspect_state',
            include_source: input.include_source,
            include_direct_document: input.include_direct_document,
          },
          input.port,
          context.mcpReq.signal,
        )
        return textResult({
          port: res.port,
          status: res.status,
          ...(res.message !== undefined ? { message: res.message } : {}),
          state: res.state ?? null,
        })
      } catch (error) {
        return errorResult(error)
      }
    },
  )
}

function registerEditorOpenDocumentTool(server: McpServer): void {
  server.registerTool(
    'editor_open_document',
    {
      title: 'Open OpenSCAD, Rush, DirectDocument, or STEP in live browser tab',
      description:
        'Push OpenSCAD (.scad), Rush (.r), Solid DirectDocument JSON, or ISO 10303-21 STEP directly into an open local browser tab and wait for tab acknowledgment.',
      inputSchema: z
        .object({
          format: z.enum(['openscad', 'rush', 'direct', 'step']),
          content: z
            .string()
            .min(1)
            .max(6 * 1024 * 1024),
          file_name: z.string().min(1).max(128).optional(),
          port: portSchema,
        })
        .strict(),
      outputSchema: toolOutputSchema(
        z.object({
          port: z.number().int().min(1).max(65_535),
          status: transportStatusSchema,
          opened_format: z.enum(['openscad', 'rush', 'direct', 'step']).optional(),
          file_name: z.string().optional(),
          message: z.string().optional(),
        }),
      ),
      annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: false, openWorldHint: false },
    },
    async (input, context) => {
      try {
        const res = await invokeLocalEditorCommand(
          {
            action: 'open_document',
            format: input.format,
            content: input.content,
            ...(input.file_name !== undefined ? { file_name: input.file_name } : {}),
          },
          input.port,
          context.mcpReq.signal,
        )
        return textResult({
          port: res.port,
          status: res.status,
          ...(res.opened_format !== undefined ? { opened_format: res.opened_format } : {}),
          ...(res.file_name !== undefined ? { file_name: res.file_name } : {}),
          ...(res.message !== undefined ? { message: res.message } : {}),
        })
      } catch (error) {
        return errorResult(error)
      }
    },
  )
}

function registerEditorCaptureViewportTool(server: McpServer): void {
  server.registerTool(
    'editor_capture_viewport',
    {
      title: 'Capture PNG screenshot from live browser editor viewport',
      description:
        'Capture a PNG snapshot of the live 3D viewport in the open browser tab (with orthographic scene fallback if the GPU drawing buffer is not preserved).',
      inputSchema: z
        .object({
          port: portSchema,
          width: z.number().int().min(128).max(2048).optional(),
          height: z.number().int().min(128).max(2048).optional(),
        })
        .strict(),
      outputSchema: toolOutputSchema(
        z.object({
          port: z.number().int().min(1).max(65_535),
          status: transportStatusSchema,
          capture_source: z.enum(['live-canvas', 'scene-orthographic']).nullable(),
          width: z.number().int().positive().nullable(),
          height: z.number().int().positive().nullable(),
          byte_length: z.number().int().nonnegative().nullable(),
          message: z.string().optional(),
        }),
      ),
      annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    },
    async (input, context) => {
      try {
        const res = await invokeLocalEditorCommand(
          {
            action: 'capture_viewport',
            ...(input.width !== undefined ? { width: input.width } : {}),
            ...(input.height !== undefined ? { height: input.height } : {}),
          },
          input.port,
          context.mcpReq.signal,
        )
        const cap = res.capture
        const structured = {
          port: res.port,
          status: res.status,
          capture_source: cap?.capture_source ?? null,
          width: cap?.width ?? null,
          height: cap?.height ?? null,
          byte_length: cap?.byte_length ?? null,
          ...(res.message !== undefined ? { message: res.message } : {}),
        }
        if (!cap) return textResult(structured)
        return {
          structuredContent: structured,
          content: [
            { type: 'text' as const, text: JSON.stringify(structured) },
            { type: 'image' as const, mimeType: 'image/png', data: cap.png_base64 },
          ],
        }
      } catch (error) {
        return errorResult(error)
      }
    },
  )
}

export function registerLiveEditorTools(server: McpServer): void {
  registerNativeEditorTools(server)
  registerEditorInspectStateTool(server)
  registerEditorOpenDocumentTool(server)
  registerEditorCaptureViewportTool(server)
}
