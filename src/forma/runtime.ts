import type { Slots, VNodeChild } from 'svet'
import { parseFormaUi, type FormaAstNode, type FormaComponentAst, type FormaElementNode } from './parser'
import { renderElement } from './runtimeElements'
import { batch, compileFormaExpression, type CompiledExprAst, signal, type Signal } from './svet'

export interface FormaRenderContext {
  state: Record<string, unknown>
  signals?: Map<string, Signal<unknown>> | undefined
  tokens: Record<string, string>
  i18n: Record<string, string>
  locals: Record<string, unknown>
  slots?: Slots | undefined
  onAction?: ((name: string, args: unknown[], event?: Event) => void) | undefined
  onBinding?: ((path: string, value: unknown) => void) | undefined
}

function getByPathParts(obj: unknown, parts: readonly string[]): unknown {
  let cur: unknown = obj
  for (let i = 0; i < parts.length; i++) {
    if (cur == null || typeof cur !== 'object') return undefined
    cur = (cur as Record<string, unknown>)[parts[i]!]
  }
  return cur
}

function readStateField(ctx: FormaRenderContext, key: string): unknown {
  if (ctx.signals) {
    let sig = ctx.signals.get(key)
    if (!sig) {
      sig = signal(ctx.state[key])
      ctx.signals.set(key, sig)
    }
    return sig()
  }
  return ctx.state[key]
}

const pathPartsCache = new Map<string, readonly string[]>()
function splitPathCached(path: string): readonly string[] {
  let parts = pathPartsCache.get(path)
  if (!parts) {
    parts = path.split('.')
    pathPartsCache.set(path, parts)
  }
  return parts
}

const compiledActionArgsCache = new WeakMap<object, CompiledExprAst[]>()
export function getCompiledActionArgs(act: { args: string[] }): CompiledExprAst[] {
  let compiled = compiledActionArgsCache.get(act)
  if (!compiled) {
    compiled = act.args.map(compileFormaExpression)
    compiledActionArgsCache.set(act, compiled)
  }
  return compiled
}

export function evalProp(el: FormaElementNode, name: string, ctx: FormaRenderContext): unknown {
  if (name in el.bindings) {
    const path = splitPathCached(el.bindings[name]!)
    const rootVal = readStateField(ctx, path[0]!)
    return path.length === 1 ? rootVal : getByPathParts(rootVal, path.slice(1))
  }
  if (!(name in el.props)) return undefined
  return evalCompiledAst(compileFormaExpression(el.props[name]!), ctx)
}

function attachElementStyleAndActions(
  el: FormaElementNode,
  ctx: FormaRenderContext,
  attrs: Record<string, unknown>,
): void {
  const style: Record<string, string> = {}
  const gap = evalProp(el, 'gap', ctx)
  if (gap !== undefined) {
    style.gap = typeof gap === 'number' || /^\d+(?:\.\d+)?$/.test(String(gap)) ? `${gap}px` : String(gap)
  }
  const padding = evalProp(el, 'padding', ctx)
  if (padding !== undefined) {
    style.padding = typeof padding === 'number' ? `${padding}px` : String(padding)
  }
  const width = evalProp(el, 'width', ctx)
  if (width !== undefined) style.width = typeof width === 'number' ? `${width}px` : String(width)
  const height = evalProp(el, 'height', ctx)
  if (height !== undefined) {
    style.height = typeof height === 'number' ? `${height}px` : String(height)
  }
  if (Object.keys(style).length) attrs.style = style

  if (el.actions.clicked) {
    const act = el.actions.clicked
    const compiledArgs = getCompiledActionArgs(act)
    attrs.onClick = (ev: Event) => {
      const evaluatedArgs = compiledArgs.map(a => evalCompiledAst(a, ctx))
      ctx.onAction?.(act.name, evaluatedArgs, ev)
    }
  }
  for (const [signalName, handler] of [
    ['pointerenter', 'onPointerenter'],
    ['pointerleave', 'onPointerleave'],
  ] as const) {
    const action = el.actions[signalName]
    if (action) {
      const args = getCompiledActionArgs(action)
      attrs[handler] = (event: Event) =>
        ctx.onAction?.(
          action.name,
          args.map(arg => evalCompiledAst(arg, ctx)),
          event,
        )
    }
  }
  if (el.actions.keydown) {
    const act = el.actions.keydown
    const compiledArgs = getCompiledActionArgs(act)
    attrs.onKeydown = (ev: Event) => {
      const evaluatedArgs = compiledArgs.map(a => evalCompiledAst(a, ctx))
      ctx.onAction?.(act.name, evaluatedArgs, ev)
    }
  }
}

export function buildAriaAndDomAttrs(
  el: FormaElementNode,
  ctx: FormaRenderContext,
  extraClass = '',
): Record<string, unknown> {
  const attrs: Record<string, unknown> = {}
  const cls: string[] = []
  if (extraClass && evalProp(el, 'unstyled', ctx) !== true) cls.push(extraClass)
  const userClass = evalProp(el, 'class', ctx) ?? evalProp(el, 'className', ctx)
  if (userClass) cls.push(String(userClass))
  if (evalProp(el, 'active', ctx)) cls.push('active')
  if (cls.length) attrs.class = cls.join(' ')

  const id = evalProp(el, 'id', ctx)
  if (id !== undefined && id !== null && id !== '') attrs.id = String(id)
  if ('controlId' in el.props) attrs['data-solid-control'] = evalProp(el, 'controlId', ctx)
  if ('dataField' in el.props) attrs['data-field'] = evalProp(el, 'dataField', ctx)
  if (evalProp(el, 'ariaInvalid', ctx)) attrs['aria-invalid'] = 'true'
  const role = evalProp(el, 'role', ctx)
  if (role) attrs.role = String(role)
  const title = evalProp(el, 'title', ctx) ?? evalProp(el, 'tooltip', ctx)
  if (title !== undefined && title !== null && title !== '') attrs.title = String(title)
  const ariaLabel = evalProp(el, 'ariaLabel', ctx)
  if (ariaLabel !== undefined && ariaLabel !== null && ariaLabel !== '') {
    attrs['aria-label'] = String(ariaLabel)
  }
  const describedBy = evalProp(el, 'ariaDescribedby', ctx)
  if ('ariaDescribedby' in el.props) attrs['aria-describedby'] = describedBy ? String(describedBy) : undefined
  if ('ariaChecked' in el.props) attrs['aria-checked'] = Boolean(evalProp(el, 'ariaChecked', ctx))
  if ('modeId' in el.props) attrs['data-mode'] = evalProp(el, 'modeId', ctx)
  const ariaPressed = evalProp(el, 'ariaPressed', ctx)
  if (ariaPressed !== undefined && ariaPressed !== null) attrs['aria-pressed'] = Boolean(ariaPressed)
  const ariaExpanded = evalProp(el, 'ariaExpanded', ctx)
  if (ariaExpanded !== undefined && ariaExpanded !== null) attrs['aria-expanded'] = Boolean(ariaExpanded)
  const ariaSelected = evalProp(el, 'ariaSelected', ctx)
  if (ariaSelected !== undefined && ariaSelected !== null) attrs['aria-selected'] = Boolean(ariaSelected)
  const ariaControls = evalProp(el, 'ariaControls', ctx)
  if (ariaControls) attrs['aria-controls'] = String(ariaControls)
  const ariaKeyshortcuts = evalProp(el, 'ariaKeyshortcuts', ctx)
  if (ariaKeyshortcuts) attrs['aria-keyshortcuts'] = String(ariaKeyshortcuts)
  const ariaHaspopup = evalProp(el, 'ariaHaspopup', ctx)
  if (ariaHaspopup) attrs['aria-haspopup'] = String(ariaHaspopup)
  const ariaLive = evalProp(el, 'ariaLive', ctx)
  if (ariaLive) attrs['aria-live'] = String(ariaLive)
  const ariaOrientation = evalProp(el, 'ariaOrientation', ctx)
  if (ariaOrientation) attrs['aria-orientation'] = String(ariaOrientation)
  if (evalProp(el, 'ariaMultiselectable', ctx)) attrs['aria-multiselectable'] = 'true'
  const ariaHidden = evalProp(el, 'ariaHidden', ctx)
  if (ariaHidden !== undefined) attrs['aria-hidden'] = String(Boolean(ariaHidden))
  const tabindex = evalProp(el, 'tabindex', ctx)
  if (tabindex !== undefined && tabindex !== null) attrs.tabindex = Number(tabindex)
  const disabled = evalProp(el, 'disabled', ctx)
  if (disabled !== undefined) attrs.disabled = Boolean(disabled)
  const marker = evalProp(el, 'dataAttribute', ctx)
  if (typeof marker === 'string' && /^[a-z][a-z0-9-]*$/.test(marker)) attrs['data-' + marker] = ''
  const testId = evalProp(el, 'testId', ctx)
  if (testId) attrs['data-testid'] = String(testId)

  attachElementStyleAndActions(el, ctx, attrs)
  return attrs
}

export function evalCompiledAst(ast: CompiledExprAst, ctx: FormaRenderContext): unknown {
  switch (ast.type) {
    case 'literal':
      return ast.value
    case 'token':
      return ctx.tokens[ast.key] ?? ''
    case 'i18n':
      return ctx.i18n[ast.key] ?? ast.key
    case 'state': {
      const head = ast.path[0]!
      const rootVal = readStateField(ctx, head)
      return ast.path.length === 1 ? rootVal : getByPathParts(rootVal, ast.path.slice(1))
    }
    case 'ident': {
      const { name, path } = ast
      if (name in ctx.locals) {
        return path.length === 0 ? ctx.locals[name] : getByPathParts(ctx.locals[name], path)
      }
      if (name in ctx.state || ctx.signals?.has(name)) {
        const rootVal = readStateField(ctx, name)
        return path.length === 0 ? rootVal : getByPathParts(rootVal, path)
      }
      if (path.length === 0) {
        if (name in ctx.i18n) return ctx.i18n[name]
        if (name in ctx.tokens) return ctx.tokens[name]
      }
      return path.length === 0 ? name : `${name}.${path.join('.')}`
    }
    case 'unary': {
      const v = evalCompiledAst(ast.arg, ctx)
      if (ast.op === '!') return !v
      if (ast.op === '-') return -Number(v)
      return +Number(v)
    }
    case 'binary': {
      if (ast.op === '||') {
        const l = evalCompiledAst(ast.left, ctx)
        return l ? l : evalCompiledAst(ast.right, ctx)
      }
      if (ast.op === '&&') {
        const l = evalCompiledAst(ast.left, ctx)
        return l ? evalCompiledAst(ast.right, ctx) : l
      }
      if (ast.op === '??') {
        const l = evalCompiledAst(ast.left, ctx)
        return l !== null && l !== undefined ? l : evalCompiledAst(ast.right, ctx)
      }
      const left = evalCompiledAst(ast.left, ctx)
      const right = evalCompiledAst(ast.right, ctx)
      switch (ast.op) {
        case '===':
        case '==':
          return left === right
        case '!==':
        case '!=':
          return left !== right
        case '>=':
          return Number(left) >= Number(right)
        case '<=':
          return Number(left) <= Number(right)
        case '>':
          return Number(left) > Number(right)
        case '<':
          return Number(left) < Number(right)
        case '+':
          if (typeof left === 'string' || typeof right === 'string') {
            return `${left ?? ''}${right ?? ''}`
          }
          return Number(left) + Number(right)
        case '-':
          return Number(left) - Number(right)
        case '*':
          return Number(left) * Number(right)
        case '/':
          return Number(left) / Number(right)
        case '%':
          return Number(left) % Number(right)
        default:
          return undefined
      }
    }
    case 'conditional':
      return evalCompiledAst(ast.test, ctx) ? evalCompiledAst(ast.consequent, ctx) : evalCompiledAst(ast.alternate, ctx)
  }
}

export function evalFormaExpr(expr: string, ctx: FormaRenderContext): unknown {
  return evalCompiledAst(compileFormaExpression(expr), ctx)
}

export function renderNodes(nodes: FormaAstNode[], ctx: FormaRenderContext): VNodeChild[] {
  const out: VNodeChild[] = []
  for (const node of nodes) {
    if (node.kind === 'let') {
      ctx.locals[node.name] = evalCompiledAst(compileFormaExpression(node.expr), ctx)
      continue
    }
    if (node.kind === 'if') {
      const cond = Boolean(evalCompiledAst(compileFormaExpression(node.condition), ctx))
      const branch = cond ? node.thenBranch : node.elseBranch
      out.push(...renderNodes(branch, ctx))
      continue
    }
    if (node.kind === 'for') {
      const rawList = evalCompiledAst(compileFormaExpression(node.listExpr), ctx)
      const list = Array.isArray(rawList) ? rawList : []
      const keyAst = node.keyExpr ? compileFormaExpression(node.keyExpr) : null
      list.forEach((item, index) => {
        const childCtx: FormaRenderContext = {
          ...ctx,
          locals: {
            ...ctx.locals,
            [node.itemVar]: item,
            ...(node.indexVar ? { [node.indexVar]: index } : {}),
          },
        }
        const itemKey = keyAst ? evalCompiledAst(keyAst, childCtx) : index
        for (const bodyNode of node.body) {
          if (bodyNode.kind === 'element') {
            out.push(renderElement(bodyNode, childCtx, renderNodes, itemKey))
          } else {
            out.push(...renderNodes([bodyNode], childCtx))
          }
        }
      })
      continue
    }
    if (node.kind === 'element') {
      out.push(renderElement(node, ctx, renderNodes))
    }
  }
  return out
}

export function syncFormaSignals(signals: Map<string, Signal<unknown>>, nextState: Record<string, unknown>): void {
  batch(() => {
    for (const key of Object.keys(nextState)) {
      const nextVal = nextState[key]
      let sig = signals.get(key)
      if (!sig) {
        sig = signal(nextVal)
        signals.set(key, sig)
      } else {
        sig.set(nextVal)
      }
    }
  })
}

export function renderFormaAst(
  ast: FormaComponentAst,
  state: Record<string, unknown>,
  locale: string,
  options: {
    signals?: Map<string, Signal<unknown>>
    slots?: Slots
    onAction?: (name: string, args: unknown[], event?: Event) => void
    onBinding?: (path: string, value: unknown) => void
  } = {},
): VNodeChild[] {
  const ctx: FormaRenderContext = {
    state,
    signals: options.signals,
    tokens: ast.tokens,
    i18n: ast.i18n[locale] ?? ast.i18n.ru ?? {},
    locals: {},
    slots: options.slots,
    onAction: options.onAction,
    onBinding: options.onBinding,
  }
  return renderNodes(ast.children, ctx)
}

export { parseFormaUi }
