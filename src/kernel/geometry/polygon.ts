/** Public polygon API. No spline representation or Manifold dependency. */
import type { SketchPlane } from '../../app/directSketchGeometry'
import { callGeometryRust } from './kernel'
/** Mesh buffers are typed arrays end to end: halved memory, O(1) structuredClone
 * across worker postMessage, and no per-element boxing at the WASM binary codec
 * (encodeBinary accepts numeric views verbatim). JSON boundaries convert
 * explicitly: parse-side validators box plain arrays into views, stringify goes
 * through `stringifyMeshJson` (services/meshJson). */
export interface PolygonMesh {
  positions: Float64Array
  indices: Uint32Array
  uv?: Float64Array
}
/** Indices are u32; positions are f64. Anything beyond 4G vertices is rejected
 * instead of silently wrapping. */
const MAX_MESH_VERTICES = 0xffffffff
export function toPolygonPositions(values: ArrayLike<number>): Float64Array {
  return values instanceof Float64Array ? values : Float64Array.from(values)
}
export function toPolygonIndices(values: ArrayLike<number>): Uint32Array {
  if (values instanceof Uint32Array) return values
  if (values.length > MAX_MESH_VERTICES * 3) throw new Error('Mesh index buffer exceeds u32 range.')
  return Uint32Array.from(values)
}
/** Normalize an arbitrary mesh-like payload (freshly JSON/binary-decoded plain
 * arrays, or already typed views) into the canonical typed PolygonMesh fields. */
export function normalizePolygonMesh<
  T extends { positions: ArrayLike<number>; indices: ArrayLike<number>; uv?: ArrayLike<number> },
>(mesh: T): T & PolygonMesh {
  if (mesh.positions.length / 3 > MAX_MESH_VERTICES) throw new Error('Mesh exceeds u32 vertex range.')
  mesh.positions = toPolygonPositions(mesh.positions)
  mesh.indices = toPolygonIndices(mesh.indices)
  if (mesh.uv !== undefined) mesh.uv = toPolygonPositions(mesh.uv)
  return mesh as T & PolygonMesh
}
/** Kernel results decode as plain number[]; box them exactly once, here. */
function typedBuild<T extends { positions: ArrayLike<number>; indices: ArrayLike<number>; uv?: ArrayLike<number> }>(
  build: T,
): T & PolygonMesh {
  return normalizePolygonMesh(build)
}
export interface PolygonReport {
  triangleCount: number
  vertexCount: number
  boundaryEdges: number
  nonManifoldEdges: number
  orientationConflicts: number
  degenerateTriangles: number
  closed: boolean
  signedVolumeMm3: number
  errorBoundCertified: false
  selfIntersectionStatus: 'not_checked' | 'checked_with_tolerance'
  boolean?: PolygonBooleanReport
  construction: 'boolean' | 'triangle_mesh' | 'sampled_surface' | 'fixed_vector_thickening'
  uvArea?: number
  sampledDeviationMm?: number | undefined
  parameterSeamsWelded?: { u: boolean; v: boolean }
  collapsedBoundaryCount?: number
}
export interface PolygonBuild extends PolygonMesh {
  report: PolygonReport
}
export function inspectPolygonMesh(mesh: PolygonMesh): PolygonReport {
  return callGeometryRust('mesh_inspect', { mesh })
}
export function polygonBoundaryLoops(mesh: PolygonMesh): number[][] {
  return callGeometryRust('mesh_boundary_loops', { mesh })
}
export function transformPolygonMesh(mesh: PolygonMesh, matrix: number[][]): PolygonBuild {
  return typedBuild(callGeometryRust<PolygonBuild>('mesh_transform', { mesh, matrix }))
}
export function thickenPolygonMesh(mesh: PolygonMesh, vector: number[]): PolygonBuild {
  return typedBuild(callGeometryRust<PolygonBuild>('mesh_thicken', { mesh, vector }))
}
export function exportPolygonStl(mesh: PolygonMesh): string {
  return callGeometryRust('mesh_export_stl', { mesh })
}

export type PolygonBooleanOperation = 'union' | 'intersection' | 'difference'
export interface PolygonBooleanOptions {
  relativeTolerance?: number
  maxWork?: number
  maxFragments?: number
  maxOutputTriangles?: number
}
export interface PolygonBooleanReport {
  operation: PolygonBooleanOperation
  toleranceMm: number
  work: number
  fragments: number
  inputTriangles: [number, number]
}
export function booleanPolygonMeshes(
  a: PolygonMesh,
  b: PolygonMesh,
  operation: PolygonBooleanOperation,
  options: PolygonBooleanOptions = {},
): PolygonBuild {
  return typedBuild(callGeometryRust<PolygonBuild>('mesh_boolean', { a, b, operation, options }))
}

/** Horizontal mesh section at z (mm). Contours are not yet printable regions. */
export interface MeshSectionContour {
  points: number[][]
  sourceTriangles: number[]
}
export interface MeshSectionResult {
  z_mm: number
  candidateTriangles: number
  contours: MeshSectionContour[]
}
export function sectionPolygonMesh(mesh: PolygonMesh, z: number): MeshSectionResult {
  return callGeometryRust('mesh_section', { mesh, z })
}

export interface ToolpathSettingsInput {
  layerHeightMm?: number | undefined
  lineWidthMm?: number | undefined
  wallCount?: number | undefined
  infillSpacingMm?: number | undefined
  feedrateMmS?: number | undefined
  travelFeedrateMmS?: number | undefined
  filamentDiameterMm?: number | undefined
}
export interface ToolpathPath {
  role: 'outline' | 'inset' | 'hatch'
  closed: boolean
  points: number[][]
}
export interface ToolpathLayerResult {
  z_mm: number
  paths: ToolpathPath[]
}
export interface ToolpathPlanResult {
  layers: ToolpathLayerResult[]
}
export interface GcodePreviewMove {
  x: number
  y: number
  z: number
  /** Absolute filament length in mm. */
  e: number
  extruded: boolean
  feedrateMmS: number
  layerIndex: number
}
export const GCODE_PREVIEW_DIALECT = 'open-scad-viewer/print-preview 2'
export const GCODE_JOB_DIALECT = 'open-scad-viewer/print-job 1'
/** Firmware families for `mesh_gcode_job`; names follow slicer `gcode_flavor` values. */
export const GCODE_FLAVORS = ['marlin', 'klipper', 'reprapfirmware'] as const
export type GcodeFlavor = (typeof GCODE_FLAVORS)[number]
export interface GcodePreviewResult {
  layers: number
  extrusionMm: number
  depositedVolumeMm3: number
  bounds: { min: [number, number, number]; max: [number, number, number] } | null
  travelDistanceMm: number
  printDistanceMm: number
  /** Constant-speed estimate; excludes initial positioning and firmware dynamics. */
  estimatedTimeS: number
  moves: GcodePreviewMove[]
}
export interface GcodeExportResult {
  gcode: string
  dialect: string
  layerCount: number
  preview: GcodePreviewResult
}
export interface GcodeJobExportResult extends GcodeExportResult {
  /** Stored OPC `.gcode.3mf` bytes, standard base64. */
  gcode3mfBase64: string
  flavor: GcodeFlavor
  /** Layers that carry support. */
  supportLayerCount: number
}
/** Result of opening an arbitrary G-code file: preview plus what was detected. */
export interface GcodeFirmwareState {
  activeTool?: number
  bedTargetC?: number | null
  chamberTargetC?: number | null | undefined
  tools?: { id: number; targetC: number | null; standbyC: number | null; retracted: boolean | null }[] | undefined
  events?:
    | { line: number; tool: number | null; targetC: number | null; wait: string; retractOffsetMm: number | null }[]
    | undefined
  unverifiedLines?: number[]
  error?: string | undefined
}
export interface GcodeInspectResult {
  firmware?: GcodeFirmwareState | null | undefined
  preview: GcodePreviewResult
  /** Native dialect line, or `"<generator> G-code (tolerant preview)"` for foreign files. */
  dialect: string
  /** True for this app's own strict preview/job dialects. */
  native: boolean
  generator: string
  /** Firmware flavor declared by the slicer header, when present. */
  flavor: string | null
  filamentDiameterMm: number | null
}
export interface JobSettingsInput extends ToolpathSettingsInput {
  inches?: boolean | undefined
  relativeXyz?: boolean | undefined
  relativeE?: boolean | undefined
  startTemplate?: string | undefined
  zHopMm?: number | undefined
  chamberTempC?: number | undefined
  nozzleTempC?: number | undefined
  bedTempC?: number | undefined
  retractLengthMm?: number | undefined
  retractFeedrateMmS?: number | undefined
  unretractFeedrateMmS?: number | undefined
  retractMinTravelMm?: number | undefined
  fanSpeed?: number | undefined
  homeAxes?: boolean | undefined
  /** Print walls thinner than two lines with one line of their own width. */
  thinWalls?: boolean | undefined
  /** Print support under faces that lean further than this from vertical, 0 to 90 degrees. */
  supportAngleDeg?: number | undefined
  flavor?: GcodeFlavor | undefined
  /** `gcode-core` profile whose own start and end commands go into the job. */
  printer?: string | undefined
  simplifyToleranceMm?: number | undefined
  max2optSwaps?: number | undefined
}

// Explicit fields preserve the operation and mesh even for untyped callers.
function toolpathArguments(settings: ToolpathSettingsInput): ToolpathSettingsInput {
  return {
    layerHeightMm: settings.layerHeightMm,
    lineWidthMm: settings.lineWidthMm,
    wallCount: settings.wallCount,
    infillSpacingMm: settings.infillSpacingMm,
    feedrateMmS: settings.feedrateMmS,
    travelFeedrateMmS: settings.travelFeedrateMmS,
    filamentDiameterMm: settings.filamentDiameterMm,
  }
}
function jobArguments(settings: JobSettingsInput): JobSettingsInput {
  return {
    ...toolpathArguments(settings),
    inches: settings.inches,
    relativeXyz: settings.relativeXyz,
    relativeE: settings.relativeE,
    startTemplate: settings.startTemplate,
    zHopMm: settings.zHopMm,
    chamberTempC: settings.chamberTempC,
    nozzleTempC: settings.nozzleTempC,
    bedTempC: settings.bedTempC,
    retractLengthMm: settings.retractLengthMm,
    retractFeedrateMmS: settings.retractFeedrateMmS,
    unretractFeedrateMmS: settings.unretractFeedrateMmS,
    retractMinTravelMm: settings.retractMinTravelMm,
    fanSpeed: settings.fanSpeed,
    homeAxes: settings.homeAxes,
    ...(settings.thinWalls ? { thinWalls: true } : {}),
    ...(settings.supportAngleDeg === undefined ? {} : { supportAngleDeg: settings.supportAngleDeg }),
    flavor: settings.flavor,
    ...(settings.printer ? { printer: settings.printer } : {}),
    simplifyToleranceMm: settings.simplifyToleranceMm,
    max2optSwaps: settings.max2optSwaps,
  }
}
/** Samples Z = zMin + i * layerHeightMm below zMax, preserving model coordinates. */
export function planPolygonMeshToolpaths(
  mesh: PolygonMesh,
  zMin: number,
  zMax: number,
  settings: ToolpathSettingsInput = {},
): ToolpathPlanResult {
  return callGeometryRust('mesh_toolpaths', { mesh, zMin, zMax, ...toolpathArguments(settings) })
}
/** Preview dialect after slicer → optimize → emit. */
export function emitPolygonMeshGcode(
  mesh: PolygonMesh,
  zMin: number,
  zMax: number,
  settings: ToolpathSettingsInput = {},
): GcodeExportResult {
  const result = callGeometryRust<Omit<GcodeExportResult, 'preview'> & { preview: PackedGcodePreview }>('mesh_gcode', {
    mesh,
    zMin,
    zMax,
    ...toolpathArguments(settings),
    packedMoves: true,
  })
  return { ...result, preview: unpackGcodePreview(result.preview) }
}
/**
 * Machine job + thick `.gcode.3mf` after slicer → optimize → emit_job. A bead fills the slab below
 * the nozzle (`beadLayers`), so a part standing at zMin is printed from one layer height above it.
 */
export function emitPolygonMeshGcodeJob(
  mesh: PolygonMesh,
  zMin: number,
  zMax: number,
  settings: JobSettingsInput = {},
): GcodeJobExportResult {
  const result = callGeometryRust<Omit<GcodeJobExportResult, 'preview'> & { preview: PackedGcodePreview }>(
    'mesh_gcode_job',
    { mesh, zMin, zMax, ...jobArguments(settings), beadLayers: true, packedMoves: true },
  )
  return { ...result, preview: unpackGcodePreview(result.preview) }
}

/** Native dialects parse strictly; other slicers' files use the tolerant reader. */
export function parseGcodePreview(gcode: string): GcodePreviewResult {
  return unpackGcodePreview(callGeometryRust<PackedGcodePreview>('gcode_preview', { gcode, packedMoves: true }))
}
/** Like `parseGcodePreview`, plus detected dialect, generator and firmware flavor. */
export function inspectGcode(gcode: string): GcodeInspectResult {
  const result = callGeometryRust<Omit<GcodeInspectResult, 'preview'> & { preview: PackedGcodePreview }>(
    'gcode_parse',
    { gcode, packedMoves: true },
  )
  return { ...result, preview: unpackGcodePreview(result.preview) }
}

import { unpackGcodePreview, type PackedGcodePreview } from '../../fabrication/gcodePreviewTransport'

export interface PolygonProfile {
  outer: number[][]
  holes?: number[][][]
}
/** The vector and the profile are given over the plane, when there is one. */
export const extrudePolygonProfile = (profile: PolygonProfile, vector: number[], plane?: SketchPlane): PolygonBuild =>
  typedBuild(callGeometryRust<PolygonBuild>('polygon_extrude', { profile, vector, plane }))
export const revolvePolygonProfile = (profile: number[][], angle = 360, segments = 32, caps = true): PolygonBuild =>
  typedBuild(callGeometryRust<PolygonBuild>('polygon_revolve', { profile, angle, segments, caps }))
export const loftPolygonSections = (sections: number[][][], caps = true): PolygonBuild =>
  typedBuild(callGeometryRust<PolygonBuild>('polygon_loft', { sections, caps }))
export const sweepPolygonProfile = (profile: number[][], path: number[][], up = [1, 0, 0], caps = true): PolygonBuild =>
  typedBuild(callGeometryRust<PolygonBuild>('polygon_sweep', { profile, path, up, caps }))

import { validateSculptBrush, type GeometryDeformation, type GeometryBrush, type SculptBrush } from '../geometryEditing'
export const sculptPolygonMesh = (mesh: PolygonMesh, brush: SculptBrush): PolygonBuild => {
  validateSculptBrush(brush)
  return typedBuild(callGeometryRust<PolygonBuild>('polygon_sculpt', { mesh, brush }))
}
export const deformPolygonMesh = (mesh: PolygonMesh, deformation: GeometryDeformation): PolygonBuild =>
  typedBuild(callGeometryRust<PolygonBuild>('polygon_deform', { mesh, deformation }))
export const brushPolygonMesh = (mesh: PolygonMesh, brush: GeometryBrush): PolygonBuild =>
  typedBuild(callGeometryRust<PolygonBuild>('polygon_brush', { mesh, brush }))
export const extrudePolygonFaces = (mesh: PolygonMesh, triangles: number[], vector: number[]): PolygonBuild =>
  typedBuild(callGeometryRust<PolygonBuild>('polygon_extrude_faces', { mesh, triangles, vector }))
