import { expect, it } from 'vitest'
import { faceOutline, projectFaceOutline } from '../src/features/directModeler/faceOutline'

const luminance = (rgb: readonly number[]) => {
  const [r, g, b] = rgb.map(v => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4))
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!
}
const relativeContrast = (a: readonly number[], b: readonly number[]) => {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y)
  return (high! + 0.05) / (low! + 0.05)
}

// A 2x1 rectangle of two triangles that do not share vertex numbers, and one triangle elsewhere.
const mesh = {
  positions: [0, 0, 0, 2, 0, 0, 2, 1, 0, 0, 0, 0, 2, 1, 0, 0, 1, 0, 5, 5, 5, 6, 5, 5, 5, 6, 5],
  indices: [0, 1, 2, 3, 4, 5, 6, 7, 8],
}
const top = (p: readonly number[]) => [p[0]!, -p[1]!]

it('keeps only the sides around a face, not its triangulation', () => {
  const { segments } = faceOutline(mesh, [0, 1])
  expect(segments).toHaveLength(4)
  expect(segments).not.toContainEqual([
    [2, 1, 0],
    [0, 0, 0],
  ])
})

it('tells a face turned to the viewer from one turned away', () => {
  const outline = faceOutline(mesh, [0, 1])
  expect(projectFaceOutline(outline, top)).toMatchObject({ away: false })
  expect(projectFaceOutline(outline, p => [-p[0]!, -p[1]!])).toMatchObject({ away: true })
  expect(projectFaceOutline(outline, top).path).toContain('M 0,0 L 2,0')
})

it('draws two line colours of which one always stands out from the body', () => {
  // Any luminance is at least 3:1 away from one of the two.
  for (let grey = 0; grey <= 255; grey++) {
    const body: [number, number, number] = [grey, grey, grey]
    expect(
      Math.max(relativeContrast(body, [0x14, 0x12, 0x0f]), relativeContrast(body, [0xff, 0xc9, 0x77])),
    ).toBeGreaterThanOrEqual(3)
  }
})
