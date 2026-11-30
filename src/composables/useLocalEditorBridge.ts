import { onMounted, onUnmounted } from 'svet'
import type { DirectDocument } from '../app/directModeling'
import {
  MAX_WORKSPACE_FILE_NAME_LENGTH,
  MAX_WORKSPACE_SOURCE_LENGTH,
  workspaceSourceByteLength,
} from '../app/workspaceDocument'
import type { OpenScadHandoffDocument } from '../core/handoffBundle'
import {
  LOCAL_EDITOR_HEADER,
  LOCAL_EDITOR_PATH,
  LOCAL_EDITOR_TAB_HEADER,
  type EditorBridgeCommandReply,
  type EditorBridgeCommandRequest,
  type EditorTabStateSnapshot,
  type EditorViewportCapturePayload,
} from '../core/localEditorProtocol'
import type { MeshData } from '../core/mesh'
import { storageGet } from '../core/safeStorage'
import { truncateWellFormed } from '../core/unicode'
import { isRushFrontend, withSourceExtension } from '../language/rushFrontendDetect'

export interface LocalEditorLiveHooks {
  readonly canReplaceDocument: () => boolean
  readonly openSourceInEditor: (source: string, fileName: string, language: 'openscad' | 'rush') => Promise<void>
  readonly openSolidInEditor: (document: DirectDocument) => Promise<void> | void
  readonly readWorkspaceState: () => {
    mode: 'code' | 'solid' | 'mesh'
    editorOpen: boolean
    fileName: string
    source: string
    rendering: boolean
    renderedQuality: string
    error: string
    warnings: readonly string[]
    meshCount: number
    triangleCount: number
    volume: number
    surfaceArea: number
    selectedMeshIndex: number | null
    selectedIndices: readonly number[]
    isolated: boolean
    selectedHit: unknown
  }
  readonly getCanvas: () => HTMLCanvasElement | null
  readonly getSceneMeshes: () => readonly MeshData[]
}

export type LocalEditorBridgeInput = ((document: OpenScadHandoffDocument) => Promise<boolean>) | LocalEditorLiveHooks

const SOLID_STORAGE_KEY = 'scad-solid-modeler-v1'

async function sha256Hex(text: string): Promise<string> {
  if (typeof crypto !== 'undefined' && crypto.subtle) {
    const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text))
    return Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, '0')).join('')
  }
  return '0'.repeat(64)
}

function clampFileName(rawName: string, source: string): string {
  const name = withSourceExtension(rawName, source)
  const extIndex = name.lastIndexOf('.')
  const extension = extIndex >= 0 ? name.slice(extIndex) : '.scad'
  const stem = extIndex >= 0 ? name.slice(0, extIndex) : name
  return truncateWellFormed(stem, MAX_WORKSPACE_FILE_NAME_LENGTH - extension.length) + extension
}

async function readSolidDraftInfo(includeDocument: boolean): Promise<{
  hasSolidDraft: boolean
  bodyCount: number | null
  groupCount: number | null
  sketchCount: number | null
  directDocument?: string
}> {
  const markerOrJson = storageGet(SOLID_STORAGE_KEY)
  if (!markerOrJson) {
    return { hasSolidDraft: false, bodyCount: null, groupCount: null, sketchCount: null }
  }
  try {
    const { readSolidDraftSnapshot, solidDraftSnapshotId } = await import('../kernel/solidDraftStore')
    const snapshotId = solidDraftSnapshotId(markerOrJson)
    const rawJson = snapshotId ? await readSolidDraftSnapshot(markerOrJson) : markerOrJson
    const parsed = JSON.parse(rawJson) as {
      bodies?: unknown[]
      groups?: unknown[]
      sketches?: unknown[]
    }
    return {
      hasSolidDraft: true,
      bodyCount: Array.isArray(parsed.bodies) ? parsed.bodies.length : 0,
      groupCount: Array.isArray(parsed.groups) ? parsed.groups.length : 0,
      sketchCount: Array.isArray(parsed.sketches) ? parsed.sketches.length : 0,
      ...(includeDocument ? { directDocument: rawJson } : {}),
    }
  } catch {
    return { hasSolidDraft: true, bodyCount: null, groupCount: null, sketchCount: null }
  }
}

function renderOrthographicFallbackPng(
  meshes: readonly MeshData[],
  width: number,
  height: number,
): EditorViewportCapturePayload {
  const canvas = document.createElement('canvas')
  canvas.width = width
  canvas.height = height
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('2D canvas context unavailable for fallback viewport capture.')
  ctx.fillStyle = '#181a20'
  ctx.fillRect(0, 0, width, height)
  const invSqrt2 = 1 / Math.sqrt(2)
  const invSqrt6 = 1 / Math.sqrt(6)
  const projected: Array<[number, number, number, number, number, number]> = []
  let minX = Infinity
  let minY = Infinity
  let maxX = -Infinity
  let maxY = -Infinity
  for (const mesh of meshes) {
    const v = mesh.vertices
    const idx = mesh.indices
    const t = mesh.transform
    for (let i = 0; i + 2 < idx.length && projected.length < 25_000; i += 3) {
      const pts: Array<[number, number]> = []
      for (let k = 0; k < 3; k++) {
        const b = idx[i + k]! * 6
        const lx = v[b] ?? 0
        const ly = v[b + 1] ?? 0
        const lz = v[b + 2] ?? 0
        const wx = t[0]! * lx + t[1]! * ly + t[2]! * lz + t[3]!
        const wy = t[4]! * lx + t[5]! * ly + t[6]! * lz + t[7]!
        const wz = t[8]! * lx + t[9]! * ly + t[10]! * lz + t[11]!
        const px = (wx - wy) * invSqrt2
        const py = (-wx - wy + 2 * wz) * invSqrt6
        if (px < minX) minX = px
        if (px > maxX) maxX = px
        if (py < minY) minY = py
        if (py > maxY) maxY = py
        pts.push([px, py])
      }
      projected.push([pts[0]![0], pts[0]![1], pts[1]![0], pts[1]![1], pts[2]![0], pts[2]![1]])
    }
  }
  if (projected.length > 0 && Number.isFinite(minX)) {
    const scale = Math.min(width - 32, height - 32) / Math.max(maxX - minX, maxY - minY, 1e-6)
    const cx = (minX + maxX) / 2
    const cy = (minY + maxY) / 2
    ctx.strokeStyle = '#6ea8fe'
    ctx.fillStyle = 'rgba(78, 134, 228, 0.28)'
    ctx.lineWidth = 0.75
    for (const [x0, y0, x1, y1, x2, y2] of projected) {
      ctx.beginPath()
      ctx.moveTo((x0 - cx) * scale + width / 2, height / 2 - (y0 - cy) * scale)
      ctx.lineTo((x1 - cx) * scale + width / 2, height / 2 - (y1 - cy) * scale)
      ctx.lineTo((x2 - cx) * scale + width / 2, height / 2 - (y2 - cy) * scale)
      ctx.closePath()
      ctx.fill()
      ctx.stroke()
    }
  }
  const dataUrl = canvas.toDataURL('image/png')
  const base64 = dataUrl.slice(dataUrl.indexOf(',') + 1)
  return {
    capture_source: 'scene-orthographic',
    mime_type: 'image/png',
    width,
    height,
    byte_length: Math.floor((base64.length * 3) / 4),
    png_base64: base64,
  }
}

async function captureViewportFromHooks(
  hooks: LocalEditorLiveHooks,
  reqWidth?: number,
  reqHeight?: number,
): Promise<EditorViewportCapturePayload> {
  await new Promise<void>(resolve => requestAnimationFrame(() => resolve()))
  const activeCanvas = hooks.getCanvas() ?? document.querySelector<HTMLCanvasElement>('canvas')
  if (activeCanvas && activeCanvas.width > 0 && activeCanvas.height > 0) {
    try {
      const dataUrl = activeCanvas.toDataURL('image/png')
      const base64 = dataUrl.slice(dataUrl.indexOf(',') + 1)
      // Non-preserved WebGPU/WebGL buffers produce tiny blank PNGs; fall back when empty and scene has meshes.
      if (base64.length > 1_200 || hooks.getSceneMeshes().length === 0) {
        return {
          capture_source: 'live-canvas',
          mime_type: 'image/png',
          width: activeCanvas.width,
          height: activeCanvas.height,
          byte_length: Math.floor((base64.length * 3) / 4),
          png_base64: base64,
        }
      }
    } catch {
      // Fall through to orthographic scene projection.
    }
  }
  return renderOrthographicFallbackPng(hooks.getSceneMeshes(), reqWidth ?? 512, reqHeight ?? 512)
}

async function executeBridgeCommand(
  hooks: LocalEditorLiveHooks,
  request: EditorBridgeCommandRequest,
): Promise<{ httpStatus: 200 | 422 | 500; reply: EditorBridgeCommandReply }> {
  try {
    if (request.action === 'inspect_state') {
      const raw = hooks.readWorkspaceState()
      const solidInfo = await readSolidDraftInfo(request.include_direct_document === true)
      const language: 'openscad' | 'rush' =
        raw.fileName.endsWith('.r') || isRushFrontend(raw.source) ? 'rush' : 'openscad'
      const state: EditorTabStateSnapshot = {
        mode: raw.mode,
        editor_open: raw.editorOpen,
        file_name: raw.fileName,
        language,
        source_sha256: await sha256Hex(raw.source),
        source_length: raw.source.length,
        ...(request.include_source ? { source: raw.source } : {}),
        rendering: raw.rendering,
        rendered_quality: raw.renderedQuality,
        error: raw.error || null,
        warnings: [...raw.warnings],
        mesh_count: raw.meshCount,
        triangle_count: raw.triangleCount,
        volume: raw.volume,
        surface_area: raw.surfaceArea,
        selection: {
          selected_mesh_index: raw.selectedMeshIndex,
          selected_indices: [...raw.selectedIndices],
          isolated: raw.isolated,
          selected_hit: raw.selectedHit ?? null,
        },
        solid: {
          has_solid_draft: solidInfo.hasSolidDraft,
          body_count: solidInfo.bodyCount,
          group_count: solidInfo.groupCount,
          sketch_count: solidInfo.sketchCount,
        },
        ...(solidInfo.directDocument !== undefined ? { direct_document: solidInfo.directDocument } : {}),
      }
      return { httpStatus: 200, reply: { ok: true, status: 'ok', state } }
    }
    if (request.action === 'capture_viewport') {
      const capture = await captureViewportFromHooks(hooks, request.width, request.height)
      return { httpStatus: 200, reply: { ok: true, status: 'ok', capture } }
    }
    if (!hooks.canReplaceDocument()) {
      return {
        httpStatus: 422,
        reply: { ok: false, status: 'editor_blocked', message: 'Browser workspace is busy or has an active conflict.' },
      }
    }
    if (request.format === 'openscad' || request.format === 'rush') {
      if (workspaceSourceByteLength(request.content) > MAX_WORKSPACE_SOURCE_LENGTH) {
        return { httpStatus: 422, reply: { ok: false, status: 'editor_blocked', message: 'Source exceeds limit.' } }
      }
      const fallbackName = request.format === 'rush' ? 'model.r' : 'model.scad'
      const nextName = clampFileName(request.file_name ?? fallbackName, request.content)
      await hooks.openSourceInEditor(request.content, nextName, request.format)
      return {
        httpStatus: 200,
        reply: { ok: true, status: 'opened', opened_format: request.format, file_name: nextName },
      }
    }
    if (request.format === 'direct') {
      const { parseDirectDocument } = await import('../app/directModeling')
      const parsed = parseDirectDocument(request.content)
      await hooks.openSolidInEditor(parsed)
      return {
        httpStatus: 200,
        reply: { ok: true, status: 'opened', opened_format: 'direct', file_name: request.file_name ?? 'model.json' },
      }
    }
    const [{ emptyDirectDocument }, { importStepForWorkbench }] = await Promise.all([
      import('../app/directModeling'),
      import('../kernel/cadStepRouting'),
    ])
    const imported = importStepForWorkbench(request.content)
    await hooks.openSolidInEditor({ ...emptyDirectDocument(), bodies: imported.bodies })
    return {
      httpStatus: 200,
      reply: { ok: true, status: 'opened', opened_format: 'step', file_name: request.file_name ?? 'model.step' },
    }
  } catch (error) {
    return {
      httpStatus: 500,
      reply: { ok: false, status: 'error', message: error instanceof Error ? error.message : String(error) },
    }
  }
}

export function useLocalEditorBridge(input: LocalEditorBridgeInput) {
  let timer: ReturnType<typeof setTimeout> | undefined
  const lifecycle = new AbortController()
  const tabId =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : Math.random().toString(36).slice(2, 12)
  const tabHeader = () =>
    `${tabId}:${typeof document !== 'undefined' && document.visibilityState === 'hidden' ? '0' : '1'}`
  const openHandoff = async (doc: OpenScadHandoffDocument): Promise<boolean> => {
    if (typeof input === 'function') return input(doc)
    if (!input.canReplaceDocument() || workspaceSourceByteLength(doc.source) > MAX_WORKSPACE_SOURCE_LENGTH) return false
    const nextFileName = clampFileName(doc.name, doc.source)
    const language: 'openscad' | 'rush' =
      nextFileName.endsWith('.r') || isRushFrontend(doc.source) ? 'rush' : 'openscad'
    await input.openSourceInEditor(doc.source, nextFileName, language)
    return true
  }

  async function poll() {
    try {
      const response = await fetch(LOCAL_EDITOR_PATH, {
        cache: 'no-store',
        headers: {
          [LOCAL_EDITOR_HEADER]: 'poll',
          [LOCAL_EDITOR_TAB_HEADER]: tabHeader(),
        },
        signal: lifecycle.signal,
      })
      if (response.headers.get(LOCAL_EDITOR_HEADER) !== 'bridge') {
        lifecycle.abort()
        return
      }
      if (response.status === 204) return
      if (!response.ok || !response.headers.get('content-type')?.startsWith('application/json')) {
        lifecycle.abort()
        return
      }
      const { id, bundle, request } = (await response.json()) as {
        id?: unknown
        bundle?: unknown
        request?: EditorBridgeCommandRequest
      }
      if (typeof id !== 'string' || !/^[a-f0-9-]{36}$/.test(id) || lifecycle.signal.aborted) return
      if (request && typeof input !== 'function') {
        const { httpStatus, reply } = await executeBridgeCommand(input, request)
        await fetch(LOCAL_EDITOR_PATH, {
          method: 'POST',
          headers: {
            [LOCAL_EDITOR_HEADER]: `reply:${httpStatus}:${id}`,
            [LOCAL_EDITOR_TAB_HEADER]: tabHeader(),
            'Content-Type': 'application/json',
          },
          body: JSON.stringify(reply),
          signal: lifecycle.signal,
        })
        return
      }
      let opened = false
      try {
        const { verifyOpenScadHandoffBundle } = await import('../core/handoffBundle')
        const verified = verifyOpenScadHandoffBundle(bundle)
        if (verified.origin === 'mcp-catalog') opened = await openHandoff(verified.document)
      } finally {
        await fetch(LOCAL_EDITOR_PATH, {
          method: 'POST',
          headers: {
            [LOCAL_EDITOR_HEADER]: `${opened ? 'opened' : 'blocked'}:${id}`,
            [LOCAL_EDITOR_TAB_HEADER]: tabHeader(),
          },
          signal: lifecycle.signal,
        })
      }
    } catch {
      // A local server restart can interrupt a poll. The next poll reconnects.
    } finally {
      if (!lifecycle.signal.aborted) {
        timer = setTimeout(poll, document.visibilityState === 'visible' ? 800 : 1_800)
      }
    }
  }

  function handleVisibilityChange() {
    if (document.visibilityState === 'visible' && !lifecycle.signal.aborted) {
      clearTimeout(timer)
      void poll()
    }
  }

  onMounted(() => {
    if (['localhost', '127.0.0.1', '[::1]'].includes(location.hostname)) {
      document.addEventListener('visibilitychange', handleVisibilityChange)
      void poll()
    }
  })
  onUnmounted(() => {
    document.removeEventListener('visibilitychange', handleVisibilityChange)
    lifecycle.abort()
    clearTimeout(timer)
  })
}
