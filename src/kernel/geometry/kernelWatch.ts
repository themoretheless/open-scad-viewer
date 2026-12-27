/** Watching the long operations of the geometry kernel: how far they have come, and stopping them.
 *
 * The module imports nothing. It exports one empty slot, the table `abi_host`, that the host fills with a
 * function of its own; the kernel tells it the stage of the operation and the whole percents behind it, and
 * ends the operation when the answer is 0. Without a watcher the slot stays unused.
 */

/** Is told the stage of the running operation, the whole percents behind it and how long the current kernel
 * request has been running; `false` stops that request. */
export type KernelWatcher = (stage: string, percent: number, elapsedMs: number) => boolean

/** Code of a request that its watcher has stopped. */
export const KERNEL_CANCELLED = 'NURBS_CANCELLED'
const cancelled = () => Object.assign(new Error('The operation was cancelled'), { code: KERNEL_CANCELLED })

export interface WatchedKernel {
  readonly memory: WebAssembly.Memory
  readonly abi_host: WebAssembly.Table
  abi_watch(on: number): void
}

/** Hands the imported function on as one of WebAssembly, because a table takes no other. */
const HANDOVER = Uint8Array.of(
  ...[0, 0x61, 0x73, 0x6d, 1, 0, 0, 0],
  ...[1, 8, 1, 0x60, 3, 0x7f, 0x7f, 0x7f, 1, 0x7f], // (i32, i32, i32) -> i32
  ...[2, 7, 1, 1, 0x68, 1, 0x66, 0, 0], // import "h" "f"
  ...[7, 5, 1, 1, 0x66, 0, 0], // export "f"
)

let kernel: WatchedKernel | undefined
let asks = false
let watcher: KernelWatcher | undefined
let refusal: () => Error = cancelled
/** Of the current request. */
let begun = 0
let stopped = false
/** The part of the way that the current kernel request covers. */
let part = { start: 0, width: 1 }
/** Stage names are constants of the module, so their addresses name them. */
const names = new Map<number, string>()

function tell(stage: number, length: number, percent: number): number {
  if (!watcher || !kernel) return 1
  let name = names.get(stage)
  if (name === undefined) {
    name = new TextDecoder().decode(new Uint8Array(kernel.memory.buffer, stage, length))
    names.set(stage, name)
  }
  // Once stopped, whatever the operation does instead is stopped as well.
  const whole = Math.floor(part.start * 100 + part.width * percent)
  if (!stopped) stopped = !watcher(name, whole, performance.now() - begun)
  return stopped ? 0 : 1
}

/** Before a request: tells the module whether to ask. Its slot is filled once. */
export function attachKernelWatch(instance: WatchedKernel): void {
  const ask = watcher !== undefined
  stopped = false
  if (ask) begun = performance.now()
  if (kernel !== instance) {
    if (!ask) return
    kernel = instance
    asks = false
    names.clear()
    const { exports } = new WebAssembly.Instance(new WebAssembly.Module(HANDOVER), { h: { f: tell } })
    instance.abi_host.set(0, exports.f)
  }
  if (asks !== ask) instance.abi_watch(ask ? 1 : 0)
  asks = ask
}

/** What the last request is refused with if its watcher stopped it: whatever it answered is not to be used. */
export function kernelWatchRefusal(): Error | undefined {
  return stopped ? refusal() : undefined
}

/** Sets who watches the kernel requests of this thread until the returned function is called. A request that
 * the watcher stops is refused with the error of `reason`. */
export function watchKernel(next: KernelWatcher, reason: () => Error = cancelled): () => void {
  const before = { watcher, refusal, part }
  watcher = next
  refusal = reason
  part = { start: 0, width: 1 }
  return () => {
    watcher = before.watcher
    refusal = before.refusal
    part = before.part
  }
}

/** The kernel requests that `work` makes before it returns cover the way from `start` to `end`, from 0 to 1. */
export function kernelPart<T>(start: number, end: number, work: () => T): T {
  const outer = part
  part = { start: outer.start + outer.width * start, width: outer.width * (end - start) }
  try {
    return work()
  } finally {
    part = outer
  }
}
