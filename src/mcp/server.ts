#!/usr/bin/env node
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { serveStdio, StdioServerTransport } from '@modelcontextprotocol/server/stdio'
import { defaultGeometryBuildEngine } from '../kernel/geometryBuildEngine'
import { BoundedTransport, MAX_MCP_SUBSCRIPTIONS } from './boundedTransport'
import { createRushGraphMcpServer as createOpenScadMcpServer } from './createRushGraphServer'
import { DirectGeometrySupervisor } from './directGeometrySupervisor'
import { DuckDbModelStore } from './duckdbModelStore'
import { HeadlessGeometryService, type McpGeometryBuildRuntime } from './geometryService'
import type { ModelStore } from './modelStore'
import {
  OfficialOpenScadRuntimeSupervisor,
  type OfficialOpenScadRuntimeService,
} from './officialOpenScadRuntimeService'
import { MCP_TOOLSET_PROFILES, parseMcpToolsetProfiles, type McpToolsetProfile } from './toolsetProfiles'

export interface McpCliOptions {
  databasePath: string
  showHelp: boolean
  toolsetProfiles?: ReadonlySet<McpToolsetProfile>
}

interface ClosableModelStore extends ModelStore {
  close(): Promise<void>
}

interface ClosableGeometryRuntime extends McpGeometryBuildRuntime {
  close(): Promise<void>
}

export interface RunMcpServerDependencies {
  openStore(databasePath: string): Promise<ClosableModelStore>
  createGeometryRuntime(): ClosableGeometryRuntime
  createOfficialRuntime(): OfficialOpenScadRuntimeService
  createTransport(): BoundedTransport
  startServer: typeof serveStdio
}

const defaultDependencies: RunMcpServerDependencies = {
  openStore: databasePath => DuckDbModelStore.open(databasePath),
  createGeometryRuntime: () => new DirectGeometrySupervisor(),
  createOfficialRuntime: () => new OfficialOpenScadRuntimeSupervisor(),
  createTransport: () => new BoundedTransport(new StdioServerTransport()),
  startServer: serveStdio,
}

export function parseMcpCliOptions(
  argv: string[],
  environment: NodeJS.ProcessEnv = process.env,
  cwd = process.cwd(),
): McpCliOptions {
  let databasePath = environment.OPENSCAD_VIEWER_DUCKDB
    ? resolve(cwd, environment.OPENSCAD_VIEWER_DUCKDB)
    : resolve(cwd, '.open-scad-viewer.duckdb')
  let showHelp = false
  let rawProfiles = environment.OPENSCAD_VIEWER_MCP_PROFILES

  for (let index = 0; index < argv.length; index++) {
    const argument = argv[index]
    if (argument === '--memory') {
      databasePath = ':memory:'
    } else if (argument === '--db') {
      const value = argv[++index]
      if (!value) throw new TypeError('--db requires a file path')
      databasePath = value === ':memory:' ? value : resolve(cwd, value)
    } else if (argument === '--profiles') {
      const value = argv[++index]
      if (!value) throw new TypeError('--profiles requires a comma-separated list or "all"')
      rawProfiles = value
    } else if (argument === '--help' || argument === '-h') {
      showHelp = true
    } else {
      throw new TypeError(`Unknown argument: ${argument}`)
    }
  }
  const toolsetProfiles = rawProfiles !== undefined ? parseMcpToolsetProfiles(rawProfiles) : undefined
  return {
    databasePath,
    showHelp,
    ...(toolsetProfiles !== undefined ? { toolsetProfiles } : {}),
  }
}

function helpText(): string {
  return `OpenSCAD Viewer MCP server

Usage: npm run --silent mcp -- [--db PATH | --memory] [--profiles LIST]

Options:
  --db PATH        DuckDB file (default: .open-scad-viewer.duckdb)
  --memory         Use an ephemeral in-memory DuckDB database
  --profiles LIST  "all" (default) or comma-separated: ${MCP_TOOLSET_PROFILES.join(',')}
  -h, --help       Show this help

Environment:
  OPENSCAD_VIEWER_DUCKDB        Alternate DuckDB path
  OPENSCAD_VIEWER_MCP_PROFILES  Default --profiles value
`
}

export async function runMcpServer(
  options: McpCliOptions,
  dependencyOverrides: Partial<RunMcpServerDependencies> = {},
): Promise<{ close(): Promise<void> }> {
  const dependencies = { ...defaultDependencies, ...dependencyOverrides }
  const store = await dependencies.openStore(options.databasePath)
  let runtime: ClosableGeometryRuntime | null = null
  let officialRuntime: OfficialOpenScadRuntimeService | null = null
  let transport: BoundedTransport | null = null
  let handle: ReturnType<typeof serveStdio> | null = null
  let closePromise: Promise<void> | null = null
  const close = () => {
    closePromise ??= (async () => {
      const hostResults = await Promise.allSettled([
        handle?.close() ?? transport?.close() ?? Promise.resolve(),
        runtime?.close() ?? Promise.resolve(),
        officialRuntime?.close() ?? Promise.resolve(),
      ])
      const storeResult = await Promise.allSettled([store.close()])
      const errors = [...hostResults, ...storeResult]
        .filter((result): result is PromiseRejectedResult => result.status === 'rejected')
        .map(result => result.reason)
      if (errors.length) throw new AggregateError(errors, 'MCP server shutdown failed')
    })()
    return closePromise
  }
  try {
    runtime = dependencies.createGeometryRuntime()
    const activeOfficialRuntime = dependencies.createOfficialRuntime()
    officialRuntime = activeOfficialRuntime
    const geometry = new HeadlessGeometryService(defaultGeometryBuildEngine, runtime)
    const activeTransport = dependencies.createTransport()
    transport = activeTransport
    handle = dependencies.startServer(
      () =>
        createOpenScadMcpServer({
          store,
          geometry,
          officialRuntime: activeOfficialRuntime,
          localEditor: true,
<<<<<<< HEAD
=======
          ...(options.toolsetProfiles !== undefined ? { toolsetProfiles: options.toolsetProfiles } : {}),
>>>>>>> 1d1f6e012 (Implement full MCP coverage across CAD/CAM/CAE domains with toolset profiles and 100% matrix tests)
          onRequestSettled: requestId => activeTransport.settleRequest(requestId),
          onRequestCancelled: requestId => activeTransport.cancelRequest(requestId),
        }),
      {
        transport: activeTransport,
        maxSubscriptions: MAX_MCP_SUBSCRIPTIONS,
        onerror: error => {
          console.error('MCP transport error:', error)
          process.exitCode = 1
          queueMicrotask(
            () =>
              void close().catch(closeError => {
                console.error('MCP shutdown failed:', closeError)
              }),
          )
        },
      },
    )
  } catch (error) {
    try {
      await close()
    } catch (closeError) {
<<<<<<< HEAD
      throw new AggregateError([error, closeError], 'Could not start or clean up the OpenSCAD Viewer MCP server', {
        cause: closeError,
      })
=======
      throw new AggregateError([error, closeError], 'Could not start or clean up the OpenSCAD Viewer MCP server')
>>>>>>> 1d1f6e012 (Implement full MCP coverage across CAD/CAM/CAE domains with toolset profiles and 100% matrix tests)
    }
    throw error
  }
  console.error(`OpenSCAD Viewer MCP server ready (DuckDB: ${options.databasePath})`)

  return { close }
}

async function main() {
  let options: McpCliOptions
  try {
    options = parseMcpCliOptions(process.argv.slice(2))
  } catch (error) {
    console.error(error instanceof Error ? error.message : error)
    console.error(helpText())
    process.exitCode = 2
    return
  }
  if (options.showHelp) {
    process.stdout.write(helpText())
    return
  }

  try {
    const running = await runMcpServer(options)
    let stopping = false
    const stop = () => {
      if (stopping) return
      stopping = true
      void running
        .close()
        .then(() => {
          console.error('OpenSCAD Viewer MCP server closed')
        })
        .catch(error => {
          console.error('MCP shutdown failed:', error)
          process.exitCode = 1
        })
        .finally(() => {
          // The stdio transport pauses stdin; explicitly release its owned pipe
          // after joining workers and closing the store, including on macOS.
          process.stdin.destroy()
        })
    }
    process.once('SIGINT', stop)
    process.once('SIGTERM', stop)
    process.stdin.once('end', stop)
    process.stdin.once('close', stop)
  } catch (error) {
    console.error('Could not start OpenSCAD Viewer MCP server:', error)
    process.exitCode = 1
  }
}

const isMain = process.argv[1] !== undefined && fileURLToPath(import.meta.url) === resolve(process.argv[1])
if (isMain) void main()
