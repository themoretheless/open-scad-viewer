import type { SceneSection } from '../kernel/sceneSection'

/** Letters of the drawing axes, in the order of `SECTION_AXES`. */
export const SECTION_LETTERS = { x: ['Y', 'Z'], y: ['Z', 'X'], z: ['X', 'Y'] } as const

const coordinate = (value: number) => String(Number(value.toFixed(6)))

export interface SectionSummary {
  areaMm2: number
  perimeterMm: number
  outlines: number
  holes: number
  size: [number, number]
  /** Bodies without a closed surface, which have no inside to outline. */
  open: number
  path: string
  viewBox: string
}

/** Totals of the section and its drawing; the second axis points up, as on paper. */
export function summarizeSection({ bodies }: SceneSection): SectionSummary {
  const closed = bodies.filter(body => body !== null)
  const outlines = closed.flatMap(body => body.outlines)
  const box = [Infinity, Infinity, -Infinity, -Infinity]
  for (const { points } of outlines)
    for (const [x, y] of points) {
      box[0] = Math.min(box[0]!, x)
      box[1] = Math.min(box[1]!, y)
      box[2] = Math.max(box[2]!, x)
      box[3] = Math.max(box[3]!, y)
    }
  const [left, bottom, right, top] = outlines.length ? (box as [number, number, number, number]) : [0, 0, 0, 0]
  const size: [number, number] = [right - left, top - bottom]
  const margin = Math.max(...size, 1e-6) * 0.03
  return {
    areaMm2: closed.reduce((sum, body) => sum + body.areaMm2, 0),
    perimeterMm: closed.reduce((sum, body) => sum + body.perimeterMm, 0),
    outlines: outlines.length,
    holes: outlines.filter(outline => outline.hole).length,
    size,
    open: bodies.length - closed.length,
    path: outlines
      .map(({ points }) => `M${points.map(([x, y]) => `${coordinate(x)} ${coordinate(-y)}`).join('L')}Z`)
      .join(''),
    viewBox: [left - margin, -top - margin, size[0] + 2 * margin, size[1] + 2 * margin].map(coordinate).join(' '),
  }
}

/** The section at full scale, one path per body, so that an even-odd fill never cancels touching bodies. */
export function sectionSvg(section: SceneSection): string {
  const { viewBox } = summarizeSection(section)
  const [, , width, height] = viewBox.split(' ')
  const paths = section.bodies
    .filter(body => body !== null && body.outlines.length > 0)
    .map(body => `<path d="${summarizeSection({ bodies: [body] }).path}"/>`)
  return [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}mm" height="${height}mm" viewBox="${viewBox}">`,
    `<g fill="none" fill-rule="evenodd" stroke="#000" stroke-width="0.1">${paths.join('')}</g>`,
    '</svg>',
  ].join('\n')
}
