import * as nodeModule from 'node:module'
import { inspect } from 'node:util'
import vm from 'node:vm'
import { parentPort, workerData } from 'node:worker_threads'

interface WorkerBootstrapData {
  readonly code: string
  readonly input: Record<string, unknown>
  readonly toolNames: readonly string[]
  readonly maxLogEntries: number
  readonly maxLogChars: number
  readonly maxResultBytes: number
  readonly cpuSliceMs: number
}

type SandboxRpcOp =
  'call' | 'readResource' | 'search' | 'stash_put' | 'stash_get' | 'stash_list' | 'stash_delete' | 'stash_clear'

type HostReplyMessage =
  | { readonly kind: 'reply'; readonly callId: number; readonly ok: true; readonly value: unknown }
  | {
      readonly kind: 'reply'
      readonly callId: number
      readonly ok: false
      readonly message: string
      readonly errorValue?: unknown
    }

const bootstrap = workerData as WorkerBootstrapData
const port = parentPort!
const pendingCalls = new Map<number, { resolve: (value: unknown) => void; reject: (error: Error) => void }>()
let nextCallId = 1
const logs: string[] = []
let loggedChars = 0
let logsTruncated = false

function appendLog(level: string, values: unknown[]): void {
  if (logs.length >= bootstrap.maxLogEntries || loggedChars >= bootstrap.maxLogChars) {
    logsTruncated = true
    return
  }
  const formatted = values
    .map(v => (typeof v === 'string' ? v : inspect(v, { depth: 4, maxArrayLength: 32, breakLength: 100 })))
    .join(' ')
  const prefix = level === 'log' ? '' : `[${level}] `
  const remaining = bootstrap.maxLogChars - loggedChars
  const text = `${prefix}${formatted}`
  if (text.length > remaining) {
    logs.push(text.slice(0, Math.max(0, remaining)))
    loggedChars = bootstrap.maxLogChars
    logsTruncated = true
    return
  }
  logs.push(text)
  loggedChars += text.length
}

port.on('message', (msg: HostReplyMessage) => {
  if (msg?.kind !== 'reply') return
  const entry = pendingCalls.get(msg.callId)
  if (!entry) return
  pendingCalls.delete(msg.callId)
  if (msg.ok) {
    entry.resolve(msg.value)
  } else {
    const err = Object.assign(new Error(msg.message), {
      ...(msg.errorValue !== undefined ? { toolError: msg.errorValue } : {}),
    })
    entry.reject(err)
  }
})

function requestHost(op: SandboxRpcOp, payload: Record<string, unknown>): Promise<unknown> {
  const callId = nextCallId++
  return new Promise((resolve, reject) => {
    pendingCalls.set(callId, { resolve, reject })
    port.postMessage({ kind: 'rpc', callId, op, ...payload })
  })
}

const callTool = (name: string, args: Record<string, unknown> = {}, includeAttachments = false) => {
  if (typeof name !== 'string' || name.length === 0) {
    return Promise.reject(new TypeError('Tool name must be a non-empty string'))
  }
  if (args !== undefined && (typeof args !== 'object' || args === null || Array.isArray(args))) {
    return Promise.reject(new TypeError(`Arguments for "${name}" must be a plain object`))
  }
  return requestHost('call', { name, args: args ?? {}, includeAttachments })
}

const toolsMap: Record<string, (args?: Record<string, unknown>) => Promise<unknown>> = Object.create(null)
for (const toolName of bootstrap.toolNames) {
  toolsMap[toolName] = (args: Record<string, unknown> = {}) => callTool(toolName, args, false)
}
Object.freeze(toolsMap)

const stashApi = Object.freeze({
  put: (key: string, value: unknown) => requestHost('stash_put', { key, value }),
  get: (key: string) => requestHost('stash_get', { key }),
  list: () => requestHost('stash_list', {}),
  delete: (key: string) => requestHost('stash_delete', { key }),
  clear: () => requestHost('stash_clear', {}),
})

const cadApi = Object.freeze({
  call: (name: string, args: Record<string, unknown> = {}) => callTool(name, args, false),
  callWithAttachments: (name: string, args: Record<string, unknown> = {}) => callTool(name, args, true),
  tools: toolsMap,
  stash: stashApi,
  readResource: (uri: string) => {
    if (typeof uri !== 'string' || uri.length === 0) {
      return Promise.reject(new TypeError('Resource URI must be a non-empty string'))
    }
    return requestHost('readResource', { uri })
  },
  search: (options: Record<string, unknown> = {}) => requestHost('search', { options: options ?? {} }),
})

const safeConsole = Object.freeze({
  log: (...args: unknown[]) => appendLog('log', args),
  info: (...args: unknown[]) => appendLog('info', args),
  warn: (...args: unknown[]) => appendLog('warn', args),
  error: (...args: unknown[]) => appendLog('error', args),
})

const context = vm.createContext(
  {
    cad: cadApi,
    tools: toolsMap,
    input: structuredClone(bootstrap.input ?? {}),
    console: safeConsole,
    Buffer: Object.freeze({
      from: (data: string | ArrayLike<number>, encoding?: BufferEncoding) =>
        typeof data === 'string' ? Buffer.from(data, encoding) : Buffer.from(data),
      byteLength: (data: string | Uint8Array, encoding?: BufferEncoding) => Buffer.byteLength(data, encoding),
    }),
    TextEncoder,
    TextDecoder,
    URL,
    URLSearchParams,
    structuredClone,
  },
  {
    codeGeneration: { strings: false, wasm: false },
  },
)

const nativeStripTypes = (
  nodeModule as {
    stripTypeScriptTypes?: (code: string, options?: { mode?: 'strip' | 'transform' }) => string
  }
).stripTypeScriptTypes

/** Node 20 has no built-in type stripping; the esbuild that `tsx` runs on does it there. */
async function transpileCodeModeSource(userCode: string): Promise<string> {
  const wrapped = `'use strict';\n(async () => {\n${userCode}\n})()`
  try {
    if (typeof nativeStripTypes === 'function') return nativeStripTypes(wrapped, { mode: 'strip' })
    const { transform } = await import('esbuild')
    return (await transform(wrapped, { loader: 'ts', target: 'node20' })).code
  } catch {
    return wrapped
  }
}

try {
  const executableSource = await transpileCodeModeSource(bootstrap.code)
  const script = new vm.Script(executableSource, { filename: 'codemode-script.ts' })
  const promise = script.runInContext(context, { timeout: bootstrap.cpuSliceMs }) as Promise<unknown>
  const rawResult = await promise
  const normalized = rawResult === undefined ? null : JSON.parse(JSON.stringify(rawResult))
  const serialized = JSON.stringify(normalized)
  const byteLength = Buffer.byteLength(serialized, 'utf8')
  if (byteLength > bootstrap.maxResultBytes) {
    throw new Error(`Script return value (${byteLength} bytes) exceeds limit of ${bootstrap.maxResultBytes} bytes`)
  }
  port.postMessage({ kind: 'done', ok: true, result: normalized, logs, logsTruncated })
} catch (error) {
  const message = error instanceof Error ? error.message : String(error)
  port.postMessage({ kind: 'done', ok: false, message, logs, logsTruncated })
}
