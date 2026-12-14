import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import Ajv2020 from 'ajv/dist/2020'
import { InMemoryTransport, type JSONRPCMessage } from '@modelcontextprotocol/server'
import { afterEach, beforeAll, describe, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createCodeModeMcpServer } from '../src/mcp/codeMode/createCodeModeServer'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { parseCodeModeCliArgs } from '../src/mcp/codeModeServer'
import { DuckDbModelStore } from '../src/mcp/duckdbModelStore'
import { createRushGraphHttpServer } from '../src/mcp/rushGraphHttp'
import { parseMcpToolsetProfiles } from '../src/mcp/toolsetProfiles'

interface JsonRpcResponse {
  jsonrpc: '2.0'
  id: number
  result?: Record<string, unknown>
  error?: { code: number; message: string }
}

const ajv = new Ajv2020({ strict: false, allErrors: true })
const closeables: Array<() => Promise<void>> = []
const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..')

beforeAll(async () => {
  await warmGeometryKernel()
})

afterEach(async () => {
  for (const close of closeables.splice(0).reverse()) {
    await close()
  }
})

async function connectCodeMode() {
  const store = await DuckDbModelStore.open(':memory:')
  const codeMode = await createCodeModeMcpServer({ store, localEditor: true })
  const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair()
  const pending = new Map<number, (response: JsonRpcResponse) => void>()
  clientTransport.onmessage = message => {
    if ('id' in message && typeof message.id === 'number' && ('result' in message || 'error' in message)) {
      pending.get(message.id)?.(message as JsonRpcResponse)
      pending.delete(message.id)
    }
  }
  await clientTransport.start()
  await codeMode.server.connect(serverTransport)
  let nextId = 1
  const request = async (method: string, params: Record<string, unknown> = {}) => {
    const id = nextId++
    const promise = new Promise<JsonRpcResponse>((resolveReply, rejectReply) => {
      const timer = setTimeout(() => {
        pending.delete(id)
        rejectReply(new Error(`Timed out waiting for ${method}`))
      }, 25_000)
      pending.set(id, reply => {
        clearTimeout(timer)
        resolveReply(reply)
      })
    })
    await clientTransport.send({ jsonrpc: '2.0', id, method, params } as JSONRPCMessage)
    const reply = await promise
    if (reply.error) throw new Error(`${reply.error.code}: ${reply.error.message}`)
    return reply.result ?? {}
  }
  await request('initialize', {
    protocolVersion: '2025-11-25',
    capabilities: {},
    clientInfo: { name: 'mcp-codemode-test', version: '1.0.0' },
  })
  await clientTransport.send({ jsonrpc: '2.0', method: 'notifications/initialized' } as JSONRPCMessage)

  closeables.push(async () => {
    await codeMode.close()
    await clientTransport.close()
    await store.close()
  })

  const callTool = async (name: string, args: Record<string, unknown> = {}) =>
    (await request('tools/call', { name, arguments: args })) as {
      isError?: boolean
      structuredContent: Record<string, unknown>
      content: Array<{ type: string; text?: string; mimeType?: string }>
    }

  return { request, callTool, codeMode }
}

describe('Standalone Code Mode server, sandbox isolation, HTTP /codemode, and plugin packager', () => {
  it('distinguishes sandbox deadlines from caller cancellation', async () => {
    const { callTool, codeMode } = await connectCodeMode()
    const code = 'await new Promise(() => {})'
    const expired = await callTool('cad_code_execute', { code, timeout_ms: 250 })
    expect(expired).toMatchObject({
      isError: true,
      structuredContent: { error: { code: 'deadline_exceeded', details: { deadline_ms: 250 } } },
    })

    const controller = new AbortController()
    const pending = executeCodeModeScript(codeMode.bridge, { code, signal: controller.signal })
    setImmediate(() => controller.abort())
    await expect(pending).rejects.toMatchObject({ name: 'AbortError' })
  })

  it('exposes exactly 2 compact tools (~90% smaller tool surface), resource guide, and validates Ajv outputSchemas', async () => {
    const { request, callTool, codeMode } = await connectCodeMode()
    const listed = (await request('tools/list')) as {
      tools: Array<{ name: string; outputSchema?: Record<string, unknown> }>
    }
    expect(listed.tools.map(t => t.name)).toEqual(['cad_code_search', 'cad_code_execute'])
    const fullTools = await codeMode.bridge.listToolsRaw()
    const fullBytes = Buffer.byteLength(JSON.stringify(fullTools), 'utf8')
    const serializedBytes = Buffer.byteLength(JSON.stringify(listed.tools), 'utf8')
    expect(serializedBytes).toBeLessThan(8_500)
    expect(serializedBytes).toBeLessThan(fullBytes * 0.1)

    const guide = (await request('resources/read', { uri: 'codemode://guide' })) as {
      contents: Array<{ text: string }>
    }
    expect(JSON.parse(guide.contents[0]!.text).schema).toBe('openscad-viewer/code-mode-v1')

    const prompts = (await request('prompts/list')) as { prompts: Array<{ name: string }> }
    expect(prompts.prompts.map(p => p.name)).toEqual(['codemode_cad_workflow'])

    const searched = await callTool('cad_code_search', {
      query: 'rush_check',
      domain: 'rush',
      include_schemas: true,
    })
    expect(searched.isError).not.toBe(true)
    expect(Number(searched.structuredContent.total_tools)).toBeGreaterThanOrEqual(60)
    const searchTools = searched.structuredContent.tools as Array<{
      name: string
      inputSchema?: Record<string, unknown>
    }>
    expect(searchTools.some(t => t.name === 'rush_check' && Boolean(t.inputSchema))).toBe(true)

    const searchSchema = listed.tools.find(t => t.name === 'cad_code_search')?.outputSchema
    expect(ajv.compile(searchSchema!)(searched.structuredContent)).toBe(true)

    const executed = await callTool('cad_code_execute', {
      input: {
        source:
          '// @rush/1\nparam w = 10mm range 5mm..30mm\nbody = box([w, 8mm, 5mm])\nshow body\nassert body.isWatertight()',
      },
      code: [
        'const compiled = await tools.rush_frontend_compile({ source: input.source });',
        'const checked = await tools.rush_check({ document: compiled.document });',
        'console.log("volume", checked.analysis.volume);',
        'return { volume: checked.analysis.volume, checks: checked.checks.map(c => c.status) };',
      ].join('\n'),
    })
    expect(executed.isError).not.toBe(true)
    expect(executed.structuredContent.result).toEqual({ volume: 400, checks: ['passed'] })
    expect(executed.structuredContent.logs).toEqual(['volume 400'])
    expect((executed.structuredContent.tool_calls as unknown[]).length).toBe(2)

    const execSchema = listed.tools.find(t => t.name === 'cad_code_execute')?.outputSchema
    expect(ajv.compile(execSchema!)(executed.structuredContent)).toBe(true)
  }, 30_000)

  it('enforces sandbox isolation (no require/process/fetch/eval), read_only mode, call limits, and attachment forwarding', async () => {
    const { callTool } = await connectCodeMode()

    const isolation = await callTool('cad_code_execute', {
      read_only: true,
      code: [
        'return {',
        '  hasProcess: typeof process !== "undefined",',
        '  hasRequire: typeof require !== "undefined",',
        '  hasFetch: typeof fetch !== "undefined",',
        '};',
      ].join('\n'),
    })
    expect(isolation.isError).not.toBe(true)
    expect(isolation.structuredContent.result).toEqual({
      hasProcess: false,
      hasRequire: false,
      hasFetch: false,
    })

    const blockedDynamicEval = await callTool('cad_code_execute', {
      code: 'return eval("1 + 1");',
    })
    expect(blockedDynamicEval.isError).toBe(true)

    const blockedMutation = await callTool('cad_code_execute', {
      read_only: true,
      code: 'return await cad.call("openscad_save_model", { id: "ro:block", name: "Block", source: "cube(1);" });',
    })
    expect(blockedMutation.isError).toBe(true)
    expect(String((blockedMutation.structuredContent.error as { message: string }).message)).toContain('readOnly')

    const callCapExceeded = await callTool('cad_code_execute', {
      max_tool_calls: 2,
      code: [
        'for (let i = 0; i < 4; i++) {',
        '  await tools.cad_iso286_fit({ nominal_diameter_mm: 10 + i, hole_zone: "H7", shaft_zone: "g6" });',
        '}',
        'return true;',
      ].join('\n'),
    })
    expect(callCapExceeded.isError).toBe(true)
    expect(String((callCapExceeded.structuredContent.error as { message: string }).message)).toContain('maxToolCalls')

    const withImages = await callTool('cad_code_execute', {
      forward_attachments: true,
      code: [
        'const lang = await cad.readResource("openscad://language/rush-1");',
        'const report = await tools.rush_report({ document: lang.units_example });',
        'return { volume: report.analysis.volume };',
      ].join('\n'),
    })
    expect(withImages.isError).not.toBe(true)
    expect(withImages.content.filter(c => c.type === 'image').length).toBe(3)
    expect((withImages.structuredContent.attachments as unknown[]).length).toBe(3)
  }, 30_000)

  it('supports MCP profile presets, CLI option parsing, HTTP /codemode, and OpenCode + Code Mode plugin packaging', async () => {
    expect(parseMcpToolsetProfiles('modeling')).toEqual(new Set(['openscad', 'rush', 'direct']))
    expect(parseMcpToolsetProfiles('manufacturing')).toEqual(new Set(['exchange', 'drawing', 'cam', 'cae']))
    expect(parseMcpToolsetProfiles('cad')).toEqual(new Set(['rush', 'direct', 'exchange', 'drawing']))

    expect(parseCodeModeCliArgs(['search', 'gear', '--domain', 'rush', '--schemas'])).toEqual({
      kind: 'search',
      query: 'gear',
      domain: 'rush',
      includeSchemas: true,
      includeTypeScript: false,
      readOnlyOnly: false,
      limit: 25,
    })
    expect(parseCodeModeCliArgs(['search', 'step', '--dts'])).toMatchObject({
      kind: 'search',
      query: 'step',
      includeTypeScript: true,
    })
    expect(
      parseCodeModeCliArgs(['exec', '-e', 'return 42', '--input', '{"x":1}', '--read-only', '--max-calls', '4']),
    ).toMatchObject({
      kind: 'exec',
      code: 'return 42',
      input: { x: 1 },
      readOnly: true,
      maxToolCalls: 4,
    })

    const httpServer = createRushGraphHttpServer({ maxBodyBytes: 1024 * 1024 })
    await new Promise<void>(resolveListen => httpServer.listen(0, '127.0.0.1', resolveListen))
    closeables.push(async () => {
      httpServer.closeAllConnections()
      await new Promise<void>(resolveClose => httpServer.close(() => resolveClose()))
    })
    const port = (httpServer.address() as { port: number }).port
    const httpRes = await fetch(`http://127.0.0.1:${port}/codemode`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        'MCP-Protocol-Version': '2025-11-25',
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'tools/call',
        params: {
          name: 'cad_code_execute',
          arguments: {
            read_only: true,
            code: 'const fit = await tools.cad_iso286_fit({ nominal_diameter_mm: 20, hole_zone: "H7", shaft_zone: "g6" }); return fit.fit_type;',
          },
        },
      }),
    })
    const httpJson = (await httpRes.json()) as {
      result: { isError?: boolean; structuredContent: { result: string } }
    }
    expect(httpJson.result.isError).not.toBe(true)
    expect(httpJson.result.structuredContent.result).toBe('clearance')

    const tempOut = mkdtempSync(join(tmpdir(), 'osv-plugin-test-'))
    try {
      execFileSync(process.execPath, [join(repositoryRoot, 'scripts/package-rush-plugin.mjs'), tempOut], {
        cwd: repositoryRoot,
      })
      const openCodeMcp = JSON.parse(readFileSync(join(tempOut, 'opencode.json'), 'utf8'))
      const openCodeCodeMode = JSON.parse(readFileSync(join(tempOut, 'opencode-codemode.json'), 'utf8'))
      const openCliSpec = JSON.parse(readFileSync(join(tempOut, 'opencli/opencli.json'), 'utf8'))
      const openCliRoot = JSON.parse(
        readFileSync(join(tempOut, 'opencli/clis/openscad-viewer/project-root.json'), 'utf8'),
      )
      expect(openCodeMcp.mcp.rush.type).toBe('local')
      expect(openCodeMcp.mcp.rush.environment.RUSH_GRAPH_PROJECT_ROOT).toBe(repositoryRoot)
      expect(openCodeCodeMode.mcp['rush-codemode'].command[1]).toContain('launch-codemode.mjs')
      expect(openCliSpec.opencliVersion).toBe('1.0.0-alpha.16')
      expect(openCliRoot.projectRoot).toBe(repositoryRoot)
    } finally {
      rmSync(tempOut, { recursive: true, force: true })
    }
  }, 25_000)

  it('supports TypeScript syntax, .d.ts signature search, cad.callWithAttachments pipelines, and cad.stash', async () => {
    const { request, callTool } = await connectCodeMode()

    const dtsResource = (await request('resources/read', { uri: 'codemode://types.d.ts' })) as {
      contents: Array<{ text: string; mimeType?: string }>
    }
    expect(dtsResource.contents[0]!.mimeType).toBe('text/typescript')
    expect(dtsResource.contents[0]!.text).toContain('declare namespace tools {')
    expect(dtsResource.contents[0]!.text).toContain('function cad_export_step(')

    const dtsSearch = await callTool('cad_code_search', {
      query: 'cad_iso286_fit',
      include_typescript: true,
    })
    expect(dtsSearch.isError).not.toBe(true)
    expect(String(dtsSearch.structuredContent.typescript_declarations)).toContain('function cad_iso286_fit(')

    const tsPipeline = await callTool('cad_code_execute', {
      code: [
        'interface FitReport { fit: string; watertight: boolean; stashedBytes: number }',
        'const fit = await tools.cad_iso286_fit({ nominal_diameter_mm: 16, hole_zone: "H7" as const, shaft_zone: "g6" });',
        'const compiled = await tools.rush_frontend_compile({ source: "// @rush/1\\nshow box([6mm, 4mm, 2mm])" });',
        'const exported = await cad.callWithAttachments("rush_export", { document: compiled.document, format: "stl_binary" });',
        'const stlBase64: string = exported.attachments[0]!.data_base64!;',
        'const mesh = await tools.mesh_inspect({ target: { file_name: "box.stl", data_base64: stlBase64 } });',
        'const saved = await cad.stash.put("box-doc", compiled.document);',
        'const report: FitReport = { fit: fit.fit_type, watertight: mesh.watertight, stashedBytes: saved.byte_length };',
        'return report;',
      ].join('\n'),
    })
    expect(tsPipeline.isError).not.toBe(true)
    expect(tsPipeline.structuredContent.result).toMatchObject({
      fit: 'clearance',
      watertight: true,
    })
    expect(Number((tsPipeline.structuredContent.result as { stashedBytes: number }).stashedBytes)).toBeGreaterThan(20)

    const turnTwo = await callTool('cad_code_execute', {
      read_only: true,
      code: [
        'const doc = await cad.stash.get<Record<string, unknown>>("box-doc");',
        'const entries = await cad.stash.list();',
        'const checked = await tools.rush_check({ document: doc! });',
        'return { count: entries.length, volume: checked.analysis.volume };',
      ].join('\n'),
    })
    expect(turnTwo.isError).not.toBe(true)
    expect(turnTwo.structuredContent.result).toEqual({ count: 1, volume: 48 })

    const blockedStashWrite = await callTool('cad_code_execute', {
      read_only: true,
      code: 'return await cad.stash.put("illegal", { a: 1 });',
    })
    expect(blockedStashWrite.isError).toBe(true)
    expect(String((blockedStashWrite.structuredContent.error as { message: string }).message)).toContain('readOnly')
  }, 30_000)
})
