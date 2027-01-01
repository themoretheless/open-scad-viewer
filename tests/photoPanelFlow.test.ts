import { expect, it } from 'vitest'
import { PhotoInputError } from '../src/app/photogrammetry/input'
import {
  appended,
  button,
  call,
  canvas,
  choose,
  click,
  clickModel,
  comparison,
  done,
  events,
  files,
  labelled,
  latest,
  markPair,
  model,
  page,
  props,
  referenceFile,
  scaleOf,
  settle,
  solid,
  sparse,
  start,
  surface,
  view,
} from './support/photoPanel'

const moved = { ...sparse, result: { ...sparse.result, cameras: [{ image: 0, rotation: [], translation: [] }] } }
const type = (name: string, value: string) => call(labelled(name), 'onInput', { target: { value } })

it('says that only points came when the surface could not be built', async () => {
  const worker = await start()
  await worker.send(...events(sparse, { type: 'warning', message: 'Insufficient multi-view depth agreement; only' }))
  expect(page()).not.toContain('only the points remain')
  await worker.send(...events(done))
  expect(page()).toContain(
    'The surface could not be built, and only the points remain. The body and the texture need it.',
  )
  props.locale = 'ru'
  await settle()
  expect(page()).toContain('Без неё нельзя сделать тело и текстуру')
  // The earlier warning changed its language as well.
  expect(page()).toContain('Снимки слишком мало согласуются')
  expect(page()).not.toContain('Insufficient')
})

it('tells first that most photos were thrown away', async () => {
  await (await start()).send(...events({ ...moved, result: { ...moved.result, inputImages: 12 } }, surface, done))
  expect(page()).toContain('Only 1 of 12 photos fit together')
})

it('keeps the results until a new run has something to show, and the size when nothing moved', async () => {
  await (await start()).send(...events(sparse, surface, solid, done))
  await choose('.stl', referenceFile())
  await markPair('8')
  await latest().send(...scaleOf(10))
  await click('Reconstruct 3D')
  const second = latest()
  expect(button('Download body STL')).toBeTruthy()
  second.onerror!()
  await settle()
  expect(page()).toContain('The result below is from the earlier run')
  expect(button('Download body STL')).toBeTruthy()

  await click('Reconstruct 3D')
  await latest().send(...events(sparse))
  expect(button('Download body STL')).toBeUndefined()
  await latest().send(...events(surface, solid, done))
  expect(page()).toContain('10 × 10 × 10 mm')
  expect(page()).toContain('part.stl: 10 × 10 × 2 mm')
  expect(page()).not.toContain('earlier run')

  // Other cameras are other coordinates: old marks would point somewhere else.
  await click('Reconstruct 3D')
  await latest().send(...events(moved, surface, solid, done))
  expect(page()).toContain('The size is not set yet')
  expect(page()).toContain('part.stl: 10 × 10 × 2 mm')
})

it('does not promise a result that is not there', async () => {
  await start()
  await click('Stop')
  expect(page()).toContain('Stopped.')
  expect(page()).not.toContain('Existing results')
  view.decodeError = new PhotoInputError('decode', 'a.jpg')
  await click('Reconstruct 3D')
  expect(page()).toContain('a.jpg: the photo cannot be opened')
  props.locale = 'ru'
  await settle()
  expect(page()).toContain('a.jpg: снимок не открывается')
})

it('keeps one button under the keyboard and ignores the second half of a double click', async () => {
  await start()
  const run = button('Stop')!
  await call(run, 'onClick', { detail: 2 })
  expect(latest().ended).toBe(false)
  await call(run, 'onClick', { detail: 1 })
  expect(latest().ended).toBe(true)
  expect(button('Reconstruct 3D')).toBe(run)
  await click('Reconstruct 3D')
  await latest().send(...events(sparse, surface, done))
  await click('Mark two points')
  expect(view.focused).toBe('canvas')
  await clickModel(-40, 0)
  await call(canvas(), 'onKeydown', { key: 'Escape', preventDefault() {}, stopPropagation() {} })
  expect(button('Mark two points')).toBeTruthy()
})

it('warns next to the files when the distances contradict each other', async () => {
  await (await start()).send(...events(sparse, surface, solid, done))
  await markPair('8')
  await latest().send(...scaleOf(10, { standardError: 0.4, residuals: [0] }))
  expect(page()).not.toContain('contradict')
  await markPair('90')
  await latest().send(...scaleOf(10, { standardError: 2, residuals: [1, -60] }))
  expect(page()).toContain('so the size cannot be trusted')
  expect(page()).toContain('The volume, the size and the files may be wrong')
})

it('takes the height over the table and keeps a typed number through a change of language', async () => {
  await (await start()).send(...events(sparse, surface, solid, done))
  await model('How to set the size', 'height')
  await type('Known height', '1,234')
  expect(page()).toContain('1,234 may mean two lengths. Write 1234 or 1.234.')
  expect(button('Download body STL')!.props.disabled).toBe(true)
  await type('Known height', '1234')
  expect(page()).toContain('Length × width × height: 1,234 × 1,234 × 1,234 mm')
  props.locale = 'ru'
  await settle()
  await type('Известная высота', '1,5')
  expect(page()).toContain('Длина × ширина × высота: 1,5 × 1,5 × 1,5 мм')
  props.locale = 'en'
  await settle()
  expect(page()).toContain('1.5 × 1.5 × 1.5 mm')
  await click('Download JSON report')
  expect(JSON.parse(await files.at(-1)!.bytes.text()).size).toEqual({
    method: 'height',
    millimetresPerUnit: 1.5,
    heightMm: 1.5,
  })
  // Without a table there is no height to ask for.
  const flying = { ...solid, result: { ...solid.result, report: { ...solid.result.report, base: null } } }
  await click('Reconstruct 3D')
  await latest().send(...events(sparse, surface, flying, done))
  expect(page()).not.toContain('From the height over the table')
  await model('How to set the size', 'width')
  await type('Known full width', '20')
  expect(page()).toContain('Size in the STL file along X, Y, Z: 20 × 20 × 20 mm')
})

it('adds a body once, and again after it was taken out', async () => {
  await (await start()).send(...events(sparse, surface, solid, done))
  await markPair('8')
  await latest().send(...scaleOf(10))
  const room = props.remainingSource
  await click('Add body to document')
  expect(page()).toContain('The body was added at the end of the document')
  expect(button('Add body to document')!.props.disabled).toBe(true)
  props.remainingSource = room
  await settle()
  await click('Add body to document')
  expect(appended).toHaveLength(2)
})

it('compares in the units of the file, and the photographed part at the place of the whole', async () => {
  const seen = { ...solid, result: { ...solid.result, filled: Uint8Array.from([1, 0, 0, 0, 0, 0, 0, 0]) } }
  await (await start()).send(...events(sparse, surface, seen, done))
  await choose('.stl', referenceFile())
  expect(page()).toContain('An STL file does not say its units')
  await model('Units of the file', 'cm')
  expect(page()).toContain('part.stl: 100 × 100 × 20 mm')
  await model('What to compare', 'seen')
  await click('Compare')
  const request = latest().request as {
    part: Uint32Array
    surface: { triangles: Uint32Array }
    reference: { positions: Float64Array }
  }
  expect(request.surface.triangles).toHaveLength(36)
  expect(request.part.length).toBeLessThan(36)
  expect(request.part).not.toContain(0)
  expect(Math.max(...request.reference.positions)).toBe(100)
  await latest().send(...comparison('reliable'))
  await click('Download JSON report')
  const saved = JSON.parse(await files.at(-1)!.bytes.text()).comparison
  expect(saved).toMatchObject({ compared: 'seen', reference: { unit: 'cm', size: [100, 100, 20] } })
  // A part of half a millimetre is a file in other units.
  await model('Units of the file', 'mm')
  await choose(
    '.stl',
    new File([(await referenceFile().text()).replaceAll('10', '0.1').replace('0.1 2', '0.1 0')], 'metres.stl'),
  )
  expect(page()).toContain('The reference is very small')
  await choose('.stl', new File(['hello'], 'bad.stl'))
  expect(page()).toContain('The STL file could not be read')
  props.locale = 'ru'
  await settle()
  expect(page()).toContain('Файл STL прочитать не удалось. Файл повреждён или это не STL.')
})
