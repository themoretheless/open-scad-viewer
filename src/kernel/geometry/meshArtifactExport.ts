/** Native mesh artifact transport. The host only copies the committed byte buffer. */
import type { DocumentLengthUnit } from '../../app/documentUnits'
import { callGeometryRust, kernelRuntime } from './kernel'
type Mesh = { positions: ArrayLike<number>; indices: ArrayLike<number> }
/** `colors`: one `0x01RRGGBB` per triangle of a single body. 3MF, OBJ and PLY write them. */
type PaintedMesh = Mesh & { colors?: ArrayLike<number> | undefined }
const paint = (mesh: PaintedMesh) => (mesh.colors?.length ? { colors: mesh.colors } : {})

function copyArtifact(result: number): Uint8Array {
  const { exports: wasm } = kernelRuntime()
  try {
    const ptr = wasm.abi_array_field(result, 0),
      length = wasm.abi_array_field(result, 1)
    return new Uint8Array(kernelRuntime().memory.buffer, ptr, length).slice()
  } finally {
    wasm.abi_array_free(result)
  }
}

export function export3mfModelInKernel(mesh: Mesh & { parts?: Mesh[] }): Uint8Array {
  const geometry = (part: Mesh) => ({ positions: part.positions, indices: part.indices })
  return copyArtifact(
    callGeometryRust<number>('mesh_export_3mf_model', {
      mesh: geometry(mesh),
      parts: (mesh.parts ?? []).map(geometry),
    }),
  )
}

export function export3mfInKernel(mesh: PaintedMesh & { parts?: Mesh[] }, compressed: boolean): Uint8Array {
  const geometry = (part: Mesh) => ({ positions: part.positions, indices: part.indices })
  return copyArtifact(
    callGeometryRust<number>('mesh_export_3mf', {
      mesh: geometry(mesh),
      parts: (mesh.parts ?? []).map(geometry),
      compressed,
      ...paint(mesh),
    }),
  )
}

export function exportMeshArtifactInKernel(
  mesh: PaintedMesh,
  format: 'stl' | 'stl_binary' | 'obj' | 'ply' | 'off' | 'amf',
  /** Unit of the written coordinates; the mesh itself is in millimetres. */
  unit: DocumentLengthUnit = 'mm',
): Uint8Array {
  const result = callGeometryRust<number>('mesh_export_format', {
    mesh: { positions: mesh.positions, indices: mesh.indices },
    format,
    ...(unit === 'mm' ? {} : { unit }),
    ...paint(mesh),
  })
  return copyArtifact(result)
}
