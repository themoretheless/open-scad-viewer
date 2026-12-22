import { readFileSync } from 'node:fs'
import { IDBFactory } from 'fake-indexeddb'
import { beforeAll, expect, it, vi } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { emptyDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { prepareSolidStepImport } from '../src/kernel/solidStepExchange'
import { directEditInWorker } from '../src/kernel/retainedCadClient'
import { faceDiagonal, stockOptions } from '../src/features/directModeler/directEditForm'
import { cylindricalDiameter } from '../src/features/directModeler/diameterEdit'
import {
  captureFaceSelection,
  extractLineageFromSteps,
  guardSelectionForEdit,
  resolveFaceSelection,
} from '../src/app/directPicking'

const M5 = readFileSync(new URL('./fixtures/m5-shared-assembly-ap214.step', import.meta.url), 'utf8')

beforeAll(async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  await warmGeometryKernel()
})

it('keeps shared-definition M5 occurrences distinct and survives face renumbering', async () => {
  const imported = await prepareSolidStepImport(M5, emptyDirectDocument())
  const [source, instance] = imported.document.bodies
  expect(source).toBeDefined()
  expect(instance).toBeDefined()
  const boreIndex = source!.brep!.faces.findIndex(f => cylindricalDiameter(f.surface) !== undefined)
  expect(boreIndex).toBeGreaterThanOrEqual(0)

  const refA = captureFaceSelection(imported.document, source!.id, boreIndex)
  const refB = captureFaceSelection(imported.document, instance!.id, boreIndex)
  expect(refA.faceId).toBe(refB.faceId)
  expect(refA.occurrencePath).toEqual([source!.id])
  expect(refB.occurrencePath).toEqual([source!.id, instance!.id])

  const resA = resolveFaceSelection(imported.document, refA)
  const resB = resolveFaceSelection(imported.document, refB)
  expect(resA).toMatchObject({ status: 'resolved', bodyId: source!.id, faceIndex: boreIndex, via: 'exact' })
  expect(resB).toMatchObject({ status: 'resolved', bodyId: instance!.id, faceIndex: boreIndex, via: 'exact' })

  // Permute face ordering identically with topologyIds (simulating renumbering).
  const count = source!.brep!.faces.length
  const renumbered: DirectDocument = {
    ...imported.document,
    bodies: imported.document.bodies.map(body =>
      body.id !== source!.id
        ? body
        : {
            ...body,
            brep: {
              ...body.brep!,
              faces: [...body.brep!.faces].reverse(),
              topologyIds: {
                ...body.brep!.topologyIds!,
                faces: [...body.brep!.topologyIds!.faces].reverse(),
              },
            },
          },
    ),
  }
  const resRenumbered = resolveFaceSelection(renumbered, refA)
  expect(resRenumbered).toMatchObject({
    status: 'resolved',
    bodyId: source!.id,
    faceIndex: count - 1 - boreIndex,
    faceId: refA.faceId,
    via: 'exact',
  })

  // Mismatched occurrence path fails closed.
  expect(resolveFaceSelection(imported.document, { ...refB, occurrencePath: [source!.id] })).toMatchObject({
    status: 'missing',
    reason: 'body-missing',
  })
})

it('refuses ambiguous split descendants without mutating and resolves cleanly after join-faces', async () => {
  const root = await directEditInWorker({ action: 'create', stock: stockOptions.block })
  const baseDoc: DirectDocument = {
    ...emptyDirectDocument(),
    bodies: [{ id: 'block', name: 'Block', mesh: root.mesh, brep: root.model, directJournal: root.document }],
  }
  const originalRef = captureFaceSelection(baseDoc, 'block', 0)

  const split = await directEditInWorker({
    action: 'edit',
    id: 'block',
    model: root.model,
    journal: root.document,
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'split_0',
        edit: { kind: 'split-face', face: 0, vertices: faceDiagonal(root.model, 0) },
      },
    },
  })
  const splitDoc: DirectDocument = {
    ...emptyDirectDocument(),
    bodies: [{ id: 'block', name: 'Block', mesh: split.mesh, brep: split.model, directJournal: split.document }],
  }
  const splitReport = split.steps[0]!.report!
  expect(splitReport.childIds).toHaveLength(2)

  const splitLineage = extractLineageFromSteps(split.steps)
  const ambiguous = resolveFaceSelection(splitDoc, originalRef, splitLineage)
  expect(ambiguous.status).toBe('ambiguous')
  if (ambiguous.status === 'ambiguous') {
    expect(ambiguous.reason).toBe('split-descendants')
    expect(ambiguous.candidates).toHaveLength(2)
  }
  const beforeGuard = JSON.stringify(splitDoc)
  expect(() => guardSelectionForEdit(ambiguous)).toThrow(/Ambiguous face selection/)
  expect(JSON.stringify(splitDoc)).toBe(beforeGuard)

  // Join both child faces back along the split edge.
  const splitEdgeId = splitReport.edgeId!
  const joined = await directEditInWorker({
    action: 'edit',
    id: 'block',
    model: split.model,
    journal: split.document,
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'join_0',
        dependsOn: ['split_0'],
        edit: { kind: 'join-faces', edge: splitEdgeId },
      },
    },
  })
  const joinedDoc: DirectDocument = {
    ...emptyDirectDocument(),
    bodies: [{ id: 'block', name: 'Block', mesh: joined.mesh, brep: joined.model, directJournal: joined.document }],
  }
  const joinLineage = extractLineageFromSteps(joined.steps)
  const resolved = resolveFaceSelection(joinedDoc, originalRef, joinLineage)
  expect(resolved.status, JSON.stringify({ joinReport: joined.steps[1]?.report, joinLineage, resolved })).toBe(
    'resolved',
  )
  expect(guardSelectionForEdit(resolved).bodyId).toBe('block')
}, 120_000)
