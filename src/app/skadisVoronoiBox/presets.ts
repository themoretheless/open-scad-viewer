import { getSolidKernelSync } from '../../forma/solidActions.mjs'
import type { SkadisVoronoiBoxParams } from './schema'

export interface SkadisVoronoiPreset {
  id: string
  name: { ru: string; en: string }
  description: { ru: string; en: string }
  params: SkadisVoronoiBoxParams
}

let cachedPresets: readonly SkadisVoronoiPreset[] | undefined

export function getSkadisVoronoiPresets(): readonly SkadisVoronoiPreset[] {
  cachedPresets ??= JSON.parse(getSolidKernelSync().skadisVoronoiPresetsJson()) as SkadisVoronoiPreset[]
  return cachedPresets
}

export const SKADIS_VORONOI_PRESETS: readonly SkadisVoronoiPreset[] = new Proxy([] as readonly SkadisVoronoiPreset[], {
  get(_target, prop) {
    const list = getSkadisVoronoiPresets()
    const val = Reflect.get(list, prop, list)
    return typeof val === 'function' ? val.bind(list) : val
  },
  ownKeys() {
    return Reflect.ownKeys(getSkadisVoronoiPresets())
  },
  getOwnPropertyDescriptor(_target, prop) {
    return Reflect.getOwnPropertyDescriptor(getSkadisVoronoiPresets(), prop)
  },
})
