import { AVAILABILITY_CAUSES, ERROR_KEYS, MAX_ERROR_MESSAGE_CHARACTERS } from '../directGeometryProtocol'
import type { DirectGeometryError } from '../directGeometryProtocol'
import type { GeometryEngineAvailabilityCause } from '../../kernel/geometryBuildEngine'
import { exactDataKeys, positiveSafeInteger, record } from '../../core/plainData'
import { truncateWellFormed, isWellFormedUnicode as wellFormed } from '../../core/unicode'

export function denseDataArray(value: unknown, maximum: number): value is unknown[] {
  if (!Array.isArray(value) || value.length > maximum) return false
  const keys = Reflect.ownKeys(value)
  if (keys.length !== value.length + 1 || !keys.includes('length')) return false
  for (let index = 0; index < value.length; index++) {
    const descriptor = Object.getOwnPropertyDescriptor(value, String(index))
    if (descriptor === undefined || !descriptor.enumerable || !Object.hasOwn(descriptor, 'value')) return false
  }
  return true
}

function nullablePositiveInteger(value: unknown): value is number | null {
  return value === null || positiveSafeInteger(value)
}

function nullableNonNegativeInteger(value: unknown): value is number | null {
  return value === null || (Number.isSafeInteger(value) && (value as number) >= 0)
}

export function compactMessage(value: string): string {
  return truncateWellFormed(value.replace(/[\r\n\u2028\u2029]+/g, ' ').trim(), MAX_ERROR_MESSAGE_CHARACTERS)
}

export function isDirectGeometryError(value: unknown): value is DirectGeometryError {
  const candidate = record(value)
  if (
    candidate === null ||
    !exactDataKeys(candidate, ERROR_KEYS) ||
    ![
      'openscad-parse',
      'rush-text',
      'rush-geometry',
      'aborted',
      'language-contract',
      'engine-unavailable',
      'capability-unavailable',
      'provider-contract',
      'internal',
    ].includes(String(candidate.category)) ||
    typeof candidate.name !== 'string' ||
    candidate.name.length < 1 ||
    candidate.name.length > 128 ||
    !wellFormed(candidate.name) ||
    typeof candidate.message !== 'string' ||
    candidate.message.length > MAX_ERROR_MESSAGE_CHARACTERS ||
    !wellFormed(candidate.message) ||
    /[\r\n\u2028\u2029]/.test(candidate.message) ||
    !(
      candidate.code === null ||
      (typeof candidate.code === 'string' && candidate.code.length <= 80 && wellFormed(candidate.code))
    ) ||
    !nullablePositiveInteger(candidate.line) ||
    !nullablePositiveInteger(candidate.column) ||
    !nullableNonNegativeInteger(candidate.start) ||
    !nullableNonNegativeInteger(candidate.end) ||
    !(
      candidate.reportedContract === null ||
      (typeof candidate.reportedContract === 'string' &&
        candidate.reportedContract.length <= 128 &&
        wellFormed(candidate.reportedContract))
    ) ||
    !(
      candidate.availabilityCause === null ||
      (typeof candidate.availabilityCause === 'string' &&
        AVAILABILITY_CAUSES.has(candidate.availabilityCause as GeometryEngineAvailabilityCause))
    ) ||
    !denseDataArray(candidate.missingCapabilities, 32) ||
    candidate.missingCapabilities.some(
      capability => typeof capability !== 'string' || !/^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$/.test(capability),
    )
  )
    return false

  const start = candidate.start as number | null
  const end = candidate.end as number | null
  if ((start === null) !== (end === null) || (start !== null && end! < start)) return false
  const noPositions = candidate.line === null && candidate.column === null && start === null && end === null
  const noRouting =
    candidate.reportedContract === null &&
    candidate.availabilityCause === null &&
    candidate.missingCapabilities.length === 0

  switch (candidate.category) {
    case 'openscad-parse':
      return (
        candidate.name === 'OpenSCADParseError' &&
        candidate.line !== null &&
        candidate.column !== null &&
        start !== null &&
        end !== null &&
        noRouting
      )
    case 'rush-text':
    case 'rush-geometry':
      return (
        candidate.name === 'RushProgramError' &&
        candidate.message.length > 0 &&
        candidate.code === null &&
        candidate.column === null &&
        start === null &&
        noRouting
      )
    case 'aborted':
      return candidate.name === 'AbortedError' && noPositions && noRouting
    case 'language-contract':
      return (
        candidate.name === 'GeometryLanguageContractError' &&
        candidate.column === null &&
        start === null &&
        end === null &&
        candidate.availabilityCause === null &&
        candidate.missingCapabilities.length === 0
      )
    case 'engine-unavailable':
      return (
        candidate.name === 'GeometryEngineUnavailableError' &&
        noPositions &&
        candidate.reportedContract === null &&
        candidate.availabilityCause !== null &&
        candidate.missingCapabilities.length === 0
      )
    case 'capability-unavailable':
      return (
        candidate.name === 'GeometryCapabilityUnavailableError' &&
        noPositions &&
        candidate.reportedContract === null &&
        candidate.availabilityCause === null &&
        candidate.missingCapabilities.length > 0
      )
    case 'provider-contract':
      return candidate.name === 'GeometryProviderContractError' && noPositions && noRouting
    case 'internal':
      return candidate.name === 'DirectGeometryWorkerError' && noPositions && noRouting && candidate.code === null
    default:
      return false
  }
}
