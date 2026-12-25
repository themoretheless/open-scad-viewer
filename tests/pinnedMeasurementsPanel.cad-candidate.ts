import { readFileSync } from 'node:fs'
import { IDBFactory } from 'fake-indexeddb'
import { createRenderer, h, nextTick, ref, shallowRef } from 'svet'
import { beforeAll, expect, it, vi } from 'vitest'
import {
  emptyDirectDocument,
  parseDirectDocument,
  serializeDirectDocument,
  type DirectDocument,
} from '../src/app/directModeling'
import type { DocumentLengthUnit } from '../src/app/documentUnits'
import { pinClearanceMeasurement, unpinMeasurement } from '../src/app/pinnedMeasurements'
import PinnedMeasurementsPanel from '../src/components/PinnedMeasurementsPanel.svt'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { transformSolidInstance } from '../src/kernel/solidInstances'
import { prepareSolidStepImport } from '../src/kernel/solidStepExchange'

const M5 = readFileSync(new URL('./fixtures/m5-shared-assembly-ap214.step', import.meta.url), 'utf8')
const EXPECTED_TOTAL_VOL = 2 * (48000 - 12 * Math.PI * 25)

type HostNode = {
  type: string
  children: HostNode[]
  props: Record<string, unknown> & { onClick?: () => unknown; disabled?: boolean; 'data-testid'?: string }
  parent: HostNode | null
  text: string
}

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
  return { node, renderer, byTestId }
}

beforeAll(async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  await warmGeometryKernel()
})

it('pins M5 clearance, tracks move and unit switches, persists across reload and unpins cleanly', async () => {
  const imported = await prepareSolidStepImport(M5, emptyDirectDocument())
  const [source, instance] = imported.document.bodies
  expect(source).toBeDefined()
  expect(instance).toBeDefined()

  const doc = shallowRef<DirectDocument>(imported.document)
  const unit = ref<DocumentLengthUnit>('mm')
  const { node, renderer, byTestId } = createHostRenderer()
  const root = node('root')

  const app = renderer.createApp({
    render: () =>
      h(PinnedMeasurementsPanel, {
        document: doc.value,
        selectedBody: doc.value.bodies.find(b => b.id === source!.id),
        targetBody: doc.value.bodies.find(b => b.id === instance!.id),
        ru: false,
        unit: unit.value,
        active: true,
        onPin: (a: string, b: string) => {
          doc.value = pinClearanceMeasurement(doc.value, a, b).document
        },
        onUnpin: (id: string) => {
          doc.value = unpinMeasurement(doc.value, id)
        },
      }),
  })
  app.mount(root)

  try {
    expect(byTestId(root, 'pinned-measurements')).toBeUndefined()
    byTestId(root, 'pin-clearance')!.props.onClick!()
    await nextTick()
    expect(byTestId(root, 'pinned-measurements')).toBeDefined()
    expect(byTestId(root, 'pinned-gap-0')!.text).toContain('20 mm')
    expect(byTestId(root, 'pinned-volume-0')!.text).toContain(EXPECTED_TOTAL_VOL.toFixed(3))

    // Move occurrence 2 by +5 mm along X.
    doc.value = transformSolidInstance(doc.value, instance!.id, [5, 0, 0], [0, 0, 1], 0, 1)
    await nextTick()
    expect(byTestId(root, 'pinned-gap-0')!.text).toContain('25 mm')
    expect(byTestId(root, 'pinned-volume-0')!.text).toContain(EXPECTED_TOTAL_VOL.toFixed(3))

    // Switch live units mm -> cm.
    unit.value = 'cm'
    doc.value = { ...doc.value, units: 'cm' }
    await nextTick()
    expect(byTestId(root, 'pinned-gap-0')!.text).toContain('2.5 cm')

    // Serialize, reload and remount.
    const reloaded = parseDirectDocument(serializeDirectDocument(doc.value))
    app.unmount()
    doc.value = reloaded
    unit.value = reloaded.units ?? 'mm'
    const root2 = node('root')
    const app2 = renderer.createApp({
      render: () =>
        h(PinnedMeasurementsPanel, {
          document: doc.value,
          selectedBody: doc.value.bodies.find(b => b.id === source!.id),
          targetBody: doc.value.bodies.find(b => b.id === instance!.id),
          ru: false,
          unit: unit.value,
          active: true,
          onPin: (a: string, b: string) => {
            doc.value = pinClearanceMeasurement(doc.value, a, b).document
          },
          onUnpin: (id: string) => {
            doc.value = unpinMeasurement(doc.value, id)
          },
        }),
    })
    app2.mount(root2)
    try {
      expect(byTestId(root2, 'pinned-gap-0')!.text).toContain('2.5 cm')
      expect(byTestId(root2, 'pinned-volume-0')!.text).toContain(EXPECTED_TOTAL_VOL.toFixed(3))

      byTestId(root2, 'unpin-measurement-0')!.props.onClick!()
      await nextTick()
      expect(byTestId(root2, 'pinned-measurements')).toBeUndefined()
      expect(doc.value.pinnedMeasurements).toBeUndefined()
    } finally {
      app2.unmount()
    }
  } finally {
    // app may already be unmounted above; unmount safely if still mounted.
    try {
      app.unmount()
    } catch {
      // already unmounted
    }
  }
}, 120_000)
