import {
  parseWorkspaceDocumentValue,
  workspaceDocumentsEqual,
  type WorkspaceDocumentSnapshot,
} from './workspaceDocument'

export const WORKSPACE_DRAFT_COPIES_KEY = 'open-scad-viewer.draft-copies-v1'
export const WORKSPACE_DRAFT_COPIES_MAX = 5
/** localStorage holds about five million characters, and the recovery journal lives there too. */
export const WORKSPACE_DRAFT_COPIES_MAX_CHARACTERS = 1_500_000

export interface WorkspaceDraftCopy {
  readonly id: string
  /** When the draft was put aside. */
  readonly keptAt: number
  readonly document: WorkspaceDocumentSnapshot
}

interface DraftCopyStorage {
  getItem(key: string): string | null
  setItem(key: string, value: string): void
}

/** Drafts put aside by a choice between two versions, newest first. */
export function listDraftCopies(storage: DraftCopyStorage): readonly WorkspaceDraftCopy[] {
  let rows: unknown
  try {
    rows = JSON.parse(storage.getItem(WORKSPACE_DRAFT_COPIES_KEY) ?? '[]')
  } catch {
    return []
  }
  if (!Array.isArray(rows)) return []
  return rows.slice(0, WORKSPACE_DRAFT_COPIES_MAX).flatMap((row: Partial<WorkspaceDraftCopy> | null) => {
    const document = parseWorkspaceDocumentValue(row?.document)
    return document && typeof row?.id === 'string' && typeof row.keptAt === 'number'
      ? [{ id: row.id, keptAt: row.keptAt, document }]
      : []
  })
}

/** Keeps one more copy; the oldest ones give way to the limits and to a full storage. */
export function keepDraftCopy(
  storage: DraftCopyStorage,
  document: WorkspaceDocumentSnapshot,
  keptAt = Date.now(),
): boolean {
  const older = listDraftCopies(storage).filter(copy => !workspaceDocumentsEqual(copy.document, document))
  const copies = [{ id: `${keptAt}-${document.mutation}-${older.length}`, keptAt, document }, ...older]
  for (let count = Math.min(copies.length, WORKSPACE_DRAFT_COPIES_MAX); count > 0; count--) {
    const text = JSON.stringify(copies.slice(0, count))
    if (text.length > WORKSPACE_DRAFT_COPIES_MAX_CHARACTERS) continue
    try {
      storage.setItem(WORKSPACE_DRAFT_COPIES_KEY, text)
      return true
    } catch {
      /* A shorter list may still fit. */
    }
  }
  return false
}

export function removeDraftCopy(storage: DraftCopyStorage, id: string): void {
  storage.setItem(WORKSPACE_DRAFT_COPIES_KEY, JSON.stringify(listDraftCopies(storage).filter(copy => copy.id !== id)))
}
