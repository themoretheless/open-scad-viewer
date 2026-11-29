import type { CodeModeBackendBridge } from '../codeMode/backendBridge'
import { inferToolDomain } from '../codeMode/types'
import { MCP_TOOLSET_PROFILES } from '../toolsetProfiles'

export const OPENCLI_SPEC_VERSION = '1.0.0-alpha.16'

export interface OpenCliChoice {
  readonly value: string
  readonly description?: string
}

export interface OpenCliOption {
  readonly name: string
  readonly short?: string
  readonly type: 'string' | 'boolean' | 'integer' | 'number'
  readonly required?: boolean
  readonly recursive?: boolean
  readonly default?: string | number | boolean
  readonly description: string
  readonly choices?: readonly OpenCliChoice[]
}

export interface OpenCliArgument {
  readonly name: string
  readonly type: 'string'
  readonly required: boolean
  readonly description: string
}

export interface OpenCliCommand {
  readonly name: string
  readonly summary: string
  readonly description?: string
  readonly aliases?: readonly string[]
  readonly arguments?: readonly OpenCliArgument[]
  readonly options?: readonly OpenCliOption[]
  readonly commands?: readonly OpenCliCommand[]
}

export interface OpenCliDocument {
  readonly opencliVersion: typeof OPENCLI_SPEC_VERSION
  readonly info: {
    readonly title: string
    readonly version: string
    readonly summary: string
    readonly description: string
  }
  readonly conventions: {
    readonly groupOptions: boolean
    readonly optionArgumentSeparator: string
  }
  readonly options: readonly OpenCliOption[]
  readonly commands: readonly OpenCliCommand[]
}

function mapJsonSchemaTypeToCliType(prop: Record<string, unknown>): OpenCliOption['type'] {
  const raw = prop.type
  if (raw === 'boolean') return 'boolean'
  if (raw === 'integer') return 'integer'
  if (raw === 'number') return 'number'
  return 'string'
}

function buildToolCommand(tool: {
  readonly name: string
  readonly title?: string
  readonly description?: string
  readonly inputSchema?: {
    readonly properties?: Record<string, unknown>
    readonly required?: readonly string[]
  }
}): OpenCliCommand {
  const props = (tool.inputSchema?.properties ?? {}) as Record<string, Record<string, unknown>>
  const required = new Set(tool.inputSchema?.required ?? [])
  const options: OpenCliOption[] = Object.entries(props).map(([propName, schema]) => {
    const cliType = mapJsonSchemaTypeToCliType(schema)
    const enumValues = Array.isArray(schema.enum)
      ? schema.enum.filter((v): v is string => typeof v === 'string').map(value => ({ value }))
      : undefined
    const rawDesc = typeof schema.description === 'string' ? schema.description : undefined
    const complexHint =
      schema.type === 'object' || schema.type === 'array' || schema.anyOf || schema.oneOf
        ? ' (JSON value or @file path via --set)'
        : ''
    return {
      name: propName,
      type: cliType,
      required: required.has(propName),
      description: `${rawDesc ?? `Tool input "${propName}"`}${complexHint}`,
      ...(enumValues && enumValues.length > 0 ? { choices: enumValues } : {}),
    }
  })
  return {
    name: tool.name,
    summary: tool.title ?? tool.description?.slice(0, 120) ?? `Invoke MCP tool ${tool.name}`,
    ...(tool.description ? { description: tool.description } : {}),
    options,
  }
}

function buildEditorSpecCommand(): OpenCliCommand {
  return {
    name: 'editor',
    summary: 'Inspect, open files in, or screenshot an active local browser editor tab',
    commands: [
      {
        name: 'status',
        summary: 'Check whether a local Vite server and active browser tab are reachable',
        options: [{ name: 'port', type: 'integer', default: 5173, description: 'Local Vite port.' }],
      },
      {
        name: 'state',
        summary: 'Read active mode, scene metrics, live selection, and Solid summary from the open tab',
        options: [
          { name: 'port', type: 'integer', default: 5173, description: 'Local Vite port.' },
          { name: 'include-source', type: 'boolean', default: false, description: 'Include editor source code.' },
          {
            name: 'include-direct',
            type: 'boolean',
            default: false,
            description: 'Include serialized Solid DirectDocument JSON.',
          },
        ],
      },
      {
        name: 'open',
        summary: 'Open an OpenSCAD (.scad), Rush (.r), DirectDocument (.json), or STEP (.step) file in the tab',
        arguments: [{ name: 'file', type: 'string', required: true, description: 'File to open in browser tab.' }],
        options: [
          { name: 'port', type: 'integer', default: 5173, description: 'Local Vite port.' },
          {
            name: 'format',
            type: 'string',
            description: 'Explicit format override.',
            choices: ['openscad', 'rush', 'direct', 'step'].map(value => ({ value })),
          },
        ],
      },
      {
        name: 'screenshot',
        summary: 'Capture a PNG screenshot of the live browser viewport',
        options: [
          { name: 'port', type: 'integer', default: 5173, description: 'Local Vite port.' },
          { name: 'output', short: 'o', type: 'string', required: true, description: 'Output .png path.' },
        ],
      },
    ],
  }
}

function buildRootSpecCommands(domainSubcommands: readonly OpenCliCommand[]): OpenCliCommand[] {
  const domainChoices: OpenCliChoice[] = MCP_TOOLSET_PROFILES.map(value => ({ value }))
  const formatChoices = ['step', 'iges', 'stl', 'stl_binary', '3mf', 'obj', 'ply', 'off', 'amf', 'svg'].map(value => ({
    value,
  }))
  return [
    {
      name: 'spec',
      summary: 'Emit the OpenCLI Specification JSON document for this CLI and all backend tools',
      options: [
        { name: 'output', short: 'o', type: 'string', description: 'Write opencli.json to path instead of stdout.' },
        { name: 'compact', type: 'boolean', default: false, description: 'Emit minified single-line JSON.' },
      ],
    },
    {
      name: 'tools',
      aliases: ['search'],
      summary: 'Search available CAD/CAM/CAE tools, MCP resources, or TypeScript .d.ts signatures',
      arguments: [{ name: 'query', type: 'string', required: false, description: 'Keyword filter.' }],
      options: [
        { name: 'domain', type: 'string', description: 'Filter by toolset domain.', choices: domainChoices },
        { name: 'dts', type: 'boolean', default: false, description: 'Emit compact TypeScript .d.ts declarations.' },
        { name: 'schemas', type: 'boolean', default: false, description: 'Include raw JSON Schemas.' },
        { name: 'read-only', type: 'boolean', default: false, description: 'Only list read-only tools.' },
        { name: 'limit', type: 'integer', default: 30, description: 'Max tools to return (1..100).' },
      ],
    },
    {
      name: 'call',
      summary: 'Invoke any registered CAD/CAM/CAE/Editor MCP tool directly with @file / @base64:file injection',
      arguments: [{ name: 'tool', type: 'string', required: true, description: 'Exact MCP tool name.' }],
      options: [
        { name: 'args', type: 'string', description: 'Inline JSON object of tool arguments.' },
        { name: 'args-file', type: 'string', description: 'Path to JSON file containing tool arguments.' },
        {
          name: 'set',
          type: 'string',
          description: 'Repeatable key=value (supports dot paths, JSON literals, @textfile, and @base64:binfile).',
        },
        {
          name: 'output',
          short: 'o',
          type: 'string',
          description: 'Write the first returned binary/text attachment (STL/3MF/STEP/PNG/SVG) to this path.',
        },
      ],
      commands: domainSubcommands,
    },
    {
      name: 'codemode',
      aliases: ['exec'],
      summary: 'Execute a sandboxed async TypeScript or JavaScript CAD orchestration script',
      options: [
        { name: 'eval', short: 'e', type: 'string', description: 'Inline TypeScript/JavaScript source.' },
        { name: 'file', short: 'f', type: 'string', description: 'Path to .ts / .js script file.' },
        { name: 'input', type: 'string', description: 'JSON object exposed as `input` inside the sandbox.' },
        { name: 'read-only', type: 'boolean', default: false, description: 'Block mutating tools and stash writes.' },
        { name: 'timeout-ms', type: 'integer', default: 15000, description: 'Execution deadline (250..30000 ms).' },
        { name: 'max-calls', type: 'integer', default: 16, description: 'Tool call cap (1..32).' },
      ],
    },
    {
      name: 'check',
      summary: 'Auto-detect and validate a CAD or mesh file (.scad, .r, .step, .iges, .json, .stl, .3mf, .obj)',
      arguments: [{ name: 'file', type: 'string', required: true, description: 'Input CAD or mesh file path.' }],
    },
    {
      name: 'export',
      summary: 'Convert or export a CAD/mesh file (.scad, .r, Direct .json, .step, .iges, mesh) to an output file',
      arguments: [{ name: 'input', type: 'string', required: true, description: 'Source file path.' }],
      options: [
        { name: 'output', short: 'o', type: 'string', required: true, description: 'Destination file path.' },
        {
          name: 'format',
          type: 'string',
          description: 'Explicit target format (inferred from output extension when omitted).',
          choices: formatChoices,
        },
      ],
    },
    buildEditorSpecCommand(),
    {
      name: 'mcp',
      summary: 'Start stdio MCP server (full catalog or --codemode)',
      options: [
        { name: 'codemode', type: 'boolean', default: false, description: 'Start the 2-tool Code Mode MCP server.' },
        { name: 'memory', type: 'boolean', default: false, description: 'Use in-memory DuckDB.' },
      ],
    },
  ]
}

/**
 * Generate a deterministic OpenCLI Specification (`opencli.json`) document
 * directly from the live CLI command tree and registered MCP tool schemas.
 */
export async function generateOpenCliSpec(
  bridge: CodeModeBackendBridge,
  signal?: AbortSignal,
): Promise<OpenCliDocument> {
  const rawTools = await bridge.listToolsRaw(signal)
  const domainGroups = new Map<string, OpenCliCommand[]>()
  for (const tool of rawTools) {
    const domain = inferToolDomain(tool.name)
    const bucket = domainGroups.get(domain) ?? []
    bucket.push(buildToolCommand(tool))
    domainGroups.set(domain, bucket)
  }
  const domainSubcommands: OpenCliCommand[] = [...domainGroups.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([domain, cmds]) => ({
      name: domain,
      summary: `${domain.toUpperCase()} domain tools (${cmds.length})`,
      commands: [...cmds].sort((a, b) => a.name.localeCompare(b.name)),
    }))

  return {
    opencliVersion: OPENCLI_SPEC_VERSION,
    info: {
      title: 'OpenSCAD Viewer & Rush CAD Agent CLI (osv)',
      version: '0.1.0',
      summary: 'Deterministic agent-first CLI for OpenSCAD, Rush, B-rep/NURBS, STEP/IGES, CAM, CAE, and Live Editor.',
      description:
        'Unified zero-prehook CLI exposing all 65+ CAD/CAM/CAE tools, TypeScript Code Mode sandbox, smart file check/export, and bidirectional browser editor control.',
    },
    conventions: { groupOptions: false, optionArgumentSeparator: ' ' },
    options: [
      { name: 'json', type: 'boolean', recursive: true, default: true, description: 'Emit deterministic JSON output.' },
      { name: 'db', type: 'string', recursive: true, default: ':memory:', description: 'DuckDB catalog path.' },
      { name: 'profiles', type: 'string', recursive: true, default: 'all', description: 'MCP toolset profiles.' },
    ],
    commands: buildRootSpecCommands(domainSubcommands),
  }
}
