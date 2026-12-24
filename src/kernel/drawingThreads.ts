import type { DirectBody, DirectDocument as SolidDocument } from '../app/directModeling'
import { isRigidPlacement } from '../app/placementRelations'
import { directHistory, type DirectDocument, type HoleThreadReport } from './geometry/brep/directEdit'

/** The journal of a drawn body, or of the source of a linked one together with its placement. */
export interface DrawingJournal {
  bodyId: string
  journal: DirectDocument
  matrix?: number[][]
}
export interface DrawingThread {
  bodyId: string
  /** Designation, with the length of a blind thread. */
  designation: string
  lengthMm: number
  through: boolean
  modeled: boolean
  /** On a boss instead of in a hole. */
  external?: true
  diameterMm: number
  minorDiameterMm: number
  originMm: [number, number, number]
  /** From the face into the body. */
  direction: [number, number, number]
  spanMm: [number, number]
}

const threaded = (journal: DirectDocument | undefined) =>
  !!journal?.events.some(
    ({ change }) =>
      'edit' in change && (change.edit.kind === 'boss-thread' || (change.edit.kind === 'hole' && change.edit.thread)),
  )

export const modeledThread = ({ journal }: DrawingJournal) =>
  journal.events.some(
    ({ change }) =>
      'edit' in change &&
      ((change.edit.kind === 'boss-thread' && change.edit.form !== 'designation') ||
        (change.edit.kind === 'hole' && change.edit.thread?.form === 'modeled')),
  )

/** Journals that the threads of these bodies are read from. */
export function drawingJournals(document: SolidDocument, bodies: readonly DirectBody[]): DrawingJournal[] {
  return bodies.flatMap(({ id, directJournal, instance }) => {
    const journal = instance
      ? document.bodies.find(body => body.id === instance.sourceId)?.directJournal
      : directJournal
    return journal && threaded(journal) ? [{ bodyId: id, journal, ...(instance && { matrix: instance.matrix }) }] : []
  })
}

function placed({ originMm, direction }: HoleThreadReport, m?: number[][]) {
  if (!m) return { originMm, direction }
  const turn = (v: readonly number[]) =>
    [0, 1, 2].map(i => m[i]![0]! * v[0]! + m[i]![1]! * v[1]! + m[i]![2]! * v[2]!) as [number, number, number]
  return {
    originMm: turn(originMm).map((x, i) => x + m[i]![3]!) as [number, number, number],
    direction: turn(direction),
  }
}

/** Threads that are still in the bodies, read by replaying the journals. */
export function drawingThreads(journals: readonly DrawingJournal[]): DrawingThread[] {
  return journals.flatMap(({ bodyId, journal, matrix }) => {
    if (matrix && !isRigidPlacement(matrix)) return []
    return directHistory({ action: 'replay', document: journal }).steps.flatMap(({ edit, report }) => {
      const thread = report?.thread
      if (!thread?.present) return []
      const inner = edit.kind === 'hole' ? edit.thread : undefined
      const diameterMm = inner?.diameterMm ?? thread.diameterMm
      if (!diameterMm) return []
      const { designation, modeled, spanMm, minorDiameterMm } = thread
      return [
        {
          bodyId,
          designation,
          modeled,
          spanMm,
          minorDiameterMm,
          lengthMm: spanMm[1] - spanMm[0],
          through: edit.kind === 'hole' && edit.through && inner?.depthMm === null,
          diameterMm,
          ...(thread.external && { external: thread.external }),
          ...placed(thread, matrix),
        },
      ]
    })
  })
}
