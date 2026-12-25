export const LOCAL_EDITOR_PATH = '/__openscada/mcp-editor'
export const LOCAL_EDITOR_HEADER = 'x-openscada-editor'
export const LOCAL_EDITOR_TAB_HEADER = 'x-openscada-tab'
export const LOCAL_EDITOR_DEFAULT_PORT = 5173
export const LOCAL_EDITOR_TIMEOUT_MS = 8_000
export const LOCAL_EDITOR_MAX_BYTES = 8 * 1024 * 1024

export type EditorDocumentFormat = 'openscad' | 'rush' | 'direct' | 'step'

export type EditorBridgeCommandRequest =
  | {
      readonly action: 'inspect_state'
      readonly include_source?: boolean
      readonly include_direct_document?: boolean
    }
  | {
      readonly action: 'open_document'
      readonly format: EditorDocumentFormat
      readonly content: string
      readonly file_name?: string
    }
  | {
      readonly action: 'capture_viewport'
      readonly width?: number
      readonly height?: number
    }
  | {
      readonly action: 'animate_meshes'
      readonly spec: Record<string, unknown>
    }

export interface EditorTabSelectionSummary {
  readonly selected_mesh_index: number | null
  readonly selected_indices: readonly number[]
  readonly isolated: boolean
  readonly selected_hit: unknown
}

export interface EditorTabSolidSummary {
  readonly has_solid_draft: boolean
  readonly body_count: number | null
  readonly group_count: number | null
  readonly sketch_count: number | null
}

export interface EditorTabStateSnapshot {
  readonly mode: 'code' | 'solid' | 'mesh'
  readonly editor_open: boolean
  readonly file_name: string
  readonly language: 'openscad' | 'rush'
  readonly source_sha256: string
  readonly source_length: number
  readonly source?: string
  readonly rendering: boolean
  readonly rendered_quality: string
  readonly error: string | null
  readonly warnings: readonly string[]
  readonly mesh_count: number
  readonly triangle_count: number
  readonly volume: number
  readonly surface_area: number
  readonly selection: EditorTabSelectionSummary
  readonly solid: EditorTabSolidSummary
  readonly direct_document?: string
}

export interface EditorViewportCapturePayload {
  readonly capture_source: 'live-canvas' | 'scene-orthographic'
  readonly mime_type: 'image/png'
  readonly width: number
  readonly height: number
  readonly byte_length: number
  readonly png_base64: string
}

export interface EditorBridgeCommandReply {
  readonly ok: boolean
  readonly status: 'ok' | 'opened' | 'editor_blocked' | 'error'
  readonly message?: string
  readonly state?: EditorTabStateSnapshot
  readonly capture?: EditorViewportCapturePayload
  readonly opened_format?: EditorDocumentFormat
  readonly file_name?: string
}

export function isEditorPort(value: number): boolean {
  return Number.isInteger(value) && value >= 1 && value <= 65_535
}
