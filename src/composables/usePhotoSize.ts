import { computed, ref, shallowRef, watch } from 'svet'
import type { PhotoScaleEstimate } from '../app/photogrammetry/measure'
import type { PhotoPlacement } from '../app/photogrammetry/placement'
import {
  ambiguousMillimetres,
  parseMillimetres,
  scaleFromLength,
  type PhotoPoint,
  type PhotoSizeMethod,
  type PhotoSizeRecord,
} from '../app/photogrammetry/size'
import { measurePhoto } from './photoWorker'

/** A length as typed, and what it meant in the language it was typed in. */
export interface PhotoLength {
  text: string
  value: number | null
  /** English "1,234", which is either a thousand or one and a bit. */
  unclear: boolean
}

/** Two marked points of the model and the distance measured on the real object. */
export interface PhotoPair extends PhotoLength {
  id: number
  from: PhotoPoint
  to: PhotoPoint
}

const EMPTY: PhotoLength = { text: '', value: null, unclear: false }
/** Distances that differ by more than this share measure different things. */
const DOUBTFUL_SPREAD = 0.05

/** Real size of the shown model: from measured distances, or from one known side of it. */
export function usePhotoSize(placement: () => PhotoPlacement | null, english: () => boolean) {
  const method = ref<PhotoSizeMethod>('distances')
  const known = shallowRef<PhotoLength>(EMPTY)
  const pairs = shallowRef<readonly PhotoPair[]>([])
  const start = shallowRef<PhotoPoint | null>(null)
  const picking = ref(false)
  const estimate = shallowRef<PhotoScaleEstimate | null>(null)
  const working = ref(false)
  /** Empty when the worker died without a reason. */
  const error = ref<string | null>(null)
  let task: { stop(): void } | null = null
  let nextId = 1

  const read = (text: string): PhotoLength => ({
    text,
    value: parseMillimetres(text, english()),
    unclear: english() && ambiguousMillimetres(text),
  })
  const measured = computed(() => pairs.value.filter(pair => pair.value !== null))
  const suspect = computed(() => {
    const index = estimate.value?.suspect
    return typeof index === 'number' ? (measured.value[index]?.id ?? null) : null
  })
  const spread = computed(() => {
    const value = estimate.value
    return method.value === 'distances' && value && value.standardError !== null
      ? value.standardError / value.scale
      : null
  })
  const conflict = computed(() => spread.value !== null && spread.value > DOUBTFUL_SPREAD)
  const onTable = computed(() => placement()?.onTable ?? false)
  const axis = computed(() => (method.value === 'height' ? 2 : 0))
  const millimetresPerUnit = computed(() => {
    if (method.value === 'distances') return estimate.value?.scale ?? null
    const place = placement()
    return place && scaleFromLength(place.size[axis.value]!, known.value.value)
  })
  /** The side that the known length belongs to, to be drawn on the model. */
  const span = computed<{ label: string; points: PhotoPoint[] } | null>(() => {
    const place = placement()
    if (method.value === 'distances' || !place) return null
    const end = [0, 1, 2].map(k => (k === axis.value ? place.size[k]! : 0)) as unknown as PhotoPoint
    return {
      label: known.value.value === null ? '?' : known.value.text.trim(),
      points: [place.back([0, 0, 0]), place.back(end)],
    }
  })

  function pick(point: PhotoPoint) {
    const from = start.value
    if (!from) {
      start.value = point
      return
    }
    if (from.every((value, k) => value === point[k])) return
    pairs.value = [...pairs.value, { ...EMPTY, id: nextId++, from, to: point }]
    start.value = null
    picking.value = false
  }
  function togglePicking() {
    picking.value = !picking.value
    start.value = null
  }
  function setDistance(id: number, text: string) {
    pairs.value = pairs.value.map(pair => (pair.id === id ? { ...pair, ...read(text) } : pair))
  }
  function setKnown(text: string) {
    known.value = read(text)
  }
  function removePair(id: number) {
    pairs.value = pairs.value.filter(pair => pair.id !== id)
  }
  function stop() {
    task?.stop()
    task = null
    working.value = false
  }
  function reset() {
    stop()
    pairs.value = []
    start.value = null
    picking.value = false
    known.value = EMPTY
    estimate.value = null
    error.value = null
  }

  // A length typed for one side says nothing about another one.
  watch(method, () => {
    known.value = EMPTY
    start.value = null
    picking.value = false
  })
  watch(onTable, table => {
    if (!table && method.value === 'height') method.value = 'distances'
  })
  watch(pairs, () => {
    stop()
    estimate.value = null
    error.value = null
    if (!measured.value.length) return
    working.value = true
    const distances = measured.value.map(({ from, to, value }) => ({ from, to, distance: value! }))
    task = measurePhoto(
      { measure: 'scale', distances },
      result => {
        working.value = false
        estimate.value = result
      },
      message => {
        working.value = false
        error.value = message ?? ''
      },
    )
  })

  const record = computed<PhotoSizeRecord | null>(() => {
    if (millimetresPerUnit.value === null) return null
    const base = { method: method.value, millimetresPerUnit: millimetresPerUnit.value }
    if (method.value === 'width') return { ...base, widthMm: known.value.value! }
    if (method.value === 'height') return { ...base, heightMm: known.value.value! }
    const distances = measured.value.map(({ from, to, value }) => ({ from, to, millimetres: value! }))
    return { ...base, distances, estimate: estimate.value! }
  })

  return {
    method,
    known,
    pairs,
    start,
    picking,
    estimate,
    suspect,
    spread,
    conflict,
    onTable,
    working,
    error,
    millimetresPerUnit,
    span,
    record,
    pick,
    togglePicking,
    setDistance,
    setKnown,
    removePair,
    reset,
    stop,
  }
}
export type PhotoSizeState = ReturnType<typeof usePhotoSize>
