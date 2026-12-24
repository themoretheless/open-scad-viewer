import type { XmlElement } from '../openScadImport'
import { THREE_MF_CORE_NAMESPACE } from '../openScadImport'
import { attributeNs, childElementsNs } from './parseXml'

const MATERIAL_NAMESPACE = 'http://schemas.microsoft.com/3dmanufacturing/material/2015/02'

/** Colours as `0x01RRGGBB`, the form of the mesh kernel; 0 when there is none. Alpha is dropped. */
export function packHexColor(value: string | undefined): number {
  const digits = /^#([0-9a-f]{6})(?:[0-9a-f]{2})?$/iu.exec(value?.trim() ?? '')?.[1]
  return digits ? 0x1000000 | Number.parseInt(digits, 16) : 0
}

/** Core base materials and colour groups of the materials extension, by resource id. */
export function threeMfPalettes(resources: XmlElement): ReadonlyMap<string, readonly number[]> {
  const palettes = new Map<string, readonly number[]>()
  for (const [group, item, key, namespace] of [
    ['basematerials', 'base', 'displaycolor', THREE_MF_CORE_NAMESPACE],
    ['colorgroup', 'color', 'color', MATERIAL_NAMESPACE],
  ] as const) {
    for (const element of childElementsNs(resources, group, namespace)) {
      const id = attributeNs(element, 'id', null)?.trim()
      if (!id) continue
      palettes.set(
        String(Number(id)),
        childElementsNs(element, item, namespace).map(entry => packHexColor(attributeNs(entry, key, null))),
      )
    }
  }
  return palettes
}

/**
 * Colour of one triangle: its own property, or else that of the object. A triangle whose corners differ takes the
 * first corner. Colour never decides if a file can be read, so a bad reference means no colour.
 */
export function threeMfTriangleColor(
  palettes: ReadonlyMap<string, readonly number[]>,
  object: XmlElement,
  triangle: XmlElement,
): number {
  if (palettes.size === 0) return 0
  const own = attributeNs(triangle, 'p1', null)
  const index = own ?? attributeNs(object, 'pindex', null)
  const group = (own === undefined ? undefined : attributeNs(triangle, 'pid', null)) ?? attributeNs(object, 'pid', null)
  if (index === undefined || group === undefined) return 0
  return palettes.get(String(Number(group)))?.[Number(index)] ?? 0
}
