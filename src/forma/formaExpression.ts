export type CompiledExprAst =
  | { type: 'literal'; value: unknown; static: true }
  | { type: 'token'; key: string; static: true }
  | { type: 'i18n'; key: string; static: false }
  | { type: 'state'; path: readonly string[]; static: false }
  | { type: 'ident'; name: string; path: readonly string[]; static: false }
  | { type: 'unary'; op: '!' | '-' | '+'; arg: CompiledExprAst; static: boolean }
  | { type: 'binary'; op: string; left: CompiledExprAst; right: CompiledExprAst; static: boolean }
  | {
      type: 'conditional'
      test: CompiledExprAst
      consequent: CompiledExprAst
      alternate: CompiledExprAst
      static: boolean
    }

interface ExprTok {
  kind: 'num' | 'str' | 'ident' | 'op' | 'punc'
  val: string
}

const exprAstCache = new Map<string, CompiledExprAst>()
const MAX_EXPR_CACHE = 2048

function tokenizeExpr(src: string): ExprTok[] {
  const tokens: ExprTok[] = []
  let i = 0
  const n = src.length
  while (i < n) {
    const ch = src[i]!
    if (/\s/.test(ch)) {
      i++
      continue
    }
    if (ch === '"' || ch === "'") {
      const q = ch
      let s = ''
      i++
      while (i < n && src[i] !== q) {
        if (src[i] === '\\' && i + 1 < n) i++
        s += src[i++]!
      }
      i++
      tokens.push({ kind: 'str', val: s })
      continue
    }
    if (
      /\d/.test(ch) ||
      (ch === '-' &&
        /\d/.test(src[i + 1] ?? '') &&
        (tokens.length === 0 || tokens.at(-1)!.kind === 'op' || tokens.at(-1)!.val === '('))
    ) {
      let numStr = ch
      i++
      while (i < n && /[0-9.]/.test(src[i]!)) numStr += src[i++]!
      let unit = ''
      while (i < n && /[a-zA-Z%]/.test(src[i]!)) unit += src[i++]!
      tokens.push(unit ? { kind: 'str', val: numStr + unit } : { kind: 'num', val: numStr })
      continue
    }
    const three = src.slice(i, i + 3)
    if (three === '===' || three === '!==') {
      tokens.push({ kind: 'op', val: three })
      i += 3
      continue
    }
    const two = src.slice(i, i + 2)
    if (['==', '!=', '<=', '>=', '&&', '||', '??'].includes(two)) {
      tokens.push({ kind: 'op', val: two })
      i += 2
      continue
    }
    if ('+-*/%<>!?:'.includes(ch)) {
      tokens.push({ kind: 'op', val: ch })
      i++
      continue
    }
    if ('()[].,'.includes(ch)) {
      tokens.push({ kind: 'punc', val: ch })
      i++
      continue
    }
    if (/[a-zA-Z_$#]/.test(ch)) {
      let id = ''
      while (i < n && /[a-zA-Z0-9_$#-]/.test(src[i]!)) id += src[i++]!
      tokens.push({ kind: 'ident', val: id })
      continue
    }
    i++
  }
  return tokens
}

export function compileFormaExpression(raw: string): CompiledExprAst {
  const trimmed = raw.trim()
  if (!trimmed) return { type: 'literal', value: '', static: true }
  const cached = exprAstCache.get(trimmed)
  if (cached) return cached

  const tokens = tokenizeExpr(trimmed)
  let pos = 0
  const peek = () => tokens[pos]
  const next = () => tokens[pos++]

  const parsePrimary = (): CompiledExprAst => {
    const tok = next()
    if (!tok) return { type: 'literal', value: undefined, static: true }
    if (tok.kind === 'num') return { type: 'literal', value: Number(tok.val), static: true }
    if (tok.kind === 'str') return { type: 'literal', value: tok.val, static: true }
    if (tok.kind === 'ident') {
      if (tok.val === 'true') return { type: 'literal', value: true, static: true }
      if (tok.val === 'false') return { type: 'literal', value: false, static: true }
      if (tok.val === 'null' || tok.val === 'none') return { type: 'literal', value: null, static: true }
      if (tok.val.startsWith('#')) return { type: 'literal', value: tok.val, static: true }
      const parts = [tok.val]
      while (peek()?.kind === 'punc' && peek()!.val === '.') {
        next()
        const prop = next()
        if (prop) parts.push(prop.val)
      }
      if (parts[0] === 'tokens' && parts.length > 1)
        return { type: 'token', key: parts.slice(1).join('.'), static: true }
      if (parts[0] === 'i18n' && parts.length > 1) return { type: 'i18n', key: parts.slice(1).join('.'), static: false }
      if (parts[0] === 'state' && parts.length > 1) return { type: 'state', path: parts.slice(1), static: false }
      return { type: 'ident', name: parts[0]!, path: parts.slice(1), static: false }
    }
    if (tok.kind === 'punc' && tok.val === '(') {
      const inner = parseTernary()
      if (peek()?.val === ')') next()
      return inner
    }
    return { type: 'literal', value: trimmed, static: true }
  }

  const parseUnary = (): CompiledExprAst => {
    const p = peek()
    if (p && p.kind === 'op' && (p.val === '!' || p.val === '-' || p.val === '+')) {
      next()
      const arg = parseUnary()
      return { type: 'unary', op: p.val as '!' | '-' | '+', arg, static: arg.static }
    }
    return parsePrimary()
  }

  const parseBin = (nextLevel: () => CompiledExprAst, ops: readonly string[]): CompiledExprAst => {
    let left = nextLevel()
    while (peek() && ops.includes(peek()!.val)) {
      const op = next()!.val
      const right = nextLevel()
      left = { type: 'binary', op, left, right, static: left.static && right.static }
    }
    return left
  }

  const parseMul = () => parseBin(parseUnary, ['*', '/', '%'])
  const parseAdd = () => parseBin(parseMul, ['+', '-'])
  const parseRel = () => parseBin(parseAdd, ['<', '>', '<=', '>='])
  const parseEq = () => parseBin(parseRel, ['==', '!=', '===', '!=='])
  const parseAnd = () => parseBin(parseEq, ['&&'])
  const parseOr = () => parseBin(parseAnd, ['||', '??'])

  const parseTernary = (): CompiledExprAst => {
    const test = parseOr()
    if (peek()?.val === '?') {
      next()
      const consequent = parseTernary()
      if (peek()?.val === ':') next()
      const alternate = parseTernary()
      return {
        type: 'conditional',
        test,
        consequent,
        alternate,
        static: test.static && consequent.static && alternate.static,
      }
    }
    return test
  }

  const ast = parseTernary()
  if (exprAstCache.size >= MAX_EXPR_CACHE) {
    const oldest = exprAstCache.keys().next().value
    if (oldest !== undefined) exprAstCache.delete(oldest)
  }
  exprAstCache.set(trimmed, ast)
  return ast
}
