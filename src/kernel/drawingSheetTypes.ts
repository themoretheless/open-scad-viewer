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

export interface DrawingSheet {
  svg: string
  width: number
  height: number
  title: string
  references?: DrawingReference[]
  kind?: 'drawing' | 'specification'
  specificationRows?: DrawingSpecificationRow[]
}
