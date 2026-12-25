import { IDBFactory } from 'fake-indexeddb'
import { createRenderer, h, nextTick, ref } from 'svet'
import { beforeAll, expect, it, vi } from 'vitest'
import type { DirectBody } from '../src/app/directModeling'
import { stockOptions } from '../src/features/directModeler/directEditForm'
import type { DirectEditPreview } from '../src/kernel/directEditPreview'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { directEditInWorker } from '../src/kernel/retainedCadClient'

type HostHandler = (event?: unknown) => unknown
type HostNode = {
  type: string
  children: HostNode[]
  props: Record<string, unknown> & {
    onClick?: HostHandler
    onChange?: HostHandler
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
  const node = (type: string): HostNode => ({
    type,
    children: [],
    props: {},
    parent: null,
    text: '',
  })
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
  return { node, renderer, all, byTestId }
}

async function waitFor(predicate: () => boolean, label: string, timeoutMs = 20_000) {
  const started = Date.now()
  while (!predicate()) {
    if (Date.now() - started > timeoutMs) throw Error(`Timed out waiting for: ${label}`)
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 25))
  }
  await nextTick()
}

beforeAll(async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  await warmGeometryKernel()
})

it('disambiguates split-face descendants interactively and rejoins cleanly on join-faces', async () => {
  const rootSolid = await directEditInWorker({ action: 'create', stock: stockOptions.block })
  const body = ref<DirectBody>({
    id: 'block',
    name: 'Block',
    mesh: rootSolid.mesh,
    brep: rootSolid.model,
    directJournal: rootSolid.document,
  })
  const revision = ref(0)
  const { node, renderer, byTestId } = createHostRenderer()
  const root = node('root')
  let lastPreview: DirectEditPreview | null = null

  const app = renderer.createApp({
    render: () =>
      h(DirectEditPanel, {
        active: true,
        ru: false,
        unit: 'mm',
        revision: revision.value,
        body: body.value,
        apply: async (preview: DirectEditPreview) => {
          lastPreview = preview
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

    byTestId(root, 'direct-kind')!.props.onChange!({ target: { value: 'split-face' } })
    await nextTick()

    byTestId(root, 'direct-preview')!.props.onClick!()
    await waitFor(() => !!byTestId(root, 'direct-apply'), 'split-face preview ready')

    byTestId(root, 'direct-apply')!.props.onClick!()
    await waitFor(() => !!byTestId(root, 'direct-disambiguate'), 'split disambiguation banner')

    expect(byTestId(root, 'direct-disambiguate-0')).toBeDefined()
    expect(byTestId(root, 'direct-disambiguate-1')).toBeDefined()
    expect(byTestId(root, 'direct-preview')!.props.disabled).toBe(true)

    const splitEdgeId = lastPreview!.steps[0]!.report!.edgeId!
    expect(typeof splitEdgeId).toBe('string')

    byTestId(root, 'direct-disambiguate-0')!.props.onClick!()
    await nextTick()
    expect(byTestId(root, 'direct-disambiguate')).toBeUndefined()
    expect(byTestId(root, 'direct-preview')!.props.disabled).toBe(false)

    // Switch to join-faces using the exact edge created by split-face.
    byTestId(root, 'direct-kind')!.props.onChange!({ target: { value: 'join-faces' } })
    await nextTick()
    fieldState.latestEdit!.edge = splitEdgeId
    await nextTick()

    byTestId(root, 'direct-preview')!.props.onClick!()
    await waitFor(() => !!byTestId(root, 'direct-apply'), 'join-faces preview ready')

    byTestId(root, 'direct-apply')!.props.onClick!()
    await waitFor(() => body.value.brep!.faces.length === 6, 'join-faces applied')

    expect(byTestId(root, 'direct-disambiguate')).toBeUndefined()
    expect(byTestId(root, 'direct-error')).toBeUndefined()
    expect(byTestId(root, 'direct-preview')!.props.disabled).toBe(false)
  } finally {
    app.unmount()
  }
}, 120_000)
