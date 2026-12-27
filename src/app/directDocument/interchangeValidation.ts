import type { DirectInterchangeMetadata } from './model'

const LONGEST_TEXT = 4096
const MOST_ENTRIES = 1024

const isTextList = (values: unknown) =>
  Array.isArray(values) &&
  values.length <= MOST_ENTRIES &&
  values.every(value => typeof value === 'string' && value.length <= LONGEST_TEXT)

function isBoundedJson(value: unknown, depth = 0): boolean {
  if (depth > 24) return false
  if (value === null || typeof value === 'boolean') return true
  if (typeof value === 'number') return Number.isFinite(value)
  if (typeof value === 'string') return value.length <= LONGEST_TEXT
  if (Array.isArray(value)) return value.length <= 300_000 && value.every(item => isBoundedJson(item, depth + 1))
  if (value && typeof value === 'object') return Object.values(value).every(item => isBoundedJson(item, depth + 1))
  return false
}

type StepMetadata = NonNullable<DirectInterchangeMetadata['step']>

const isScene = (scene: StepMetadata['sceneTree']) =>
  scene === undefined ||
  (scene.kind === 'stepScene' &&
    Array.isArray(scene.products) &&
    scene.products.length <= MOST_ENTRIES &&
    !!scene.unsupported &&
    Array.isArray(scene.unsupported.presentation) &&
    Array.isArray(scene.unsupported.xde) &&
    isBoundedJson(scene))

const isDisplay = (display: StepMetadata['display']) =>
  display === undefined ||
  (!!display &&
    Array.isArray(display.products) &&
    Array.isArray(display.bodies) &&
    Array.isArray(display.faces) &&
    isBoundedJson(display))

const isCacheKey = (key: unknown) => typeof key === 'string' && /^[0-9a-f]{64}$/.test(key)

/** What a STEP file left with the document: bounded texts and trees, no geometry. */
export function validateInterchange(interchange: DirectInterchangeMetadata): void {
  const step = interchange.step
  if (!step) return
  const texts = [
    step.refusalBoundary,
    step.identityLoss,
    step.metadataLoss,
    step.definitionIdentities,
    step.occurrenceIdentities,
    step.productHierarchy,
    step.externalReferences,
  ]
  const shellKeys = step.lod0ShellCacheKeys
  if (
    typeof step.route !== 'string' ||
    typeof step.retained !== 'boolean' ||
    !texts.every(isTextList) ||
    !isScene(step.sceneTree) ||
    !isDisplay(step.display) ||
    (step.xde !== undefined &&
      !(Array.isArray(step.xde) && step.xde.length <= MOST_ENTRIES && isBoundedJson(step.xde))) ||
    (step.lod0CacheKey !== undefined && !isCacheKey(step.lod0CacheKey)) ||
    (shellKeys !== undefined &&
      !(Array.isArray(shellKeys) && shellKeys.length <= MOST_ENTRIES && shellKeys.every(isCacheKey)))
  )
    throw Error('Invalid interchange metadata.')
}
