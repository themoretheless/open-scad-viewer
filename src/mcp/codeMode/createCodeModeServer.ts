import { McpServer, SUPPORTED_PROTOCOL_VERSIONS, type RequestId } from '@modelcontextprotocol/server'
import { z } from 'zod/v4'
import { createRushGraphMcpServer } from '../createRushGraphServer'
import { CACHE_FIVE_MINUTES } from '../createServer'
import { errorResult, textResult } from '../createServer/persistedFailureStatus'
import type { McpServerContext } from '../createServer/register/context'
import { installRequestLifecycle } from '../createServer/register/installRequestLifecycle'
import { toolErrorSchema } from '../createServer/schemas/executionAndBuildSchemas'
import { HeadlessGeometryService, type McpGeometryService } from '../geometryService'
import type { ModelStore } from '../modelStore'
import {
  OfficialOpenScadRuntimeSupervisor,
  type OfficialOpenScadRuntimeService,
} from '../officialOpenScadRuntimeService'
import { createStaticToolRegistration } from '../staticToolSchemas'
import { MCP_TOOLSET_PROFILES, type McpToolsetProfile } from '../toolsetProfiles'
import { CodeModeBackendBridge } from './backendBridge'
import { executeCodeModeScript } from './executeSandbox'
import {
  CODE_MODE_DEFAULT_TIMEOUT_MS,
  CODE_MODE_DEFAULT_TOOL_CALLS,
  CODE_MODE_MAX_CODE_CHARS,
  CODE_MODE_MAX_QUERY_CHARS,
  CODE_MODE_MAX_TIMEOUT_MS,
  CODE_MODE_MAX_TOOL_CALLS,
  CODE_MODE_STASH_MAX_ENTRIES,
  CODE_MODE_STASH_MAX_TOTAL_BYTES,
} from './types'

export const CODE_MODE_INSTRUCTIONS = `Code Mode exposes the entire OpenSCAD / Rush / B-rep / STEP / CAM / CAE / Live-Editor backend through just two compact tools:
1. Call cad_code_search(query?, domain?, include_typescript?) first to discover tool names, compact TypeScript signatures (.d.ts), optional JSON Schemas, and MCP resource URIs without loading 65+ tool schemas upfront.
2. Call cad_code_execute(code, input?) to run an async TypeScript or JavaScript orchestration script inside an isolated sandbox.

Sandbox globals available inside cad_code_execute:
- await tools.<toolName>(args) or await cad.call(toolName, args) — invoke any backend tool and receive its structured JSON output (throws on tool isError; err.toolError holds structured diagnostics).
- await cad.callWithAttachments(toolName, args) — returns { data, attachments } including base64/text payloads (e.g. STL/3MF/STEP/PNG) so one script can chain export -> mesh_inspect -> cam_slice_gcode.
- await cad.stash.put(key, value) / get(key) / list() / delete(key) / clear() — bounded session scratchpad to keep multi-megabyte DirectDocument / STEP / mesh intermediates across cad_code_execute turns off the prompt.
- await cad.readResource(uri) — read any MCP resource (e.g. "openscad://language/rush-1", "direct://schema", "cae://guide", "codemode://types.d.ts").
- await cad.search({ query, domain, include_typescript, include_schemas }) — inspect tool contracts inside code.
- input — frozen JSON object passed via cad_code_execute.input.
- console.log(...) — bounded execution logs returned in logs[].
Return a concise JSON-serializable summary from your script instead of dumping large intermediate meshes or STEP text into context.`

const staticToolRegistration = createStaticToolRegistration()
const codeModeErrorSchema = z.object({ error: toolErrorSchema })
const codeModeOutputSchema = <T extends z.ZodType>(success: T) => z.union([success, codeModeErrorSchema])

const searchOutputSchema = codeModeOutputSchema(
  z.object({
    total_tools: z.number().int().nonnegative(),
    matched_tools: z.number().int().nonnegative(),
    domains: z.record(z.string(), z.number().int().nonnegative()),
    tools: z.array(
      z.object({
        name: z.string(),
        domain: z.string(),
        title: z.string().optional(),
        description: z.string(),
        readOnly: z.boolean(),
        destructive: z.boolean(),
        idempotent: z.boolean(),
        inputProperties: z.array(z.string()),
        requiredProperties: z.array(z.string()),
        inputSchema: z.record(z.string(), z.unknown()).optional(),
        outputSchema: z.record(z.string(), z.unknown()).optional(),
      }),
    ),
    resources: z.array(
      z.object({
        uri: z.string(),
        name: z.string(),
        title: z.string().optional(),
        description: z.string().optional(),
        mimeType: z.string().optional(),
      }),
    ),
    typescript_declarations: z.string().optional(),
  }),
)

const executeOutputSchema = codeModeOutputSchema(
  z.object({
    result: z.unknown(),
    logs: z.array(z.string()),
    logs_truncated: z.boolean(),
    tool_calls: z.array(
      z.object({
        step: z.number().int().positive(),
        tool: z.string(),
        duration_ms: z.number().int().nonnegative(),
        ok: z.boolean(),
        error_code: z.string().optional(),
      }),
    ),
    attachments: z.array(
      z.object({
        kind: z.enum(['image', 'resource']),
        tool: z.string(),
        mime_type: z.string().optional(),
        uri: z.string().optional(),
        byte_length: z.number().int().nonnegative(),
      }),
    ),
    duration_ms: z.number().int().nonnegative(),
  }),
)

function registerCodeModeTools(staticServer: McpServer, bridge: CodeModeBackendBridge): void {
  staticServer.registerTool(
    'cad_code_search',
    {
      title: 'Search CAD / OpenSCAD / Rush / CAM / CAE capabilities',
      description:
        'Search available backend tools and MCP resources by keyword or domain. Set include_typescript=true for compact .d.ts signatures (token-optimal) or include_schemas=true for full JSON Schemas.',
      inputSchema: z
        .object({
          query: z.string().max(CODE_MODE_MAX_QUERY_CHARS).optional(),
          domain: z.enum(MCP_TOOLSET_PROFILES).optional(),
          read_only_only: z.boolean().optional(),
          include_schemas: z.boolean().default(false),
          include_typescript: z.boolean().default(false),
          limit: z.number().int().min(1).max(100).default(25),
        })
        .strict(),
      outputSchema: searchOutputSchema,
      annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    },
    async (input, context) => {
      try {
        const result = await bridge.searchCatalog(
          {
            query: input.query,
            domain: input.domain,
            readOnlyOnly: input.read_only_only,
            includeSchemas: input.include_schemas,
            includeTypeScript: input.include_typescript,
            limit: input.limit,
          },
          context.mcpReq.signal,
        )
        return textResult(result)
      } catch (error) {
        return errorResult(error)
      }
    },
  )

  staticServer.registerTool(
    'cad_code_execute',
    {
      title: 'Execute sandboxed CAD orchestration TypeScript / JavaScript',
      description:
        'Run an async TypeScript or JavaScript snippet in an isolated VM worker with tools.<name>(args), cad.callWithAttachments(tool, args), cad.stash, cad.readResource(uri), and input.',
      inputSchema: z
        .object({
          code: z.string().min(1).max(CODE_MODE_MAX_CODE_CHARS),
          input: z.record(z.string(), z.unknown()).optional(),
          timeout_ms: z.number().int().min(250).max(CODE_MODE_MAX_TIMEOUT_MS).default(CODE_MODE_DEFAULT_TIMEOUT_MS),
          max_tool_calls: z.number().int().min(1).max(CODE_MODE_MAX_TOOL_CALLS).default(CODE_MODE_DEFAULT_TOOL_CALLS),
          read_only: z.boolean().default(false),
          forward_attachments: z.boolean().default(false),
        })
        .strict(),
      outputSchema: executeOutputSchema,
      annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: false },
    },
    async (input, context) => {
      try {
        const executed = await executeCodeModeScript(bridge, {
          code: input.code,
          input: input.input,
          timeoutMs: input.timeout_ms,
          maxToolCalls: input.max_tool_calls,
          readOnly: input.read_only,
          signal: context.mcpReq.signal,
        })
        const wirePayload = {
          result: executed.result,
          logs: [...executed.logs],
          logs_truncated: executed.logs_truncated,
          tool_calls: [...executed.tool_calls],
          attachments: [...executed.attachments],
          duration_ms: executed.duration_ms,
        }
        if (!input.forward_attachments || executed.raw_attachments.length === 0) return textResult(wirePayload)
        return {
          content: [{ type: 'text' as const, text: JSON.stringify(wirePayload) }, ...executed.raw_attachments],
          structuredContent: wirePayload as Record<string, unknown>,
        }
      } catch (error) {
        return errorResult(error)
      }
    },
  )
}

function registerCodeModeMetadata(server: McpServer, bridge: CodeModeBackendBridge): void {
  server.registerResource(
    'codemode_guide',
    'codemode://guide',
    {
      title: 'Code Mode sandbox API and examples',
      description: 'Reference for tools.*, cad.callWithAttachments, cad.stash, TypeScript execution, and budgets.',
      mimeType: 'application/json',
      cacheHint: { ttlMs: CACHE_FIVE_MINUTES, cacheScope: 'private' },
    },
    async uri => ({
      contents: [
        {
          uri: uri.href,
          mimeType: 'application/json',
          text: JSON.stringify({
            schema: 'openscad-viewer/code-mode-v1',
            typescript_supported: true,
            types_resource_uri: 'codemode://types.d.ts',
            instructions: CODE_MODE_INSTRUCTIONS,
            limits: {
              max_code_chars: CODE_MODE_MAX_CODE_CHARS,
              max_tool_calls: CODE_MODE_MAX_TOOL_CALLS,
              default_tool_calls: CODE_MODE_DEFAULT_TOOL_CALLS,
              max_timeout_ms: CODE_MODE_MAX_TIMEOUT_MS,
              default_timeout_ms: CODE_MODE_DEFAULT_TIMEOUT_MS,
              stash_max_entries: CODE_MODE_STASH_MAX_ENTRIES,
              stash_max_total_bytes: CODE_MODE_STASH_MAX_TOTAL_BYTES,
            },
            examples: {
              rush_compile_and_check: [
                'const compiled = await tools.rush_frontend_compile({ source: String(input.source) });',
                'const checked = await tools.rush_check({ document: compiled.document });',
                'return { volume_mm3: checked.analysis.volume, bounds: checked.analysis.bounds, checks: checked.checks };',
              ].join('\n'),
              export_and_slice_pipeline: [
                'const exp = await cad.callWithAttachments("rush_export", { document: input.doc, format: "stl_binary" });',
                'const stlBase64 = exp.attachments[0]?.data_base64!;',
                'const mesh = await tools.mesh_inspect({ target: { file_name: "part.stl", data_base64: stlBase64 } });',
                'return { watertight: mesh.watertight, volume_mm3: mesh.volume_mm3 };',
              ].join('\n'),
            },
          }),
        },
      ],
    }),
  )

  server.registerResource(
    'codemode_types',
    'codemode://types.d.ts',
    {
      title: 'Code Mode full TypeScript declarations (.d.ts)',
      description: 'Ambient TypeScript signatures for cad.*, cad.stash.*, and every active backend tool.',
      mimeType: 'text/typescript',
      cacheHint: { ttlMs: CACHE_FIVE_MINUTES, cacheScope: 'private' },
    },
    async (uri, context) => ({
      contents: [
        {
          uri: uri.href,
          mimeType: 'text/typescript',
          text: await bridge.renderFullTypeScriptSdk(context.mcpReq.signal),
        },
      ],
    }),
  )

  server.registerPrompt(
    'codemode_cad_workflow',
    {
      title: 'Author and validate CAD geometry in Code Mode',
      description: 'Discover TypeScript signatures via cad_code_search and batch CAD steps in cad_code_execute.',
      argsSchema: z.object({ goal: z.string().min(1).max(2_048) }),
    },
    ({ goal }) => ({
      messages: [
        {
          role: 'user' as const,
          content: {
            type: 'text' as const,
            text: `Complete this CAD engineering task using Code Mode: ${goal}\n1. Call cad_code_search with relevant keywords and include_typescript=true for the exact tools you need.\n2. Run a TypeScript/JS cad_code_execute script that compiles, validates geometry/clearances, stashes large intermediates in cad.stash if multi-turn, and returns a concise JSON report.`,
          },
        },
      ],
    }),
  )
}

export interface CreateCodeModeServerOptions {
  readonly store: ModelStore
  readonly geometry?: McpGeometryService
  readonly officialRuntime?: OfficialOpenScadRuntimeService
  readonly localEditor?: boolean
  readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
  readonly onRequestSettled?: (requestId: RequestId) => void
  readonly onRequestCancelled?: (requestId: RequestId) => void
}

/** Attach a lightweight 2-tool Code Mode MCP front server to an already connected backend bridge. */
export function createCodeModeFrontServer(
  bridge: CodeModeBackendBridge,
  lifecycle?: {
    store: ModelStore
    onRequestSettled: (requestId: RequestId) => void
    onRequestCancelled?: (requestId: RequestId) => void
  },
): McpServer {
  const server = new McpServer(
    {
      name: 'open-scad-viewer-codemode',
      version: '0.1.0',
      description:
        'Token-efficient Code Mode sandbox (search + TS/JS execution) over OpenSCAD, Rush, B-rep, CAM, and CAE.',
    },
    {
      supportedProtocolVersions: ['2026-07-28', ...SUPPORTED_PROTOCOL_VERSIONS],
      instructions: CODE_MODE_INSTRUCTIONS,
      cacheHints: {
        'server/discover': { ttlMs: CACHE_FIVE_MINUTES, cacheScope: 'private' },
        'tools/list': { ttlMs: CACHE_FIVE_MINUTES, cacheScope: 'private' },
        'prompts/list': { ttlMs: CACHE_FIVE_MINUTES, cacheScope: 'private' },
      },
    },
  )
  registerCodeModeTools(staticToolRegistration(server), bridge)
  registerCodeModeMetadata(server, bridge)
  if (lifecycle) {
    installRequestLifecycle({
      options: {
        store: lifecycle.store,
        onRequestSettled: lifecycle.onRequestSettled,
        ...(lifecycle.onRequestCancelled ? { onRequestCancelled: lifecycle.onRequestCancelled } : {}),
      },
      server,
    } as unknown as McpServerContext)
  }
  return server
}

/**
 * Create a standalone Code Mode MCP server exposing only `cad_code_search` and
 * `cad_code_execute` while delegating calls in-memory to the full CAD backend.
 */
export async function createCodeModeMcpServer(options: CreateCodeModeServerOptions): Promise<{
  readonly server: McpServer
  readonly bridge: CodeModeBackendBridge
  close(): Promise<void>
}> {
  const geometry = options.geometry ?? new HeadlessGeometryService()
  const officialRuntime = options.officialRuntime ?? new OfficialOpenScadRuntimeSupervisor()
  const backendServer = createRushGraphMcpServer({
    store: options.store,
    geometry,
    officialRuntime,
    ...(options.localEditor !== undefined ? { localEditor: options.localEditor } : {}),
    ...(options.backendProfiles !== undefined ? { toolsetProfiles: options.backendProfiles } : {}),
  })
  const bridge = await CodeModeBackendBridge.connect(backendServer)
  const server = createCodeModeFrontServer(
    bridge,
    options.onRequestSettled
      ? {
          store: options.store,
          onRequestSettled: options.onRequestSettled,
          ...(options.onRequestCancelled ? { onRequestCancelled: options.onRequestCancelled } : {}),
        }
      : undefined,
  )
  return {
    server,
    bridge,
    async close() {
      await Promise.allSettled([server.close(), bridge.close()])
    },
  }
}
