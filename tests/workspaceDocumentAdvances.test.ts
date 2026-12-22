import { expect, it } from 'vitest'
import {
  createWorkspaceDocument,
  updateWorkspaceDocument,
  workspaceDocumentAdvances,
} from '../src/app/workspaceDocument'

const saved = createWorkspaceDocument('cube(1);')

it('saves an edit of a project file or library path while the main source stays', () => {
  const added = updateWorkspaceDocument(saved, { projectFiles: [{ path: 'lib.scad', source: '' }] })
  expect(workspaceDocumentAdvances(saved, added)).toBe(true)
  const typed = updateWorkspaceDocument(added, { projectFiles: [{ path: 'lib.scad', source: 'cube(2);' }] })
  expect(workspaceDocumentAdvances(added, typed)).toBe(true)
  expect(workspaceDocumentAdvances(saved, updateWorkspaceDocument(saved, { libraryPaths: ['libraries'] }))).toBe(true)
})

it('saves an edit that was undone before the draft was written', () => {
  const back = updateWorkspaceDocument(updateWorkspaceDocument(saved, { source: 'cube(12);' }), { source: 'cube(1);' })
  expect(workspaceDocumentAdvances(saved, back)).toBe(true)
})

it('still refuses an older document and a changed content without a new revision', () => {
  const next = updateWorkspaceDocument(saved, { source: 'cube(2);' })
  expect(workspaceDocumentAdvances(next, saved)).toBe(false)
  expect(workspaceDocumentAdvances(saved, { ...next, revision: saved.revision })).toBe(false)
  const files = updateWorkspaceDocument(saved, { projectFiles: [{ path: 'lib.scad', source: '' }] })
  expect(workspaceDocumentAdvances(saved, { ...files, revision: saved.revision })).toBe(false)
  expect(workspaceDocumentAdvances(saved, { ...next, documentId: createWorkspaceDocument('x').documentId })).toBe(false)
})
