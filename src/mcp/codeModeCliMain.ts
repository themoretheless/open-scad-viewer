import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { serveStdio, StdioServerTransport } from '@modelcontextprotocol/server/stdio'
import { defaultGeometryBuildEngine } from '../kernel/geometryBuildEngine'
import { BoundedTransport, MAX_MCP_SUBSCRIPTIONS } from './boundedTransport'
import { CodeModeBackendBridge } from './codeMode/backendBridge'
import { createCodeModeMcpServer } from './codeMode/createCodeModeServer'
import { executeCodeModeScript } from './codeMode/executeSandbox'
import { createRushGraphMcpServer } from './createRushGraphServer'
import { DirectGeometrySupervisor } from './directGeometrySupervisor'
import { DuckDbModelStore } from './duckdbModelStore'
import { HeadlessGeometryService } from './geometryService'
import { limitKernelRequests } from './kernelDeadline'
import { OfficialOpenScadRuntimeSupervisor } from './officialOpenScadRuntimeService'
import { publicToolError } from './publicError'
import { MCP_TOOLSET_PROFILES, parseMcpToolsetProfiles, type McpToolsetProfile } from './toolsetProfiles'

export type CodeModeCliCommand =
  | {
      readonly kind: 'serve'
      readonly databasePath: string
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }
  | {
      readonly kind: 'search'
      readonly query?: string
      readonly domain?: McpToolsetProfile
      readonly includeSchemas: boolean
      readonly includeTypeScript: boolean
      readonly readOnlyOnly: boolean
      readonly limit: number
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }
  | {
      readonly kind: 'exec'
      readonly code: string
      readonly input?: Record<string, unknown>
      readonly timeoutMs?: number
      readonly maxToolCalls?: number
      readonly readOnly: boolean
      readonly databasePath: string
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }
  | { readonly kind: 'help' }

export function parseCodeModeCliArgs(
  argv: readonly string[],
  env: NodeJS.ProcessEnv = process.env,
  cwd = process.cwd(),
): CodeModeCliCommand {
  if (argv.includes('--help') || argv.includes('-h')) return { kind: 'help' }
  const first = argv[0]
  const subcommand =
    first === 'serve' || first === 'search' || first === 'exec'
      ? first
      : first === undefined || first.startsWith('-')
        ? 'serve'
        : null
  if (!subcommand) {
    throw new TypeError(`Unknown Code Mode subcommand "${first}". Expected serve, search, or exec.`)
  }
  const rest = first === subcommand ? argv.slice(1) : argv.slice()
  let databasePath = env.OPENSCAD_VIEWER_DUCKDB ? resolve(cwd, env.OPENSCAD_VIEWER_DUCKDB) : ':memory:'
  let rawProfiles = env.OPENSCAD_VIEWER_MCP_PROFILES
  let query: string | undefined
  let domain: McpToolsetProfile | undefined
  let includeSchemas = false
  let includeTypeScript = false
  let readOnly = false
  let limit = 25
  let inlineCode: string | undefined
  let fileCodePath: string | undefined
  let inputJson: Record<string, unknown> | undefined
  let timeoutMs: number | undefined
  let maxToolCalls: number | undefined

  for (let i = 0; i < rest.length; i++) {
    const arg = rest[i]!
    if (arg === '--memory') databasePath = ':memory:'
    else if (arg === '--db') {
      const val = rest[++i]
      if (!val) throw new TypeError('--db requires a path')
      databasePath = val === ':memory:' ? val : resolve(cwd, val)
    } else if (arg === '--profiles') {
      const val = rest[++i]
      if (!val) throw new TypeError('--profiles requires a comma-separated list or "all"')
      rawProfiles = val
    } else if (arg === '--domain') {
      const val = rest[++i]
      if (!val || !(MCP_TOOLSET_PROFILES as readonly string[]).includes(val)) {
        throw new TypeError(`--domain must be one of: ${MCP_TOOLSET_PROFILES.join(', ')}`)
      }
      domain = val as McpToolsetProfile
    } else if (arg === '--schemas') includeSchemas = true
    else if (arg === '--dts' || arg === '--typescript') includeTypeScript = true
    else if (arg === '--read-only') readOnly = true
    else if (arg === '--limit') {
      const val = Number(rest[++i])
      if (!Number.isInteger(val) || val < 1 || val > 100) throw new TypeError('--limit must be 1..100')
      limit = val
    } else if (arg === '-e' || arg === '--eval') {
      const val = rest[++i]
      if (!val) throw new TypeError(`${arg} requires JavaScript code`)
      inlineCode = val
    } else if (arg === '-f' || arg === '--file') {
      const val = rest[++i]
      if (!val) throw new TypeError(`${arg} requires a script path`)
      fileCodePath = resolve(cwd, val)
    } else if (arg === '--input') {
      const val = rest[++i]
      if (!val) throw new TypeError('--input requires a JSON object')
      const parsed = JSON.parse(val) as unknown
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        throw new TypeError('--input must be a JSON object')
      }
      inputJson = parsed as Record<string, unknown>
    } else if (arg === '--timeout-ms') {
      const val = Number(rest[++i])
      if (!Number.isInteger(val) || val < 250 || val > 30_000) throw new TypeError('--timeout-ms must be 250..30000')
      timeoutMs = val
    } else if (arg === '--max-calls') {
      const val = Number(rest[++i])
      if (!Number.isInteger(val) || val < 1 || val > 32) throw new TypeError('--max-calls must be 1..32')
      maxToolCalls = val
    } else if (subcommand === 'search' && !arg.startsWith('-') && query === undefined) {
      query = arg
    } else {
      throw new TypeError(`Unknown option: ${arg}`)
    }
  }

  const backendProfiles = rawProfiles !== undefined ? parseMcpToolsetProfiles(rawProfiles) : undefined
  if (subcommand === 'serve') {
    return { kind: 'serve', databasePath, ...(backendProfiles ? { backendProfiles } : {}) }
  }
  if (subcommand === 'search') {
    return {
      kind: 'search',
      ...(query !== undefined ? { query } : {}),
      ...(domain !== undefined ? { domain } : {}),
      includeSchemas,
      includeTypeScript,
      readOnlyOnly: readOnly,
      limit,
      ...(backendProfiles ? { backendProfiles } : {}),
    }
  }
  const code = inlineCode ?? (fileCodePath ? readFileSync(fileCodePath, 'utf8') : undefined)
  if (!code) throw new TypeError('exec requires -e "<js>" or -f <script.js>')
  return {
    kind: 'exec',
    code,
    ...(inputJson ? { input: inputJson } : {}),
    ...(timeoutMs !== undefined ? { timeoutMs } : {}),
    ...(maxToolCalls !== undefined ? { maxToolCalls } : {}),
    readOnly,
    databasePath,
    ...(backendProfiles ? { backendProfiles } : {}),
  }
}

function helpText(): string {
  return `OpenSCAD Viewer Code Mode (standalone sandboxed server + CLI)

Usage:
  npm run --silent codemode -- [serve] [--memory | --db PATH] [--profiles LIST]
  npm run --silent codemode -- search [QUERY] [--domain DOMAIN] [--schemas] [--read-only] [--limit N]
  npm run --silent codemode -- exec (-e CODE | -f FILE) [--input JSON] [--read-only] [--timeout-ms MS] [--max-calls N]

Domains: ${MCP_TOOLSET_PROFILES.join(', ')}
`
}

async function runOneShotCli(cmd: Exclude<CodeModeCliCommand, { kind: 'serve' | 'help' }>): Promise<void> {
  const store = await DuckDbModelStore.open(cmd.kind === 'exec' ? cmd.databasePath : ':memory:')
  const runtime = new DirectGeometrySupervisor()
  const officialRuntime = new OfficialOpenScadRuntimeSupervisor()
  const geometry = new HeadlessGeometryService(defaultGeometryBuildEngine, runtime)
  const backend = createRushGraphMcpServer({
    store,
    geometry,
    officialRuntime,
    localEditor: true,
    ...(cmd.backendProfiles ? { toolsetProfiles: cmd.backendProfiles } : {}),
  })
  const bridge = await CodeModeBackendBridge.connect(backend)
  try {
    if (cmd.kind === 'search') {
      const out = await bridge.searchCatalog({
        query: cmd.query,
        domain: cmd.domain,
        includeSchemas: cmd.includeSchemas,
        includeTypeScript: cmd.includeTypeScript,
        readOnlyOnly: cmd.readOnlyOnly,
        limit: cmd.limit,
      })
      process.stdout.write(`${JSON.stringify(out, null, 2)}\n`)
      return
    }
    const executed = await executeCodeModeScript(bridge, {
      code: cmd.code,
      input: cmd.input,
      timeoutMs: cmd.timeoutMs,
      maxToolCalls: cmd.maxToolCalls,
      readOnly: cmd.readOnly,
    })
    process.stdout.write(
      `${JSON.stringify(
        {
          ok: true,
          result: executed.result,
          logs: executed.logs,
          logs_truncated: executed.logs_truncated,
          tool_calls: executed.tool_calls,
          attachments: executed.attachments,
          duration_ms: executed.duration_ms,
        },
        null,
        2,
      )}\n`,
    )
  } finally {
    await Promise.allSettled([bridge.close(), runtime.close(), officialRuntime.close()])
    await store.close()
  }
}

export async function runCodeModeStdioServer(options: {
  databasePath: string
  backendProfiles?: ReadonlySet<McpToolsetProfile>
}): Promise<{ close(): Promise<void> }> {
  const store = await DuckDbModelStore.open(options.databasePath)
  const runtime = new DirectGeometrySupervisor()
  const officialRuntime = new OfficialOpenScadRuntimeSupervisor()
  const geometry = new HeadlessGeometryService(defaultGeometryBuildEngine, runtime)
  const transport = new BoundedTransport(new StdioServerTransport())
  const codeMode = await createCodeModeMcpServer({
    store,
    geometry,
    officialRuntime,
    localEditor: true,
    ...(options.backendProfiles ? { backendProfiles: options.backendProfiles } : {}),
    onRequestSettled: requestId => transport.settleRequest(requestId),
    onRequestCancelled: requestId => transport.cancelRequest(requestId),
  })
  const handle = serveStdio(() => codeMode.server, {
    transport,
    maxSubscriptions: MAX_MCP_SUBSCRIPTIONS,
    onerror: err => {
      console.error('Code Mode transport error:', err)
      process.exitCode = 1
    },
  })
  let closePromise: Promise<void> | null = null
  const close = () => {
    closePromise ??= (async () => {
      await Promise.allSettled([handle.close(), codeMode.close(), runtime.close(), officialRuntime.close()])
      await store.close()
    })()
    return closePromise
  }
  console.error(`OpenSCAD Viewer Code Mode server ready (DuckDB: ${options.databasePath})`)
  return { close }
}

export async function main(): Promise<void> {
  process.stdout.on('error', (err: NodeJS.ErrnoException) => {
    if (err.code === 'EPIPE') return
    throw err
  })
  let command: CodeModeCliCommand
  try {
    command = parseCodeModeCliArgs(process.argv.slice(2))
  } catch (error) {
    console.error(error instanceof Error ? error.message : error)
    console.error(helpText())
    process.exitCode = 2
    return
  }
  if (command.kind === 'help') {
    process.stdout.write(helpText())
    return
  }
  limitKernelRequests()
  if (command.kind === 'serve') {
    try {
      const running = await runCodeModeStdioServer(command)
      let stopping = false
      const stop = () => {
        if (stopping) return
        stopping = true
        void running.close().finally(() => process.stdin.destroy())
      }
      process.once('SIGINT', stop)
      process.once('SIGTERM', stop)
      process.stdin.once('end', stop)
      process.stdin.once('close', stop)
    } catch (error) {
      console.error('Could not start Code Mode server:', error)
      process.exitCode = 1
    }
    return
  }
  try {
    await runOneShotCli(command)
  } catch (error) {
    const mapped = publicToolError(error)
    process.stdout.write(`${JSON.stringify({ ok: false, error: mapped.error }, null, 2)}\n`)
    process.exitCode = 1
  }
}

export function isDirectEntry(metaUrl: string): boolean {
  return process.argv[1] !== undefined && fileURLToPath(metaUrl) === resolve(process.argv[1])
}
