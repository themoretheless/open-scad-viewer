import type { DirectDocument } from '../../app/directModeling'

/**
 * A copy of a preview document that a commit may adjust: a commit assigns only top-level fields
 * (`id`, `group`) of objects the scene does not have yet. Objects taken over from `current` stay the
 * published ones, so the history and the worker request recognize them without comparing geometry.
 */
export function commitCandidate(preview: DirectDocument, current: DirectDocument): DirectDocument {
  const own = <T extends object>(items: T[], published: readonly T[] | undefined): T[] => {
    const shared = new Set<T>(published)
    return items.map(item => (shared.has(item) ? item : { ...item }))
  }
  return {
    ...preview,
    bodies: own(preview.bodies, current.bodies),
    sketches: own(preview.sketches, current.sketches),
    ...(preview.curves ? { curves: own(preview.curves, current.curves) } : {}),
    ...(preview.surfaces ? { surfaces: own(preview.surfaces, current.surfaces) } : {}),
  }
}
