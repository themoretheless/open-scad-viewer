import { beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { createDrawingSheets } from '../src/app/drawingSheets'
import { createBrepCylinder, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { GeometryKernelError, warmGeometryKernel } from '../src/kernel/geometry/kernel'

const asked = vi.hoisted(() => ({ views: [] as string[], refusal: undefined as Error | undefined }))
vi.mock('../src/kernel/geometry/kernel', async importOriginal => {
  const actual = await importOriginal<typeof import('../src/kernel/geometry/kernel')>()
  return {
    ...actual,
    callGeometryRust: (op: string, args: { view: string; occlusion: string }) => {
      if (op === 'cad_drawing_project') {
        asked.views.push(`${args.view} ${args.occlusion}`)
        if (args.view === 'front' && args.occlusion === 'brep' && asked.refusal) throw asked.refusal
      }
      return actual.callGeometryRust(op, args)
    },
  }
})

const draw = (occlusion: 'brep' | 'mesh') => {
  const brep = createBrepCylinder(5, 30)
  const { positions, indices } = tessellateNurbsBrep(brep, 8)
  const [sheet] = createDrawingSheets([{ id: 'body', name: 'Pin', brep, mesh: { positions, indices } }] as never, {
    template: 'A4',
    scale: 1,
    fit: true,
    title: 'Pin',
    author: '',
    frame: 'detail',
    perBody: false,
    locale: 'en',
    occlusion,
  })
  return sheet!.svg
}
beforeAll(async () => {
  await warmGeometryKernel()
})
beforeEach(() => {
  asked.views = []
  asked.refusal = undefined
})

it('hides lines by the mesh, and says so, where the surfaces take too long to ask', () => {
  expect(draw('brep')).toContain('B-rep surfaces · band 0.00001 mm')
  expect(asked.views).toEqual(['top brep', 'front brep', 'right brep'])
  asked.views = []
  asked.refusal = new GeometryKernelError('GEOMETRY_RESOURCE_LIMIT', 'Too many steps')
  expect(draw('brep')).toMatch(/B-rep surfaces and meshes · band 0\.\d+ mm/)
  expect(asked.views).toEqual(['top brep', 'front brep', 'front mesh', 'right mesh'])
  expect(draw('mesh')).toMatch(/Mesh occlusion · band 0\.\d+ mm/)
})

it('does not hide any other refusal', () => {
  asked.refusal = new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Broken body')
  expect(() => draw('brep')).toThrow('Broken body')
  expect(asked.views).toEqual(['top brep', 'front brep'])
})
