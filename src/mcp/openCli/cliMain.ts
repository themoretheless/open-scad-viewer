import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, dirname } from 'node:path'
import { defaultGeometryBuildEngine } from '../../kernel/geometryBuildEngine'
import { CodeModeBackendBridge } from '../codeMode/backendBridge'
import { executeCodeModeScript } from '../codeMode/executeSandbox'
import { runCodeModeStdioServer } from '../codeModeCliMain'
import { createRushGraphMcpServer } from '../createRushGraphServer'
import { DirectGeometrySupervisor } from '../directGeometrySupervisor'
import { DuckDbModelStore } from '../duckdbModelStore'
import { HeadlessGeometryService } from '../geometryService'
import { invokeLocalEditorCommand, probeLocalEditorStatus } from '../liveEditorTools'
import { OfficialOpenScadRuntimeSupervisor } from '../officialOpenScadRuntimeService'
import { InvalidToolInputError, publicToolError } from '../publicError'
import { runMcpServer } from '../serverMain'
import type { McpToolsetProfile } from '../toolsetProfiles'
import { osvHelpText, parseOsvCliArgs, type OsvCliCommand } from './cliParser'
import { runSmartFileCheck, runSmartFileExport, writeFirstOutcomeAttachment } from './fileWorkflows'
import { generateOpenCliSpec } from './openCliSpec'

async function withBackendBridge<T>(
  options: { databasePath?: string | undefined; backendProfiles?: ReadonlySet<McpToolsetProfile> | undefined },
  fn: (bridge: CodeModeBackendBridge) => Promise<T>,
): Promise<T> {
  const store = await DuckDbModelStore.open(options.databasePath ?? ':memory:')
  const runtime = new DirectGeometrySupervisor()
  const officialRuntime = new OfficialOpenScadRuntimeSupervisor()
  const geometry = new HeadlessGeometryService(defaultGeometryBuildEngine, runtime)
  const server = createRushGraphMcpServer({
    store,
    geometry,
    officialRuntime,
    localEditor: true,
    ...(options.backendProfiles ? { toolsetProfiles: options.backendProfiles } : {}),
  })
  const bridge = await CodeModeBackendBridge.connect(server)
  try {
    return await fn(bridge)
  } finally {
    await Promise.allSettled([bridge.close(), runtime.close(), officialRuntime.close()])
    await store.close()
  }
}

function writeJson(value: unknown, compact = false): void {
  process.stdout.write(`${JSON.stringify(value, null, compact ? undefined : 2)}\n`)
}

async function runEditorCli(cmd: Extract<OsvCliCommand, { kind: 'editor' }>): Promise<void> {
  if (cmd.subcommand === 'status') {
    const res = await probeLocalEditorStatus(cmd.port)
    writeJson({ ok: true, ...res })
    return
  }
  if (cmd.subcommand === 'state') {
    const res = await invokeLocalEditorCommand(
      {
        action: 'inspect_state',
        include_source: cmd.includeSource,
        include_direct_document: cmd.includeDirect,
      },
      cmd.port,
    )
    writeJson({ ok: res.status === 'ok', ...res })
    if (res.status !== 'ok') process.exitCode = 1
    return
  }
  if (cmd.subcommand === 'open') {
    const content = readFileSync(cmd.filePath!, 'utf8')
    const res = await invokeLocalEditorCommand(
      {
        action: 'open_document',
        format: cmd.format ?? 'openscad',
        content,
        file_name: basename(cmd.filePath!),
      },
      cmd.port,
    )
    writeJson({ ok: res.status === 'opened', ...res })
    if (res.status !== 'opened') process.exitCode = 1
    return
  }
  const res = await invokeLocalEditorCommand({ action: 'capture_viewport' }, cmd.port)
  if (!res.capture) {
    writeJson({ ok: false, port: res.port, status: res.status, message: res.message ?? 'No active browser tab' })
    process.exitCode = 1
    return
  }
  mkdirSync(dirname(cmd.outputPath!), { recursive: true })
  const bytes = Buffer.from(res.capture.png_base64, 'base64')
  writeFileSync(cmd.outputPath!, bytes)
  writeJson({
    ok: true,
    port: res.port,
    status: res.status,
    capture_source: res.capture.capture_source,
    width: res.capture.width,
    height: res.capture.height,
    byte_length: bytes.byteLength,
    output: cmd.outputPath,
  })
}

async function executeParsedOsvCommand(cmd: Exclude<OsvCliCommand, { kind: 'help' | 'mcp' }>): Promise<void> {
  if (cmd.kind === 'editor') {
    await runEditorCli(cmd)
    return
  }
  if (cmd.kind === 'spec') {
    const spec = await withBackendBridge({ backendProfiles: cmd.backendProfiles }, bridge => generateOpenCliSpec(bridge))
    if (cmd.outputPath) {
      mkdirSync(dirname(cmd.outputPath), { recursive: true })
      writeFileSync(cmd.outputPath, `${JSON.stringify(spec, null, cmd.compact ? undefined : 2)}\n`, 'utf8')
      writeJson({ ok: true, output: cmd.outputPath, commands: spec.commands.length })
      return
    }
    writeJson(spec, cmd.compact)
    return
  }
  if (cmd.kind === 'tools') {
    const result = await withBackendBridge({ backendProfiles: cmd.backendProfiles }, bridge =>
      bridge.searchCatalog({
        ...(cmd.query !== undefined ? { query: cmd.query } : {}),
        ...(cmd.domain !== undefined ? { domain: cmd.domain } : {}),
        includeSchemas: cmd.includeSchemas,
        includeTypeScript: cmd.includeTypeScript,
        readOnlyOnly: cmd.readOnlyOnly,
        limit: cmd.limit,
      }),
    )
    if (cmd.includeTypeScript && !cmd.includeSchemas && result.typescript_declarations) {
      process.stdout.write(`${result.typescript_declarations}\n`)
      return
    }
    writeJson(result)
    return
  }
  if (cmd.kind === 'call') {
    await withBackendBridge(
      { databasePath: cmd.databasePath, backendProfiles: cmd.backendProfiles },
      async bridge => {
        const outcome = await bridge.invokeTool(cmd.toolName, cmd.args)
        const saved = cmd.outputPath ? writeFirstOutcomeAttachment(outcome, cmd.outputPath) : null
        writeJson({
          ok: outcome.ok,
          tool: cmd.toolName,
          result: outcome.value,
          attachments: outcome.attachments,
          ...(saved ? { written_attachment: saved } : {}),
        })
        if (!outcome.ok) process.exitCode = 1
      },
    )
    return
  }
  if (cmd.kind === 'codemode') {
    await withBackendBridge(
      { databasePath: cmd.databasePath, backendProfiles: cmd.backendProfiles },
      async bridge => {
        const executed = await executeCodeModeScript(bridge, {
          code: cmd.code,
          input: cmd.input,
          timeoutMs: cmd.timeoutMs,
          maxToolCalls: cmd.maxToolCalls,
          readOnly: cmd.readOnly,
        })
        writeJson({
          ok: true,
          result: executed.result,
          logs: executed.logs,
          logs_truncated: executed.logs_truncated,
          tool_calls: executed.tool_calls,
          attachments: executed.attachments,
          duration_ms: executed.duration_ms,
        })
      },
    )
    return
  }
  if (cmd.kind === 'check') {
    const checked = await withBackendBridge({ databasePath: cmd.databasePath }, bridge =>
      runSmartFileCheck(bridge, cmd.filePath),
    )
    writeJson({ ok: true, ...checked })
    return
  }
  if (cmd.kind === 'export') {
    const exported = await withBackendBridge({ databasePath: cmd.databasePath }, bridge =>
      runSmartFileExport(bridge, cmd.inputPath, cmd.outputPath, cmd.format),
    )
    writeJson({ ok: true, ...exported })
    return
  }
  throw new InvalidToolInputError('Unhandled CLI command')
}

export async function runOsvCli(argv = process.argv.slice(2)): Promise<void> {
  process.stdout.on('error', (err: NodeJS.ErrnoException) => {
    if (err.code === 'EPIPE') return
    throw err
  })
  let command: OsvCliCommand
  try {
    command = parseOsvCliArgs(argv)
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error))
    console.error(osvHelpText())
    process.exitCode = 2
    return
  }
  if (command.kind === 'help') {
    process.stdout.write(osvHelpText())
    return
  }
  if (command.kind === 'mcp') {
    const running = command.codeMode
      ? await runCodeModeStdioServer({
          databasePath: command.databasePath,
          ...(command.backendProfiles ? { backendProfiles: command.backendProfiles } : {}),
        })
      : await runMcpServer({
          databasePath: command.databasePath,
          showHelp: false,
          ...(command.backendProfiles ? { toolsetProfiles: command.backendProfiles } : {}),
        })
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
    return
  }
  try {
    await executeParsedOsvCommand(command)
  } catch (error) {
    const mapped = publicToolError(error)
    writeJson({ ok: false, error: mapped.error })
    process.exitCode = 1
  }
}
