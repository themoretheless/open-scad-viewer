/**
 * # Svet Fine-Grained Reactive Signals & Compiled Forma AST Engine (`svet.ts`)
 */
export interface ReadonlySignal<T> {
  (): T
  readonly id: number
  readonly __svet_sig: true
  peek(): T
  dispose(): void
}
export interface Signal<T> extends ReadonlySignal<T> {
  set(value: T | ((prev: T) => T)): void
  update(updater: (prev: T) => T): void
}
export interface EffectHandle {
  readonly id: number
  run(): void
  dispose(): void
}
export interface OwnerScope {
  disposables: Array<() => void>
  children: Set<OwnerScope> | null
  parent: OwnerScope | null
  disposed: boolean
}

const STATE_CLEAN = 0,
  STATE_CHECK = 1,
  STATE_DIRTY = 2

interface ObserverNode {
  readonly kind: 'computed' | 'effect'
  readonly id: number
  state: number
  deps: Set<SignalNode<unknown> | ComputedNode<unknown>>
  cleanups: Array<() => void>
  disposed: boolean
  run(): void
}
interface SignalNode<T> {
  readonly kind: 'signal'
  readonly id: number
  value: T
  version: number
  subs: Set<ObserverNode>
  disposed: boolean
}
interface ComputedNode<T> extends ObserverNode {
  readonly kind: 'computed'
  value: T
  version: number
  initialized: boolean
  computing: boolean
  fn: () => T
  equals(a: T, b: T): boolean
  subs: Set<ObserverNode>
}
interface EffectNode extends ObserverNode {
  readonly kind: 'effect'
  fn: (onCleanupFn: (cb: () => void) => void) => void | (() => void)
  owner: OwnerScope | null
  queued: boolean
  running: boolean
  sync: boolean
  scheduler?: (() => void) | undefined
}

let nextNodeId = 1
const freeIds: number[] = []
let activeObserver: ObserverNode | null = null
let trackingEnabled = true
let currentOwner: OwnerScope | null = null
let batchDepth = 0
const pendingEffects: EffectNode[] = []
let flushing = false

const allocNodeId = (): number => freeIds.pop() ?? nextNodeId++
const releaseNodeId = (id: number): void => {
  freeIds.push(id)
}

function clearObserverDeps(observer: ObserverNode): void {
  for (const dep of observer.deps) dep.subs.delete(observer)
  observer.deps.clear()
}

function runObserverCleanups(observer: ObserverNode): void {
  if (observer.cleanups.length === 0) return
  const list = observer.cleanups.splice(0)
  for (let i = list.length - 1; i >= 0; i--) {
    try {
      list[i]!()
    } catch {
      /* continue */
    }
  }
}

function markSubscribers(subs: Set<ObserverNode>, state: number): void {
  if (subs.size === 0) return
  for (const sub of subs) {
    if (sub.disposed || sub === activeObserver) continue
    if (sub.state < state) sub.state = state
    if (sub.kind === 'computed') {
      markSubscribers((sub as ComputedNode<unknown>).subs, STATE_CHECK)
    } else {
      const eff = sub as EffectNode
      if (!eff.queued) {
        eff.queued = true
        pendingEffects.push(eff)
      }
    }
  }
}

function ensureComputedUpToDate<T>(node: ComputedNode<T>): void {
  if (node.disposed) return
  if (!node.initialized || node.state === STATE_DIRTY) {
    recomputeNode(node)
    return
  }
  if (node.state === STATE_CHECK) {
    for (const dep of node.deps) {
      if (dep.kind === 'computed') {
        ensureComputedUpToDate(dep)
        if ((node.state as number) === STATE_DIRTY) {
          recomputeNode(node)
          return
        }
      }
    }
    node.state = STATE_CLEAN
  }
}

function isEffectDirty(eff: EffectNode): boolean {
  if (eff.state === STATE_DIRTY) return true
  if (eff.state === STATE_CHECK) {
    for (const dep of eff.deps) {
      if (dep.kind === 'computed') {
        ensureComputedUpToDate(dep)
        if ((eff.state as number) === STATE_DIRTY) return true
      }
    }
    eff.state = STATE_CLEAN
  }
  return false
}

function recomputeNode<T>(node: ComputedNode<T>): void {
  if (node.computing) return
  node.computing = true
  const prevObserver = activeObserver
  const prevTracking = trackingEnabled
  clearObserverDeps(node)
  runObserverCleanups(node)
  activeObserver = node
  trackingEnabled = true
  try {
    const nextVal = node.fn()
    if (!node.initialized || !node.equals(node.value, nextVal)) {
      node.value = nextVal
      node.version++
      if (node.initialized) {
        markSubscribers(node.subs, STATE_DIRTY)
      }
      node.initialized = true
    }
    node.state = STATE_CLEAN
  } finally {
    activeObserver = prevObserver
    trackingEnabled = prevTracking
    node.computing = false
  }
}

function flushEffects(): void {
  if (flushing || batchDepth > 0) return
  flushing = true
  try {
    let iterations = 0
    while (pendingEffects.length > 0) {
      if (++iterations > 1000) {
        pendingEffects.length = 0
        throw new Error('Svet: maximum reactive effect cascade depth exceeded')
      }
      let idx = -1
      for (let i = 0; i < pendingEffects.length; i++) {
        const cand = pendingEffects[i]!
        if (cand.running) continue
        if (cand.sync) {
          if (idx < 0 || !pendingEffects[idx]!.sync || cand.id < pendingEffects[idx]!.id) {
            idx = i
          }
        } else if (idx < 0 || (!pendingEffects[idx]!.sync && cand.id < pendingEffects[idx]!.id)) {
          idx = i
        }
      }
      if (idx < 0) break
      const eff = pendingEffects.splice(idx, 1)[0]!
      eff.queued = false
      if (eff.disposed || eff.state === STATE_CLEAN) continue
      if (isEffectDirty(eff)) {
        if (eff.scheduler) eff.scheduler()
        else eff.run()
      }
    }
  } finally {
    flushing = false
  }
}

export function signal<T>(initialValue: T, equals: (a: T, b: T) => boolean = Object.is): Signal<T> {
  const node: SignalNode<T> = {
    kind: 'signal',
    id: allocNodeId(),
    value: initialValue,
    version: 0,
    subs: new Set(),
    disposed: false,
  }
  const read = (() => {
    if (!node.disposed && trackingEnabled && activeObserver) {
      node.subs.add(activeObserver)
      activeObserver.deps.add(node)
    }
    return node.value
  }) as Signal<T>

  Object.defineProperty(read, 'id', { value: node.id, enumerable: true })
  Object.defineProperty(read, '__svet_sig', { value: true })
  read.peek = () => node.value
  read.set = (nextValue: T | ((prev: T) => T)) => {
    if (node.disposed) return
    const resolved = typeof nextValue === 'function' ? (nextValue as (prev: T) => T)(node.value) : nextValue
    if (equals(node.value, resolved)) return
    node.value = resolved
    node.version++
    if (node.subs.size > 0) {
      markSubscribers(node.subs, STATE_DIRTY)
      if (batchDepth === 0) flushEffects()
    }
  }
  read.update = (updater: (prev: T) => T) => read.set(updater(node.value))
  read.dispose = () => {
    if (node.disposed) return
    node.disposed = true
    node.subs.clear()
    releaseNodeId(node.id)
  }
  return read
}

export function computed<T>(fn: () => T, equals: (a: T, b: T) => boolean = Object.is): ReadonlySignal<T> {
  const node: ComputedNode<T> = {
    kind: 'computed',
    id: allocNodeId(),
    state: STATE_DIRTY,
    deps: new Set(),
    cleanups: [],
    disposed: false,
    value: undefined as unknown as T,
    version: 0,
    initialized: false,
    computing: false,
    fn,
    equals,
    subs: new Set(),
    run: () => recomputeNode(node),
  }
  const read = (() => {
    if (!node.disposed) {
      ensureComputedUpToDate(node)
      if (trackingEnabled && activeObserver) {
        node.subs.add(activeObserver)
        activeObserver.deps.add(node)
      }
    }
    return node.value
  }) as ReadonlySignal<T>

  Object.defineProperty(read, 'id', { value: node.id, enumerable: true })
  Object.defineProperty(read, '__svet_sig', { value: true })
  read.peek = () => {
    if (!node.disposed) ensureComputedUpToDate(node)
    return node.value
  }
  read.dispose = () => {
    if (node.disposed) return
    node.disposed = true
    clearObserverDeps(node)
    runObserverCleanups(node)
    node.subs.clear()
    releaseNodeId(node.id)
  }
  return read
}

export function effect(
  fn: (onCleanupFn: (cb: () => void) => void) => void | (() => void),
  options?: { sync?: boolean; scheduler?: (() => void) | undefined },
): EffectHandle {
  const node: EffectNode = {
    kind: 'effect',
    id: allocNodeId(),
    state: STATE_DIRTY,
    deps: new Set(),
    cleanups: [],
    disposed: false,
    fn,
    owner: currentOwner,
    queued: false,
    running: false,
    sync: Boolean(options?.sync),
    scheduler: options?.scheduler,
    run() {
      if (node.disposed || node.running) return
      node.running = true
      clearObserverDeps(node)
      runObserverCleanups(node)
      const prevObserver = activeObserver
      const prevTracking = trackingEnabled
      activeObserver = node
      trackingEnabled = true
      node.state = STATE_CLEAN
      try {
        const ret = node.fn(cb => node.cleanups.push(cb))
        if (typeof ret === 'function') node.cleanups.push(ret)
      } finally {
        activeObserver = prevObserver
        trackingEnabled = prevTracking
        node.running = false
        if (batchDepth === 0 && pendingEffects.length > 0 && !flushing) {
          flushEffects()
        }
      }
    },
  }
  const handle: EffectHandle = {
    id: node.id,
    run() {
      node.run()
    },
    dispose() {
      if (node.disposed) return
      node.disposed = true
      clearObserverDeps(node)
      runObserverCleanups(node)
      releaseNodeId(node.id)
    },
  }
  if (currentOwner && !currentOwner.disposed) currentOwner.disposables.push(() => handle.dispose())
  node.run()
  return handle
}

export function batch<T>(fn: () => T): T {
  batchDepth++
  try {
    return fn()
  } finally {
    if (--batchDepth === 0) flushEffects()
  }
}

export function untrack<T>(fn: () => T): T {
  const prev = trackingEnabled
  trackingEnabled = false
  try {
    return fn()
  } finally {
    trackingEnabled = prev
  }
}

function disposeScope(scope: OwnerScope): void {
  if (scope.disposed) return
  scope.disposed = true
  if (scope.children) {
    for (const child of scope.children) disposeScope(child)
    scope.children.clear()
  }
  for (let i = scope.disposables.length - 1; i >= 0; i--) {
    try {
      scope.disposables[i]!()
    } catch {
      /* continue */
    }
  }
  scope.disposables.length = 0
  if (scope.parent?.children) {
    scope.parent.children.delete(scope)
    scope.parent = null
  }
}

export function createRoot<T>(fn: (dispose: () => void) => T): T {
  const prevOwner = currentOwner
  const scope: OwnerScope = { disposables: [], children: null, parent: prevOwner, disposed: false }
  if (prevOwner && !prevOwner.disposed) {
    if (!prevOwner.children) prevOwner.children = new Set()
    prevOwner.children.add(scope)
  }
  currentOwner = scope
  try {
    return fn(() => untrack(() => disposeScope(scope)))
  } finally {
    currentOwner = prevOwner
  }
}

export function onCleanup(cb: () => void): void {
  if (activeObserver) activeObserver.cleanups.push(cb)
  else if (currentOwner && !currentOwner.disposed) currentOwner.disposables.push(cb)
}

export { compileFormaExpression, type CompiledExprAst } from './formaExpression'
