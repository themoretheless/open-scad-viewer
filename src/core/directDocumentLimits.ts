/**
 * Twenty exact herringbone gears serialize to about 20 MB because helical faces
 * retain cubic loft control points. Browser drafts have a separate smaller quota.
 */
export const MAX_DOCUMENT_CHARACTERS = 64 * 1024 * 1024
/** Bounded display cache: at most 100,000 vertices and 100,000 triangles.
 * A ten-face periodic sweep at the supported 32 segments has 152,748 coordinates.
 * The kernel meshes exact parts within it (`MAX_PART_TRIANGLES`).
 */
export const MAX_BODY_MESH_COMPONENTS = 300_000
export const BODY_MESH_TOO_LARGE = `Body mesh exceeds ${MAX_BODY_MESH_COMPONENTS / 3} triangles or vertices. Choose a coarser mesh.`
