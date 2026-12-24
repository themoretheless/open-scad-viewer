import { escapeDrawingText as escape } from './drawingSheets/formatting'
import {
  createSpecificationSheets,
  type DrawingPartMetadata,
  type DrawingSpecificationRow,
} from './drawingSpecification'
import type { DirectBody } from './directModeling'
import { drawingThreads, type DrawingJournal, type DrawingThread } from '../kernel/drawingThreads'
import { callGeometryRust } from '../kernel/geometry/kernel'
export interface DrawingSheetOptions {
  template: 'A5' | 'A4' | 'A3' | 'A2' | 'Letter'
  scale: number
  /** Take the largest preferred scale that fits, instead of `scale`. */
  fit?: boolean
  /** Journals of the threaded bodies; without them a drawing has no thread marks. */
  journals?: DrawingJournal[]
  title: string
  author: string
  perBody: boolean
  portrait?: boolean
  hidden?: 'show' | 'hide' | 'dash'
  dimensions?: boolean
  occlusion?: 'mesh' | 'brep'
  frame?: 'simple' | 'detail' | 'assembly'
  drawingNumber?: string
  revision?: string
  material?: string
  linkedDimensions?: DrawingDimension[]
  vertexLabels?: boolean
  specification?: boolean
  parts?: DrawingPartMetadata[]
  locale?: 'ru' | 'en'
}
export interface DrawingDimension {
  bodyId: string
  vertices: [number, number]
  topologySignature: string
  vertexIds?: [string, string]
  view: 'top' | 'front' | 'right'
  axis: 'horizontal' | 'vertical'
}
export interface DrawingReference {
  bodyId: string
  topologySignature: string
  vertices: number[][]
  vertexIds: string[]
}
export interface DrawingSheet {
  svg: string
  width: number
  height: number
  title: string
  references?: DrawingReference[]
  kind?: 'drawing' | 'specification'
  specificationRows?: DrawingSpecificationRow[]
}

export {
  DRAWING_SHEET_FORMATS,
  formatDrawingDimensionWithTolerance,
  generateDrawingTitleBlockSvg,
  type DrawingSheetFormatSpec,
  type DrawingToleranceCalloutOptions,
  type DrawingTitleBlockSvgOptions,
} from './drawingSheets/formatting'

export function parseDrawingDimensions(text: string): DrawingDimension[] {
  if (text.length > 1048576) throw Error('Dimension definitions exceed 1 MiB.')
  const values: unknown = JSON.parse(text)
  if (!Array.isArray(values) || values.length > 64) throw Error('Expected up to 64 dimension definitions.')
  for (const value of values) {
    if (!value || typeof value !== 'object') throw Error('Invalid dimension definition.')
    const d = value as DrawingDimension
    if (
      d.vertexIds !== undefined &&
      (!Array.isArray(d.vertexIds) ||
        d.vertexIds.length !== 2 ||
        d.vertexIds.some(id => typeof id !== 'string' || !/^v:[0-9a-f]{32}$/.test(id)) ||
        d.vertexIds[0] === d.vertexIds[1])
    )
      throw Error('Invalid dimension vertex identities.')
    if (
      typeof d.bodyId !== 'string' ||
      !d.bodyId ||
      d.bodyId.length > 120 ||
      typeof d.topologySignature !== 'string' ||
      d.topologySignature.length > 1000000 ||
      !Array.isArray(d.vertices) ||
      d.vertices.length !== 2 ||
      d.vertices.some(v => !Number.isInteger(v) || v < 0 || v >= 16384) ||
      d.vertices[0] === d.vertices[1] ||
      !['top', 'front', 'right'].includes(d.view) ||
      !['horizontal', 'vertical'].includes(d.axis)
    )
      throw Error('Invalid dimension reference.')
  }
  return values as DrawingDimension[]
}
const wrapped = (text: string, characters: number) => {
  const points = Array.from(text),
    lines: string[] = []
  for (let i = 0; i < points.length; i += characters) lines.push(points.slice(i, i + characters).join(''))
  return lines
}
const fieldText = (x: number, y: number, text: string, characters: number, size = 2.6) =>
  wrapped(text, characters)
    .map((line, i) => `<text x="${x}" y="${y + i * 3}" font-size="${size}">${escape(line)}</text>`)
    .join('')
type ViewName = 'top' | 'front' | 'right'
const VIEW_NAMES = {
  en: { top: 'TOP XY', front: 'FRONT XZ', right: 'RIGHT YZ' },
  ru: { top: 'СВЕРХУ XY', front: 'СПЕРЕДИ XZ', right: 'СПРАВА YZ' },
} as const
/** Preferred scales of ISO 5455. */
const SCALES = [50, 20, 10, 5, 2, 1, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01, 0.005, 0.002, 0.001]
const scaleText = (scale: number) => {
  const reduced = Math.round(1 / scale)
  return scale < 1 && Math.abs(reduced * scale - 1) < 1e-9 ? `1:${reduced}` : `${scale}:1`
}
/** Sheet coordinates of a point, the same as in the kernel projection. */
const flat = ([x, y, z]: readonly number[], view: ViewName): [number, number] =>
  view === 'top' ? [x!, -y!] : view === 'front' ? [x!, -z!] : [y!, -z!]

interface ThreadCallout {
  view: ViewName
  text: string
  /** Center of the first hole of the group. */
  at: [number, number]
  radius: number
}
/** One callout for equal threads of one side, in the view that looks along them. */
function threadCallouts(threads: readonly DrawingThread[], locale: 'ru' | 'en'): ThreadCallout[] {
  const groups = new Map<string, { count: number; first: DrawingThread; view: ViewName }>()
  for (const thread of threads) {
    const [x, y, z] = thread.direction.map(Math.abs) as [number, number, number]
    const view = z >= x && z >= y ? 'top' : y >= x ? 'front' : 'right'
    const side = thread.direction.map(v => v.toFixed(6)).join()
    const key = [thread.designation, thread.external, thread.through || thread.lengthMm.toFixed(6), side].join('/')
    const group = groups.get(key)
    if (group) group.count++
    else groups.set(key, { count: 1, first: thread, view })
  }
  return [...groups.values()].map(({ count, first, view }) => {
    const length = Number(first.lengthMm.toFixed(3))
    const [ru, en] = first.external ? ['длина', 'length'] : ['глубина', 'depth']
    const depth = first.through ? '' : ` ${locale === 'ru' ? ru : en} ${length}`
    return {
      view,
      text: `${count > 1 ? `${count}× ` : ''}${first.designation}${depth}`,
      at: flat(first.originMm, view),
      radius: first.diameterMm / 2,
    }
  })
}
function fittingScale(groups: readonly DirectBody[][], width: number, height: number): number {
  let spanX = 0,
    spanY = 0
  for (const group of groups) {
    const low = [Infinity, Infinity, Infinity],
      high = [-Infinity, -Infinity, -Infinity]
    for (const { mesh } of group)
      mesh.positions.forEach((value: number, i: number) => {
        low[i % 3] = Math.min(low[i % 3]!, value)
        high[i % 3] = Math.max(high[i % 3]!, value)
      })
    const [x, y, z] = high.map((value, i) => value - low[i]!) as [number, number, number]
    spanX = Math.max(spanX, x, y)
    spanY = Math.max(spanY, y, z)
  }
  const scale = SCALES.find(s => spanX * s <= width && spanY * s <= height)
  if (!scale) throw Error('Geometry does not fit this scale. Reduce the scale or select a larger sheet.')
  return scale
}
/** Native orthographic projection; host work is sheet layout and annotations only. */
export function createDrawingSheets(bodies: DirectBody[], given: DrawingSheetOptions): DrawingSheet[] {
  let options = given
  if (bodies.reduce((n, b) => n + b.mesh.indices.length / 3, 0) > 100000)
    throw Error('Drawing exceeds 100000 mesh faces.')
  if (!bodies.length || bodies.length > 200) throw Error('Select 1–200 bodies.')
  if (
    !['A5', 'A4', 'A3', 'A2', 'Letter'].includes(options.template) ||
    !Number.isFinite(options.scale) ||
    options.scale <= 0 ||
    options.scale > 100
  )
    throw Error('Invalid sheet template or scale.')
  if (
    (options.linkedDimensions ?? []).some(
      d => !bodies.some(b => b.id === d.bodyId) || !['top', 'front', 'right'].includes(d.view),
    )
  )
    throw Error('A linked dimension references a missing body or view. Reattach it.')
  if ((options.linkedDimensions?.length ?? 0) > 64) throw Error('At most 64 linked dimensions.')
  if (options.frame && !['simple', 'detail', 'assembly'].includes(options.frame)) throw Error('Invalid drawing frame.')
  if ((options.revision?.length ?? 0) > 20) throw Error('Revision is limited to 20 characters.')
  if ([options.drawingNumber ?? '', options.material ?? ''].some(s => s.length > 80))
    throw Error('Drawing frame labels are too long.')
  if (options.title.length > 120 || options.author.length > 80) throw Error('Drawing labels are too long.')
  const formats = { A5: [210, 148], A4: [297, 210], A3: [420, 297], A2: [594, 420], Letter: [279.4, 215.9] } as const
  const format = formats[options.template]
  const [width, height] = options.portrait ? [format[1], format[0]] : format
  if (options.frame && options.frame !== 'simple' && width < 196)
    throw Error('Engineering title blocks need a sheet at least 196 mm wide. Select landscape A5 or A4.')
  if (options.hidden && !['show', 'hide', 'dash'].includes(options.hidden)) throw Error('Invalid hidden line mode.')
  const threads = drawingThreads(options.journals ?? [])
  const locale = options.locale ?? 'en'
  const say = (ru: string, en: string) => (locale === 'ru' ? ru : en)
  const groups = options.perBody ? bodies.map(b => [b]) : [bodies]
  if (groups.length > 40) throw Error('Drawing export is limited to 40 sheets.')
  const specifications = createSpecificationSheets(bodies, options, width, height)
  const totalSheets = groups.length + specifications.length
  if (totalSheets > 40) throw Error('Drawing export is limited to 40 total sheets, including specifications.')
  const cellWidth = (width - 24) / 3,
    cellHeight =
      height - (options.frame && options.frame !== 'simple' ? 80 : options.linkedDimensions?.length ? 72 : 60)
  // Callouts stand above their view, one line each.
  const lines = Math.max(
    0,
    ...groups.map(group => {
      const callouts = threadCallouts(
        threads.filter(thread => group.some(body => body.id === thread.bodyId)),
        locale,
      )
      return Math.max(...(['top', 'front', 'right'] as const).map(v => callouts.filter(c => c.view === v).length))
    }),
  )
  if (lines > 12) throw Error('At most 12 different threads per view. Draw the bodies on separate sheets.')
  const margin = 20 + 8 * Math.max(0, lines - 1)
  if (options.fit) options = { ...options, scale: fittingScale(groups, cellWidth - 8, cellHeight - margin) }
  const drawingSheets = groups.map((group, index) => {
    const title = options.perBody ? group[0]!.name : options.title
    const views = (['top', 'front', 'right'] as const).map(view => ({ view, name: VIEW_NAMES[locale][view] }))
    const own = threads.filter(thread => group.some(body => body.id === thread.bodyId))
    const callouts = threadCallouts(own, locale)
    let approximate = false
    let references: DrawingReference[] = []
    const drawings = views
      .map((view, column) => {
        const projected = callGeometryRust<{
          paths: { d: string; hidden: boolean; thread?: boolean }[]
          bounds: [number, number, number, number]
          approximate: boolean
          occlusionToleranceMm: number
          references: DrawingReference[]
          dimensions: { a: [number, number]; b: [number, number]; valueMm: number; axis: 'horizontal' | 'vertical' }[]
        }>('cad_drawing_project', {
          bodies: group,
          view: view.view,
          ...(own.length && { threads: own }),
          hidden: options.hidden ?? 'dash',
          occlusion: options.occlusion ?? 'mesh',
          dimensions: (options.linkedDimensions ?? []).filter(
            d => d.view === view.view && group.some(b => b.id === d.bodyId),
          ),
        })
        approximate ||= projected.approximate
        if (view.view === 'top') references = projected.references
        const [minX, minY, maxX, maxY] = projected.bounds
        const spanX = maxX - minX,
          spanY = maxY - minY
        if (projected.dimensions.length > 4)
          throw Error('At most four linked dimensions per view. Use a separate sheet for more.')
        if (
          spanX * options.scale > cellWidth - (projected.dimensions.length ? 36 : 8) ||
          spanY * options.scale > cellHeight - (projected.dimensions.length ? 20 + margin : margin)
        )
          throw Error('Geometry does not fit this scale. Reduce the scale or select a larger sheet.')
        const x = 12 + column * cellWidth + (cellWidth - spanX * options.scale) / 2,
          y = 24 + (cellHeight - spanY * options.scale) / 2
        const dimensions = options.dimensions
          ? `<path d="M${x},${y + spanY * options.scale + 3}h${spanX * options.scale}" fill="none" stroke="black" stroke-width=".12"/><text x="${x}" y="${y + spanY * options.scale + 7}">${spanX.toFixed(2)} × ${spanY.toFixed(2)} ${say('мм', 'mm')}</text>`
          : ''
        const linked = projected.dimensions
          .map((d, i) => {
            const ax = x + (d.a[0] - minX) * options.scale,
              ay = y + (d.a[1] - minY) * options.scale
            const bx = x + (d.b[0] - minX) * options.scale,
              by = y + (d.b[1] - minY) * options.scale
            const offset = 8 + i * 6
            if (d.axis === 'horizontal') {
              const dy = y + spanY * options.scale + offset
              return `<g data-dimension="linked" fill="none" stroke="black" stroke-width=".12"><path d="M${ax} ${ay}V${dy + 1} M${bx} ${by}V${dy + 1} M${ax} ${dy}H${bx}"/><path d="M${ax - 1} ${dy - 1}l2 2 M${bx - 1} ${dy - 1}l2 2"/></g><text x="${(ax + bx) / 2}" y="${dy - 1}" text-anchor="middle">${d.valueMm.toFixed(2)} ${say('мм', 'mm')}</text>`
            }
            const dx = x + spanX * options.scale + offset
            return `<g data-dimension="linked" fill="none" stroke="black" stroke-width=".12"><path d="M${ax} ${ay}H${dx + 1} M${bx} ${by}H${dx + 1} M${dx} ${ay}V${by}"/><path d="M${dx - 1} ${ay - 1}l2 2 M${dx - 1} ${by - 1}l2 2"/></g><text x="${dx + 1}" y="${(ay + by) / 2}">${d.valueMm.toFixed(2)} ${say('мм', 'mm')}</text>`
          })
          .join('')
        const markers = options.vertexLabels
          ? projected.references
              .flatMap(r =>
                r.vertices.map(
                  (p, i) =>
                    `<text x="${x + (p[0]! - minX) * options.scale + 1}" y="${y + (p[1]! - minY) * options.scale - 1}" fill="#2870aa" font-size="2">${i + 1}</text>`,
                ),
              )
              .join('')
          : ''
        const marked = callouts
          .filter(callout => callout.view === view.view)
          .map((callout, i) => {
            const size = callout.text.length * 1.7
            const left = 12 + column * cellWidth
            const cx = x + (callout.at[0] - minX) * options.scale,
              cy = y + (callout.at[1] - minY) * options.scale
            const reach = callout.radius * options.scale * Math.SQRT1_2
            const tx = Math.max(left, Math.min(cx + reach + 4, left + cellWidth - size - 2)),
              ty = y - 4 - i * 4
            return `<g data-thread-callout="true"><path d="M${cx + reach} ${cy - reach}L${tx} ${ty}H${tx + size}" fill="none" stroke="black" stroke-width=".12"/><text x="${tx}" y="${ty - 0.8}">${escape(callout.text)}</text></g>`
          })
          .join('')
        return `<text x="${12 + column * cellWidth}" y="18">${view.name}</text><g transform="translate(${x},${y}) scale(${options.scale}) translate(${-minX},${-minY})" fill="none" stroke="black" stroke-width="${0.25 / options.scale}">${projected.paths.map(p => `<path d="${escape(p.d)}"${p.thread ? ` data-thread="true" stroke-width="${0.12 / options.scale}"` : ''}${p.hidden ? ` stroke-dasharray="${0.8 / options.scale} ${0.5 / options.scale}"` : ''}/>`).join('')}</g>${dimensions}${linked}${marked}${markers}`
      })
      .join('')
    const engineering = options.frame && options.frame !== 'simple'
    const headingLines = [
      ...wrapped(title, 65),
      ...wrapped(
        [options.drawingNumber, options.frame === 'assembly' ? say('Сборка', 'Assembly') : say('Деталь', 'Detail')]
          .filter(Boolean)
          .join(' · '),
        65,
      ),
    ]
    const block = engineering
      ? `<g font-size="2.6"><path d="M${width - 188} ${height - 40}H${width - 8}V${height - 8}H${width - 188}Z M${width - 188} ${height - 24}H${width - 8} M${width - 188} ${height - 16}H${width - 8} M${width - 55} ${height - 24}V${height - 8}" fill="none" stroke="black" stroke-width=".25"/>${headingLines.map((line, i) => `<text x="${width - 184}" y="${height - 36 + i * 3}" font-size="2.4">${escape(line)}</text>`).join('')}${fieldText(width - 184, height - 21, options.frame === 'assembly' ? say(`Деталей: ${group.length}`, `${group.length} parts`) : (options.material ?? ''), 43)}${fieldText(width - 51, height - 21, `${say('Изм.', 'Rev')} ${options.revision ?? ''}`, 13)}${fieldText(width - 184, height - 13, options.author, 45, 2.4)}<text x="${width - 51}" y="${height - 13}" font-size="2.4">${scaleText(options.scale)}</text><text x="${width - 51}" y="${height - 10}" data-sheet-number="true">${index + 1}/${totalSheets}</text></g>`
      : ''
    const surfaceNote = engineering
      ? `<text x="12" y="${height - 43}" font-size="2.4">${options.occlusion === 'brep' ? say('Видимость по поверхностям', 'B-rep surfaces') : say('Видимость по сетке', 'Mesh occlusion')} · ${say('допуск', 'band')} ${options.occlusion === 'brep' ? '0.00001' : '0.02'} ${say('мм', 'mm')}</text>`
      : ''
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}mm" height="${height}mm" viewBox="0 0 ${width} ${height}"><rect width="${width}" height="${height}" fill="white"/><g font-family="sans-serif" font-size="3" fill="black"><rect x="8" y="8" width="${width - 16}" height="${height - 16}" fill="none" stroke="black" stroke-width=".25"/>${drawings}${engineering ? '' : `<path d="M8 ${height - 32} H${width - 8}" stroke="black" stroke-width=".25"/><text x="12" y="${height - 25}">${escape(title)}</text><text x="12" y="${height - 18}">${escape(options.author)}</text><text x="12" y="${height - 11}">${say('Масштаб', 'Scale')} ${scaleText(options.scale)} · ${say('мм', 'mm')} · <tspan data-sheet-number="true">${index + 1}/${totalSheets}</tspan></text><text x="${width - 95}" y="${height - 11}">${approximate ? say('Приближённые кривые', 'Mesh/approximated curves') : say('Точные кривые', 'Retained B-rep curves')}${say('', ` · ${options.occlusion ?? 'mesh'} hidden ${options.hidden ?? 'dash'}`)}</text>`}${block}${surfaceNote}</g></svg>`
    return { svg, width, height, title, references, kind: 'drawing' as const }
  })
  if (!specifications.length) return drawingSheets
  return [
    ...drawingSheets,
    ...specifications.map((sheet, i) => ({
      ...sheet,
      svg: sheet.svg.replace(
        /(<(?:text|tspan)\b[^>]*data-sheet-number="true"[^>]*>)[^<]*(<\/(?:text|tspan)>)/g,
        (_, open, close) => `${open}${drawingSheets.length + i + 1}/${totalSheets}${close}`,
      ),
    })),
  ]
}
/** JPEG pages preserve Unicode labels and browser font rendering in the PDF. */
export function drawingPdf(
  pages: { jpeg: Uint8Array; width: number; height: number; pixelWidth: number; pixelHeight: number }[],
): Uint8Array {
  if (!pages.length || pages.length > 40) throw Error('Expected 1–40 PDF pages.')
  const enc = new TextEncoder(),
    chunks: Uint8Array[] = [],
    offsets = [0]
  let size = 0
  const append = (v: string | Uint8Array) => {
    const b = typeof v === 'string' ? enc.encode(v) : v
    chunks.push(b)
    size += b.length
  }
  const object = (id: number, body: string | Uint8Array) => {
    offsets[id] = size
    append(`${id} 0 obj\n`)
    append(body)
    append('\nendobj\n')
  }
  append('%PDF-1.4\n')
  object(1, '<< /Type /Catalog /Pages 2 0 R >>')
  object(2, `<< /Type /Pages /Count ${pages.length} /Kids [${pages.map((_, i) => `${3 + i * 3} 0 R`).join(' ')}] >>`)
  pages.forEach((page, i) => {
    const id = 3 + i * 3,
      w = (page.width * 72) / 25.4,
      h = (page.height * 72) / 25.4
    object(
      id,
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${w} ${h}] /Resources << /XObject << /Im ${id + 2} 0 R >> >> /Contents ${id + 1} 0 R >>`,
    )
    const content = `q ${w} 0 0 ${h} 0 0 cm /Im Do Q`
    object(id + 1, `<< /Length ${enc.encode(content).length} >>\nstream\n${content}\nendstream`)
    offsets[id + 2] = size
    append(
      `${id + 2} 0 obj\n<< /Type /XObject /Subtype /Image /Width ${page.pixelWidth} /Height ${page.pixelHeight} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${page.jpeg.length} >>\nstream\n`,
    )
    append(page.jpeg)
    append('\nendstream\nendobj\n')
  })
  const start = size,
    count = 3 + pages.length * 3
  append(
    `xref\n0 ${count}\n0000000000 65535 f \n${offsets
      .slice(1)
      .map(o => String(o).padStart(10, '0') + ' 00000 n \n')
      .join('')}trailer\n<< /Size ${count} /Root 1 0 R >>\nstartxref\n${start}\n%%EOF\n`,
  )
  const result = new Uint8Array(size)
  let cursor = 0
  for (const chunk of chunks) {
    result.set(chunk, cursor)
    cursor += chunk.length
  }
  return result
}
/** Native vector PDF; searchable Unicode text uses the embedded bundled font. */
export function vectorDrawingPdf(sheets: DrawingSheet[]): Uint8Array {
  if (!sheets.length || sheets.length > 40) throw Error('Expected 1–40 PDF sheets.')
  return new TextEncoder().encode(callGeometryRust<string>('drawing_pdf', { sheets: sheets.map(sheet => sheet.svg) }))
}
export async function renderDrawingPdf(sheets: DrawingSheet[]): Promise<Uint8Array> {
  return vectorDrawingPdf(sheets)
}

export type Iso286HoleZone = 'H7' | 'H8' | 'H9'
export type Iso286ShaftZone = 'g6' | 'f7' | 'h6' | 'k6' | 'n6' | 'p6' | 's6'

export interface Iso286FitAnalysis {
  nominalDiaMm: number
  geometricMeanDiaMm: number
  fundamentalToleranceUnitUm: number
  holeZone: Iso286HoleZone
  shaftZone: Iso286ShaftZone
  holeToleranceMm: number
  shaftToleranceMm: number
  holeUpperDeviationMm: number
  holeLowerDeviationMm: number
  shaftUpperDeviationMm: number
  shaftLowerDeviationMm: number
  maxClearanceMm: number
  minClearanceMm: number
  fitType: 'clearance' | 'transition' | 'interference'
}

const ISO286_DIAMETER_STEPS_MM: ReadonlyArray<readonly [number, number]> = [
  [0, 3],
  [3, 6],
  [6, 10],
  [10, 18],
  [18, 30],
  [30, 50],
  [50, 80],
  [80, 120],
  [120, 180],
  [180, 250],
  [250, 315],
  [315, 400],
  [400, 500],
]

/**
 * Evaluates an ISO 286-1 hole-basis shaft/hole fit, computing the fundamental tolerance unit
 * $i = 0.45 \sqrt[3]{D} + 0.001 D$ ($\mu\text{m}$), standard IT6/IT7/IT8/IT9 grade tolerances,
 * hole deviations $(ES, EI)$ in mm, shaft deviations $(es, ei)$ in mm, maximum/minimum clearance,
 * and fit classification (`'clearance' | 'transition' | 'interference'`).
 */
export function evaluateIso286HoleBasisFit(
  nominalDiaMm: number,
  holeZone: Iso286HoleZone,
  shaftZone: Iso286ShaftZone,
): Iso286FitAnalysis {
  if (!Number.isFinite(nominalDiaMm) || nominalDiaMm <= 0 || nominalDiaMm > 500) {
    throw new RangeError('Nominal diameter must be in the ISO 286-1 standard range (0, 500] mm.')
  }

  let dMin = 1
  let dMax = 3
  for (let idx = 0; idx < ISO286_DIAMETER_STEPS_MM.length; idx++) {
    const step = ISO286_DIAMETER_STEPS_MM[idx]!
    if (nominalDiaMm > step[0] && nominalDiaMm <= step[1]) {
      dMin = step[0] === 0 ? 1 : step[0]
      dMax = step[1]
      break
    }
  }

  const D = Math.sqrt(dMin * dMax)
  const iUm = 0.45 * Math.cbrt(D) + 0.001 * D

  const it6Um = 10 * iUm
  const it7Um = 16 * iUm
  const it8Um = 25 * iUm
  const it9Um = 40 * iUm

  const holeTolUm = holeZone === 'H7' ? it7Um : holeZone === 'H8' ? it8Um : it9Um
  const holeLowerDeviationMm = 0
  const holeUpperDeviationMm = holeTolUm * 1e-3

  let shaftTolUm = it6Um
  let esUm = 0
  let eiUm = 0

  switch (shaftZone) {
    case 'g6': {
      shaftTolUm = it6Um
      esUm = -2.5 * Math.pow(D, 0.34)
      eiUm = esUm - shaftTolUm
      break
    }
    case 'f7': {
      shaftTolUm = it7Um
      esUm = -5.5 * Math.pow(D, 0.41)
      eiUm = esUm - shaftTolUm
      break
    }
    case 'h6': {
      shaftTolUm = it6Um
      esUm = 0
      eiUm = -shaftTolUm
      break
    }
    case 'k6': {
      shaftTolUm = it6Um
      eiUm = 0.6 * Math.cbrt(D)
      esUm = eiUm + shaftTolUm
      break
    }
    case 'n6': {
      shaftTolUm = it6Um
      eiUm = 5 * Math.pow(D, 0.34)
      esUm = eiUm + shaftTolUm
      break
    }
    case 'p6': {
      shaftTolUm = it6Um
      eiUm = it7Um + 2
      esUm = eiUm + shaftTolUm
      break
    }
    case 's6': {
      shaftTolUm = it6Um
      eiUm = it8Um + 0.4 * D
      esUm = eiUm + shaftTolUm
      break
    }
  }

  const shaftUpperDeviationMm = esUm * 1e-3
  const shaftLowerDeviationMm = eiUm * 1e-3
  const holeToleranceMm = holeTolUm * 1e-3
  const shaftToleranceMm = shaftTolUm * 1e-3

  const maxClearanceMm = holeUpperDeviationMm - shaftLowerDeviationMm
  const minClearanceMm = holeLowerDeviationMm - shaftUpperDeviationMm

  let fitType: 'clearance' | 'transition' | 'interference'
  if (minClearanceMm >= -1e-9) {
    fitType = 'clearance'
  } else if (maxClearanceMm <= 1e-9) {
    fitType = 'interference'
  } else {
    fitType = 'transition'
  }

  return {
    nominalDiaMm,
    geometricMeanDiaMm: D,
    fundamentalToleranceUnitUm: iUm,
    holeZone,
    shaftZone,
    holeToleranceMm,
    shaftToleranceMm,
    holeUpperDeviationMm,
    holeLowerDeviationMm,
    shaftUpperDeviationMm,
    shaftLowerDeviationMm,
    maxClearanceMm,
    minClearanceMm,
    fitType,
  }
}
