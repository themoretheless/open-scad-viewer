import { Worker } from 'node:worker_threads'
import { GeometryDeadlineExceededError } from '../geometryService'
import { InvalidToolInputError } from '../publicError'
import type { McpToolsetProfile } from '../toolsetProfiles'
import type { CodeModeBackendBridge } from './backendBridge'
import {
  CODE_MODE_DEFAULT_TIMEOUT_MS,
  CODE_MODE_DEFAULT_TOOL_CALLS,
  CODE_MODE_MAX_CODE_CHARS,
  CODE_MODE_MAX_LOG_CHARS,
  CODE_MODE_MAX_LOG_ENTRIES,
  CODE_MODE_MAX_RESULT_BYTES,
  CODE_MODE_MAX_TIMEOUT_MS,
  CODE_MODE_MAX_TOOL_CALLS,
  CODE_MODE_WORKER_JOIN_TIMEOUT_MS,
  type CodeModeAttachmentSummary,
  type CodeModeExecuteOptions,
  type CodeModeExecuteResult,
  type CodeModeRawAttachment,
  type CodeModeToolCallTrace,
} from './types'

interface WorkerRpcMessage {
  readonly kind: 'rpc'
  readonly callId: number
  readonly op: 'call' | 'readResource' | 'search'
  readonly name?: string
  readonly args?: Record<string, unknown>
  readonly uri?: string
  readonly options?: Record<string, unknown>
}

interface WorkerDoneMessage {
  readonly kind: 'done'
  readonly ok: boolean
  readonly result?: unknown
  readonly message?: string
  readonly logs: readonly string[]
  readonly logsTruncated: boolean
}

type WorkerOutboundMessage = WorkerRpcMessage | WorkerDoneMessage

interface RpcDispatchContext {
  readonly bridge: CodeModeBackendBridge
  readonly worker: Worker
  readonly maxToolCalls: number
  readonly readOnly?: boolean | undefined
  readonly signal: AbortSignal
  readonly traces: CodeModeToolCallTrace[]
  readonly attachments: CodeModeAttachmentSummary[]
  readonly rawAttachments: CodeModeRawAttachment[]
  callCounter: number
}

async function terminateWorkerBounded(worker: Worker): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined
  try {
    await Promise.race([
      worker.terminate(),
      new Promise<void>((_, reject) => {
        timer = setTimeout(() => {
          worker.unref()
          reject(new Error('Code Mode sandbox worker join timed out'))
        }, CODE_MODE_WORKER_JOIN_TIMEOUT_MS)
      }),
    ])
  } finally {
    clearTimeout(timer)
  }
}

function extractPublicErrorMessage(value: unknown, fallbackTool: string): string {
  if (value && typeof value === 'object') {
    const err = (value as { error?: { code?: unknown; message?: unknown } }).error
    if (err && typeof err.message === 'string') {
      return typeof err.code === 'string' ? `[${err.code}] ${err.message}` : err.message
    }
  }
  return `Tool "${fallbackTool}" returned an error`
}

async function dispatchWorkerRpc(ctx: RpcDispatchContext, msg: WorkerRpcMessage): Promise<void> {
  const stepStarted = performance.now()
  ctx.callCounter++
  const step = ctx.callCounter
  if (step > ctx.maxToolCalls) {
    ctx.worker.postMessage({
      kind: 'reply',
      callId: msg.callId,
      ok: false,
      message: `Exceeded maxToolCalls budget (${ctx.maxToolCalls}). Batch or simplify your loop.`,
    })
    return
  }
  try {
    if (msg.op === 'call') {
      const outcome = await ctx.bridge.invokeTool(msg.name ?? '', msg.args ?? {}, {
        readOnly: ctx.readOnly,
        signal: ctx.signal,
      })
      ctx.traces.push({
        step,
        tool: msg.name ?? '',
        duration_ms: Math.round(performance.now() - stepStarted),
        ok: outcome.ok,
        ...(outcome.errorCode ? { error_code: outcome.errorCode } : {}),
      })
      if (ctx.attachments.length + outcome.attachments.length <= 16) {
        ctx.attachments.push(...outcome.attachments)
        ctx.rawAttachments.push(...outcome.rawAttachments)
      }
      ctx.worker.postMessage(
        outcome.ok
          ? { kind: 'reply', callId: msg.callId, ok: true, value: outcome.value }
          : {
              kind: 'reply',
              callId: msg.callId,
              ok: false,
              message: extractPublicErrorMessage(outcome.value, msg.name ?? ''),
              errorValue: outcome.value,
            },
      )
      return
    }
    if (msg.op === 'readResource') {
      const content = await ctx.bridge.readResource(msg.uri ?? '', ctx.signal)
      ctx.traces.push({
        step,
        tool: `resource:${msg.uri ?? ''}`,
        duration_ms: Math.round(performance.now() - stepStarted),
        ok: true,
      })
      ctx.worker.postMessage({ kind: 'reply', callId: msg.callId, ok: true, value: content })
      return
    }
    const rawOpts = msg.options ?? {}
    const found = await ctx.bridge.searchCatalog(
      {
        query: typeof rawOpts.query === 'string' ? rawOpts.query : undefined,
        domain: typeof rawOpts.domain === 'string' ? (rawOpts.domain as McpToolsetProfile) : undefined,
        readOnlyOnly: ctx.readOnly ? true : Boolean(rawOpts.read_only_only ?? rawOpts.readOnlyOnly),
        includeSchemas: Boolean(rawOpts.include_schemas ?? rawOpts.includeSchemas),
        limit: typeof rawOpts.limit === 'number' ? rawOpts.limit : undefined,
      },
      ctx.signal,
    )
    ctx.traces.push({
      step,
      tool: 'cad.search',
      duration_ms: Math.round(performance.now() - stepStarted),
      ok: true,
    })
    ctx.worker.postMessage({ kind: 'reply', callId: msg.callId, ok: true, value: found })
  } catch (error) {
    ctx.traces.push({
      step,
      tool: msg.op === 'call' ? (msg.name ?? '') : msg.op,
      duration_ms: Math.round(performance.now() - stepStarted),
      ok: false,
    })
    ctx.worker.postMessage({
      kind: 'reply',
      callId: msg.callId,
      ok: false,
      message: error instanceof Error ? error.message : String(error),
    })
  }
}

/**
 * Execute an untrusted JavaScript orchestration snippet inside a disposable
 * `node:vm` + Worker sandbox with strict wall-clock, memory, and call-count budgets.
 */
export async function executeCodeModeScript(
  bridge: CodeModeBackendBridge,
  options: CodeModeExecuteOptions,
): Promise<CodeModeExecuteResult> {
  if (typeof options.code !== 'string' || options.code.trim().length === 0) {
    throw new InvalidToolInputError('Code Mode script must be a non-empty string.')
  }
  if (options.code.length > CODE_MODE_MAX_CODE_CHARS) {
    throw new InvalidToolInputError(`Code Mode script exceeds ${CODE_MODE_MAX_CODE_CHARS} characters.`)
  }
  if (options.signal?.aborted) throw new DOMException('Cancelled', 'AbortError')

  const timeoutMs = Math.min(Math.max(options.timeoutMs ?? CODE_MODE_DEFAULT_TIMEOUT_MS, 250), CODE_MODE_MAX_TIMEOUT_MS)
  const maxToolCalls = Math.min(
    Math.max(options.maxToolCalls ?? CODE_MODE_DEFAULT_TOOL_CALLS, 1),
    CODE_MODE_MAX_TOOL_CALLS,
  )
  const rawTools = await bridge.listToolsRaw(options.signal)
  const toolNames = rawTools
    .filter(tool => !options.readOnly || tool.annotations?.readOnlyHint === true)
    .map(tool => tool.name)

  const startedAt = performance.now()
  const controller = new AbortController()
  const onParentAbort = () => controller.abort()
  options.signal?.addEventListener('abort', onParentAbort, { once: true })

  const worker = new Worker(new URL('./sandbox.worker.mjs', import.meta.url), {
    execArgv: [],
    env: {},
    stdout: true,
    stderr: true,
    resourceLimits: { maxOldGenerationSizeMb: 128, maxYoungGenerationSizeMb: 32, stackSizeMb: 8 },
    workerData: {
      code: options.code,
      input: options.input ?? {},
      toolNames,
      maxLogEntries: CODE_MODE_MAX_LOG_ENTRIES,
      maxLogChars: CODE_MODE_MAX_LOG_CHARS,
      maxResultBytes: CODE_MODE_MAX_RESULT_BYTES,
      cpuSliceMs: Math.min(timeoutMs, 5_000),
    },
  })
  worker.stdout?.resume()
  worker.stderr?.resume()

  const dispatchCtx: RpcDispatchContext = {
    bridge,
    worker,
    maxToolCalls,
    readOnly: options.readOnly,
    signal: controller.signal,
    traces: [],
    attachments: [],
    rawAttachments: [],
    callCounter: 0,
  }
  let deadlineTimer: ReturnType<typeof setTimeout> | undefined

  try {
    const done = await new Promise<WorkerDoneMessage>((resolve, reject) => {
      const onCancel = () => reject(new DOMException('Cancelled', 'AbortError'))
      controller.signal.addEventListener('abort', onCancel, { once: true })
      deadlineTimer = setTimeout(() => {
        controller.abort()
        reject(new GeometryDeadlineExceededError(timeoutMs))
      }, timeoutMs)
      worker.on('message', (raw: WorkerOutboundMessage) => {
        if (raw?.kind === 'rpc') void dispatchWorkerRpc(dispatchCtx, raw)
        else if (raw?.kind === 'done') resolve(raw)
      })
      worker.once('error', reject)
      worker.once('exit', code => {
        reject(new InvalidToolInputError(`Code Mode sandbox worker exited unexpectedly (code ${code}).`))
      })
    })
    if (!done.ok) {
      throw new InvalidToolInputError(`Code Mode execution error: ${done.message ?? 'Unknown script failure'}`, {
        nextAction: 'Inspect the script syntax or tool arguments via cad_code_search(include_schemas: true) and retry.',
      })
    }
    return {
      result: done.result ?? null,
      logs: done.logs,
      logs_truncated: done.logsTruncated,
      tool_calls: dispatchCtx.traces,
      attachments: dispatchCtx.attachments,
      raw_attachments: dispatchCtx.rawAttachments,
      duration_ms: Math.round(performance.now() - startedAt),
    }
  } finally {
    clearTimeout(deadlineTimer)
    options.signal?.removeEventListener('abort', onParentAbort)
    controller.abort()
    await terminateWorkerBounded(worker)
  }
}
