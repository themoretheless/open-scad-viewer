import type { NurbsBrep } from './geometry/brep/core'
import { directHistory } from './geometry/brep/directEdit'
import { isRigidPlacement } from '../app/placementRelations'
import type { DrawingJournal } from './drawingThreads'
import { liveImportedThreads } from './importedThreads'

/** Named values that the STEP writer attaches to a group of faces. */
export interface StepFaceAttributes {
  /** Indices in the written body. */
  faces: number[]
  name: string
  texts: { name: string; value: string }[]
  lengthsMm: { name: string; value: number }[]
}

const attributes = (designation: string, faces: number[], lengthMm: number | undefined): StepFaceAttributes => ({
  faces,
  name: designation,
  texts: [{ name: 'Thread', value: designation }],
  lengthsMm: lengthMm === undefined ? [] : [{ name: 'Thread length', value: lengthMm }],
})

/**
 * Designations of the threads on the walls of their holes. STEP has no agreed form for a thread
 * without modeled turns, so they are user-defined attributes that any reader can show.
 */
export function stepThreads(journal: Omit<DrawingJournal, 'bodyId'> | undefined, brep: NurbsBrep) {
  if (!journal || (journal.matrix && !isRigidPlacement(journal.matrix))) return []
  const named = journal.imported
    ? liveImportedThreads({ ...journal.imported, brep }).map(({ thread, faces }) =>
        attributes(thread.designation, faces, thread.lengthMm),
      )
    : []
  if (!journal.journal) return named
  const { model, steps } = directHistory({ action: 'replay', document: journal.journal })
  // The indices of the journal mean nothing for a body that is no longer its result.
  if (model.faces.length !== brep.faces.length || model.edges.length !== brep.edges.length) return named
  const own = steps.flatMap(({ report }): StepFaceAttributes[] => {
    const thread = report?.thread
    if (!thread?.faces?.length) return []
    return [attributes(thread.designation, thread.faces, thread.spanMm[1] - thread.spanMm[0])]
  })
  return [...named, ...own]
}
