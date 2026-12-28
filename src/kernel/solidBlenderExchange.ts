import { isPlainMeshBody } from './blenderReturn'
import { parseDirectDocument, serializeDirectDocument, type DirectDocument } from '../app/directModeling'
/** Explicit project identity keeps repeated exports independent of filenames. */
export function exportSolidBlenderSnapshot(document: DirectDocument, projectId: string): string {
  if (!projectId.trim() || projectId.length > 100) throw Error('A stable project ID is required for Blender updates.')
  if (document.sourceBodies?.length)
    throw Error('Blender mesh exchange cannot yet display exact source bodies. Keep the native document.')
  const validated = parseDirectDocument(serializeDirectDocument(document))
  if (validated.sketches.length || validated.curves?.length || validated.surfaces?.length)
    throw Error('Blender mesh exchange currently requires a body-only document.')
  return snapshotText(validated, projectId)
}

/** The bodies as they are shown, for a link that is written after every change of the document. */
export function liveBlenderSnapshot(document: DirectDocument, projectId: string) {
  const left = [document.sketches, document.curves, document.surfaces, document.sourceBodies]
  return {
    text: snapshotText(document, projectId),
    /** Sketches, curves and other objects that a mesh scene cannot show. */
    omitted: left.reduce((sum, items) => sum + (items?.length ?? 0), 0),
  }
}

function snapshotText(document: DirectDocument, projectId: string): string {
  const text = JSON.stringify({
    schema: 'openscad-viewer/blender-1',
    units: 'mm',
    projectId,
    bodies: document.bodies.map(body => ({
      id: body.id,
      name: body.name,
      material: body.material,
      // Edits of such a body in Blender come back as a new body beside it.
      ...(isPlainMeshBody(body) ? {} : { exact: true }),
      mesh: { positions: Array.from(body.mesh.positions), indices: Array.from(body.mesh.indices) },
    })),
  })
  if (new TextEncoder().encode(text).byteLength > 64_000_000) throw Error('Blender snapshot exceeds 64 MB.')
  return text
}
