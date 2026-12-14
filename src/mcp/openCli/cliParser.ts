import { readFileSync } from 'node:fs'
import { extname, resolve } from 'node:path'
import type { EditorDocumentFormat } from '../../core/localEditorProtocol'
import { MCP_TOOLSET_PROFILES, parseMcpToolsetProfiles, type McpToolsetProfile } from '../toolsetProfiles'
import { applyDotPathAssignment, expandAtFileReferences } from './fileWorkflows'

export type OsvCliCommand =
  | { readonly kind: 'help' }
  | {
      readonly kind: 'spec'
      readonly outputPath?: string
      readonly compact: boolean
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }
  | {
      readonly kind: 'tools'
      readonly query?: string
      readonly domain?: McpToolsetProfile
      readonly includeSchemas: boolean
      readonly includeTypeScript: boolean
      readonly readOnlyOnly: boolean
      readonly limit: number
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }
  | {
      readonly kind: 'call'
      readonly toolName: string
      readonly args: Record<string, unknown>
      readonly outputPath?: string
      readonly databasePath: string
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }
  | {
      readonly kind: 'codemode'
      readonly code: string
      readonly input?: Record<string, unknown>
      readonly timeoutMs?: number
      readonly maxToolCalls?: number
      readonly readOnly: boolean
      readonly databasePath: string
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }
  | {
      readonly kind: 'check'
      readonly filePath: string
      readonly databasePath: string
    }
  | {
      readonly kind: 'export'
      readonly inputPath: string
      readonly outputPath: string
      readonly format?: string
      readonly databasePath: string
    }
  | {
      readonly kind: 'editor'
      readonly subcommand: 'status' | 'state' | 'open' | 'screenshot'
      readonly port?: number
      readonly filePath?: string
      readonly format?: EditorDocumentFormat
      readonly outputPath?: string
      readonly includeSource: boolean
      readonly includeDirect: boolean
    }
  | {
      readonly kind: 'mcp'
      readonly codeMode: boolean
      readonly databasePath: string
      readonly backendProfiles?: ReadonlySet<McpToolsetProfile>
    }

function inferEditorFormat(filePath: string): EditorDocumentFormat {
  const ext = extname(filePath).toLowerCase()
  if (ext === '.r') return 'rush'
  if (ext === '.step' || ext === '.stp') return 'step'
  if (ext === '.json') return 'direct'
  return 'openscad'
}

export function osvHelpText(): string {
  return `osv — OpenSCAD Viewer & Rush CAD Unified Agent CLI (OpenCLI Spec compatible)

Usage:
  osv spec [-o opencli.json] [--compact]
  osv tools [QUERY] [--domain DOMAIN] [--dts] [--schemas] [--read-only] [--limit N]
  osv call <TOOL> [--args JSON | --args-file FILE] [--set k=v | --set k=@file] [-o OUT]
  osv codemode (-e "<ts/js>" | -f script.ts) [--input JSON] [--read-only] [--timeout-ms MS]
  osv check <FILE.{scad,r,step,iges,json,stl,3mf,obj}>
  osv export <INPUT_FILE> -o <OUTPUT_FILE> [--format json|step|iges|stl|stl_binary|3mf|obj|svg]
  osv editor <status | state | open <FILE> | screenshot -o <PNG>> [--port 5173]
  osv mcp [--codemode] [--memory | --db PATH] [--profiles LIST]

Domains: ${MCP_TOOLSET_PROFILES.join(', ')}
`
}

function parseEditorSubcommand(rest: readonly string[], cwd: string): OsvCliCommand {
  const sub = rest[0]
  if (sub !== 'status' && sub !== 'state' && sub !== 'open' && sub !== 'screenshot') {
    throw new TypeError('osv editor expects subcommand: status, state, open <file>, or screenshot -o <file.png>')
  }
  let port: number | undefined
  let filePath: string | undefined
  let format: EditorDocumentFormat | undefined
  let outputPath: string | undefined
  let includeSource = false
  let includeDirect = false
  for (let i = 1; i < rest.length; i++) {
    const arg = rest[i]!
    if (arg === '--port') {
      port = Number(rest[++i])
      if (!Number.isInteger(port) || port < 1 || port > 65_535) throw new TypeError('--port must be 1..65535')
    } else if (arg === '-o' || arg === '--output') {
      const v = rest[++i]
      if (!v) throw new TypeError(`${arg} requires a path`)
      outputPath = resolve(cwd, v)
    } else if (arg === '--format') {
      const v = rest[++i]
      if (v !== 'openscad' && v !== 'rush' && v !== 'direct' && v !== 'step') {
        throw new TypeError('--format for editor open must be openscad, rush, direct, or step')
      }
      format = v
    } else if (arg === '--include-source') includeSource = true
    else if (arg === '--include-direct') includeDirect = true
    else if (arg === '--json') continue
    else if (!arg.startsWith('-') && filePath === undefined) filePath = resolve(cwd, arg)
    else throw new TypeError(`Unknown editor option: ${arg}`)
  }
  if (sub === 'open' && !filePath) throw new TypeError('osv editor open requires a <file> argument')
  if (sub === 'screenshot' && !outputPath) throw new TypeError('osv editor screenshot requires -o <output.png>')
  return {
    kind: 'editor',
    subcommand: sub,
    ...(port !== undefined ? { port } : {}),
    ...(filePath !== undefined ? { filePath, format: format ?? inferEditorFormat(filePath) } : {}),
    ...(outputPath !== undefined ? { outputPath } : {}),
    includeSource,
    includeDirect,
  }
}

interface ScannedFlags {
  databasePath: string
  rawProfiles: string | undefined
  outputPath?: string
  compact: boolean
  domain?: McpToolsetProfile
  includeSchemas: boolean
  includeTypeScript: boolean
  readOnly: boolean
  codeMode: boolean
  limit: number
  inlineCode?: string
  fileCodePath?: string
  inputJson?: Record<string, unknown>
  argsJson: Record<string, unknown>
  setAssignments: string[]
  format?: string
  timeoutMs?: number
  maxToolCalls?: number
  positionals: string[]
}

function scanGeneralFlags(rest: readonly string[], env: NodeJS.ProcessEnv, cwd: string): ScannedFlags {
  const s: ScannedFlags = {
    databasePath: env.OPENSCAD_VIEWER_DUCKDB ? resolve(cwd, env.OPENSCAD_VIEWER_DUCKDB) : ':memory:',
    rawProfiles: env.OPENSCAD_VIEWER_MCP_PROFILES,
    compact: false,
    includeSchemas: false,
    includeTypeScript: false,
    readOnly: false,
    codeMode: false,
    limit: 30,
    argsJson: {},
    setAssignments: [],
    positionals: [],
  }
  const reqVal = (flag: string, v: string | undefined): string => {
    if (!v) throw new TypeError(`${flag} requires a value`)
    return v
  }
  for (let i = 0; i < rest.length; i++) {
    const arg = rest[i]!
    if (arg === '--json') continue
    if (arg === '--memory') s.databasePath = ':memory:'
    else if (arg === '--db') {
      const v = reqVal(arg, rest[++i])
      s.databasePath = v === ':memory:' ? v : resolve(cwd, v)
    } else if (arg === '--profiles') s.rawProfiles = reqVal(arg, rest[++i])
    else if (arg === '-o' || arg === '--output') s.outputPath = resolve(cwd, reqVal(arg, rest[++i]))
    else if (arg === '--compact') s.compact = true
    else if (arg === '--domain') {
      const v = reqVal(arg, rest[++i])
      if (!(MCP_TOOLSET_PROFILES as readonly string[]).includes(v)) {
        throw new TypeError(`--domain must be one of: ${MCP_TOOLSET_PROFILES.join(', ')}`)
      }
      s.domain = v as McpToolsetProfile
    } else if (arg === '--schemas') s.includeSchemas = true
    else if (arg === '--dts' || arg === '--typescript') s.includeTypeScript = true
    else if (arg === '--read-only') s.readOnly = true
    else if (arg === '--codemode') s.codeMode = true
    else if (arg === '--limit') {
      s.limit = Number(reqVal(arg, rest[++i]))
      if (!Number.isInteger(s.limit) || s.limit < 1 || s.limit > 100) throw new TypeError('--limit must be 1..100')
    } else if (arg === '-e' || arg === '--eval') s.inlineCode = reqVal(arg, rest[++i])
    else if (arg === '-f' || arg === '--file') s.fileCodePath = resolve(cwd, reqVal(arg, rest[++i]))
    else if (arg === '--input') {
      s.inputJson = expandAtFileReferences(JSON.parse(reqVal(arg, rest[++i])), cwd) as Record<string, unknown>
    } else if (arg === '--args') {
      s.argsJson = expandAtFileReferences(JSON.parse(reqVal(arg, rest[++i])), cwd) as Record<string, unknown>
    } else if (arg === '--args-file') {
      const text = readFileSync(resolve(cwd, reqVal(arg, rest[++i])), 'utf8')
      s.argsJson = expandAtFileReferences(JSON.parse(text), cwd) as Record<string, unknown>
    } else if (arg === '--set') s.setAssignments.push(reqVal(arg, rest[++i]))
    else if (arg === '--format') s.format = reqVal(arg, rest[++i])
    else if (arg === '--timeout-ms') s.timeoutMs = Number(reqVal(arg, rest[++i]))
    else if (arg === '--max-calls') s.maxToolCalls = Number(reqVal(arg, rest[++i]))
    else if (!arg.startsWith('-')) s.positionals.push(arg)
    else throw new TypeError(`Unknown option: ${arg}`)
  }
  return s
}

export function parseOsvCliArgs(
  argv: readonly string[],
  env: NodeJS.ProcessEnv = process.env,
  cwd = process.cwd(),
): OsvCliCommand {
  if (argv.length === 0 || argv.includes('--help') || argv.includes('-h')) return { kind: 'help' }
  const sub = argv[0]!
  const rest = argv.slice(1)
  if (sub === 'editor') return parseEditorSubcommand(rest, cwd)
  const s = scanGeneralFlags(rest, env, cwd)
  const backendProfiles = s.rawProfiles !== undefined ? parseMcpToolsetProfiles(s.rawProfiles) : undefined

  if (sub === 'spec') {
    return {
      kind: 'spec',
      ...(s.outputPath ? { outputPath: s.outputPath } : {}),
      compact: s.compact,
      ...(backendProfiles ? { backendProfiles } : {}),
    }
  }
  if (sub === 'tools' || sub === 'search') {
    return {
      kind: 'tools',
      ...(s.positionals[0] ? { query: s.positionals[0] } : {}),
      ...(s.domain ? { domain: s.domain } : {}),
      includeSchemas: s.includeSchemas,
      includeTypeScript: s.includeTypeScript,
      readOnlyOnly: s.readOnly,
      limit: s.limit,
      ...(backendProfiles ? { backendProfiles } : {}),
    }
  }
  if (sub === 'call') {
    const toolName = s.positionals[0]
    if (!toolName) throw new TypeError('osv call requires <TOOL_NAME>')
    const mergedArgs = { ...s.argsJson }
    for (const item of s.setAssignments) applyDotPathAssignment(mergedArgs, item, cwd)
    return {
      kind: 'call',
      toolName,
      args: mergedArgs,
      ...(s.outputPath ? { outputPath: s.outputPath } : {}),
      databasePath: s.databasePath,
      ...(backendProfiles ? { backendProfiles } : {}),
    }
  }
  if (sub === 'codemode' || sub === 'exec') {
    const code = s.inlineCode ?? (s.fileCodePath ? readFileSync(s.fileCodePath, 'utf8') : undefined)
    if (!code) throw new TypeError('osv codemode requires -e "<code>" or -f <script.ts>')
    return {
      kind: 'codemode',
      code,
      ...(s.inputJson ? { input: s.inputJson } : {}),
      ...(s.timeoutMs !== undefined ? { timeoutMs: s.timeoutMs } : {}),
      ...(s.maxToolCalls !== undefined ? { maxToolCalls: s.maxToolCalls } : {}),
      readOnly: s.readOnly,
      databasePath: s.databasePath,
      ...(backendProfiles ? { backendProfiles } : {}),
    }
  }
  if (sub === 'check') {
    const target = s.positionals[0]
    if (!target) throw new TypeError('osv check requires <FILE>')
    return { kind: 'check', filePath: resolve(cwd, target), databasePath: s.databasePath }
  }
  if (sub === 'export') {
    const inputPath = s.positionals[0]
    if (!inputPath || !s.outputPath) throw new TypeError('osv export requires <INPUT_FILE> -o <OUTPUT_FILE>')
    return {
      kind: 'export',
      inputPath: resolve(cwd, inputPath),
      outputPath: s.outputPath,
      ...(s.format ? { format: s.format } : {}),
      databasePath: s.databasePath,
    }
  }
  if (sub === 'mcp') {
    const defaultDb =
      s.databasePath === ':memory:' && !argv.includes('--memory') && !env.OPENSCAD_VIEWER_DUCKDB
        ? resolve(cwd, '.open-scad-viewer.duckdb')
        : s.databasePath
    return {
      kind: 'mcp',
      codeMode: s.codeMode,
      databasePath: s.codeMode ? s.databasePath : defaultDb,
      ...(backendProfiles ? { backendProfiles } : {}),
    }
  }
  throw new TypeError(`Unknown osv command "${sub}". Run "osv --help" for usage.`)
}
