import type { DirectBody, DirectDocument as SolidDocument } from '../app/directModeling'
import { isRigidPlacement } from '../app/placementRelations'
import { importedDrawingThreads, undecidedThreads, type ThreadStart } from './importedThreads'
import { directHistory, type DirectDocument, type HoleThreadReport } from './geometry/brep/directEdit'

/** What names the threads of a drawn body, or of the source of a linked one together with its placement. */
export interface DrawingJournal {
  bodyId: string
  journal?: DirectDocument
  /** The body whose imported file named threads. */
  imported?: Pick<DirectBody, 'brep' | 'importedThreads'>
  /** Chosen ends of imported threads that the file leaves open. */
  starts?: ThreadStart[]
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
  leadInMm?: [number, number]
  runOutMm?: number
}

const threaded = (journal: DirectDocument | undefined) =>
  !!journal?.events.some(
    ({ change }) =>
      'edit' in change && (change.edit.kind === 'boss-thread' || (change.edit.kind === 'hole' && change.edit.thread)),
  )

export const modeledThread = ({ journal }: DrawingJournal) =>
  !!journal?.events.some(
    ({ change }) =>
      'edit' in change &&
      ((change.edit.kind === 'boss-thread' && change.edit.form !== 'designation') ||
        (change.edit.kind === 'hole' && change.edit.thread?.form === 'modeled')),
  )

/** Journals that the threads of these bodies are read from. */
export function drawingJournals(document: SolidDocument, bodies: readonly DirectBody[]): DrawingJournal[] {
  return bodies.flatMap(body => {
    const { id, instance } = body
    const source = instance ? document.bodies.find(other => other.id === instance.sourceId) : body
    const journal = threaded(source?.directJournal) ? source!.directJournal : undefined
    const { brep, importedThreads } = source ?? {}
    const imported = brep && importedThreads ? { brep, importedThreads } : undefined
    if (!journal && !imported) return []
    return [
      {
        bodyId: id,
        ...(journal && { journal }),
        ...(imported && { imported }),
        ...(instance && { matrix: instance.matrix }),
      },
    ]
  })
}

function placed({ originMm, direction }: Pick<HoleThreadReport, 'originMm' | 'direction'>, m?: number[][]) {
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
  return journals.flatMap(({ bodyId, journal, imported, starts, matrix }) => {
    if (matrix && !isRigidPlacement(matrix)) return []
    const named = (imported ? importedDrawingThreads(imported, starts) : []).map(
      ({ external, ...thread }): DrawingThread => ({
        ...thread,
        ...placed(thread, matrix),
        bodyId,
        modeled: false,
        lengthMm: thread.spanMm[1] - thread.spanMm[0],
        ...(external && { external }),
      }),
    )
    if (!journal) return named
    const own = directHistory({ action: 'replay', document: journal }).steps.flatMap(({ edit, report }) => {
      const thread = report?.thread
      if (!thread?.present) return []
      const inner = edit.kind === 'hole' ? edit.thread : undefined
      const diameterMm = inner?.diameterMm ?? thread.diameterMm
      if (!diameterMm) return []
      const { designation, modeled, spanMm, minorDiameterMm, leadInMm, runOutMm } = thread
      return [
        {
          bodyId,
          designation,
          modeled,
          spanMm,
          ...(leadInMm && { leadInMm }),
          ...(runOutMm && { runOutMm }),
          minorDiameterMm,
          // A countersink belongs to the depth of its thread, the floor of a counterbore starts it.
          lengthMm: spanMm[1] - (edit.kind === 'hole' && edit.head === 'countersink' ? 0 : spanMm[0]),
          through: edit.kind === 'hole' && edit.through && inner?.depthMm === null,
          diameterMm,
          ...(thread.external && { external: thread.external }),
          ...placed(thread, matrix),
        },
      ]
    })
    return [...named, ...own]
  })
}

/** Short threads whose starting end the user has to name, in the coordinates of the drawn body. */
export const undecidedDrawingThreads = (journals: readonly DrawingJournal[]) =>
  journals.flatMap(({ bodyId, imported, matrix }) =>
    imported && !(matrix && !isRigidPlacement(matrix))
      ? undecidedThreads(imported).map(start => ({
          bodyId,
          start,
          into: placed({ originMm: [0, 0, 0], direction: start.into }, matrix).direction,
        }))
      : [],
  )
