import type { McpToolsetProfile } from '../toolsetProfiles'

export const CODE_MODE_MAX_CODE_CHARS = 65_536
export const CODE_MODE_MAX_QUERY_CHARS = 256
export const CODE_MODE_MAX_TOOL_CALLS = 32
export const CODE_MODE_DEFAULT_TOOL_CALLS = 16
export const CODE_MODE_MAX_TIMEOUT_MS = 30_000
export const CODE_MODE_DEFAULT_TIMEOUT_MS = 15_000
export const CODE_MODE_MAX_LOG_ENTRIES = 64
export const CODE_MODE_MAX_LOG_CHARS = 16_384
export const CODE_MODE_MAX_RESULT_BYTES = 1_048_576
export const CODE_MODE_WORKER_JOIN_TIMEOUT_MS = 1_000
export const CODE_MODE_STASH_MAX_ENTRIES = 32
export const CODE_MODE_STASH_MAX_ENTRY_BYTES = 16 * 1024 * 1024
export const CODE_MODE_STASH_MAX_TOTAL_BYTES = 32 * 1024 * 1024
export const CODE_MODE_STASH_MAX_KEY_CHARS = 128
export const CODE_MODE_MAX_SANDBOX_ATTACHMENT_BYTES = 8 * 1024 * 1024

export interface CodeModeStashEntrySummary {
  readonly key: string
  readonly sha256: string
  readonly byte_length: number
  readonly updated_at: string
}

export interface CodeModeSandboxAttachment {
  readonly kind: 'image' | 'resource'
  readonly tool: string
  readonly mime_type?: string | undefined
  readonly uri?: string | undefined
  readonly byte_length: number
  readonly text?: string | undefined
  readonly data_base64?: string | undefined
}

export interface CodeModeToolDescriptor {
  readonly name: string
  readonly domain: McpToolsetProfile | 'other'
  readonly title?: string | undefined
  readonly description: string
  readonly readOnly: boolean
  readonly destructive: boolean
  readonly idempotent: boolean
  readonly inputProperties: readonly string[]
  readonly requiredProperties: readonly string[]
  readonly inputSchema?: Record<string, unknown> | undefined
  readonly outputSchema?: Record<string, unknown> | undefined
}

export interface CodeModeResourceDescriptor {
  readonly uri: string
  readonly name: string
  readonly title?: string | undefined
  readonly description?: string | undefined
  readonly mimeType?: string | undefined
}

export interface CodeModeSearchOptions {
  readonly query?: string | undefined
  readonly domain?: McpToolsetProfile | undefined
  readonly readOnlyOnly?: boolean | undefined
  readonly includeSchemas?: boolean | undefined
  readonly includeTypeScript?: boolean | undefined
  readonly limit?: number | undefined
}

export interface CodeModeToolCallTrace {
  readonly step: number
  readonly tool: string
  readonly duration_ms: number
  readonly ok: boolean
  readonly error_code?: string | undefined
}

export interface CodeModeAttachmentSummary {
  readonly kind: 'image' | 'resource'
  readonly tool: string
  readonly mime_type?: string | undefined
  readonly uri?: string | undefined
  readonly byte_length: number
}

export interface CodeModeExecuteOptions {
  readonly code: string
  readonly input?: Record<string, unknown> | undefined
  readonly timeoutMs?: number | undefined
  readonly maxToolCalls?: number | undefined
  readonly readOnly?: boolean | undefined
  readonly signal?: AbortSignal | undefined
}

export type CodeModeRawAttachment =
  | { readonly type: 'image'; readonly data: string; readonly mimeType: string }
  | {
      readonly type: 'resource'
      readonly resource: { readonly uri: string; readonly mimeType?: string; readonly text: string }
    }
  | {
      readonly type: 'resource'
      readonly resource: { readonly uri: string; readonly mimeType?: string; readonly blob: string }
    }

export interface CodeModeExecuteResult {
  readonly result: unknown
  readonly logs: readonly string[]
  readonly logs_truncated: boolean
  readonly tool_calls: readonly CodeModeToolCallTrace[]
  readonly attachments: readonly CodeModeAttachmentSummary[]
  readonly duration_ms: number
  readonly raw_attachments: readonly CodeModeRawAttachment[]
}

export function inferToolDomain(toolName: string): McpToolsetProfile | 'other' {
  if (toolName === 'openscad_direct_transaction' || toolName.startsWith('direct_') || toolName === 'sketch_solve') {
    return 'direct'
  }
  if (toolName === 'cad_parse_quantity' || toolName.startsWith('brep_') || toolName.startsWith('nurbs_'))
    return 'direct'
  if (toolName.startsWith('openscad_') || toolName.startsWith('editor_')) return 'openscad'
  if (toolName.startsWith('rush_')) return 'rush'
  if (toolName === 'cad_drawing_sheet' || toolName === 'cad_iso286_fit') return 'drawing'
  if (toolName.startsWith('cad_') || toolName.startsWith('mesh_')) return 'exchange'
  if (toolName.startsWith('cam_')) return 'cam'
  if (toolName.startsWith('cae_')) return 'cae'
  return 'other'
}
