export interface DrawingSpecificationRow {
  position: number
  designation: string
  description: string
  quantity: number
  material: string
  note: string
  bodyIds: string[]
}

export interface DrawingReference {
  bodyId: string
  topologySignature: string
  vertices: number[][]
  vertexIds: string[]
}

/** One view of the bodies as the kernel draws it, in its own coordinates. */
export interface ProjectedDrawingView {
  paths: { d: string; hidden: boolean; thread?: boolean }[]
  bounds: [number, number, number, number]
  approximate: boolean
  /** What hid the lines: surfaces, meshes, or surfaces of some bodies and meshes of others. */
  occlusionGeometry: 'brep' | 'mixed' | 'mesh'
  occlusionToleranceMm: number
  references: DrawingReference[]
  dimensions: { a: [number, number]; b: [number, number]; valueMm: number; axis: 'horizontal' | 'vertical' }[]
}

export interface DrawingSheet {
  svg: string
  width: number
  height: number
  title: string
  references?: DrawingReference[]
  kind?: 'drawing' | 'specification'
  specificationRows?: DrawingSpecificationRow[]
}
