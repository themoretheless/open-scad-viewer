/** Zero-allocation UTF-8 byte length matching `new TextEncoder().encode(text).byteLength`. */
function utf8ByteLength(text: string): number {
  let bytes = 0
  const len = text.length
  for (let i = 0; i < len; i++) {
    const code = text.charCodeAt(i)
    if (code <= 0x7f) bytes += 1
    else if (code <= 0x7ff) bytes += 2
    else if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 < len) {
        const low = text.charCodeAt(i + 1)
        if (low >= 0xdc00 && low <= 0xdfff) {
          bytes += 4
          i++
          continue
        }
      }
      bytes += 3
    } else bytes += 3
  }
  return bytes
}

/** Shared admission limits for untrusted exchange and mesh parsers. */
export interface ParserInputBudgets {
  readonly bytes: number
  readonly entities: number
  readonly depth: number
  readonly faces: number
  readonly controlPoints: number
}

export const DEFAULT_PARSER_INPUT_BUDGETS: ParserInputBudgets = Object.freeze({
  bytes: 16 * 1024 * 1024,
  entities: 65_536,
  depth: 32,
  faces: 250_000,
  controlPoints: 16_384,
})

export type ParserFormat = 'step' | 'iges' | 'stl'
export type ParserBudget = keyof ParserInputBudgets
export type ParserInputErrorCode =
  'input-too-large' | 'entity-limit' | 'depth-limit' | 'face-limit' | 'control-point-limit'

const ERROR_CODE: Readonly<Record<ParserBudget, ParserInputErrorCode>> = Object.freeze({
  bytes: 'input-too-large',
  entities: 'entity-limit',
  depth: 'depth-limit',
  faces: 'face-limit',
  controlPoints: 'control-point-limit',
})

export class ParserInputError extends Error {
  constructor(
    readonly format: ParserFormat,
    readonly budget: ParserBudget,
    readonly observed: number,
    readonly limit: number,
  ) {
    super(`${format.toUpperCase()} ${budget} budget exceeded: ${observed} > ${limit}`)
    this.name = 'ParserInputError'
  }

  get code(): ParserInputErrorCode {
    return ERROR_CODE[this.budget]
  }
}

export interface ParserPreflightStats {
  readonly format: ParserFormat
  readonly bytes: number
  readonly entities: number
  readonly depth: number
  readonly faces: number
  readonly controlPoints: number
}

function charge(format: ParserFormat, budgets: ParserInputBudgets, budget: ParserBudget, observed: number): void {
  if (observed > budgets[budget]) {
    throw new ParserInputError(format, budget, observed, budgets[budget])
  }
}

function stats(format: ParserFormat, values: Omit<ParserPreflightStats, 'format'>): ParserPreflightStats {
  return Object.freeze({ format, ...values })
}

export interface ScannedStepEntity {
  readonly id: number
  readonly type: string
  readonly args: string
  readonly source: string
  readonly references: readonly number[]
}

const STEP_FACE_TYPES = new Set([
  'ADVANCED_FACE',
  'FACE_SURFACE',
  'FACE',
  'TRIANGULATED_FACE',
  'COMPLEX_TRIANGULATED_FACE',
  'TRIANGULATED_SURFACE_SET',
  'COMPLEX_TRIANGULATED_SURFACE_SET',
  'CURVE_BOUNDED_SURFACE',
  'TRIANGULATED_FACE_SET',
  'COMPLEX_TRIANGULATED_FACE_SET',
])

function isStepSpace(code: number): boolean {
  return code === 32 || code === 10 || code === 13 || code === 9 || code === 12 || code === 11
}

function isStepIdentChar(code: number): boolean {
  return (code >= 65 && code <= 90) || (code >= 97 && code <= 122) || (code >= 48 && code <= 57) || code === 95
}

function tryStartStepEntity(
  text: string,
  len: number,
  afterDigits: number,
  depth: number,
): { type: string; argsStart: number; nextIndex: number; baseDepth: number } | null {
  let k = afterDigits
  while (k < len && isStepSpace(text.charCodeAt(k))) k++
  if (k >= len || text.charCodeAt(k) !== 61 /* = */) return null
  k++
  while (k < len && isStepSpace(text.charCodeAt(k))) k++
  const typeStart = k
  while (k < len && isStepIdentChar(text.charCodeAt(k))) k++
  if (k <= typeStart) return null
  const typeEnd = k
  while (k < len && isStepSpace(text.charCodeAt(k))) k++
  if (k >= len || text.charCodeAt(k) !== 40 /* ( */) return null
  return {
    type: text.slice(typeStart, typeEnd).toUpperCase(),
    argsStart: k + 1,
    nextIndex: k,
    baseDepth: depth,
  }
}

function chargeStepModel(
  budgets: ParserInputBudgets,
  bytes: number,
  entities: readonly ScannedStepEntity[],
  depth: number,
): ParserPreflightStats {
  charge('step', budgets, 'entities', entities.length)
  charge('step', budgets, 'depth', depth)
  let faces = 0,
    controlPoints = 0
  for (let i = 0; i < entities.length; i++) {
    const entity = entities[i]!
    if (STEP_FACE_TYPES.has(entity.type)) faces++
    if (entity.type.startsWith('B_SPLINE_CURVE') || entity.type.startsWith('B_SPLINE_SURFACE')) {
      if (entity.references.length > 1) controlPoints += entity.references.length - 1
    }
  }
  charge('step', budgets, 'faces', faces)
  charge('step', budgets, 'controlPoints', controlPoints)
  return stats('step', { bytes, entities: entities.length, depth, faces, controlPoints })
}

/**
 * Linear O(N) Part-21 scanner: tracks lexical parenthesis depth (ignoring strings and
 * block comments) and extracts `#id = TYPE(args);` records + `#ref` lists in a single pass
 * without regex backtracking.
 */
export function scanStepPart21(
  text: string,
  budgets: ParserInputBudgets = DEFAULT_PARSER_INPUT_BUDGETS,
): { stats: ParserPreflightStats; entities: ScannedStepEntity[]; schemas: string[] } {
  const bytes = utf8ByteLength(text)
  charge('step', budgets, 'bytes', bytes)
  const entities: ScannedStepEntity[] = []
  // Bounded routing hints only. The STEP reader validates the declaration,
  // protocol identifier and complete header before interpreting the model.
  const schemas: string[] = []
  let schemaList = false,
    schemaStart = -1
  const len = text.length
  let depth = 0,
    maxDepth = 0,
    quote = false,
    comment = false
  let entStart = -1,
    entId = 0,
    entType = '',
    argsStart = -1,
    argsEnd = -1,
    parenBaseDepth = -1,
    waitingPostClose = false
  let currentRefs: number[] = []
  const resetCandidate = () => {
    entStart = argsStart = argsEnd = parenBaseDepth = -1
    waitingPostClose = false
  }
  for (let i = 0; i < len; i++) {
    const c = text.charCodeAt(i)
    if (comment) {
      if (c === 42 && i + 1 < len && text.charCodeAt(i + 1) === 47) {
        comment = false
        i++
      }
      continue
    }
    if (quote) {
      if (c === 39) {
        if (i + 1 < len && text.charCodeAt(i + 1) === 39) i++
        else {
          if (schemaStart >= 0 && i - schemaStart <= 512 && schemas.length < 16) {
            schemas.push(text.slice(schemaStart, i).toUpperCase().split('{', 1)[0]!.trim())
          }
          schemaStart = -1
          quote = false
        }
      }
      continue
    }
    if (!depth && !entities.length && entStart < 0) {
      if (c === 59) schemaList = false
      else if (
        (c === 70 || c === 102) &&
        text.slice(i, i + 11).toUpperCase() === 'FILE_SCHEMA' &&
        !isStepIdentChar(text.charCodeAt(i - 1)) &&
        !isStepIdentChar(text.charCodeAt(i + 11))
      )
        schemaList = true
    }
    if (c === 47 && i + 1 < len && text.charCodeAt(i + 1) === 42) {
      if (waitingPostClose) resetCandidate()
      comment = true
      i++
      continue
    }
    if (c === 39) {
      if (waitingPostClose) resetCandidate()
      quote = true
      if (schemaList && depth === 2) schemaStart = i + 1
      continue
    }
    if (c === 40) {
      if (waitingPostClose) resetCandidate()
      if (++depth > maxDepth) maxDepth = depth
      continue
    }
    if (c === 41) {
      const prevDepth = depth
      depth = depth > 0 ? depth - 1 : 0
      if (entStart >= 0 && !waitingPostClose && prevDepth === parenBaseDepth + 1) {
        argsEnd = i
        waitingPostClose = true
      } else if (waitingPostClose) resetCandidate()
      continue
    }
    if (waitingPostClose) {
      if (c === 59) {
        entities.push({
          id: entId,
          type: entType,
          args: text.slice(argsStart, argsEnd),
          source: text.slice(entStart, i + 1),
          references: Object.freeze(currentRefs),
        })
        resetCandidate()
        continue
      }
      if (!isStepSpace(c)) resetCandidate()
    }
    if (c === 35) {
      let j = i + 1,
        num = 0,
        hasDigits = false
      while (j < len && text.charCodeAt(j) >= 48 && text.charCodeAt(j) <= 57) {
        num = num * 10 + (text.charCodeAt(j++) - 48)
        hasDigits = true
      }
      if (!hasDigits) continue
      if (entStart >= 0 && !waitingPostClose && i >= argsStart) {
        let k = j
        while (k < len && isStepSpace(text.charCodeAt(k))) k++
        if (k < len && text.charCodeAt(k) === 61) resetCandidate()
        else {
          currentRefs.push(num)
          i = j - 1
          continue
        }
      }
      if (entStart < 0) {
        const started = tryStartStepEntity(text, len, j, depth)
        if (started) {
          entStart = i
          entId = num
          entType = started.type
          parenBaseDepth = started.baseDepth
          if (++depth > maxDepth) maxDepth = depth
          argsStart = started.argsStart
          argsEnd = -1
          waitingPostClose = false
          currentRefs = []
          i = started.nextIndex
          continue
        }
        i = j - 1
      }
    }
  }
  return { stats: chargeStepModel(budgets, bytes, entities, maxDepth), entities, schemas }
}

export function preflightStepInput(
  text: string,
  budgets: ParserInputBudgets = DEFAULT_PARSER_INPUT_BUDGETS,
): ParserPreflightStats {
  return scanStepPart21(text, budgets).stats
}

export function preflightIgesInput(
  text: string,
  budgets: ParserInputBudgets = DEFAULT_PARSER_INPUT_BUDGETS,
): ParserPreflightStats {
  const bytes = utf8ByteLength(text)
  charge('iges', budgets, 'bytes', bytes)
  const lines = text.split(/\r?\n/)
  let entities = 0,
    faces = 0,
    controlPoints = 0
  for (const line of lines) {
    if (line.length < 73 || line[72] !== 'D') continue
    const type = Number.parseInt(line.slice(0, 8).trim(), 10)
    const sequence = Number.parseInt(line.slice(73, 80).trim(), 10)
    if (sequence % 2 === 1) {
      entities++
      if (type === 510) faces++
    }
  }
  charge('iges', budgets, 'entities', entities)
  charge('iges', budgets, 'faces', faces)
  // Parameter rows are bounded lexically. Exact composite depth and control-net
  // accounting remains in the native IGES graph pass.
  const parameterRows = lines.reduce((count, line) => count + (line.length >= 73 && line[72] === 'P' ? 1 : 0), 0)
  charge('iges', budgets, 'depth', parameterRows === 0 ? 0 : 1)
  for (const line of lines) {
    if (line.length < 73 || line[72] !== 'P') continue
    const payload = line.slice(0, 64)
    const curve = /^\s*126\s*,\s*(\d+)\s*,/.exec(payload)
    if (curve) controlPoints += Number(curve[1]) + 1
    const surface = /^\s*128\s*,\s*(\d+)\s*,\s*(\d+)(?=\s*[,;])/.exec(payload)
    if (surface) controlPoints += (Number(surface[1]) + 1) * (Number(surface[2]) + 1)
    charge('iges', budgets, 'controlPoints', controlPoints)
  }
  return stats('iges', { bytes, entities, depth: parameterRows === 0 ? 0 : 1, faces, controlPoints })
}

export function preflightStlInput(
  input: ArrayBuffer | Uint8Array,
  budgets: ParserInputBudgets = DEFAULT_PARSER_INPUT_BUDGETS,
): ParserPreflightStats {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input)
  charge('stl', budgets, 'bytes', bytes.byteLength)
  let entities = 0
  if (bytes.byteLength >= 84) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    const declared = view.getUint32(80, true)
    if (84 + declared * 50 === bytes.byteLength) entities = declared
  }
  if (entities === 0) {
    const decoded = new TextDecoder('utf-8', { fatal: false }).decode(bytes)
    entities = decoded.match(/^\s*facet\s+normal\b/gim)?.length ?? 0
  }
  charge('stl', budgets, 'entities', entities)
  charge('stl', budgets, 'faces', entities)
  return stats('stl', {
    bytes: bytes.byteLength,
    entities,
    depth: entities === 0 ? 0 : 1,
    faces: entities,
    controlPoints: 0,
  })
}
