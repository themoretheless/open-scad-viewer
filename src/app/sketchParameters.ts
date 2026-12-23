import { evaluateSafeMathExpression } from '../kernel/cadQuantity'
import { editSketchDimensions } from './directDimensions'
import type { DirectSketch } from './directModeling'
import { sampleCurve } from './directSketchGeometry'
import { evaluateUnitExpression, type DocumentLengthUnit, type UnitExpressionKind } from './documentUnits'

const MATH_BUILTINS = new Set([
  'pi',
  'e',
  'tau',
  'sqrt',
  'sin',
  'cos',
  'tan',
  'abs',
  'min',
  'max',
  'round',
  'floor',
  'ceil',
])
const UNIT_TOKENS = new Set(['mm', 'cm', 'm', 'in', 'deg', 'rad'])
const IDENT_NAME = /^[a-z_][a-z_0-9]*$/i
const IDENT_SCAN = /[a-z_][a-z_0-9]*/gi

export type SketchParameterErrorCode =
  'SKETCH_PARAM_CYCLE' | 'SKETCH_PARAM_UNIT_MISMATCH' | 'SKETCH_PARAM_UNKNOWN' | 'SKETCH_PARAM_INVALID'

export class SketchParameterError extends Error {
  readonly code: SketchParameterErrorCode
  readonly elements: readonly string[]
  constructor(code: SketchParameterErrorCode, message: string, elements: readonly string[]) {
    super(message)
    this.name = 'SketchParameterError'
    this.code = code
    this.elements = [...new Set(elements)]
  }
}

export interface SketchParameter {
  readonly name: string
  readonly kind: UnitExpressionKind
  readonly expression: string
}

export interface ResolvedSketchParameter {
  readonly name: string
  readonly kind: UnitExpressionKind
  readonly value: number
  readonly expression: string
}

/** Extract non-builtin, non-unit variable identifiers referenced in an expression. */
export function extractExpressionIdentifiers(expression: string): string[] {
  const found = new Set<string>()
  for (const match of expression.matchAll(IDENT_SCAN)) {
    const token = match[0]
    const lower = token.toLowerCase()
    const before = match.index > 0 ? expression[match.index - 1] : ''
    if (MATH_BUILTINS.has(lower) || UNIT_TOKENS.has(lower)) continue
    if (lower === 'e' && before && /\d/.test(before)) continue
    found.add(token)
  }
  return [...found]
}

type Dim = { readonly bare: true } | { readonly bare: false; readonly L: number; readonly A: number }
type DimExpr = { readonly dim: Dim; readonly literal?: number }

type DimToken =
  | { readonly type: 'num'; readonly value: number; readonly dim: Dim }
  | { readonly type: 'ident'; readonly text: string }
  | { readonly type: 'op'; readonly text: string }

const DIM_NUM = /^(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?/i
const DIM_UNIT = /^(mm|cm|m|in|deg|rad|°)(?![a-z_0-9])/i
const DIM_IDENT = /^[a-z_][a-z_0-9]*/i
const LENGTH_UNITS = new Set(['mm', 'cm', 'm', 'in'])

function kindToDim(kind: UnitExpressionKind): Dim {
  if (kind === 'length') return { bare: false, L: 1, A: 0 }
  if (kind === 'angle') return { bare: false, L: 0, A: 1 }
  return { bare: false, L: 0, A: 0 }
}

function formatDim(dim: Dim): string {
  if (dim.bare) return 'number'
  const parts: string[] = []
  if (dim.L !== 0) parts.push(dim.L === 1 ? 'length' : `length^${dim.L}`)
  if (dim.A !== 0) parts.push(dim.A === 1 ? 'angle' : `angle^${dim.A}`)
  return parts.length ? parts.join('*') : 'scalar'
}

function tokenizeDimExpression(expression: string): DimToken[] | null {
  const tokens: DimToken[] = []
  let pos = 0
  while (pos < expression.length) {
    const ch = expression[pos]!
    if (/\s/.test(ch)) {
      pos++
      continue
    }
    const rest = expression.slice(pos)
    const num = DIM_NUM.exec(rest)
    if (num) {
      const value = Number(num[0])
      pos += num[0].length
      const spaces = /^\s*/.exec(expression.slice(pos))![0]
      const unit = DIM_UNIT.exec(expression.slice(pos + spaces.length))
      let dim: Dim = { bare: true }
      if (unit) {
        const lower = unit[0].toLowerCase()
        dim = LENGTH_UNITS.has(lower) ? { bare: false, L: 1, A: 0 } : { bare: false, L: 0, A: 1 }
        pos += spaces.length + unit[0].length
      }
      tokens.push({ type: 'num', value, dim })
      continue
    }
    const ident = DIM_IDENT.exec(rest)
    if (ident) {
      tokens.push({ type: 'ident', text: ident[0] })
      pos += ident[0].length
      continue
    }
    if ('+-*/^(),'.includes(ch)) {
      tokens.push({ type: 'op', text: ch })
      pos++
      continue
    }
    return null
  }
  return tokens
}

function assertExpressionDimensions(
  expression: string,
  targetKind: UnitExpressionKind,
  varKinds: ReadonlyMap<string, UnitExpressionKind>,
  elementId: string,
): void {
  const tokens = tokenizeDimExpression(expression.trim())
  if (!tokens || !tokens.length) return
  let pos = 0
  const usedVars: string[] = []
  const mismatch = (msg: string): never => {
    throw new SketchParameterError('SKETCH_PARAM_UNIT_MISMATCH', msg, [elementId, ...usedVars])
  }
  const unifyAdd = (a: Dim, b: Dim): Dim => {
    if (a.bare) return b
    if (b.bare) return a
    if (a.L === b.L && a.A === b.A) return a
    return mismatch(`Element '${elementId}' mixes incompatible dimensions (${formatDim(a)} vs ${formatDim(b)}).`)
  }
  const isOp = (t: string) => {
    const tok = tokens[pos]
    return tok?.type === 'op' && tok.text === t
  }
  const parseExpr = (): DimExpr | null => {
    let left = parseTerm()
    if (!left) return null
    while (isOp('+') || isOp('-')) {
      pos++
      const right = parseTerm()
      if (!right) return null
      left = { dim: unifyAdd(left.dim, right.dim) }
    }
    return left
  }
  const parseTerm = (): DimExpr | null => {
    let left = parsePower()
    if (!left) return null
    while (isOp('*') || isOp('/')) {
      const op = isOp('*') ? '*' : '/'
      pos++
      const right = parsePower()
      if (!right) return null
      if (op === '*') {
        if (left.dim.bare) left = { dim: right.dim }
        else if (right.dim.bare) left = { dim: left.dim }
        else left = { dim: { bare: false, L: left.dim.L + right.dim.L, A: left.dim.A + right.dim.A } }
      } else if (right.dim.bare) {
        left = { dim: left.dim }
      } else if (left.dim.bare) {
        left = { dim: { bare: false, L: -right.dim.L, A: -right.dim.A } }
      } else {
        left = { dim: { bare: false, L: left.dim.L - right.dim.L, A: left.dim.A - right.dim.A } }
      }
    }
    return left
  }
  const parsePower = (): DimExpr | null => {
    const base = parseUnary()
    if (!base) return null
    if (!isOp('^')) return base
    pos++
    const exp = parsePower()
    if (!exp) return null
    if (!exp.dim.bare && (exp.dim.L !== 0 || exp.dim.A !== 0)) {
      mismatch(`Element '${elementId}' exponent must be dimensionless (got ${formatDim(exp.dim)}).`)
    }
    if (base.dim.bare || (base.dim.L === 0 && base.dim.A === 0)) return { dim: base.dim }
    const expLit = exp.literal
    if (expLit === undefined || !Number.isInteger(expLit)) {
      return mismatch(`Element '${elementId}' requires an integer literal exponent for ${formatDim(base.dim)}.`)
    }
    return { dim: { bare: false, L: base.dim.L * expLit, A: base.dim.A * expLit } }
  }
  const parseUnary = (): DimExpr | null => {
    if (isOp('+') || isOp('-')) {
      const neg = isOp('-')
      pos++
      const inner = parseUnary()
      if (!inner) return null
      if (inner.literal !== undefined) return { dim: inner.dim, literal: neg ? -inner.literal : inner.literal }
      return { dim: inner.dim }
    }
    return parsePrimary()
  }
  const parsePrimary = (): DimExpr | null => {
    const tok = tokens[pos]
    if (!tok) return null
    if (tok.type === 'num') {
      pos++
      return tok.dim.bare ? { dim: tok.dim, literal: tok.value } : { dim: tok.dim }
    }
    if (tok.type === 'op' && tok.text === '(') {
      pos++
      const inner = parseExpr()
      if (!inner || !isOp(')')) return null
      pos++
      return inner
    }
    if (tok.type === 'ident') {
      pos++
      const lower = tok.text.toLowerCase()
      if (isOp('(')) {
        pos++
        const args: DimExpr[] = []
        if (!isOp(')')) {
          for (;;) {
            const arg = parseExpr()
            if (!arg) return null
            args.push(arg)
            if (!isOp(',')) break
            pos++
          }
        }
        if (!isOp(')')) return null
        pos++
        if (lower === 'abs' || lower === 'round' || lower === 'floor' || lower === 'ceil') {
          return args.length >= 1 ? { dim: args[0]!.dim } : null
        }
        if (lower === 'min' || lower === 'max') {
          if (!args.length) return null
          let acc = args[0]!.dim
          for (let i = 1; i < args.length; i++) acc = unifyAdd(acc, args[i]!.dim)
          return { dim: acc }
        }
        if (lower === 'sqrt') {
          if (args.length !== 1) return null
          const d = args[0]!.dim
          if (d.bare) return { dim: d }
          if (d.L % 2 !== 0 || d.A % 2 !== 0) {
            mismatch(`Element '${elementId}' cannot take sqrt of ${formatDim(d)}.`)
          }
          return { dim: { bare: false, L: d.L / 2, A: d.A / 2 } }
        }
        if (lower === 'sin' || lower === 'cos' || lower === 'tan') {
          if (args.length !== 1) return null
          const d = args[0]!.dim
          if (!d.bare && (d.L !== 0 || (d.A !== 0 && d.A !== 1))) {
            mismatch(`Element '${elementId}' trig function ${lower}() expects scalar or angle, got ${formatDim(d)}.`)
          }
          return { dim: { bare: false, L: 0, A: 0 } }
        }
        return null
      }
      if (lower === 'pi' || lower === 'e' || lower === 'tau') return { dim: { bare: false, L: 0, A: 0 } }
      const kind = varKinds.get(tok.text)
      if (!kind) return null
      usedVars.push(tok.text)
      return { dim: kindToDim(kind) }
    }
    return null
  }
  const result = parseExpr()
  if (!result || pos !== tokens.length || result.dim.bare) return
  const expected = kindToDim(targetKind) as { bare: false; L: number; A: number }
  if (result.dim.L !== expected.L || result.dim.A !== expected.A) {
    mismatch(`Element '${elementId}' (${targetKind}) expression '${expression}' evaluates to ${formatDim(result.dim)}.`)
  }
}

/** Topologically resolve sketch parameters, diagnosing cycles, unknown names and unit mismatches. */
export function resolveSketchParameters(
  parameters: readonly SketchParameter[],
  defaultUnit: DocumentLengthUnit = 'mm',
): Map<string, ResolvedSketchParameter> {
  const defs = new Map<string, SketchParameter>()
  for (const param of parameters) {
    if (
      !IDENT_NAME.test(param.name) ||
      MATH_BUILTINS.has(param.name.toLowerCase()) ||
      UNIT_TOKENS.has(param.name.toLowerCase())
    ) {
      throw new SketchParameterError('SKETCH_PARAM_INVALID', `Invalid parameter name: ${param.name}.`, [param.name])
    }
    if (defs.has(param.name)) {
      throw new SketchParameterError('SKETCH_PARAM_INVALID', `Duplicate parameter name: ${param.name}.`, [param.name])
    }
    defs.set(param.name, param)
  }

  const resolved = new Map<string, ResolvedSketchParameter>()
  const visiting: string[] = []

  const visit = (name: string): ResolvedSketchParameter => {
    const existing = resolved.get(name)
    if (existing) return existing
    const cycleStart = visiting.indexOf(name)
    if (cycleStart >= 0) {
      const cycle = [...visiting.slice(cycleStart), name]
      throw new SketchParameterError('SKETCH_PARAM_CYCLE', `Cyclic parameter reference: ${cycle.join(' -> ')}.`, cycle)
    }
    const def = defs.get(name)
    if (!def) {
      throw new SketchParameterError('SKETCH_PARAM_UNKNOWN', `Unknown parameter: ${name}.`, [name])
    }
    visiting.push(name)
    const vars: Record<string, number> = {}
    const varKinds = new Map<string, UnitExpressionKind>()
    for (const depName of extractExpressionIdentifiers(def.expression)) {
      if (!defs.has(depName)) {
        throw new SketchParameterError(
          'SKETCH_PARAM_UNKNOWN',
          `Parameter '${name}' references unknown variable '${depName}'.`,
          [name, depName],
        )
      }
      const dep = visit(depName)
      vars[depName] = dep.value
      varKinds.set(depName, dep.kind)
    }
    visiting.pop()

    assertExpressionDimensions(def.expression, def.kind, varKinds, name)
    const evaluated = evaluateUnitExpression(def.expression, evaluateSafeMathExpression, {
      kind: def.kind,
      defaultUnit: def.kind === 'length' ? defaultUnit : undefined,
      variables: vars,
    })
    if (!evaluated.valid) {
      const code = evaluated.reason === 'unit' ? 'SKETCH_PARAM_UNIT_MISMATCH' : 'SKETCH_PARAM_INVALID'
      throw new SketchParameterError(
        code,
        `Parameter '${name}' expression '${def.expression}' failed (${evaluated.reason}).`,
        [name, def.expression],
      )
    }
    const entry: ResolvedSketchParameter = {
      name: def.name,
      kind: def.kind,
      value: evaluated.value,
      expression: def.expression,
    }
    resolved.set(name, entry)
    return entry
  }

  for (const param of parameters) visit(param.name)
  return resolved
}

/** Evaluate a single sketch expression against resolved parameters with element-specific error reporting. */
export function evaluateSketchExpression(
  expression: string,
  kind: UnitExpressionKind,
  resolved: ReadonlyMap<string, ResolvedSketchParameter>,
  defaultUnit: DocumentLengthUnit = 'mm',
  elementId = 'expression',
): number {
  const vars: Record<string, number> = {}
  const varKinds = new Map<string, UnitExpressionKind>()
  for (const depName of extractExpressionIdentifiers(expression)) {
    const dep = resolved.get(depName)
    if (!dep) {
      throw new SketchParameterError(
        'SKETCH_PARAM_UNKNOWN',
        `Element '${elementId}' references unknown variable '${depName}'.`,
        [elementId, depName],
      )
    }
    vars[depName] = dep.value
    varKinds.set(depName, dep.kind)
  }
  assertExpressionDimensions(expression, kind, varKinds, elementId)
  const evaluated = evaluateUnitExpression(expression, evaluateSafeMathExpression, {
    kind,
    defaultUnit: kind === 'length' ? defaultUnit : undefined,
    variables: vars,
  })
  if (!evaluated.valid) {
    const code = evaluated.reason === 'unit' ? 'SKETCH_PARAM_UNIT_MISMATCH' : 'SKETCH_PARAM_INVALID'
    throw new SketchParameterError(
      code,
      `Element '${elementId}' expression '${expression}' failed (${evaluated.reason}).`,
      [elementId, expression],
    )
  }
  return evaluated.value
}

/** Apply resolved parameter expressions to sketch dimensions, analytic center and slot properties. */
export function applySketchParameterExpressions(
  sketch: DirectSketch,
  parameters: readonly SketchParameter[],
  options: {
    defaultUnit?: DocumentLengthUnit
    centerExpressions?: readonly [string?, string?]
    slotExpressions?: { width?: string; length?: string }
  } = {},
): {
  sketch: DirectSketch
  resolved: Map<string, ResolvedSketchParameter>
  evaluatedDimensions: Record<number, number>
} {
  const unit = options.defaultUnit ?? 'mm'
  const resolved = resolveSketchParameters(parameters, unit)
  let current: DirectSketch = sketch

  if (options.centerExpressions && current.analytic) {
    const [exprX, exprY] = options.centerExpressions
    const nextCenter: [number, number] = [
      exprX !== undefined
        ? evaluateSketchExpression(exprX, 'length', resolved, unit, `${sketch.id}:center.x`)
        : current.analytic.center[0],
      exprY !== undefined
        ? evaluateSketchExpression(exprY, 'length', resolved, unit, `${sketch.id}:center.y`)
        : current.analytic.center[1],
    ]
    const analytic = { ...current.analytic, center: nextCenter }
    current = { ...current, analytic, points: sampleCurve(analytic) }
  }

  if (options.slotExpressions && current.slot) {
    const width =
      options.slotExpressions.width !== undefined
        ? evaluateSketchExpression(options.slotExpressions.width, 'length', resolved, unit, `${sketch.id}:slot.width`)
        : current.slot.width
    const dx = current.slot.b[0] - current.slot.a[0],
      dy = current.slot.b[1] - current.slot.a[1]
    const currentLength = Math.hypot(dx, dy)
    const length =
      options.slotExpressions.length !== undefined
        ? evaluateSketchExpression(options.slotExpressions.length, 'length', resolved, unit, `${sketch.id}:slot.length`)
        : currentLength
    if (!(width > 0 && length > 0 && currentLength > 1e-12)) {
      throw new SketchParameterError('SKETCH_PARAM_INVALID', 'Slot width and length must be positive.', [
        `${sketch.id}:slot`,
      ])
    }
    const scale = length / currentLength
    current = {
      ...current,
      slot: {
        a: [...current.slot.a],
        b: [current.slot.a[0] + dx * scale, current.slot.a[1] + dy * scale],
        width,
      },
    }
  }

  const evaluatedDimensions: Record<number, number> = {}
  const pending = new Map<number, number>()
  const dims = current.dimensions ?? []
  for (let i = 0; i < dims.length; i++) {
    const dim = dims[i]!
    if (!dim.expression) continue
    const kind: UnitExpressionKind = dim.kind === 'angle' ? 'angle' : 'length'
    const value = evaluateSketchExpression(dim.expression, kind, resolved, unit, `${sketch.id}:dimension-${i}`)
    evaluatedDimensions[i] = value
    pending.set(i, value)
  }
  if (pending.size) current = editSketchDimensions(current, pending)

  return { sketch: current, resolved, evaluatedDimensions }
}
