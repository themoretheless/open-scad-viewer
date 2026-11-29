/**
 * # Svet Renderer Props, Directives & VNode Normalization (`svet-props.ts`)
 *
 * VNode normalization, template ref assignment, directive hook invocation,
 * and component props/attrs/emits splitting for the Svet renderer.
 */
import { untrack } from './svet'
import { isRef } from './svet-reactivity'
import {
  Fragment,
  createCommentVNode,
  createTextVNode,
  createVNode,
  isVNode,
  type SvetComponentInstance,
  type SvetVNode,
} from './svet-vnode'

const camelizeCache = new Map<string, string>()
export function camelize(str: string): string {
  let res = camelizeCache.get(str)
  if (res === undefined) {
    res = str.includes('-') ? str.replace(/-(\w)/g, (_, c) => (c ? c.toUpperCase() : '')) : str
    camelizeCache.set(str, res)
  }
  return res
}

const hyphenateCache = new Map<string, string>()
export function hyphenate(str: string): string {
  let res = hyphenateCache.get(str)
  if (res === undefined) {
    res = str.replace(/\B([A-Z])/g, '-$1').toLowerCase()
    hyphenateCache.set(str, res)
  }
  return res
}

const capitalizeCache = new Map<string, string>()
export function capitalize(str: string): string {
  let res = capitalizeCache.get(str)
  if (res === undefined) {
    res = str ? str.charAt(0).toUpperCase() + str.slice(1) : ''
    capitalizeCache.set(str, res)
  }
  return res
}

export const toHandlerKey = (str: string): string => (str ? `on${capitalize(str)}` : '')
export const isReservedPropKey = (key: string): boolean =>
  key === 'key' || key === 'ref' || key === 'ref_for' || key === 'ref_key'

export function createRefUnwrapProxy<T extends object>(target: T): T {
  return new Proxy(target, {
    get(obj, key, receiver) {
      const val = Reflect.get(obj, key, receiver)
      return isRef(val) ? val.value : val
    },
    set(obj, key, value, receiver) {
      const cur = Reflect.get(obj, key, receiver)
      if (isRef(cur) && !isRef(value)) {
        cur.value = value
        return true
      }
      return Reflect.set(obj, key, value, receiver)
    },
  })
}

export function syncReactiveRecord(
  current: Record<string, unknown>,
  next: Record<string, unknown>,
  notifyOnMutate = true,
): boolean {
  let changed = false
  for (const k of Object.keys(next)) {
    if (!Object.is(current[k], next[k])) {
      current[k] = next[k]
      if (notifyOnMutate) changed = true
    }
  }
  for (const k of Object.keys(current)) {
    if (!(k in next)) {
      delete current[k]
      changed = true
    }
  }
  return changed
}

export function cloneVNode(vnode: SvetVNode): SvetVNode {
  return {
    ...vnode,
    props: vnode.props ? { ...vnode.props } : null,
    children: Array.isArray(vnode.children) ? vnode.children.slice() : vnode.children,
  }
}

export function normalizeVNode(child: unknown): SvetVNode {
  if (child == null || typeof child === 'boolean') return createCommentVNode()
  if (Array.isArray(child)) return createVNode(Fragment, null, child.slice())
  if (isVNode(child)) return child.el === null ? child : cloneVNode(child)
  return createTextVNode(String(child))
}

export function normalizeChildrenArray(children: unknown): SvetVNode[] {
  if (children == null) return []
  const rawList: unknown[] = Array.isArray(children) ? children : [children]
  const out: SvetVNode[] = new Array(rawList.length)
  for (let i = 0; i < rawList.length; i++) out[i] = normalizeVNode(rawList[i])
  return out
}

export { isSameVNodeType, patchKeyedVNodeChildren } from './svet-keyed-children'


export function setTemplateRef(rawRef: unknown, value: unknown): void {
  if (!rawRef) return
  if (value && typeof value === 'object' && '__svet_asyncInnerRef' in value) {
    value = value.__svet_asyncInnerRef
  }
  const refRecord = rawRef as { ref?: unknown; owner?: SvetComponentInstance | null }
  const refTarget = refRecord.ref !== undefined ? refRecord.ref : rawRef
  const owner = refRecord.owner
  if (typeof refTarget === 'function') {
    refTarget(value, owner?.setupState || {})
  } else if (isRef(refTarget)) {
    refTarget.value = value
  } else if (typeof refTarget === 'string' && owner?.setupState) {
    const targetRef = owner.setupState[refTarget]
    if (isRef(targetRef)) targetRef.value = value
    else if (refTarget in owner.setupState) owner.setupState[refTarget] = value
  }
}

export function invokeDirectiveHook(
  vnode: SvetVNode,
  prevVNode: SvetVNode | null,
  name: 'created' | 'beforeMount' | 'mounted' | 'beforeUpdate' | 'updated' | 'beforeUnmount' | 'unmounted',
): void {
  const bindings = vnode.dirs
  if (!bindings) return
  for (let i = 0; i < bindings.length; i++) {
    const binding = bindings[i]!
    if (prevVNode?.dirs?.[i]) binding.oldValue = prevVNode.dirs[i]!.value
    const hook = binding.dir[name]
    if (hook) untrack(() => hook(vnode.el, binding, vnode, prevVNode!))
  }
}

interface NormalizedPropsMeta {
  declaredKeys: Set<string>
  defaults: Record<string, unknown>
  booleanKeys: Set<string>
}
const propsOptionsCache = new WeakMap<object, NormalizedPropsMeta>()

export function normalizePropsOptions(rawOptions: unknown): NormalizedPropsMeta {
  if (rawOptions && typeof rawOptions === 'object') {
    const cached = propsOptionsCache.get(rawOptions)
    if (cached) return cached
  }
  const declaredKeys = new Set<string>()
  const defaults: Record<string, unknown> = {}
  const booleanKeys = new Set<string>()

  if (!rawOptions) return { declaredKeys, defaults, booleanKeys }
  if (Array.isArray(rawOptions)) {
    for (const k of rawOptions) {
      if (typeof k === 'string') declaredKeys.add(camelize(k))
    }
    const res = { declaredKeys, defaults, booleanKeys }
    propsOptionsCache.set(rawOptions, res)
    return res
  }
  if (typeof rawOptions === 'object') {
    for (const key of Object.keys(rawOptions)) {
      const camelKey = camelize(key)
      declaredKeys.add(camelKey)
      const opt: unknown = (rawOptions as Record<string, unknown>)[key]
      if (opt && typeof opt === 'object' && !Array.isArray(opt)) {
        if ('default' in opt) defaults[camelKey] = opt.default
        const optType = (opt as { type?: unknown }).type
        const types: unknown[] = Array.isArray(optType) ? optType : [optType]
        if (types.includes(Boolean)) booleanKeys.add(camelKey)
      } else if (opt === Boolean || (Array.isArray(opt) && opt.includes(Boolean))) {
        booleanKeys.add(camelKey)
      }
    }
    const res = { declaredKeys, defaults, booleanKeys }
    propsOptionsCache.set(rawOptions, res)
    return res
  }
  return { declaredKeys, defaults, booleanKeys }
}

const emitsOptionsCache = new WeakMap<object, Set<string>>()

export function normalizeEmitsOptions(rawEmits: unknown): Set<string> {
  if (rawEmits && typeof rawEmits === 'object') {
    const cached = emitsOptionsCache.get(rawEmits)
    if (cached) return cached
  }
  const declared = new Set<string>()
  if (!rawEmits) return declared
  if (Array.isArray(rawEmits)) {
    for (const e of rawEmits as string[]) declared.add(e)
  } else if (typeof rawEmits === 'object') {
    for (const e of Object.keys(rawEmits)) declared.add(e)
  }
  if (rawEmits && typeof rawEmits === 'object') {
    emitsOptionsCache.set(rawEmits, declared)
  }
  return declared
}

export function splitPropsAndAttrs(
  type: { props?: unknown; emits?: unknown },
  rawProps: Record<string, unknown> | null,
  emitFn: (event: string, ...args: unknown[]) => void,
): { propsValues: Record<string, unknown>; attrsValues: Record<string, unknown> } {
  const { declaredKeys, defaults, booleanKeys } = normalizePropsOptions(type.props)
  const declaredEmits = normalizeEmitsOptions(type.emits)
  const hasDeclaredProps = Boolean(type.props)

  const propsValues: Record<string, unknown> = {}
  const attrsValues: Record<string, unknown> = {}

  for (const key of declaredKeys) {
    if (key in defaults) {
      const def = defaults[key]
      propsValues[key] = typeof def === 'function' ? def() : def
    } else if (booleanKeys.has(key)) {
      propsValues[key] = false
    } else {
      propsValues[key] = undefined
    }
  }

  if (rawProps) {
    for (const rawKey of Object.keys(rawProps)) {
      if (isReservedPropKey(rawKey)) continue
      const val = rawProps[rawKey]
      const camelKey = camelize(rawKey)
      if (hasDeclaredProps) {
        if (declaredKeys.has(camelKey)) {
          if (booleanKeys.has(camelKey) && (val === '' || val === camelKey || val === rawKey)) {
            propsValues[camelKey] = true
          } else if (val === undefined && camelKey in defaults) {
            const def = defaults[camelKey]
            propsValues[camelKey] = typeof def === 'function' ? def() : def
          } else {
            propsValues[camelKey] = val
          }
        } else {
          const isUpdateListener = rawKey.startsWith('onUpdate:') && declaredKeys.has(camelize(rawKey.slice(9)))
          if (isUpdateListener) {
            propsValues[rawKey] = val
            const camelUpdate = `onUpdate:${camelize(rawKey.slice(9))}`
            if (camelUpdate !== rawKey) propsValues[camelUpdate] = val
          }
          const isDeclaredEmit =
            isUpdateListener ||
            (rawKey.startsWith('on') &&
              (declaredEmits.has(rawKey.slice(2, 3).toLowerCase() + rawKey.slice(3)) ||
                declaredEmits.has(camelize(rawKey.slice(2, 3).toLowerCase() + rawKey.slice(3)))))
          if (!isDeclaredEmit) {
            attrsValues[rawKey] = val
          }
        }
      } else {
        propsValues[camelKey] = val
        attrsValues[rawKey] = val
      }
    }
  }

  Object.defineProperty(propsValues, '__svet_emit', {
    value: emitFn,
    enumerable: false,
    configurable: true,
  })
  return { propsValues, attrsValues }
}

export function resolveTransitionChild(vnode: SvetVNode): SvetVNode {
  const raw: unknown = vnode.children
  const slotDefault = raw && typeof raw === 'object' ? (raw as { default?: unknown }).default : undefined
  if (typeof slotDefault === 'function') {
    const res: unknown = (raw as { default: () => unknown }).default()
    if (Array.isArray(res)) {
      return res.length === 1 ? normalizeVNode(res[0]) : createVNode(Fragment, null, res)
    }
    return normalizeVNode(res)
  }
  if (Array.isArray(raw)) {
    return raw.length === 1 ? normalizeVNode(raw[0]) : createVNode(Fragment, null, raw)
  }
  return normalizeVNode(raw)
}

export function resolveTeleportTarget<HostElement = unknown>(
  to: unknown,
  fallback: HostElement,
  querySelector?: (selector: string) => HostElement | null,
): HostElement {
  if (typeof to === 'string') {
    if (querySelector) return querySelector(to) ?? fallback
    if (typeof document !== 'undefined' && typeof document.querySelector === 'function') {
      const found = document.querySelector(to)
      if (found) return found as unknown as HostElement
    }
  } else if (to && typeof to === 'object') {
    return to as HostElement
  }
  return fallback
}

export function patchElementProps<HostElement = unknown>(
  el: HostElement,
  n1: SvetVNode,
  n2: SvetVNode,
  namespace: string | undefined,
  hostPatchProp: (el: HostElement, key: string, prevValue: unknown, nextValue: unknown, namespace?: string) => void,
): void {
  const oldProps = n1.props || {}
  const newProps = n2.props || {}
  if (oldProps === newProps) return
  const patchFlag = n2.patchFlag ?? 0
  const dynamicProps = n2.dynamicProps

  if (dynamicProps && (patchFlag & 16) === 0) {
    for (let i = 0; i < dynamicProps.length; i++) {
      const key = dynamicProps[i]!
      const prev = oldProps[key]
      const next = newProps[key]
      if (next !== prev || key === 'value' || key === 'checked' || key === 'selected') {
        hostPatchProp(el, key, prev, next, namespace)
      }
    }
    if (patchFlag & 2 && oldProps.class !== newProps.class) {
      hostPatchProp(el, 'class', oldProps.class, newProps.class, namespace)
    }
    if (patchFlag & 4 && oldProps.style !== newProps.style) {
      hostPatchProp(el, 'style', oldProps.style, newProps.style, namespace)
    }
    return
  }
  if (patchFlag === 2) {
    if (oldProps.class !== newProps.class) hostPatchProp(el, 'class', oldProps.class, newProps.class, namespace)
    return
  }
  if (patchFlag === 4) {
    if (oldProps.style !== newProps.style) hostPatchProp(el, 'style', oldProps.style, newProps.style, namespace)
    return
  }
  if (patchFlag === 1 || patchFlag === -1) return

  for (const key of Object.keys(newProps)) {
    if (isReservedPropKey(key)) continue
    const next = newProps[key]
    const prev = oldProps[key]
    if (next !== prev || key === 'value' || key === 'checked' || key === 'selected') {
      hostPatchProp(el, key, prev, next, namespace)
    }
  }
  for (const key of Object.keys(oldProps)) {
    if (isReservedPropKey(key)) continue
    if (!(key in newProps)) hostPatchProp(el, key, oldProps[key], null, namespace)
  }
}
