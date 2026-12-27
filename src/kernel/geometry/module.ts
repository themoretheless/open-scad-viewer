/** Legacy-call adapter to our handle-based Rust CAD kernel. No foreign CAD runtime. */
import { callGeometryRust, withCadMesh, importCadMesh } from './kernel'
import { renderMeshInKernel, type KernelRenderMesh } from './meshAnalysis'
import {
  booleanCooperativelyInKernel,
  sweepCooperativelyInKernel,
  type KernelBooleanOperation,
  type KernelJobCheckpoint,
} from './kernelJobs'
export type Vec2 = [number, number]
export type Vec3 = [number, number, number]
export type Mat3 = [number, number, number, number, number, number, number, number, number]
export type Mat4 = [
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
  number,
]
export type Polygons = Vec2[][] | Vec2[]
export type ErrorStatus = string
type Inspection = {
  empty: boolean
  volume: number
  area: number
  min: number[]
  max: number[]
  report?: {
    closed: boolean
  }
}
const call = <T>(action: string, args: object = {}) => callGeometryRust<T>('cad', { action, ...args })
let original = 0
class Handle {
  private deleted = false
  protected cached?: Inspection
  constructor(readonly handle: number) {}
  protected inspect() {
    if (this.deleted) throw new Error('Deleted own CAD handle')
    return (this.cached ??= call<Inspection>('inspect', { id: this.handle }))
  }
  isEmpty() {
    return this.inspect().empty
  }
  isDeleted() {
    return this.deleted
  }
  delete() {
    if (this.deleted) return
    call('delete', { ids: [this.handle] })
    this.deleted = true
  }
}
export class Mesh {
  numProp: number
  /** Authored positions; f64 keeps full precision through `importCadMesh`. */
  vertProperties: Float32Array | Float64Array
  triVerts: Uint32Array
  mergeFromVert = new Uint32Array()
  mergeToVert = new Uint32Array()
  runIndex = new Uint32Array()
  runOriginalID = new Uint32Array()
  runFlags = new Uint8Array()
  faceID = new Uint32Array()
  constructor(v: {
    numProp: number
    vertProperties: Float32Array | Float64Array
    triVerts: Uint32Array
    [key: string]: unknown
  }) {
    this.numProp = v.numProp
    this.vertProperties = v.vertProperties
    this.triVerts = v.triVerts
  }
  get numTri() {
    return this.triVerts.length / 3
  }
  get numVert() {
    return this.vertProperties.length / this.numProp
  }
  merge() {
    return false
  }
  position(index: number): Vec3 {
    return Array.from(this.vertProperties.slice(index * this.numProp, index * this.numProp + 3)) as Vec3
  }
}
export class CadSolid extends Handle {
  private normals = false
  private normalAngle = 52.5
  private invalidImport = false
  private original = ++original
  private meshSnapshot?:
    | {
        normals: boolean
        normalAngle: number
        mesh: Omit<KernelRenderMesh, 'vertices'> & { vertices: Float32Array | Float64Array }
      }
    | undefined
  constructor(value: number | Mesh) {
    super(typeof value === 'number' ? value : importCadMesh(value.numProp, value.vertProperties, value.triVerts))
    if (typeof value !== 'number' && value.triVerts.length > 0 && this.isEmpty()) this.invalidImport = true
  }
  static cube(size: Vec3 | number, center = false) {
    return new CadSolid(call('cube', { size: typeof size === 'number' ? [size, size, size] : size, center }))
  }
  static sphere(radius: number, segments = 32) {
    return new CadSolid(call('sphere', { radius, segments }))
  }
  static cylinder(height: number, bottom: number, top = bottom, segments = 32, center = false) {
    return new CadSolid(call('cylinder', { height, bottom, top, segments, center }))
  }
  static ofMesh(mesh: Mesh) {
    const m = new this(mesh)
    if (m.status() !== 'NoError') {
      m.delete()
      throw new Error('Not manifold')
    }
    return m
  }
  static union(values: CadSolid[]) {
    return this.combine(values, 'union')
  }
  static intersection(values: CadSolid[]) {
    return this.combine(values, 'intersection')
  }
  static difference(values: CadSolid[]) {
    return this.combine(values, 'difference')
  }
  static compose(values: CadSolid[]) {
    return this.combine(values, 'compose')
  }
  private static combine(values: CadSolid[], operation: string) {
    return new CadSolid(call('combine', { ids: values.map(v => v.handle), dimension: 3, operation }))
  }
  /** Same result as the single calls, driven as a start/step/cancel kernel job. */
  static async combineCooperatively(
    values: CadSolid[],
    operation: KernelBooleanOperation,
    checkpoint: KernelJobCheckpoint,
  ) {
    return new CadSolid(
      await booleanCooperativelyInKernel(
        3,
        values.map(v => v.handle),
        operation,
        checkpoint,
      ),
    )
  }
  static hull(values: CadSolid[]) {
    return new CadSolid(call('hull', { ids: values.map(v => v.handle), dimension: 3 }))
  }
  static extrude(section: CrossSection, height: number, slices = 0, twist = 0, scale: Vec2 = [1, 1], center = false) {
    return new CadSolid(call('extrude', { id: section.handle, height, slices: slices + 1, twist, scale, center }))
  }
  static revolve(section: CrossSection, segments = 32, angle = 360) {
    return new CadSolid(call('revolve', { id: section.handle, segments, angle }))
  }
  /** Same result as the single calls; a dense solid is made by a start/step/cancel kernel job. */
  static async extrudeCooperatively(
    section: CrossSection,
    options: { height: number; slices: number; twist: number; scale: Vec2; center: boolean },
    checkpoint: KernelJobCheckpoint,
  ) {
    const request = { ...options, action: 'extrude' as const, id: section.handle, slices: options.slices + 1 }
    return new CadSolid(await sweepCooperativelyInKernel(request, checkpoint))
  }
  static async revolveCooperatively(
    section: CrossSection,
    options: { segments: number; angle: number },
    checkpoint: KernelJobCheckpoint,
  ) {
    return new CadSolid(
      await sweepCooperativelyInKernel({ ...options, action: 'revolve', id: section.handle }, checkpoint),
    )
  }
  add(b: CadSolid) {
    return CadSolid.union([this, b])
  }
  subtract(b: CadSolid) {
    return CadSolid.difference([this, b])
  }
  intersect(b: CadSolid) {
    return CadSolid.intersection([this, b])
  }
  transform(values: Mat4) {
    return this.affine('solid_matrix', { values })
  }
  /** Stable-profile projective transform: honors the full homogeneous fourth row. */
  transformProjective(values: Mat4) {
    return this.affine('solid_matrix_projective', { values })
  }
  translate(offset: Vec3) {
    return this.affine('translate', { offset })
  }
  scale(v: Vec3 | number) {
    return this.affine('scale', { factors: typeof v === 'number' ? [v, v, v] : v })
  }
  private affine(operation: string, args: object) {
    const result = new CadSolid(call('transform', { id: this.handle, operation, ...args }))
    result.original = this.original
    return result
  }
  rotate(v: Vec3) {
    return this.affine('rotate', { angles: v })
  }
  mirror(v: Vec3) {
    return this.affine('mirror', { normal: v })
  }
  override delete() {
    super.delete()
    this.meshSnapshot = undefined
  }
  originalID() {
    return this.original
  }
  asOriginal() {
    const m = new CadSolid(call('copy', { id: this.handle }))
    return m
  }
  status(): ErrorStatus {
    return !this.invalidImport && (this.isEmpty() || this.inspect().report?.closed) ? 'NoError' : 'NotManifold'
  }
  volume() {
    return Math.abs(this.inspect().volume)
  }
  surfaceArea() {
    return this.inspect().area
  }
  boundingBox() {
    const r = this.inspect()
    return { min: r.min as Vec3, max: r.max as Vec3 }
  }
  calculateNormals(_index = 0, _angle = 52.5) {
    const m = new CadSolid(call('copy', { id: this.handle }))
    m.original = this.original
    m.normals = true
    m.normalAngle = _angle
    return m
  }
  /** Owned arrays: the kernel copies out once and the caller may transfer them. */
  getMesh() {
    const angle = this.normals ? this.normalAngle : 0
    let snapshot = this.meshSnapshot
    if (!snapshot || snapshot.normals !== this.normals || snapshot.normalAngle !== angle) {
      const built = this.normals
        ? renderMeshInKernel(this.handle, Math.cos((angle * Math.PI) / 180))
        : withCadMesh(this.handle, raw => ({
            // Lossless f64 copy; GPU narrowing happens in the renderer, not here.
            vertices: new Float64Array(raw.positions),
            indices: new Uint32Array(raw.indices),
            mergeFrom: new Uint32Array(),
            mergeTo: new Uint32Array(),
            faceIds: new Uint32Array(raw.faceIds),
          }))
      snapshot = { normals: this.normals, normalAngle: angle, mesh: built }
      this.meshSnapshot = snapshot
    }
    const built = snapshot.mesh
    const mesh = new Mesh({
      numProp: this.normals ? 6 : 3,
      vertProperties: built.vertices.slice(),
      triVerts: built.indices.slice(),
    })
    if (this.normals) {
      mesh.mergeFromVert = built.mergeFrom.slice()
      mesh.mergeToVert = built.mergeTo.slice()
    }
    mesh.faceID = built.faceIds.slice()
    mesh.runIndex = new Uint32Array([0, mesh.triVerts.length])
    mesh.runOriginalID = new Uint32Array([this.original])
    mesh.runFlags = new Uint8Array([0])
    return mesh
  }
  project(): CrossSection {
    return new CrossSection(call<number>('project', { id: this.handle }))
  }
  slice(height: number): CrossSection {
    return new CrossSection(call<number>('slice', { id: this.handle, height }))
  }
  minkowskiSum(other: CadSolid): CadSolid {
    return new CadSolid(call('minkowski', { id: this.handle, other: other.handle }))
  }
  splitByPlane(normal: Vec3, offset = 0): CadSolid[] {
    return call<number[]>('split', { id: this.handle, normal, offset }).map(id => new CadSolid(id))
  }
}
export class CrossSection extends Handle {
  constructor(value: number | Polygons, fill = 'Positive') {
    super(
      typeof value === 'number'
        ? value
        : call<number>('profile', { rings: typeof value[0]?.[0] === 'number' ? [value] : value, fill }),
    )
  }
  static square(size: Vec2, center = false) {
    return new CrossSection(call<number>('square', { size, center }))
  }
  static circle(radius: number, segments = 32) {
    return new CrossSection(call<number>('circle', { radius, segments }))
  }
  static ofPolygons(p: Polygons, fill = 'Positive') {
    if (!p.length || !p[0]?.length) throw new TypeError("Cannot read properties of undefined (reading 'length')")
    return new CrossSection(p, fill)
  }
  private static combine(values: CrossSection[], operation: string) {
    return new CrossSection(call<number>('combine', { ids: values.map(v => v.handle), dimension: 2, operation }))
  }
  /** Same result as union/difference/intersection/minkowski, driven as a start/step/cancel kernel job. */
  static async combineCooperatively(
    values: CrossSection[],
    operation: Exclude<KernelBooleanOperation, 'hull'>,
    checkpoint: KernelJobCheckpoint,
  ) {
    return new CrossSection(
      await booleanCooperativelyInKernel(
        2,
        values.map(v => v.handle),
        operation,
        checkpoint,
      ),
    )
  }
  static union(values: CrossSection[]) {
    return this.combine(values, 'union')
  }
  static intersection(values: CrossSection[]) {
    return this.combine(values, 'intersection')
  }
  static difference(values: CrossSection[]) {
    return this.combine(values, 'difference')
  }
  static minkowski(values: CrossSection[]) {
    return new CrossSection(call<number>('minkowski_profiles', { ids: values.map(value => value.handle) }))
  }
  static xor(values: CrossSection[]) {
    return this.combine(values, 'xor')
  }
  static exclude(values: CrossSection[]) {
    return this.xor(values)
  }
  static hull(values: CrossSection[]) {
    return new CrossSection(call<number>('hull', { ids: values.map(v => v.handle), dimension: 2 }))
  }
  static divide(values: CrossSection[]) {
    return new CrossSection(call<number>('divide', { ids: values.map(v => v.handle) }))
  }
  static crop(values: CrossSection[]) {
    return call<number[]>('crop', { ids: values.map(v => v.handle) }).map(id => new CrossSection(id))
  }
  static trim(values: CrossSection[]) {
    return call<number[]>('trim', { ids: values.map(v => v.handle) }).map(id => new CrossSection(id))
  }
  static minusFront(values: CrossSection[]) {
    return new CrossSection(call<number>('minus_front', { ids: values.map(v => v.handle) }))
  }
  static minusBack(values: CrossSection[]) {
    return new CrossSection(call<number>('minus_back', { ids: values.map(v => v.handle) }))
  }
  static shapeBuilderExtract(values: CrossSection[], point: Vec2) {
    return new CrossSection(call<number>('shape_builder_extract', { ids: values.map(v => v.handle), point }))
  }
  static shapeBuilderDelete(values: CrossSection[], point: Vec2) {
    return new CrossSection(call<number>('shape_builder_delete', { ids: values.map(v => v.handle), point }))
  }
  static makeCompound(values: CrossSection[]) {
    return call<number[]>('make_compound', { ids: values.map(v => v.handle) }).map(id => new CrossSection(id))
  }
  add(b: CrossSection) {
    return CrossSection.union([this, b])
  }
  subtract(b: CrossSection) {
    return CrossSection.difference([this, b])
  }
  intersect(b: CrossSection) {
    return CrossSection.intersection([this, b])
  }
  private affine(operation: string, args: object) {
    return new CrossSection(call<number>('transform', { id: this.handle, operation, ...args }))
  }
  transform(values: Mat3) {
    return this.affine('planar_matrix', { values })
  }
  translate(v: readonly [number, number]) {
    return this.affine('translate', { offset: [v[0], v[1], 0] })
  }
  mirror(v: Vec2) {
    return this.affine('mirror', { normal: [v[0], v[1], 0] })
  }
  scale(v: Vec2 | number) {
    const u = typeof v === 'number' ? [v, v] : v
    return this.affine('scale', { factors: [u[0], u[1], 1] })
  }
  rotate(angle: number) {
    return this.affine('rotate', { angles: [0, 0, angle] })
  }
  offset(distance: number, join = 'Round', _miter = 2, segments = 8) {
    return new CrossSection(call<number>('offset', { id: this.handle, distance, join, segments }))
  }
  extrude(height: number, slices = 0, twist = 0, scale: Vec2 = [1, 1], center = false) {
    return CadSolid.extrude(this, height, slices, twist, scale, center)
  }
  revolve(segments = 32, angle = 360) {
    return CadSolid.revolve(this, segments, angle)
  }
  decompose(): CrossSection[] {
    return call<number[]>('decompose', { id: this.handle }).map(id => new CrossSection(id))
  }
  toPolygons() {
    return call<Vec2[][]>('polygons', { id: this.handle })
  }
  area() {
    return this.inspect().area
  }
  bounds() {
    const r = this.inspect()
    return { min: r.min as Vec2, max: r.max as Vec2 }
  }
}
export class CadError extends Error {
  constructor(code: string) {
    super(code === 'NotManifold' ? 'Not manifold' : code)
    this.name = 'OwnCadError'
  }
}
export type CadToplevel = {
  CadError: typeof CadError
  CadSolid: typeof CadSolid
  CrossSection: typeof CrossSection
  Mesh: typeof Mesh
  setup(): void
}
export default async function Module(): Promise<CadToplevel> {
  // Each session family gets its own prototypes. Instrumentation must never wrap
  // global base classes and accidentally assign another runtime's allocations.
  class Solid extends CadSolid {}
  class Section extends CrossSection {}
  const localize = (value: unknown): unknown => {
    if (value instanceof CadSolid) Object.setPrototypeOf(value, Solid.prototype)
    else if (value instanceof CrossSection) Object.setPrototypeOf(value, Section.prototype)
    else if (Array.isArray(value)) return value.map(localize)
    else if (value instanceof Promise) return value.then(localize)
    return value
  }
  for (const [base, local] of [
    [CadSolid, Solid],
    [CrossSection, Section],
  ] as const) {
    for (const name of Object.getOwnPropertyNames(base)) {
      const descriptor = Object.getOwnPropertyDescriptor(base, name)!
      if (typeof descriptor.value === 'function')
        Object.defineProperty(local, name, {
          ...descriptor,
          value: function (...args: unknown[]) {
            return localize(Reflect.apply(descriptor.value, this, args))
          },
        })
    }
    for (const name of Object.getOwnPropertyNames(base.prototype)) {
      if (name === 'constructor') continue
      const descriptor = Object.getOwnPropertyDescriptor(base.prototype, name)!
      if (typeof descriptor.value === 'function')
        Object.defineProperty(local.prototype, name, {
          ...descriptor,
          value: function (...args: unknown[]) {
            return localize(Reflect.apply(descriptor.value, this, args))
          },
        })
    }
  }
  return { CadSolid: Solid, CrossSection: Section, Mesh, CadError, setup() {} }
}
