import { decodeMeshBytesInKernel } from '../kernel/geometry/meshImportKernel'
import { callGeometryRust, GeometryKernelError, warmGeometryKernel } from '../kernel/geometry/kernel'
import {
  checkManifoldInKernel,
  repairManifoldInKernel,
  type KernelManifoldRepair,
  type KernelManifoldReport,
} from '../kernel/geometry/manifoldAnalysis'
/**
 * Unified mesh file import. Decodes STL (ASCII/binary), OBJ, PLY (ASCII/binary),
 * OFF, AMF and 3MF into one welded, indexed triangle mesh that the mesh
 * modeler, the Solid workbench and the format converter can all consume.
 *
 * STL/OFF/OBJ/PLY parsing and all welding run in the Rust mesh-io kernel.
 * AMF/3MF reuse the bounded OpenSCAD XML/ZIP decoders. Positions, triangle
 * connectivity and one colour per triangle (OBJ, PLY, 3MF) cross this boundary;
 * file normals, UVs, textures and per-object identities are deliberately dropped.
 */
import { sha256Hex } from '../core/sha256'
import {
  OPENSCAD_IMPORT_MAX_TRIANGLES,
  OPENSCAD_IMPORT_MAX_VERTICES,
  OpenScadImportDataError,
  parseOpenScad3mf,
  parseOpenScadAmf,
  type OpenScadImportGeometry3D,
} from './openScadImport'
import type { OpenScadProjectBlobFile } from '../language/openScadProject'
import type { PolygonMesh } from '../kernel/geometry/polygon'
import {
  detectMeshImportFormat,
  MESH_IMPORT_FORMATS,
  MESH_IMPORT_MAX_BYTES,
  meshFormatDeclaresUnit,
  namedMeshUnit,
  type MeshImportFormat,
} from './meshFormats'
import { toMillimetres, type DocumentLengthUnit } from '../app/documentUnits'

export {
  detectMeshImportFormat,
  MESH_IMPORT_ACCEPT,
  MESH_IMPORT_FORMATS,
  MESH_IMPORT_MAX_BYTES,
  stripMeshExtension,
  type MeshImportFormat,
} from './meshFormats'

export const MESH_IMPORT_MAX_TRIANGLES = OPENSCAD_IMPORT_MAX_TRIANGLES
export const MESH_IMPORT_MAX_VERTICES = OPENSCAD_IMPORT_MAX_VERTICES

export type MeshImportErrorCode = 'unsupported-format' | 'too-large' | 'encoding' | 'invalid-data' | 'limit' | 'empty'

export class MeshImportError extends Error {
  constructor(
    readonly code: MeshImportErrorCode,
    message: string,
    readonly format?: MeshImportFormat,
  ) {
    super(message)
    this.name = 'MeshImportError'
  }
}

export type MeshImportRepairMode = 'none' | 'conservative' | 'full'
export type MeshImportRepairStats = Omit<
  KernelManifoldRepair,
  'positions' | 'indices' | 'vertexRemap' | 'sourceTriangles' | 'removedIsolatedVertices'
>

/** Before/after topology evidence and the changes made by the selected repair. */
export interface MeshImportManifoldAnalysis {
  readonly mode: MeshImportRepairMode
  readonly before: KernelManifoldReport
  readonly after: KernelManifoldReport
  readonly repair: MeshImportRepairStats | null
}

export interface ImportedMesh extends PolygonMesh {
  readonly format: MeshImportFormat
  readonly triangleCount: number
  readonly vertexCount: number
  /** Decoded vertex count before import welding and topology repair. */
  readonly sourceVertexCount: number
  /** Triangles dropped because welding collapsed them. */
  readonly degenerateTriangles: number
  /** One `0x01RRGGBB` per triangle, 0 for none; absent when the file has no colours. */
  readonly triangleColors?: Uint32Array<ArrayBuffer>
  readonly manifold: MeshImportManifoldAnalysis
}

export interface MeshImportOptions {
  /** Override extension-based detection. */
  readonly format?: MeshImportFormat | undefined
  /**
   * Absolute welding tolerance. `0` (default) merges only bit-identical
   * positions, which is enough to close well-formed STL/PLY soups without
   * distorting geometry. `false` keeps the file's own indexing.
   */
  readonly weld?: number | false | undefined
  /** Topology repair after import welding. Conservative is the safe default;
   * Full additionally splits non-manifold fans and fills simple boundary loops.
   * With `weld: false`, repair defaults to `none` so file indexing is preserved. */
  readonly repair?: MeshImportRepairMode
  readonly maxBytes?: number
  /** Unit of an STL, OBJ, PLY or OFF file that does not name one; default millimetres. */
  readonly unit?: DocumentLengthUnit | undefined
}

export interface MeshImportProgress {
  readonly phase: 'decode' | 'finalize' | 'check' | 'repair' | 'verify'
  readonly completed: number
  readonly total: 5
}

/** Decode a mesh file into one welded indexed triangle mesh. */
export async function importMeshFile(
  fileName: string,
  input: Uint8Array | ArrayBuffer,
  options: MeshImportOptions = {},
  onProgress?: (progress: MeshImportProgress) => void,
): Promise<ImportedMesh> {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input)
  const maxBytes = options.maxBytes ?? MESH_IMPORT_MAX_BYTES
  if (bytes.byteLength > maxBytes) {
    throw new MeshImportError(
      'too-large',
      `${fileName} exceeds the ${(maxBytes / 1_000_000).toFixed(0)} MB import limit.`,
    )
  }
  const format = options.format ?? detectMeshImportFormat(fileName, bytes)
  if (!format) {
    throw new MeshImportError(
      'unsupported-format',
      `Cannot detect a supported mesh format for ${fileName}. Supported: ${MESH_IMPORT_FORMATS.map(f => f.toUpperCase()).join(', ')}.`,
    )
  }
  onProgress?.({ phase: 'decode', completed: 0, total: 5 })
  await warmGeometryKernel()
  const raw = inMillimetres(await decode(format, fileName, bytes), format, bytes, options.unit)
  onProgress?.({ phase: 'finalize', completed: 1, total: 5 })
  const repair = options.repair ?? (options.weld === false ? 'none' : 'conservative')
  return finalize(format, raw, options.weld ?? 0, repair, onProgress)
}

/** Convenience wrapper for browser `File` objects. */
export async function importMeshFromFile(
  file: Blob & { name?: string },
  options: MeshImportOptions = {},
): Promise<ImportedMesh> {
  return importMeshFile(file.name ?? 'mesh', await file.arrayBuffer(), options)
}

/** Before welding: its tolerance is in millimetres. AMF and 3MF are decoded in millimetres already. */
function inMillimetres(
  raw: RawMesh,
  format: MeshImportFormat,
  bytes: Uint8Array,
  fallback: DocumentLengthUnit = 'mm',
): RawMesh {
  const unit = meshFormatDeclaresUnit(format) ? 'mm' : (namedMeshUnit(format, bytes) ?? fallback)
  if (unit === 'mm') return raw
  return { ...raw, positions: Float64Array.from(raw.positions, value => toMillimetres(value, unit)) }
}

interface RawMesh {
  positions: ArrayLike<number>
  indices: ArrayLike<number>
  colors?: ArrayLike<number> | undefined
}

async function decode(format: MeshImportFormat, fileName: string, bytes: Uint8Array): Promise<RawMesh> {
  try {
    switch (format) {
      case 'stl':
        return nativeImport(format, bytes)
      case 'off':
        return nativeImport(format, bytes)
      case 'amf':
        return fromOpenScad(await parseOpenScadAmf(blobFile(fileName, bytes)))
      case '3mf':
        return fromOpenScad(await parseOpenScad3mf(blobFile(fileName, bytes)))
      case 'obj':
        return nativeImport(format, bytes)
      case 'ply':
        return nativeImport(format, bytes)
    }
  } catch (error) {
    if (error instanceof MeshImportError) throw error
    if (error instanceof OpenScadImportDataError) {
      const code: MeshImportErrorCode =
        error.code === 'E_IMPORT_LIMIT'
          ? 'limit'
          : error.code === 'E_IMPORT_EMPTY'
            ? 'empty'
            : error.code === 'E_IMPORT_ENCODING'
              ? 'encoding'
              : 'invalid-data'
      throw new MeshImportError(code, error.message, format)
    }
    throw new MeshImportError('invalid-data', error instanceof Error ? error.message : String(error), format)
  }
}

function blobFile(path: string, data: Uint8Array): OpenScadProjectBlobFile {
  return { kind: 'blob', path, data, byteLength: data.byteLength, sha256: sha256Hex(data) }
}

function fromOpenScad(geometry: OpenScadImportGeometry3D): RawMesh {
  return { positions: geometry.vertices, indices: geometry.triangles, colors: geometry.triangleColors }
}

/** File decoding and welding run in mesh-io; errors retain the host API codes. */
function nativeImport(format: MeshImportFormat, bytes: Uint8Array): RawMesh {
  return nativeImportCall('mesh_decode', { format, bytes }, format)
}
function nativeImportCall<T>(op: string, payload: Record<string, unknown>, format: MeshImportFormat): T {
  try {
    return op === 'mesh_decode'
      ? (decodeMeshBytesInKernel(format as 'obj' | 'ply' | 'stl' | 'off', payload.bytes as Uint8Array) as T)
      : callGeometryRust<T>(op, payload)
  } catch (error) {
    const code: MeshImportErrorCode =
      error instanceof GeometryKernelError && error.code === 'MESH_IMPORT_EMPTY'
        ? 'empty'
        : error instanceof GeometryKernelError && error.code === 'MESH_IMPORT_LIMIT'
          ? 'limit'
          : error instanceof GeometryKernelError && error.code === 'MESH_IMPORT_ENCODING'
            ? 'encoding'
            : 'invalid-data'
    throw new MeshImportError(code, error instanceof Error ? error.message : String(error), format)
  }
}
function finalize(
  format: MeshImportFormat,
  { positions, indices, colors }: RawMesh,
  weld: number | false,
  mode: MeshImportRepairMode,
  onProgress?: (progress: MeshImportProgress) => void,
): ImportedMesh {
  const { colors: importedColors, ...result } = nativeImportCall<{
    positions: number[]
    indices: number[]
    colors: number[]
    sourceVertexCount: number
    degenerateTriangles: number
  }>('mesh_import_finalize', { positions, indices, weld, ...(colors?.length ? { colors } : {}) }, format)
  let finalPositions = Float64Array.from(result.positions)
  let finalIndices = Uint32Array.from(result.indices)
  let triangleColors = Uint32Array.from(importedColors)
  onProgress?.({ phase: 'check', completed: 2, total: 5 })
  const before = checkManifoldInKernel(finalPositions, finalIndices)
  let after = before
  let repair: MeshImportRepairStats | null = null
  if (mode !== 'none' && !before.isManifold) {
    // Welding is already owned by mesh_import_finalize; do not apply a second epsilon here.
    onProgress?.({ phase: 'repair', completed: 3, total: 5 })
    const repaired = repairManifoldInKernel(finalPositions, finalIndices, 0, mode === 'full')
    finalPositions = repaired.positions
    finalIndices = repaired.indices
    if (triangleColors.length) triangleColors = repaired.sourceTriangles.map(source => triangleColors[source] ?? 0)
    onProgress?.({ phase: 'verify', completed: 4, total: 5 })
    after = checkManifoldInKernel(finalPositions, finalIndices)
    repair = Object.freeze({
      weldedVertices: repaired.weldedVertices,
      removedDegenerateTriangles: repaired.removedDegenerateTriangles,
      flippedTriangles: repaired.flippedTriangles,
      splitVertices: repaired.splitVertices,
      filledHoles: repaired.filledHoles,
      filledTriangles: repaired.filledTriangles,
      mode: repaired.mode,
      isManifold: repaired.isManifold,
      isManifoldWithBoundary: repaired.isManifoldWithBoundary,
    })
  } else onProgress?.({ phase: 'verify', completed: 4, total: 5 })
  return Object.freeze({
    ...result,
    format,
    positions: finalPositions,
    indices: finalIndices,
    triangleCount: finalIndices.length / 3,
    vertexCount: finalPositions.length / 3,
    ...(triangleColors.some(Boolean) ? { triangleColors } : {}),
    manifold: Object.freeze({ mode, before, after, repair }),
  })
}
