/** Triangles of one mesh, the same number as in the geometry kernel (`geometry-ops`). */
export const MAX_MESH_TRIANGLES = 250_000
/** Owned buffers of such a mesh when it is flat-shaded: 72 bytes of vertices and 12 of indices for every triangle. */
export const MAX_MESH_BUFFER_BYTES = 24 * 1024 * 1024
