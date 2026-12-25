import { createServer, type IncomingMessage, type ServerResponse } from 'node:http'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { InMemoryTransport, type JSONRPCMessage } from '@modelcontextprotocol/server'
import { afterEach, beforeAll, describe, expect, it } from 'vitest'
import checkAdapter from '../integrations/opencli/clis/openscad-viewer/check'
import exportAdapter from '../integrations/opencli/clis/openscad-viewer/export'
import openAdapter from '../integrations/opencli/clis/openscad-viewer/open'
import screenshotAdapter from '../integrations/opencli/clis/openscad-viewer/screenshot'
import stateAdapter from '../integrations/opencli/clis/openscad-viewer/state'
import statusAdapter from '../integrations/opencli/clis/openscad-viewer/status'
import toolsAdapter from '../integrations/opencli/clis/openscad-viewer/tools'
import execAdapter from '../integrations/opencli/clis/openscad-viewer/exec'
import { localEditorBridge } from '../scripts/local-editor-bridge'
import { emptyDirectDocument, parseDirectDocument, serializeDirectDocument } from '../src/app/directModeling'
import {
  LOCAL_EDITOR_HEADER,
  LOCAL_EDITOR_PATH,
  LOCAL_EDITOR_TAB_HEADER,
  type EditorBridgeCommandReply,
  type EditorBridgeCommandRequest,
} from '../src/core/localEditorProtocol'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { createRushGraphMcpServer } from '../src/mcp/createRushGraphServer'
import { DuckDbModelStore } from '../src/mcp/duckdbModelStore'
import { OPENCLI_SPEC_VERSION, generateOpenCliSpec, parseOsvCliArgs } from '../src/mcp/openCli/entry'
import { applyDotPathAssignment, runSmartFileCheck, runSmartFileExport } from '../src/mcp/openCli/fileWorkflows'

const closeables: Array<() => Promise<void>> = []

beforeAll(async () => {
  await warmGeometryKernel()
})

afterEach(async () => {
  for (const close of closeables.splice(0).reverse()) {
    await close()
  }
})

async function createConnectedBackend() {
  const store = await DuckDbModelStore.open(':memory:')
  const server = createRushGraphMcpServer({ store, localEditor: true })
  const [client, serverSide] = InMemoryTransport.createLinkedPair()
  const pending = new Map<number, (msg: Record<string, unknown>) => void>()
  client.onmessage = msg => {
    if ('id' in msg && typeof msg.id === 'number') {
      pending.get(msg.id)?.(msg as unknown as Record<string, unknown>)
      pending.delete(msg.id)
    }
  }
  await client.start()
  await server.connect(serverSide)
  let nextId = 1
  const rpc = async (method: string, params: Record<string, unknown> = {}) => {
    const id = nextId++
    const p = new Promise<Record<string, unknown>>(resolve => pending.set(id, resolve))
    await client.send({ jsonrpc: '2.0', id, method, params } as JSONRPCMessage)
    const reply = await p
    return (reply.result ?? {}) as Record<string, unknown>
  }
  await rpc('initialize', {
    protocolVersion: '2025-11-25',
    capabilities: {},
    clientInfo: { name: 'opencli-bridge-test', version: '1.0.0' },
  })
  await client.send({ jsonrpc: '2.0', method: 'notifications/initialized' } as JSONRPCMessage)
  closeables.push(async () => {
    await server.close()
    await client.close()
    await store.close()
  })
  const callTool = async (name: string, args: Record<string, unknown> = {}) =>
    (await rpc('tools/call', { name, arguments: args })) as {
      isError?: boolean
      structuredContent: Record<string, unknown>
      content: Array<{ type: string; mimeType?: string; data?: string; resource?: { blob?: string; uri: string } }>
    }
  return { rpc, callTool, store }
}

describe('STEP/Direct MCP completeness, bidirectional browser bridge, and OpenCLI ecosystem', () => {
  it('round-trips Solid DirectDocument assemblies with groups and colours through cad_export_step, cad_import_step, direct_export, and direct_report', async () => {
    const { callTool } = await createConnectedBackend()
    const brep = createBrepBox([0, 0, 0], [12, 8, 4])
    const tess = tessellateNurbsBrep(brep, 2)
    const directDoc = serializeDirectDocument({
      ...emptyDirectDocument(),
      groups: [{ name: 'BracketGroup', source: '' }],
      bodies: [
        {
          id: 'bracket-1',
          name: 'Bracket Body',
          group: 'BracketGroup',
          material: { name: 'AnodizedBlue', color: '#2b6cb0' },
          brep,
          mesh: { positions: Array.from(tess.positions), indices: Array.from(tess.indices) },
        },
      ],
    })

    const stepExported = await callTool('cad_export_step', { direct_document: directDoc, include_resource: true })
    expect(stepExported.isError).not.toBe(true)
    expect(stepExported.structuredContent.mode).toBe('solid-assembly')
    const stepText = String(stepExported.structuredContent.step_text)
    expect(stepText).toContain('ISO-10303-21;')
    expect(stepExported.content.some(c => c.type === 'resource')).toBe(true)

    const reimported = await callTool('cad_import_step', {
      step_text: stepText,
      include_direct_document: true,
    })
    expect(reimported.isError).not.toBe(true)
    const roundTrippedDoc = parseDirectDocument(String(reimported.structuredContent.direct_document))
    expect(roundTrippedDoc.bodies.length).toBeGreaterThanOrEqual(1)

    const report = await callTool('direct_report', { document: directDoc })
    expect(report.isError).not.toBe(true)
    expect(report.structuredContent.views).toEqual(['front', 'top', 'isometric'])
    expect(report.content.filter(c => c.type === 'image').length).toBe(3)

    const exported3mf = await callTool('direct_export', { document: directDoc, format: '3mf' })
    expect(exported3mf.isError).not.toBe(true)
    const zipBlob = Buffer.from(exported3mf.content.find(c => c.type === 'resource')!.resource!.blob!, 'base64')
    expect(zipBlob.readUInt32LE(0)).toBe(0x04034b50)
  })

  it('brokers bidirectional inspect_state, multi-format open_document, and capture_viewport through localEditorBridge', async () => {
    const plugin = localEditorBridge()
    let middlewareFn!: (req: IncomingMessage, res: ServerResponse, next: () => void) => void
    const configure = plugin.configureServer as (srv: {
      middlewares: { use: typeof middlewareFn }
      watcher: { on: () => void }
    }) => void
    configure({
      middlewares: {
        use: fn => {
          middlewareFn = fn
        },
      },
      watcher: { on: () => undefined },
    })
    const httpServer = createServer((req, res) => middlewareFn(req, res, () => res.writeHead(404).end()))
    await new Promise<void>(resolve => httpServer.listen(0, '127.0.0.1', resolve))
    const port = (httpServer.address() as { port: number }).port
    let tabLoopRunning = true
    const openedPayloads: Array<{ format: string; file_name?: string }> = []
    const pngHeaderBase64 = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]).toString('base64')

    const pollLoop = (async () => {
      while (tabLoopRunning) {
        try {
          const pollRes = await fetch(`http://127.0.0.1:${port}${LOCAL_EDITOR_PATH}`, {
            headers: {
              [LOCAL_EDITOR_HEADER]: 'poll',
              'sec-fetch-site': 'same-origin',
            },
          })
          if (pollRes.status === 200) {
            const job = (await pollRes.json()) as { id: string; request?: EditorBridgeCommandRequest }
            if (job.request) {
              let reply: EditorBridgeCommandReply
              if (job.request.action === 'inspect_state') {
                reply = {
                  ok: true,
                  status: 'ok',
                  state: {
                    mode: 'solid',
                    editor_open: true,
                    file_name: 'gear.r',
                    language: 'rush',
                    source_sha256: 'a'.repeat(64),
                    source_length: 42,
                    ...(job.request.include_source ? { source: '// @rush/1\nshow box([2mm,2mm,2mm])' } : {}),
                    rendering: false,
                    rendered_quality: 'full',
                    error: null,
                    warnings: [],
                    mesh_count: 1,
                    triangle_count: 12,
                    volume: 8,
                    surface_area: 24,
                    selection: { selected_mesh_index: 0, selected_indices: [0], isolated: false, selected_hit: null },
                    solid: { has_solid_draft: true, body_count: 2, group_count: 1, sketch_count: 0 },
                  },
                }
              } else if (job.request.action === 'open_document') {
                openedPayloads.push({ format: job.request.format, file_name: job.request.file_name })
                reply = {
                  ok: true,
                  status: 'opened',
                  opened_format: job.request.format,
                  file_name: job.request.file_name ?? 'untitled',
                }
              } else {
                reply = {
                  ok: true,
                  status: 'ok',
                  capture: {
                    capture_source: 'live-canvas',
                    mime_type: 'image/png',
                    width: 640,
                    height: 480,
                    byte_length: 8,
                    png_base64: pngHeaderBase64,
                  },
                }
              }
              await fetch(`http://127.0.0.1:${port}${LOCAL_EDITOR_PATH}`, {
                method: 'POST',
                headers: {
                  [LOCAL_EDITOR_HEADER]: `reply:200:${job.id}`,
                  'sec-fetch-site': 'same-origin',
                  'Content-Type': 'application/json',
                },
                body: JSON.stringify(reply),
              })
            }
          }
        } catch {
          break
        }
        await new Promise<void>(r => setTimeout(r, 15))
      }
    })()

    closeables.push(async () => {
      tabLoopRunning = false
      httpServer.closeAllConnections()
      await new Promise<void>(resolve => httpServer.close(() => resolve()))
      await pollLoop
    })

    // Wait for first poll registration
    await new Promise<void>(r => setTimeout(r, 40))

    const { callTool } = await createConnectedBackend()
    const status = await callTool('openscad_editor_status', { port })
    expect(status.structuredContent).toEqual({ port, status: 'tab_ready' })

    const state = await callTool('editor_inspect_state', { port, include_source: true })
    expect(state.isError).not.toBe(true)
    expect(state.structuredContent.status).toBe('ok')
    expect((state.structuredContent.state as { mode: string; source: string }).mode).toBe('solid')
    expect((state.structuredContent.state as { source: string }).source).toContain('@rush/1')

    for (const fmt of ['openscad', 'rush', 'direct', 'step'] as const) {
      const opened = await callTool('editor_open_document', {
        port,
        format: fmt,
        content: 'sample-content',
        file_name: `sample.${fmt}`,
      })
      expect(opened.isError).not.toBe(true)
      expect(opened.structuredContent).toMatchObject({ port, status: 'opened', opened_format: fmt })
    }
    expect(openedPayloads.map(p => p.format)).toEqual(['openscad', 'rush', 'direct', 'step'])

    const shot = await callTool('editor_capture_viewport', { port })
    expect(shot.isError).not.toBe(true)
    expect(shot.structuredContent).toMatchObject({
      port,
      status: 'ok',
      capture_source: 'live-canvas',
      width: 640,
      height: 480,
    })
    expect(shot.content.some(c => c.type === 'image' && c.mimeType === 'image/png')).toBe(true)
  })

  it('broadcasts open commands across hidden and visible tabs without letting a background tab starve the visible tab', async () => {
    const plugin = localEditorBridge()
    let middlewareFn!: (req: IncomingMessage, res: ServerResponse, next: () => void) => void
    const configure = plugin.configureServer as (srv: {
      middlewares: { use: typeof middlewareFn }
      watcher: { on: () => void }
    }) => void
    configure({
      middlewares: {
        use: fn => {
          middlewareFn = fn
        },
      },
      watcher: { on: () => undefined },
    })
    const httpServer = createServer((req, res) => middlewareFn(req, res, () => res.writeHead(404).end()))
    await new Promise<void>(resolve => httpServer.listen(0, '127.0.0.1', resolve))
    const port = (httpServer.address() as { port: number }).port
    let running = true
    const seenByHidden: string[] = []
    const seenByVisible: string[] = []
    let inspectedBy = ''

    const startTab = (tabId: string, visible: boolean, intervalMs: number, out: string[]) =>
      (async () => {
        while (running) {
          try {
            const pollRes = await fetch(`http://127.0.0.1:${port}${LOCAL_EDITOR_PATH}`, {
              headers: {
                [LOCAL_EDITOR_HEADER]: 'poll',
                [LOCAL_EDITOR_TAB_HEADER]: `${tabId}:${visible ? '1' : '0'}`,
                'sec-fetch-site': 'same-origin',
              },
            })
            if (pollRes.status === 200) {
              const job = (await pollRes.json()) as {
                id: string
                bundle?: { document?: { id?: string } }
                request?: EditorBridgeCommandRequest
              }
              if (job.bundle) {
                out.push(`handoff:${job.bundle.document?.id ?? 'unknown'}`)
                await fetch(`http://127.0.0.1:${port}${LOCAL_EDITOR_PATH}`, {
                  method: 'POST',
                  headers: {
                    [LOCAL_EDITOR_HEADER]: `opened:${job.id}`,
                    [LOCAL_EDITOR_TAB_HEADER]: `${tabId}:${visible ? '1' : '0'}`,
                    'sec-fetch-site': 'same-origin',
                  },
                })
              } else if (job.request?.action === 'open_document') {
                out.push(`doc:${job.request.file_name ?? 'untitled'}`)
                await fetch(`http://127.0.0.1:${port}${LOCAL_EDITOR_PATH}`, {
                  method: 'POST',
                  headers: {
                    [LOCAL_EDITOR_HEADER]: `reply:200:${job.id}`,
                    [LOCAL_EDITOR_TAB_HEADER]: `${tabId}:${visible ? '1' : '0'}`,
                    'sec-fetch-site': 'same-origin',
                    'Content-Type': 'application/json',
                  },
                  body: JSON.stringify({
                    ok: true,
                    status: 'opened',
                    opened_format: job.request.format,
                    file_name: job.request.file_name ?? 'untitled',
                  } satisfies EditorBridgeCommandReply),
                })
              } else if (job.request?.action === 'inspect_state') {
                inspectedBy = tabId
                await fetch(`http://127.0.0.1:${port}${LOCAL_EDITOR_PATH}`, {
                  method: 'POST',
                  headers: {
                    [LOCAL_EDITOR_HEADER]: `reply:200:${job.id}`,
                    [LOCAL_EDITOR_TAB_HEADER]: `${tabId}:${visible ? '1' : '0'}`,
                    'sec-fetch-site': 'same-origin',
                    'Content-Type': 'application/json',
                  },
                  body: JSON.stringify({
                    ok: true,
                    status: 'ok',
                    state: {
                      mode: 'code',
                      editor_open: true,
                      file_name: 'hook.scad',
                      language: 'openscad',
                      source_sha256: 'b'.repeat(64),
                      source_length: 8,
                      rendering: false,
                      rendered_quality: 'full',
                      error: null,
                      warnings: [],
                      mesh_count: 1,
                      triangle_count: 82,
                      volume: 100,
                      surface_area: 200,
                      selection: {
                        selected_mesh_index: null,
                        selected_indices: [],
                        isolated: false,
                        selected_hit: null,
                      },
                      solid: { has_solid_draft: false, body_count: null, group_count: null, sketch_count: null },
                    },
                  } satisfies EditorBridgeCommandReply),
                })
              }
            }
          } catch {
            break
          }
          await new Promise<void>(r => setTimeout(r, intervalMs))
        }
      })()

    // Hidden tab polls much faster (10ms) than visible tab (45ms); previously hidden stole every command.
    const hiddenLoop = startTab('tab-hidden', false, 10, seenByHidden)
    const visibleLoop = startTab('tab-visible', true, 45, seenByVisible)
    closeables.push(async () => {
      running = false
      httpServer.closeAllConnections()
      await new Promise<void>(resolve => httpServer.close(() => resolve()))
      await Promise.all([hiddenLoop, visibleLoop])
    })

    await new Promise<void>(r => setTimeout(r, 70))
    const { callTool } = await createConnectedBackend()
    await callTool('openscad_save_model', {
      id: 'hook-demo',
      name: 'hook.scad',
      source: 'cube(4);',
    })

    const openedCatalog = await callTool('openscad_open_in_editor', { model_id: 'hook-demo', port })
    expect(openedCatalog.isError).not.toBe(true)
    expect(openedCatalog.structuredContent).toMatchObject({ model_id: 'hook-demo', status: 'opened' })
    expect(seenByVisible).toContain('handoff:hook-demo')
    expect(seenByHidden).toContain('handoff:hook-demo')

    const openedDirect = await callTool('editor_open_document', {
      port,
      format: 'openscad',
      content: 'sphere(3);',
      file_name: 'sphere.scad',
    })
    expect(openedDirect.isError).not.toBe(true)
    expect(seenByVisible).toContain('doc:sphere.scad')
    expect(seenByHidden).toContain('doc:sphere.scad')

    const inspected = await callTool('editor_inspect_state', { port })
    expect(inspected.isError).not.toBe(true)
    expect(inspectedBy).toBe('tab-visible')
  })

  it('round-trips exact Rush curves and the displayed basis through OpenCLI files', async () => {
    const store = await DuckDbModelStore.open(':memory:')
    const backend = createRushGraphMcpServer({ store, localEditor: true })
    const bridge = await CodeModeBackendBridge.connect(backend)
    const dir = mkdtempSync(join(tmpdir(), 'osv-splines-'))
    try {
      const source = readFileSync('examples/rush/circle-extrusion.r', 'utf8')
      const curve = source.split('.surface_extrude')[0]!
      for (const [program, family] of [
        [curve, 'curves'],
        [source, 'surfaces'],
      ] as const) {
        writeFileSync(join(dir, 'a.r'), program)
        expect((await runSmartFileCheck(bridge, 'a.r', dir)).kind).toBe('rush-nurbs')
        await runSmartFileExport(bridge, 'a.r', 'a.json', undefined, dir)
        const doc = JSON.parse(readFileSync(join(dir, 'a.json'), 'utf8'))
        expect(doc.language).toBe('rush/nurbs-1')
        expect((await runSmartFileCheck(bridge, 'a.json', dir)).kind).toBe('rush-nurbs')
        await runSmartFileExport(bridge, 'a.json', 'b.step', undefined, dir)
        await runSmartFileExport(bridge, 'a.r', 'a.stp', undefined, dir)
        expect(readFileSync(join(dir, 'a.stp'), 'utf8')).toBe(readFileSync(join(dir, 'b.step'), 'utf8'))
        const checked = await runSmartFileCheck(bridge, 'a.stp', dir)
        expect(checked.report.report).toMatchObject({ solid: false, kind: family, count: 1, protocol: 'AP242' })
        const { language, ...legacy } = doc
        writeFileSync(join(dir, 'legacy.json'), JSON.stringify({ ...legacy, schema: language }))
        expect((await runSmartFileCheck(bridge, 'legacy.json', dir)).kind).toBe('rush-nurbs')
        writeFileSync(join(dir, 'bad.json'), JSON.stringify({ ...doc, schema: 'rush/ir-1' }))
        await expect(runSmartFileExport(bridge, 'bad.json', 'a.stp', undefined, dir)).rejects.toThrow(
          /Conflicting Rush/,
        )
      }
    } finally {
      await bridge.close()
      await store.close()
      rmSync(dir, { recursive: true, force: true })
    }
  }, 180000)

  it('generates valid OpenCLI Specification, executes smart file check/export, parses @file CLI args, and validates @jackwener/opencli adapters', async () => {
    const store = await DuckDbModelStore.open(':memory:')
    const backend = createRushGraphMcpServer({ store, localEditor: true })
    const bridge = await CodeModeBackendBridge.connect(backend)
    closeables.push(async () => {
      await bridge.close()
      await store.close()
    })

    const spec = await generateOpenCliSpec(bridge)
    expect(spec.opencliVersion).toBe(OPENCLI_SPEC_VERSION)
    expect(spec.commands.map(c => c.name)).toEqual([
      'spec',
      'tools',
      'call',
      'codemode',
      'check',
      'export',
      'editor',
      'mcp',
    ])
    const callDomains = spec.commands.find(c => c.name === 'call')?.commands ?? []
    expect(callDomains.length).toBeGreaterThanOrEqual(7)

    const scratch = mkdtempSync(join(tmpdir(), 'osv-opencli-test-'))
    try {
      const rushFile = join(scratch, 'part.r')
      const out3mf = join(scratch, 'part.3mf')
      writeFileSync(rushFile, '// @rush/1\nbody = box([5mm, 4mm, 3mm])\nshow body\nassert body.isWatertight()\n')

      const targetObj: Record<string, unknown> = {}
      applyDotPathAssignment(targetObj, `source=@${rushFile}`, scratch)
      applyDotPathAssignment(targetObj, 'nested.enabled=true', scratch)
      expect(String(targetObj.source)).toContain('@rush/1')
      expect((targetObj.nested as { enabled: boolean }).enabled).toBe(true)

      const parsedCall = parseOsvCliArgs(
        ['call', 'rush_frontend_compile', '--set', `source=@${rushFile}`, '-o', out3mf],
        {},
        scratch,
      )
      expect(parsedCall.kind).toBe('call')
      if (parsedCall.kind === 'call') {
        expect(String(parsedCall.args.source)).toContain('box([5mm, 4mm, 3mm])')
      }

      const checked = await runSmartFileCheck(bridge, rushFile, scratch)
      expect(checked.kind).toBe('rush')
      expect((checked.report.analysis as { volume: number }).volume).toBeCloseTo(60)

      const exported = await runSmartFileExport(bridge, rushFile, out3mf, undefined, scratch)
      expect(exported.format).toBe('3mf')
      expect(readFileSync(out3mf).readUInt32LE(0)).toBe(0x04034b50)
    } finally {
      rmSync(scratch, { recursive: true, force: true })
    }

    const adapters = [
      statusAdapter,
      stateAdapter,
      openAdapter,
      screenshotAdapter,
      toolsAdapter,
      execAdapter,
      checkAdapter,
      exportAdapter,
    ]
    expect(adapters.map(a => a.name)).toEqual([
      'status',
      'state',
      'open',
      'screenshot',
      'tools',
      'exec',
      'check',
      'export',
    ])
    for (const adapter of adapters) {
      expect(adapter.site).toBe('openscad-viewer')
      expect(typeof adapter.run).toBe('function')
    }
  })
})
