import type { CadKernelHandle, CadKernelOps } from '../../kernel/cadKernelOps'
import { type ExportScenePartTrace, type Shape3D } from '../../parser/types'

type TraceStubHandle = CadKernelHandle & { readonly empty: boolean }

function makeTraceStubHandle(dimension: 2 | 3, empty = false): CadKernelHandle {
  return { dimension, empty } as unknown as TraceStubHandle
}

function isTraceStubEmpty(handle: CadKernelHandle): boolean {
  return Boolean((handle as Partial<TraceStubHandle>).empty)
}

/** Kernel stand-in that tracks only dimension and emptiness, so the module hierarchy can be read without geometry. */
export function createHierarchyTraceKernelOps(): CadKernelOps {
  let nextOriginalId = 0
  const unusedAnalysis = (): never => {
    throw new Error('analyzeSolid is not used in hierarchy tracing')
  }
  return {
    implementationKey: 'own-rust-cad-plan-v1',
    empty2: () => makeTraceStubHandle(2, true),
    empty3: () => makeTraceStubHandle(3, true),
    box: () => makeTraceStubHandle(3, false),
    sphere: () => makeTraceStubHandle(3, false),
    cylinder: () => makeTraceStubHandle(3, false),
    polyhedron: () => makeTraceStubHandle(3, false),
    rectangle: () => makeTraceStubHandle(2, false),
    circle: () => makeTraceStubHandle(2, false),
    polygon: () => makeTraceStubHandle(2, false),
    ofMesh: () => makeTraceStubHandle(3, false),
    gear: () => makeTraceStubHandle(3, false),
    translate: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    scale: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    rotate: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    mirror: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    transform2: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    transform3: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    transform3Projective: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    bend3: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    boolean2: (operation, inputs) => {
      const empty =
        operation === 'union'
          ? inputs.every(isTraceStubEmpty)
          : operation === 'intersection'
            ? inputs.length === 0 || inputs.some(isTraceStubEmpty)
            : inputs.length === 0 || isTraceStubEmpty(inputs[0]!)
      return makeTraceStubHandle(2, empty)
    },
    boolean3: (operation, inputs) => {
      const empty =
        operation === 'union'
          ? inputs.every(isTraceStubEmpty)
          : operation === 'intersection'
            ? inputs.length === 0 || inputs.some(isTraceStubEmpty)
            : inputs.length === 0 || isTraceStubEmpty(inputs[0]!)
      return makeTraceStubHandle(3, empty)
    },
    hull2: inputs => makeTraceStubHandle(2, inputs.every(isTraceStubEmpty)),
    hull3: inputs => makeTraceStubHandle(3, inputs.every(isTraceStubEmpty)),
    linearExtrude: input => makeTraceStubHandle(3, isTraceStubEmpty(input)),
    rotateExtrude: input => makeTraceStubHandle(3, isTraceStubEmpty(input)),
    projection: input => makeTraceStubHandle(2, isTraceStubEmpty(input)),
    offset: input => makeTraceStubHandle(2, isTraceStubEmpty(input)),
    minkowskiSum2: inputs => makeTraceStubHandle(2, inputs.length === 0 || inputs.some(isTraceStubEmpty)),
    minkowskiSum3: (left, right) => makeTraceStubHandle(3, isTraceStubEmpty(left) || isTraceStubEmpty(right)),
    polygons: () => [
      [
        [0, 0],
        [1, 0],
        [0, 1],
      ],
    ],
    bounds: () => ({ min: [0, 0, 0], max: [1, 1, 1] }),
    firstVertex3: () => [0, 0, 0],
    mirrorZ: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    translateZ: input => makeTraceStubHandle(input.dimension, isTraceStubEmpty(input)),
    isEmpty: isTraceStubEmpty,
    originalId: () => ++nextOriginalId,
    asOriginal: input => input,
    analyzeSolid: unusedAnalysis,
    analyzeSolidCooperatively: async () => unusedAnalysis(),
    delete: () => {},
  }
}

export function shapeToPartTrace(shape: Shape3D): ExportScenePartTrace {
  return {
    entityId: shape.entityId,
    moduleStack: shape.moduleStack ?? [],
    ...(shape.topModuleInstancePath !== undefined ? { topModuleInstancePath: shape.topModuleInstancePath } : {}),
    callName: shape.callName ?? 'part',
    color: [...shape.color],
  }
}
