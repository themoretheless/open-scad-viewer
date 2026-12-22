import type { GeometryEvaluationResult } from '../../core/build'
import { GEOMETRY_WORKER_PAYLOAD_LIMITS } from './limits'

export const WARNINGS_TRUNCATED_CODE = 'OPENSCAD_MESSAGES_TRUNCATED'

function shortened(text: string): string {
  const limit = GEOMETRY_WORKER_PAYLOAD_LIMITS.warningCharacters
  if (text.length <= limit) return text
  let end = limit - 1
  // Do not cut a surrogate pair in half.
  if (/[\uD800-\uDBFF]/.test(text[end - 1]!)) end--
  return text.slice(0, end) + '…'
}

/**
 * Warnings and echo output within the publication limits. A model that prints a lot is still a
 * valid model: long lines are shortened and the last line says how many were left out.
 */
export function publishedWarnings(
  result: Pick<GeometryEvaluationResult, 'warnings' | 'warningCodes'>,
): Pick<GeometryEvaluationResult, 'warnings' | 'warningCodes'> {
  const { warnings, warningCodes } = result
  const limit = GEOMETRY_WORKER_PAYLOAD_LIMITS.warnings
  if (warnings.length <= limit)
    return { warnings: warnings.map(shortened), ...(warningCodes ? { warningCodes: [...warningCodes] } : {}) }
  const kept = limit - 1
  return {
    warnings: [...warnings.slice(0, kept).map(shortened), `${warnings.length - kept} more messages are not shown`],
    warningCodes: [...(warningCodes?.slice(0, kept) ?? Array<null>(kept).fill(null)), WARNINGS_TRUNCATED_CODE],
  }
}
