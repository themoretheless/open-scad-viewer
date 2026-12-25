import { readFileSync } from 'node:fs'
import { IDBFactory } from 'fake-indexeddb'
import { createRenderer, h, nextTick, shallowRef, ref } from 'svet'
import { beforeAll, expect, it, vi } from 'vitest'
import type { DirectBody } from '../src/app/directModeling'
import { cylindricalDiameter } from '../src/features/directModeler/diameterEdit'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import type { DirectEditPreview } from '../src/kernel/directEditPreview'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { directEditInWorker } from '../src/kernel/retainedCadClient'

type HostHandler = (event?: unknown) => unknown
type HostNode = {
  type: string
  children: HostNode[]
  props: Record<string, unknown> & {
    onClick?: HostHandler
    disabled?: boolean
    'data-testid'?: string
  }
  parent: HostNode | null
  text: string
}

const fieldState = vi.hoisted(() => ({ latestEdit: null as Record<string, unknown> | null }))

vi.mock('../src/components/DirectOperationFields.svt', () => ({
  default: {
    props: ['edit', 'model', 'unit', 'ru', 'revising'],
    emits: ['validity', 'replace'],
    setup(props: { edit: Record<string, unknown> }) {
      fieldState.latestEdit = props.edit
      return () => {
        fieldState.latestEdit = props.edit
        return h('div', { 'data-testid': 'fields-stub' })
      }
    },
  },
}))

import DirectEditPanel from '../src/components/DirectEditPanel.svt'

function createHostRenderer() {
  const node = (type: string): HostNode => ({ type, children: [], props: {}, parent: null, text: '' })
  const renderer = createRenderer<HostNode, HostNode>({
    createElement: node,
    createText: text => ({ ...node('text'), text }),
    createComment: node,
    setText: (n, text) => (n.text = text),
    setElementText: (n, text) => (n.text = text),
    parentNode: n => n.parent,
    nextSibling: () => null,
    insert(n, p) {
      n.parent = p
      p.children.push(n)
    },
    remove(n) {
      const p = n.parent
      if (p) p.children.splice(p.children.indexOf(n), 1)
    },
    patchProp: (n, k, _p, v) => (n.props[k] = v),
  })
  const all = (n: HostNode): HostNode[] => [n, ...n.children.flatMap(all)]
  const byTestId = (root: HostNode, id: string) => all(root).find(n => n.props['data-testid'] === id)
  const textOf = (n: HostNode | undefined): string =>
    n ? n.text + n.children.map(child => textOf(child)).join('') : ''
  return { node, renderer, byTestId, textOf }
}

async function waitFor(predicate: () => boolean, label: string, timeoutMs = 15_000, onTimeout?: () => string) {
  const started = Date.now()
  while (!predicate()) {
    if (Date.now() - started > timeoutMs) {
      throw Error(`Timed out waiting for: ${label}${onTimeout ? ` (${onTimeout()})` : ''}`)
    }
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 25))
  }
  await nextTick()
}

beforeAll(async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  await warmGeometryKernel()
})

it('pauses and resumes queued M1 edits, drops canceled mid-flight previews, and matches reopened hash', async () => {
  const step = readFileSync('crates/cad-step/tests/fixtures/offset-bore-ap214.step', 'utf8')
  const imported = importStepForWorkbench(step)
  const model = imported.retainedModel!
  const boreIndex = model.faces.findIndex(f => cylindricalDiameter(f.surface) !== undefined)
  expect(boreIndex).toBeGreaterThanOrEqual(0)

  const body = shallowRef<DirectBody>({
    id: 'm1',
    name: 'M1',
    mesh: imported.bodies[0]!.mesh,
    brep: model,
  })
  const revision = ref(0)
  const { node, renderer, byTestId, textOf } = createHostRenderer()
  const root = node('root')
  let appliedPreview: DirectEditPreview | null = null

  const app = renderer.createApp({
    render: () =>
      h(DirectEditPanel, {
        active: true,
        ru: false,
        unit: 'mm',
        revision: revision.value,
        body: body.value,
        apply: async (preview: DirectEditPreview) => {
          appliedPreview = preview
          body.value = {
            ...body.value,
            mesh: preview.mesh,
            brep: preview.model,
            directJournal: preview.document,
          }
          revision.value++
          return true
        },
        onDisplay: () => {},
      }),
  })
  app.mount(root)

  try {
    byTestId(root, 'direct-open')!.props.onClick!()
    await nextTick()

    // Pause rebuild and queue two +0.5 mm bore radius steps (Ø8 -> Ø10 total).
    byTestId(root, 'direct-pause-rebuild')!.props.onClick!()
    await nextTick()
    expect(textOf(byTestId(root, 'direct-paused-status'))).toContain('0')

    fieldState.latestEdit!.kind = 'offset'
    fieldState.latestEdit!.scope = 'strict'
    fieldState.latestEdit!.face = boreIndex
    fieldState.latestEdit!.distanceMm = 0.5
    await nextTick()

    byTestId(root, 'direct-preview')!.props.onClick!()
    await nextTick()
    expect(textOf(byTestId(root, 'direct-paused-status'))).toContain('1')
    expect(byTestId(root, 'direct-apply')).toBeUndefined()

    byTestId(root, 'direct-preview')!.props.onClick!()
    await nextTick()
    expect(textOf(byTestId(root, 'direct-paused-status'))).toContain('2')
    expect(byTestId(root, 'direct-apply')).toBeUndefined()

    // Resume rebuild: both queued steps run sequentially and produce Ø10 (47057.522 mm³).
    byTestId(root, 'direct-pause-rebuild')!.props.onClick!()
    await waitFor(
      () => !!byTestId(root, 'direct-apply'),
      'resumed preview ready',
      15_000,
      () => `error=${textOf(byTestId(root, 'direct-error'))}`,
    )
    expect(byTestId(root, 'direct-paused-status')).toBeUndefined()
    const reportText = textOf(byTestId(root, 'direct-report'))
    expect(reportText).toContain('Steps · 2')
    expect(reportText).toContain('op1 → op2')
    expect(reportText).toContain('47057.522')

    // Apply, then test mid-flight cancel leaves no preview or error behind.
    byTestId(root, 'direct-apply')!.props.onClick!()
    await waitFor(() => !!body.value.directJournal, 'queued edits applied')
    const expectedHash = appliedPreview!.resultHash

    byTestId(root, 'direct-preview')!.props.onClick!()
    await nextTick()
    byTestId(root, 'direct-cancel')!.props.onClick!()
    await new Promise(resolve => setTimeout(resolve, 300))
    await nextTick()
    expect(byTestId(root, 'direct-apply')).toBeUndefined()
    expect(byTestId(root, 'direct-error')).toBeUndefined()

    // Reopen saved journal JSON and confirm resultHash and step chain match.
    const serialized = JSON.stringify(body.value.directJournal)
    const reopened = await directEditInWorker({ action: 'open', journal: JSON.parse(serialized) })
    expect(reopened.resultHash).toBe(expectedHash)
    expect(reopened.steps.map(s => s.id)).toEqual(appliedPreview!.steps.map(s => s.id))
    expect(reopened.steps.map(s => s.edit)).toEqual(appliedPreview!.steps.map(s => s.edit))
  } finally {
    app.unmount()
  }
}, 120_000)

it('preserves the unexecuted queue tail when a queued edit fails on resume (I-03)', async () => {
  const step = readFileSync('crates/cad-step/tests/fixtures/offset-bore-ap214.step', 'utf8')
  const imported = importStepForWorkbench(step)
  const model = imported.retainedModel!
  const boreIndex = model.faces.findIndex(f => cylindricalDiameter(f.surface) !== undefined)
  expect(boreIndex).toBeGreaterThanOrEqual(0)

  const body = shallowRef<DirectBody>({
    id: 'm1',
    name: 'M1',
    mesh: imported.bodies[0]!.mesh,
    brep: model,
  })
  const { node, renderer, byTestId, textOf } = createHostRenderer()
  const root = node('root')

  const app = renderer.createApp({
    render: () =>
      h(DirectEditPanel, {
        active: true,
        ru: false,
        unit: 'mm',
        revision: 0,
        body: body.value,
        apply: async () => true,
        onDisplay: () => {},
      }),
  })
  app.mount(root)

  try {
    byTestId(root, 'direct-open')!.props.onClick!()
    await nextTick()
    byTestId(root, 'direct-pause-rebuild')!.props.onClick!()
    await nextTick()

    // Step 1 valid (+0.5 mm), step 2 invalid (+500 mm overflows plate bounds).
    fieldState.latestEdit!.kind = 'offset'
    fieldState.latestEdit!.scope = 'strict'
    fieldState.latestEdit!.face = boreIndex
    fieldState.latestEdit!.distanceMm = 0.5
    await nextTick()
    byTestId(root, 'direct-preview')!.props.onClick!()
    await nextTick()

    fieldState.latestEdit!.distanceMm = 500
    await nextTick()
    byTestId(root, 'direct-preview')!.props.onClick!()
    await nextTick()
    expect(textOf(byTestId(root, 'direct-paused-status'))).toContain('2')

    byTestId(root, 'direct-pause-rebuild')!.props.onClick!()
    await waitFor(() => !!byTestId(root, 'direct-error'), 'resume error on step 2')

    // Unexecuted step 2 stays queued so Cancel stays visible and can clear it.
    expect(byTestId(root, 'direct-cancel')).toBeDefined()
    byTestId(root, 'direct-pause-rebuild')!.props.onClick!()
    await nextTick()
    expect(textOf(byTestId(root, 'direct-paused-status'))).toContain('1')

    byTestId(root, 'direct-cancel')!.props.onClick!()
    await nextTick()
    expect(textOf(byTestId(root, 'direct-paused-status'))).toContain('0')
  } finally {
    app.unmount()
  }
}, 120_000)
