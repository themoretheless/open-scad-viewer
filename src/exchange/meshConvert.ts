/**
 * Mesh file conversion: any importable mesh format → any exportable one.
 * Decoding is TypeScript (`meshImport`), serialization is the Rust kernel
 * (`meshExportFormats`). Geometry and triangle colours (OBJ, PLY, 3MF) go across;
 * textures, units metadata and per-object identities do not.
 */
import type { DocumentLengthUnit } from '../app/documentUnits'
import type { MeshData } from '../core/mesh'
import type { PolygonMesh } from '../kernel/geometry/polygon'
import { inspectNurbsMesh, type NurbsMesh } from '../kernel/geometry/tessellation'
import { flattenExportMeshes } from './meshExportAdapter'
import { exportMeshFormat, exportMeshFormatCompressed, MAX_FILE_BYTES } from './meshExportFormats'
import {
  isMeshExportFormat,
  MESH_EXPORT_FORMATS,
  MESH_FORMAT_LABELS,
  MESH_IMPORT_FORMATS,
  MESH_PRINTING_FORMATS,
  convertedMeshFileName,
  type MeshExportFormat,
  type MeshImportFormat,
} from './meshFormats'
import { DEFAULT_FACE_COLOR } from '../kernel/meshFaceColors'
import { importMeshFile, type MeshImportOptions } from './meshImport'

export { isMeshExportFormat, MESH_EXPORT_FORMATS, MESH_FORMAT_LABELS, MESH_IMPORT_FORMATS, MESH_PRINTING_FORMATS }
export type { MeshExportFormat, MeshImportFormat }

export type ExportMeshQualityPreset = 'viewport' | 'high' | 'ultra'

export interface MeshExportOptions {
  /** 3MF only: DEFLATE the OPC package. Default true. */
  readonly compressed?: boolean | undefined
  /** Optional export tessellation quality ('viewport' uses existing mesh; 'high'/'ultra' rebuilds from source). */
  readonly quality?: ExportMeshQualityPreset | undefined
  /** Source code used to rebuild a denser mesh when quality is 'high' or 'ultra'. */
  readonly source?: string | undefined
  /** Optional model title stored in multi-part container metadata (e.g. 3MF Title). */
  readonly title?: string | undefined
  /** One `0x01RRGGBB` per triangle of a single mesh, 0 for the default. 3MF, OBJ and PLY keep them. */
  readonly triangleColors?: Uint32Array | undefined
  /** Unit of the written coordinates; default millimetres. 3MF and AMF always declare millimetres. */
  readonly unit?: DocumentLengthUnit | undefined
  /** Largest file; the default is what the app saves to disk. */
  readonly maxOutputBytes?: number | undefined
}
export interface MeshConvertOptions extends MeshImportOptions, Omit<MeshExportOptions, 'unit'> {}
export type MeshExportArtifact = Awaited<ReturnType<typeof exportMeshFormatCompressed>>
export interface MeshExportProgress {
  readonly phase: 'inspect' | 'export'
  readonly completed: number
  readonly total: 2
}

export interface MeshConvertProgress {
  readonly phase: 'decode' | 'finalize' | 'check' | 'repair' | 'verify' | 'inspect' | 'export'
  readonly completed: number
  readonly total: 7
}

export interface MeshConvertResult {
  readonly data: Uint8Array
  readonly mimeType: string
  readonly extension: string
  /** Suggested output file name derived from the input name. */
  readonly fileName: string
  readonly format: MeshExportFormat
  readonly source: {
    readonly fileName: string
    readonly format: MeshImportFormat
    readonly byteLength: number
    readonly triangleCount: number
    readonly vertexCount: number
    readonly sourceVertexCount: number
    readonly degenerateTriangles: number
  }
}

/** Build the export-ready mesh wrapper (Rust inspection report attached). */
export function polygonMeshToExportMesh(mesh: PolygonMesh): NurbsMesh {
  const positions = mesh.positions.slice(),
    indices = mesh.indices.slice()
  const report = inspectNurbsMesh(positions, indices)
  return {
    positions,
    indices,
    report: { ...report, errorBoundCertified: false, selfIntersectionStatus: 'not_checked' },
  }
}

/** Files need a colour on every triangle, so the unpainted ones get that of the editor. */
function solidPaint(colors: Uint32Array | undefined) {
  return colors?.some(Boolean) ? { colors: colors.map(color => color || DEFAULT_FACE_COLOR) } : {}
}

export function convertedFileName(inputName: string, extension: string): string {
  return convertedMeshFileName(inputName, extension)
}

export type MeshExportInput = PolygonMesh | readonly MeshData[]

/** Inspect and serialize one body or a complete scene without blocking the UI. */
export async function exportMesh(
  mesh: MeshExportInput,
  target: MeshExportFormat,
  options: MeshExportOptions = {},
  onProgress?: (progress: MeshExportProgress) => void,
): Promise<MeshExportArtifact> {
  if (!isMeshExportFormat(target)) throw new Error(`Unsupported target format ${JSON.stringify(target)}.`)
  onProgress?.({ phase: 'inspect', completed: 0, total: 2 })
  const { unit, maxOutputBytes = MAX_FILE_BYTES } = options
  const serialize = (prepared: NurbsMesh) =>
    (options.compressed ?? true)
      ? exportMeshFormatCompressed(prepared, target, unit, maxOutputBytes)
      : exportMeshFormat(prepared, target, unit, maxOutputBytes)

  const quality = options.quality ?? 'viewport'
  const source = typeof options.source === 'string' ? options.source.trim() : ''
  if (Array.isArray(mesh) && quality !== 'viewport' && source.length > 0) {
    const { evaluateExportScene } = await import('../kernel/geometryBuildEngine')
    const candidateQualities: readonly ('ultra' | 'high')[] = quality === 'ultra' ? ['ultra', 'high'] : ['high']
    for (const candidate of candidateQualities) {
      try {
        const rebuilt = await evaluateExportScene(source, candidate)
        if (rebuilt.meshes.length > 0) {
          const prepared = flattenExportMeshes(rebuilt.meshes, rebuilt.partTraces, options.title)
          onProgress?.({ phase: 'export', completed: 1, total: 2 })
          return await serialize(prepared)
        }
      } catch {
        // Fall back to next lower density or the already-rendered viewport mesh if budget is exceeded.
      }
    }
  }
  const traces =
    Array.isArray(mesh) && source.length > 0
      ? await (await import('../kernel/geometryBuildEngine')).traceExportSceneParts(source)
      : undefined
  const prepared = Array.isArray(mesh)
    ? flattenExportMeshes(mesh as readonly MeshData[], traces, options.title)
    : { ...polygonMeshToExportMesh(mesh as PolygonMesh), ...solidPaint(options.triangleColors) }
  onProgress?.({ phase: 'export', completed: 1, total: 2 })
  return serialize(prepared)
}

export function exportPolygonMesh(
  mesh: PolygonMesh,
  target: MeshExportFormat,
  options: MeshExportOptions = {},
  onProgress?: (progress: MeshExportProgress) => void,
): Promise<MeshExportArtifact> {
  return exportMesh(mesh, target, options, onProgress)
}

/** Decode `input` and re-serialize it as `target`. */
export async function convertMeshFile(
  fileName: string,
  input: Uint8Array | ArrayBuffer,
  target: MeshExportFormat,
  options: MeshConvertOptions = {},
  onProgress?: (progress: MeshConvertProgress) => void,
): Promise<MeshConvertResult> {
  if (!isMeshExportFormat(target)) throw new Error(`Unsupported target format ${JSON.stringify(target)}.`)
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input)
  const { compressed = true, maxOutputBytes, ...importOptions } = options
  const imported = await importMeshFile(fileName, bytes, importOptions, progress => {
    onProgress?.({ ...progress, total: 7 })
  })
  const { triangleColors } = imported
  const exportOptions = { compressed, triangleColors, maxOutputBytes }
  const artifact = await exportPolygonMesh(imported, target, exportOptions, progress => {
    onProgress?.({ phase: progress.phase, completed: progress.completed + 5, total: 7 })
  })
  return Object.freeze({
    data: artifact.data,
    mimeType: artifact.mimeType,
    extension: artifact.extension,
    fileName: convertedFileName(fileName, artifact.extension),
    format: target,
    source: Object.freeze({
      fileName,
      format: imported.format,
      byteLength: bytes.byteLength,
      triangleCount: imported.triangleCount,
      vertexCount: imported.vertexCount,
      sourceVertexCount: imported.sourceVertexCount,
      degenerateTriangles: imported.degenerateTriangles,
    }),
  })
}
