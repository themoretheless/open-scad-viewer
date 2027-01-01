import { expect, it } from 'vitest'
import type { PhotoWorkerRequest } from '../src/app/photogrammetry/workerProtocol'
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
  texture,
  view,
} from './support/photoPanel'

it('asks for the body and the texture, shows both, and warns about a doubtful body', async () => {
  const worker = await start()
  const request = worker.request as PhotoWorkerRequest
  expect(request.solid).toMatchObject({ base: 'estimate' })
  expect(request.texture).toBeTruthy()
  await worker.send(...events({ type: 'stage', stage: 'solid' }))
  expect(page()).toContain('Closing the body…')
  await worker.send(...events(sparse, surface, solid, texture, done))
  expect(view.modes.at(-1)).toBe(2)
  expect(page()).toContain('Filled in without photos: 30 % of the surface')
  expect(page()).toContain('40 % of the volume was cut away')
  expect(page()).toContain('filled in, not in any photo')
  // Without a size there are no millimetres to write.
  expect(button('Download body STL')!.props.disabled).toBe(true)
  expect(button('Add body to document')!.props.disabled).toBe(true)
  expect(button('Download textured GLB')!.props.disabled).toBeFalsy()
})

it('leaves closing and texture out unless asked', async () => {
  const request = (await start(false)).request as PhotoWorkerRequest
  expect(request.solid).toBeUndefined()
  expect(request.texture).toBeUndefined()
})

it('takes the size from marked points, with a decimal comma, and names the odd distance', async () => {
  const main = await start()
  await main.send(...events(sparse, surface, solid, texture, done))
  await markPair('20,5')
  const scale = latest()
  expect(scale).not.toBe(main)
  const { measure, distances } = scale.request as { measure: string; distances: { from: number[]; distance: number }[] }
  expect(measure).toBe('scale')
  expect(distances).toHaveLength(1)
  expect(distances[0]!.distance).toBe(20.5)
  expect(distances[0]!.from[0]).toBeCloseTo(0.1, 5)
  await scale.send(...scaleOf(10))
  expect(scale.ended).toBe(true)
  expect(page()).toContain('Nothing checks it')
  expect(page()).toContain('Volume: 1 cm³')
  expect(page()).toContain('10 × 10 × 10 mm')
  await markPair('abc')
  expect(page()).toContain('Enter a number above zero')
  await markPair('90')
  await latest().send(...scaleOf(10, { standardError: 2, residuals: [1, -60], suspect: 1 }))
  // The unreadable second distance does not shift the numbering.
  expect(page()).toContain('spread ±20 %')
  expect(page()).toContain('Distance 3 disagrees with the others')
})

it('marks nothing beside the model and takes Enter for the middle of the view', async () => {
  await (await start()).send(...events(sparse, surface, solid, done))
  await click('Mark two points')
  await clickModel(400, 0)
  expect(page()).toContain('There is no model here')
  view.at = [-40, 0]
  await call(canvas(), 'onKeydown', { key: 'Enter', preventDefault() {}, stopPropagation() {} })
  expect(page()).toContain('Now the second point')
})

it('saves files in millimetres and adds the body to the document', async () => {
  await (await start()).send(...events(sparse, surface, solid, done))
  await markPair('8')
  await latest().send(...scaleOf(10))
  await click('Download body STL')
  await click('Download colored PLY')
  expect(files.map(file => file.name)).toEqual(['photo-body.stl', 'photo-surface.ply'])
  expect(files[0]!.bytes.size).toBe(84 + 12 * 50)
  await click('Add body to document')
  expect(appended).toHaveLength(1)
  expect(appended[0]).toContain('[10,10,10]')
  props.canAppend = false
  await settle()
  expect(button('Add body to document')!.props.disabled).toBe(true)
})

it('compares with a reference in millimetres, can be stopped, and drops old numbers', async () => {
  await (await start()).send(...events(sparse, surface, solid, done))
  expect(button('Compare')!.props.disabled).toBe(true)
  await choose('.stl', referenceFile())
  expect(page()).toContain('part.stl: 10 × 10 × 2 mm')
  expect(page()).toContain('the scale will come from the reference')
  await markPair('8')
  await latest().send(...scaleOf(10))
  await click('Compare')
  const stopped = latest()
  expect(page()).toContain('Comparing with the reference…')
  await click('Stop comparison')
  expect(stopped.ended).toBe(true)
  await stopped.send(...comparison('reliable'))
  expect(page()).not.toContain('The fit is reliable')

  await model('Tolerance, mm', '0,25')
  await click('Compare')
  const { surface: body, options } = latest().request as {
    surface: { positions: Float64Array }
    options: { fit: string; tolerance: number }
  }
  expect(options).toEqual({ fit: 'rigid', tolerance: 0.25 })
  expect(Math.max(...body.positions)).toBe(10)
  await latest().send(...comparison('ambiguous'))
  expect(page()).toContain('Several positions fit')
  for (const number of ['0.12', '0.34', '1.5', '90 %', '≤ 0.25']) expect(page()).toContain(number)

  await click('Download JSON report')
  const saved = JSON.parse(await files.at(-1)!.bytes.text())
  expect(saved.comparison).toMatchObject({ reference: { name: 'part.stl' }, compared: 'solid', toleranceMm: 0.25 })
  expect(saved.size).toMatchObject({ method: 'distances', millimetresPerUnit: 10 })

  await model('Tolerance, mm', '2')
  expect(page()).not.toContain('Several positions fit')
  await click('Compare')
  latest().onerror!()
  await settle()
  expect(page()).toContain('The comparison failed')
  expect(button('Download body STL')!.props.disabled).toBe(false)
})

it('keeps the dense surface when closing is refused, when the worker crashes, and after a stop', async () => {
  const refused = await start()
  const warning = { type: 'warning', stage: 'solid', message: 'No plane' }
  await refused.send(...events(sparse, surface, warning, texture, done))
  expect(page()).toContain('The body could not be closed. The surface is kept. (No plane)')
  expect(button('Download colored PLY')).toBeTruthy()
  expect(button('Download body STL')).toBeUndefined()

  await click('Reconstruct 3D')
  await latest().send(...events(sparse, surface))
  latest().onerror!()
  await settle()
  expect(page()).toContain('Compute worker failed')
  await click('Download colored PLY')
  expect(files.at(-1)!.name).toBe('photo-surface.ply')

  await click('Reconstruct 3D')
  const stopped = latest()
  await stopped.send(...events(sparse, surface, { type: 'stage', stage: 'solid' }))
  await click('Stop')
  expect(stopped.ended).toBe(true)
  await stopped.send(...events(solid))
  expect(page()).toContain('Existing results remain available')
  expect(button('Download colored PLY')).toBeTruthy()
  expect(button('Download body STL')).toBeUndefined()
})

it('speaks Russian', async () => {
  props.locale = 'ru'
  await settle()
  for (const name of ['Замкнутое тело', 'Предмет стоит на столе', 'Текстура из фотографий']) {
    expect(page()).toContain(name)
  }
})
