import type { MeshObject, MeshWorkspaceDocument } from './meshEditing'

/**
 * Colours of single triangles in the mesh editor: `faceColors[t]` is `#rrggbb`, or '' for the default.
 * Commands that keep the triangle order keep the list; the ones below know how to rearrange it.
 */
const HEX = /^#[0-9a-f]{6}$/u
const triangles = (object: MeshObject) => object.mesh.indices.length / 3
const colorsOf = (object: MeshObject) => object.faceColors ?? new Array<string>(triangles(object)).fill('')

export function validFaceColors(object: MeshObject): boolean {
  const colors = object.faceColors
  return (
    colors === undefined ||
    (Array.isArray(colors) &&
      colors.length === triangles(object) &&
      colors.every(color => color === '' || (typeof color === 'string' && HEX.test(color))))
  )
}

const withColors = (object: MeshObject, colors: string[]): MeshObject => {
  const { faceColors: _old, ...rest } = object
  return colors.some(Boolean) ? { ...rest, faceColors: colors } : rest
}

/** Paint the given triangles, or the whole object when none are given; '' takes the colour away. */
export function paintFaces(object: MeshObject, faces: readonly number[], color: string): MeshObject {
  const colors = [...colorsOf(object)]
  if (faces.length) for (const face of faces) colors[face] = color
  else colors.fill(color)
  return withColors(object, colors)
}

/** Colours of the triangles outside and inside `faces`, in their old order. */
export function splitFaceColors(object: MeshObject, faces: readonly number[]): [kept: string[], taken: string[]] {
  const inside = new Set(faces)
  const colors = colorsOf(object)
  return [colors.filter((_, face) => !inside.has(face)), colors.filter((_, face) => inside.has(face))]
}

export const joinFaceColors = (a: MeshObject, b: MeshObject) => [...colorsOf(a), ...colorsOf(b)]

/** Ids for the Boolean kernel, or undefined when neither object is painted. */
export function faceColorIds(a: MeshObject, b: MeshObject) {
  if (!a.faceColors && !b.faceColors) return undefined
  const palette = [...new Set(['', ...colorsOf(a), ...colorsOf(b)])]
  const index = new Map(palette.map((color, id) => [color, id]))
  const ids = (object: MeshObject) => Uint32Array.from(colorsOf(object), color => index.get(color)!)
  return { palette, faceIds: [ids(a), ids(b)] as [Uint32Array, Uint32Array] }
}

/** Triangles that repair added have no entry in the palette and get the default colour. */
export const colorsFromIds = (palette: readonly string[], ids: Uint32Array) => Array.from(ids, id => palette[id] ?? '')

/** Drop colour lists that no longer fit their mesh, so that a wrong face is never painted. Says if any was dropped. */
export function settleFaceColors(document: MeshWorkspaceDocument): boolean {
  let dropped = false
  document.objects = document.objects.map(object => {
    if (!object.faceColors) return object
    const fits = object.faceColors.length === triangles(object)
    dropped ||= !fits
    return withColors(object, fits ? object.faceColors : [])
  })
  return dropped
}
