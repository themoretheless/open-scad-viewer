import { CURRENT_RUNTIME_GEOMETRY_EVIDENCE } from '../src/core/currentRuntimeGeometryEvidence'
import { compileRushGraph } from '../src/language/rushGraph'
import { RUSH_GRAPH_PREVIEW_TRIANGLE_LIMIT } from '../src/mcp/rushGraphPreview'
import { CURRENT_GEOMETRY_MANIFEST_VERSIONS, GEOMETRY_MANIFEST_ARCHIVE } from '../src/core/geometryExecution'
import { createHash } from 'node:crypto'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fromJsonSchema, InMemoryTransport, type JSONRPCMessage } from '@modelcontextprotocol/server'
import { createRushGraphMcpServer as createOpenScadMcpServer } from '../src/mcp/createRushGraphServer'
import { BoundedTransport } from '../src/mcp/boundedTransport'
import { persistedFailureStatus } from '../src/mcp/createServer'
import { DuckDbModelStore } from '../src/mcp/duckdbModelStore'
import { HeadlessGeometryService, type McpGeometryService } from '../src/mcp/geometryService'
import type { ModelStore } from '../src/mcp/modelStore'
import { canonicalJson } from '../src/mcp/engineManifest'

interface JsonRpcResponse {
  jsonrpc: '2.0'
  id: number
  result?: Record<string, unknown>
  error?: { code: number; message: string }
}

const closeables: Array<() => Promise<void>> = []

afterEach(async () => {
  await Promise.all(closeables.splice(0).map(close => close()))
})

async function connectedServer(
  options: {
    maxInFlightRequests?: number
    decorateStore?: (store: ModelStore) => ModelStore
    geometry?: McpGeometryService
  } = {},
) {
  const baseStore = await DuckDbModelStore.open(':memory:')
  const store = options.decorateStore?.(baseStore) ?? baseStore
  const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair()
  const boundedTransport = new BoundedTransport(serverTransport, {
    maxInFlightRequests: options.maxInFlightRequests ?? 8,
    maxPendingOutboundMessages: 24,
  })
  const settledIds = new Set<string | number>()
  const server = createOpenScadMcpServer({
    store,
    geometry: options.geometry,
    onRequestSettled: requestId => {
      settledIds.add(requestId)
      boundedTransport.settleRequest(requestId)
    },
    onRequestCancelled: requestId => boundedTransport.cancelRequest(requestId),
  })
  const pending = new Map<number, (response: JsonRpcResponse) => void>()
  const notifications: string[] = []
  clientTransport.onmessage = message => {
    if ('id' in message && typeof message.id === 'number' && ('result' in message || 'error' in message)) {
      pending.get(message.id)?.(message as JsonRpcResponse)
      pending.delete(message.id)
    } else if ('method' in message && typeof message.method === 'string') {
      notifications.push(message.method)
    }
  }
  await clientTransport.start()
  await server.connect(boundedTransport)
  let nextId = 1

  const request = async (method: string, params: Record<string, unknown> = {}) => {
    const id = nextId++
    const response = new Promise<JsonRpcResponse>((resolve, reject) => {
      const timeout = setTimeout(() => {
        pending.delete(id)
        reject(new Error(`Timed out waiting for ${method}`))
      }, 5_000)
      pending.set(id, value => {
        clearTimeout(timeout)
        resolve(value)
      })
    })
    await clientTransport.send({ jsonrpc: '2.0', id, method, params } as JSONRPCMessage)
    const value = await response
    await new Promise<void>(resolve => queueMicrotask(resolve))
    if (value.error) throw new Error(`${value.error.code}: ${value.error.message}`)
    return value.result ?? {}
  }

  const initialize = await request('initialize', {
    protocolVersion: '2025-11-25',
    capabilities: {},
    clientInfo: { name: 'open-scad-viewer-test', version: '1.0.0' },
  })
  await clientTransport.send({ jsonrpc: '2.0', method: 'notifications/initialized' } as JSONRPCMessage)

  closeables.push(async () => {
    await server.close()
    await baseStore.close()
  })
  return { request, server, store: baseStore, notifications, initialize, clientTransport, settledIds }
}

describe('OpenSCAD MCP server', () => {
  it('does not leak legacy admission when cancellation races the built-in ping handler', async () => {
    const { request, clientTransport, settledIds } = await connectedServer({ maxInFlightRequests: 1 })
    const pingId = 90
    await Promise.all([
      clientTransport.send({ jsonrpc: '2.0', id: pingId, method: 'ping', params: {} }),
      clientTransport.send({
        jsonrpc: '2.0',
        method: 'notifications/cancelled',
        params: { requestId: pingId, reason: 'cancel built-in handler' },
      }),
    ])
    await vi.waitFor(() => expect(settledIds.has(pingId)).toBe(true))
    await new Promise<void>(resolve => setTimeout(resolve, 0))

    const listed = (await request('tools/list')) as { tools: unknown[] }
    expect(listed.tools.length).toBeGreaterThan(0)
  })

  it('advertises tools and persists a model exposed as an MCP resource', async () => {
    const { request, initialize } = await connectedServer()
    expect(initialize.instructions).toContain('openscad_check')
    expect(initialize.instructions).toContain('First call rush_language')
    const listed = (await request('tools/list')) as {
      tools: Array<{
        name: string
        outputSchema?: unknown
        annotations?: { destructiveHint?: boolean; readOnlyHint?: boolean }
      }>
    }
    expect(listed.tools.map(tool => tool.name).sort()).toEqual(
      [
        'brep_qualify_closed',
        'brep_rebuild_material',
        'brep_classify_point',
        'brep_ray_material',
        'brep_sheet_compound',
        'brep_free_edges',
        'brep_split_edge',
        'brep_sew_free_edges',
        'brep_close_gaps',
        'brep_fill_holes',
        'brep_check_faces',
        'subdivision_to_brep',
        'brep_verify_sewn_chain',
        'cad_parse_quantity',
        'brep_inspect_defects',
        'brep_sew',
        'brep_support_contact',
        'brep_graph_boolean',
        'brep_graph_snapshot',
        'brep_exchange_export',
        'brep_exchange_import',
        'brep_step_pmi',
        'brep_nurbs_import_step_lod0',
        'brep_nurbs_export_step_lod0',
        'brep_nurbs_step_lod0_hausdorff_estimate',
        'brep_export_step_assembly',
        'brep_import_step_assembly',
        'brep_extract_body',
        'brep_mass_bounds',
        'nurbs_trimmed_moments',
        'brep_make_box',
        'brep_make_primitive',
        'brep_move_with_clearance',
        'brep_turn_with_clearance',
        'brep_assemble_solids',
        'brep_check_clearance',
        'brep_solid_boolean',
        'brep_full_round',
        'brep_direct_edit',
        'brep_direct_history',
        'brep_feature_history',
        'brep_edge_chords',
        'brep_finish_bore',
        'brep_ridge_corner',
        'brep_miter_shell',
        'brep_thicken_surface',
        'brep_make_graph_solid',
        'brep_make_uv_sheet',
        'brep_sample_loop',
        'brep_route_face_pairs',
        'brep_partition_face',
        'brep_merge_faces',
        'brep_repair_surface_seams',
        'brep_sheet_boolean',
        'brep_validate_continuous',
        'nurbs_affine_chart',
        'nurbs_analytic_section',
        'nurbs_compare_surfaces',
        'nurbs_derivatives',
        'nurbs_extract_bezier',
        'nurbs_export_step_splines',
        'nurbs_import_step_splines',
        'nurbs_extend_curve',
        'nurbs_extend_surface',
        'nurbs_graph_clearance',
        'nurbs_graph_section',
        'nurbs_normal_margin',
        'nurbs_patches_tessellate',
        'nurbs_quadratic_contacts',
        'nurbs_intersect',
        'nurbs_lift_pcurve',
        'nurbs_partition_surface',
        'nurbs_surface_self_intersection_audit',
        'nurbs_surface_iso_self_intersection_audit',
        'nurbs_recognize_surface',
        'nurbs_reduce_revolved_surface',
        'nurbs_ruled_partition',
        'brep_ruled_partition_boolean',
        'brep_ruled_slice',
        'brep_ruled_regions',
        'brep_ruled_slice_regions',
        'nurbs_ruled_stack',
        'brep_make_ruled_solid',
        'brep_ruled_boolean',
        'nurbs_ruled_volume',
        'nurbs_restrict_surface',
        'nurbs_section_trace',
        'nurbs_verify_edge',
        'brep_inspect_contacts',
        'brep_solid_distance',
        'cad_drawing_sheet',
        'cad_export_iges',
        'cad_export_step',
        'cad_import_iges',
        'cad_import_step',
        'cad_iso286_fit',
        'cae_frame_analyze',
        'cae_printed_solid_analyze',
        'cae_truss_analyze',
        'cam_inspect_gcode',
        'cam_laser_section_plan',
        'cam_print_readiness',
        'cam_slice_gcode',
        'direct_create_document',
        'direct_export',
        'direct_inspect_document',
        'direct_report',
        'mesh_convert',
        'mesh_inspect',
        'mesh_repair',
        'rush_check',
        'rush_compile',
        'rush_export',
        'rush_generate',
        'rush_interference',
        'rush_language',
        'rush_modify',
        'rush_nurbs_build',
        'rush_nurbs_compile',
        'rush_nurbs_evaluate',
        'rush_nurbs_export',
        'rush_nurbs_intersect',
        'rush_nurbs_language',
        'rush_nurbs_offset_deviation',
        'rush_report',
        'rush_set_parameters',
        'rush_svg_export',
        'rush_svg_extrude',
        'rush_svg_preview',
        'rush_frontend_compile',
        'openscad_analyze',
        'openscad_brep_capabilities',
        'openscad_build_history',
        'openscad_catalog_stats',
        'openscad_check',
        'openscad_compare',
        'openscad_customize',
        'openscad_customize_model',
        'openscad_delete_model',
        'openscad_direct_transaction',
        'openscad_export',
        'openscad_export_handoff_bundle',
        'openscad_get_model',
        'openscad_import_handoff_bundle',
        'openscad_independent_check',
        'openscad_independent_export',
        'openscad_list_engines',
        'openscad_list_model_revisions',
        'openscad_list_models',
        'openscad_official_check',
        'openscad_official_export',
        'openscad_official_status',
        'openscad_parameter_sweep',
        'openscad_save_model',
        'sketch_solve',
      ].sort(),
    )
    for (const tool of listed.tools) {
      expect(tool.outputSchema, `${tool.name} should declare outputSchema`).toBeDefined()
    }
    const tools = new Map(listed.tools.map(tool => [tool.name, tool]))
    expect(tools.get('openscad_analyze')?.annotations).toMatchObject({
      readOnlyHint: false,
      destructiveHint: true,
    })
    expect(tools.get('openscad_export')?.annotations).toMatchObject({
      readOnlyHint: false,
      destructiveHint: true,
    })
    expect(tools.get('openscad_check')?.annotations).toMatchObject({
      readOnlyHint: true,
      destructiveHint: false,
      idempotentHint: true,
    })
    expect(tools.get('openscad_independent_check')?.annotations).toMatchObject({
      readOnlyHint: true,
      destructiveHint: false,
      idempotentHint: false,
    })
    expect(tools.get('openscad_independent_export')?.annotations).toMatchObject({
      readOnlyHint: false,
      destructiveHint: false,
      idempotentHint: true,
    })
    expect(tools.get('openscad_compare')?.annotations).toMatchObject({
      readOnlyHint: true,
      destructiveHint: false,
    })
    expect(tools.get('openscad_customize_model')?.annotations).toMatchObject({
      readOnlyHint: false,
      destructiveHint: true,
    })

    const called = (await request('tools/call', {
      name: 'openscad_save_model',
      arguments: { id: 'integration:part', name: 'Integration', source: 'cube(3);' },
    })) as { structuredContent: { model: { id: string; revision: number; resource_uri: string } } }
    expect(called.structuredContent.model).toMatchObject({
      id: 'integration:part',
      revision: 0,
      resource_uri: 'openscad://models/integration%3Apart',
    })

    const resource = (await request('resources/read', {
      uri: called.structuredContent.model.resource_uri,
    })) as {
      contents: Array<{ text: string; mimeType: string }>
    }
    expect(resource.contents).toEqual([
      expect.objectContaining({
        text: 'cube(3);',
        mimeType: 'text/x-openscad',
      }),
    ])

    // The product keeps its 250 ms cold-start admission budget. Poll the
    // resource until the asynchronous provider is ready before asserting it.
    await expect
      .poll(
        async () => {
          const capabilities = (await request('resources/read', {
            uri: 'openscad://capabilities',
          })) as { contents: Array<{ text: string }> }
          return JSON.parse(capabilities.contents[0].text) as Record<string, unknown>
        },
        { timeout: 10_000 },
      )
      .toMatchObject({
        protocol_versions: expect.arrayContaining(['2026-07-28', '2025-11-25']),
        geometry_engines: {
          source_directed_routing: true,
          automatic_fallback: false,
          engines: [
            { engine_class: 'mesh', permanent: true, availability: 'available' },
            { engine_class: 'brep', permanent: true, availability: 'available' },
          ],
        },
        geometry_host: {
          id: 'mcp-geometry-host-isolation-v1',
          contract_version: 1,
          scope: 'node-mcp-stdio',
          boundary: 'worker-thread',
          provider_lifecycle: 'disposable-worker-per-job',
          limits: {
            max_admitted_jobs: 8,
            max_concurrent_workers: 1,
            job_deadline_ms: 30_000,
            startup_timeout_ms: 10_000,
            cancellation_grace_ms: 25,
            worker_join_timeout_ms: 5_000,
          },
          enforcement: {
            queue_time_in_deadline: true,
            hard_terminate_after_cancel_grace: true,
            worker_terminal_settles_only_after_join: true,
            next_job_only_after_worker_join: true,
            join_timeout_rejects_and_quarantines: true,
            unjoined_worker_unref_on_quarantine: true,
            host_environment_inherited: false,
            quarantine_after_join_timeout: true,
            worker_reuse: false,
          },
          residual_risks: {
            subprocess_boundary: false,
            os_enforced_memory_limit: false,
            filesystem_sandbox: false,
            network_sandbox: false,
            worker_threads_share_process: true,
          },
        },
        limits: { pending_geometry_jobs: 8 },
        persistence: { arbitrary_sql: false, browser_indexeddb_synchronized: false },
      })
  })

  it('discovers immutable engine manifests and executes B-rep without mesh fallback', async () => {
    const { request } = await connectedServer()
    const listed = (await request('tools/call', {
      name: 'openscad_list_engines',
      arguments: {},
    })) as {
      structuredContent: {
        geometry_engines: {
          automatic_fallback: boolean
          engines: Array<{
            engine_class: string
            availability: string
            manifest_resource_uri: string
          }>
        }
      }
    }
    expect(listed).toHaveProperty('structuredContent')
    expect(listed.structuredContent.geometry_engines).toMatchObject({
      automatic_fallback: false,
      engines: [
        {
          engine_class: 'mesh',
          availability: 'available',
          manifest_resource_uri: `openscad://engines/mesh/capabilities/${CURRENT_GEOMETRY_MANIFEST_VERSIONS.mesh}`,
        },
        { engine_class: 'brep', availability: 'available' },
      ],
    })

    const brepManifestUri = listed.structuredContent.geometry_engines.engines[1].manifest_resource_uri
    const manifest = (await request('resources/read', { uri: brepManifestUri })) as {
      contents: Array<{ text: string }>
    }
    const manifestJson = JSON.parse(manifest.contents[0].text) as Record<string, unknown>
    expect(manifestJson).toMatchObject({
      engine_class: 'brep',
      permanent: true,
      input_contract: 'semantic-program-required',
      semantic_program_version: 'semantic-program-contract-v1',
      capability_manifest_version: CURRENT_GEOMETRY_MANIFEST_VERSIONS.brep,
      manifest_digest: expect.stringMatching(/^[a-f0-9]{64}$/),
      capabilities: expect.arrayContaining(['geometry.brep', 'csg.boolean']),
      planned_capabilities: [],
      limits: { sourceCharacters: 250_000, triangles: 750_000 },
      isolation: 'in-process-serialized',
      deployment: 'node-mcp',
      qualification: {
        status: 'qualified',
        record_id: CURRENT_RUNTIME_GEOMETRY_EVIDENCE.recordId,
        corpus_version: CURRENT_RUNTIME_GEOMETRY_EVIDENCE.corpusVersion,
        target: 'browser-worker/node-mcp',
      },
      dependency: {
        package_name: 'workspace:geometry-bridge',
        sbom_ref: 'THIRD_PARTY_NOTICES.md',
        sbom_sha256: expect.stringMatching(/^[a-f0-9]{64}$/),
      },
      rollback_compatibility: {
        disable_engine_capability: true,
        source_contract_preserved: true,
        cross_engine_fallback: false,
        minimum_catalog_schema: 3,
      },
      automatic_fallback: false,
    })
    expect(manifestJson).not.toHaveProperty('availability')
    expect(manifestJson).not.toHaveProperty('unavailable_reason')

    const meshManifest = (await request('resources/read', {
      uri: 'openscad://engines/mesh/capabilities/own-rust-node-v1',
    })) as { contents: Array<{ text: string }> }
    const meshManifestJson = JSON.parse(meshManifest.contents[0].text) as Record<string, unknown>
    expect(meshManifestJson).toMatchObject({
      engine_class: 'mesh',
      capability_manifest_version: 'own-rust-node-v1',
      isolation: 'in-process-serialized',
      dependency: {
        package_name: 'workspace:geometry-bridge',
        license_expression: 'MIT',
        sbom_ref: 'THIRD_PARTY_NOTICES.md',
        sbom_sha256: expect.stringMatching(/^[a-f0-9]{64}$/),
        lockfile_sha256: expect.stringMatching(/^[a-f0-9]{64}$/),
      },
    })
    expect(meshManifestJson).not.toHaveProperty('geometry_host')
    expect(meshManifestJson).not.toHaveProperty('mcp_host_contract_id')
    await expect(
      request('resources/read', {
        uri: 'openscad://engines/mesh/capabilities/manifold-node-v1',
      }),
    ).rejects.toThrow(/not found/i)
    await expect(
      request('resources/read', {
        uri: 'openscad://engines/brep/capabilities/own-rust-node-v1',
      }),
    ).rejects.toThrow(/not found/i)
    await expect(
      request('resources/read', {
        uri: 'openscad://engines/mesh/capabilities/missing-v1',
      }),
    ).rejects.toThrow(/not found/i)

    const parity = (await request('resources/read', { uri: 'openscad://parity' })) as {
      contents: Array<{ text: string }>
    }
    const parityJson = JSON.parse(parity.contents[0].text) as {
      policy: { payload: unknown; sha256: string }
      engines: Array<Record<string, unknown>>
      [key: string]: unknown
    }
    expect(parityJson).toMatchObject({
      cross_engine_geometric_equivalence: false,
      mcp_host: {
        id: 'mcp-geometry-host-isolation-v1',
        boundary: 'worker-thread',
        provider_lifecycle: 'disposable-worker-per-job',
        residual_risks: {
          subprocess_boundary: false,
          os_enforced_memory_limit: false,
        },
      },
      policy: { id: 'engine-routing-contract-v1', sha256: expect.stringMatching(/^[a-f0-9]{64}$/) },
      corpus: {
        id: 'browser-mcp-engine-parity',
        version: null,
        sha256: null,
        result_sha256: null,
        qualified_at: null,
      },
      engines: [
        {
          engine_class: 'mesh',
          manifest_digest: expect.stringMatching(/^[a-f0-9]{64}$/),
          kernel_fingerprint: GEOMETRY_MANIFEST_ARCHIVE[CURRENT_GEOMETRY_MANIFEST_VERSIONS.mesh].kernelFingerprint,
          browser_mcp_status: 'qualification-pending',
          mcp_target: 'node-wasm-disposable-worker',
          mcp_isolation: 'in-process-serialized',
          mcp_provider_manifest_isolation: 'in-process-serialized',
          mcp_host_isolation: 'disposable-worker-per-job',
          mcp_host_contract_id: 'mcp-geometry-host-isolation-v1',
        },
        {
          engine_class: 'brep',
          manifest_digest: expect.stringMatching(/^[a-f0-9]{64}$/),
          kernel_fingerprint: GEOMETRY_MANIFEST_ARCHIVE[CURRENT_GEOMETRY_MANIFEST_VERSIONS.brep].kernelFingerprint,
          browser_mcp_status: 'qualification-pending',
          mcp_provider_manifest_isolation: 'in-process-serialized',
          mcp_host_isolation: 'disposable-worker-per-job',
          mcp_host_contract_id: 'mcp-geometry-host-isolation-v1',
        },
      ],
    })
    expect(createHash('sha256').update(canonicalJson(parityJson.policy.payload)).digest('hex')).toBe(
      parityJson.policy.sha256,
    )
    expect(parityJson.policy.payload).not.toHaveProperty('mcp_host')
    expect(parityJson.policy.payload).not.toHaveProperty('geometry_host')
    const advertisedEngines = listed.structuredContent.geometry_engines.engines
    expect(
      parityJson.engines.map(engine => ({
        engine_class: engine.engine_class,
        capability_manifest_version: engine.capability_manifest_version,
        manifest_digest: engine.manifest_digest,
        kernel_fingerprint: engine.kernel_fingerprint,
      })),
    ).toEqual(
      advertisedEngines.map(engine => ({
        engine_class: engine.engine_class,
        capability_manifest_version: (engine as unknown as Record<string, unknown>).capability_manifest_version,
        manifest_digest: (engine as unknown as Record<string, unknown>).manifest_digest,
        kernel_fingerprint: (engine as unknown as Record<string, unknown>).kernel_fingerprint,
      })),
    )

    const source = '// @language openscad-viewer/brep-1\ncube(1);'
    const checked = (await request('tools/call', {
      name: 'openscad_check',
      arguments: { source, quality: 'full' },
    })) as { isError?: boolean; structuredContent: { analysis: { execution: { engine_class: string } } } }
    expect(checked).toMatchObject({
      structuredContent: {
        analysis: { execution: { engine_class: 'brep' } },
      },
    })

    const analyzed = (await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { source, quality: 'full' },
    })) as {
      isError?: boolean
      structuredContent: {
        build: { status: string; execution: { engine_class: string; evidence: string } }
      }
    }
    expect(analyzed).toMatchObject({
      structuredContent: {
        build: {
          status: 'succeeded',
          execution: { engine_class: 'brep', evidence: 'runtime' },
        },
      },
    })
  })

  it('returns a schema-valid public error when engine discovery fails', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const geometry = new HeadlessGeometryService()
    vi.spyOn(geometry, 'capabilities').mockRejectedValue(new Error('synthetic engine discovery failure'))
    const { request } = await connectedServer({ geometry })
    const listed = (await request('tools/list')) as {
      tools: Array<{ name: string; outputSchema?: Record<string, unknown> }>
    }
    const outputSchema = listed.tools.find(tool => tool.name === 'openscad_list_engines')?.outputSchema

    const failed = (await request('tools/call', {
      name: 'openscad_list_engines',
      arguments: {},
    })) as {
      isError: boolean
      structuredContent: {
        error: { code: string; retryable: boolean; correlation_id: string }
      }
    }

    expect(failed).toMatchObject({
      isError: true,
      structuredContent: {
        error: {
          code: 'internal_error',
          retryable: true,
          correlation_id: expect.any(String),
        },
      },
    })
    expect(outputSchema).toBeDefined()
    const validation = await fromJsonSchema(outputSchema!)['~standard'].validate(failed.structuredContent)
    expect(validation).not.toHaveProperty('issues')
    log.mockRestore()
  })

  it('keeps runtime provenance when persistence fails after geometry completed', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    let recordAttempts = 0
    const { request } = await connectedServer({
      decorateStore: store =>
        new Proxy(store, {
          get(target, property) {
            if (property === 'recordBuild') {
              return async (...args: Parameters<ModelStore['recordBuild']>) => {
                recordAttempts++
                if (recordAttempts === 1) throw new Error('injected persistence failure')
                return await target.recordBuild(...args)
              }
            }
            const value = Reflect.get(target, property, target) as unknown
            return typeof value === 'function' ? value.bind(target) : value
          },
        }),
    })

    const result = (await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { source: 'cube(1);', quality: 'full' },
    })) as {
      isError: boolean
      structuredContent: {
        execution: { engine_class: string; evidence: string }
        build: { status: string; execution: { engine_class: string; evidence: string } }
        error: { code: string }
      }
    }
    expect(result).toMatchObject({
      isError: true,
      structuredContent: {
        execution: { engine_class: 'mesh', evidence: 'runtime' },
        build: {
          status: 'failed',
          execution: { engine_class: 'mesh', evidence: 'runtime' },
        },
        error: { code: 'internal_error' },
      },
    })
    expect(recordAttempts).toBe(2)
    log.mockRestore()
  })

  it('does not rewrite an unrelated late failure as cancellation after the request signal aborts', () => {
    const request = new AbortController()
    request.abort('client stopped waiting')
    expect(request.signal.aborted).toBe(true)
    expect(persistedFailureStatus(new Error('unrelated provider failure settled after abort'))).toBe('failed')
    expect(persistedFailureStatus(new DOMException('cancelled', 'AbortError'))).toBe('cancelled')
  })

  it('advertises the source selector as an inspectable JSON Schema XOR', async () => {
    const { request } = await connectedServer()
    const listed = (await request('tools/list')) as {
      tools: Array<{
        name: string
        inputSchema: {
          anyOf?: Array<{
            required?: string[]
            properties?: Record<string, unknown>
          }>
        }
      }>
    }
    const analyze = listed.tools.find(tool => tool.name === 'openscad_analyze')
    const variants = analyze?.inputSchema.anyOf

    expect(variants).toHaveLength(2)
    expect(variants?.map(variant => variant.required)).toEqual([['source'], ['model_id']])
    expect(variants?.[0].properties?.model_id).toEqual({ not: {} })
    expect(variants?.[1].properties?.source).toEqual({ not: {} })

    const neither = (await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { quality: 'full' },
    })) as { isError: boolean; content: Array<{ text: string }> }
    const both = (await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { source: 'cube(1);', model_id: 'integration:part' },
    })) as { isError: boolean; content: Array<{ text: string }> }
    const inlineRevision = (await request('tools/call', {
      name: 'openscad_check',
      arguments: { source: 'cube(1);', revision: 0 },
    })) as { isError: boolean; content: Array<{ text: string }> }

    expect(neither).toMatchObject({ isError: true })
    expect(neither.content[0].text).toMatch(/Input validation error/)
    expect(both).toMatchObject({ isError: true })
    expect(both.content[0].text).toMatch(/Input validation error/)
    expect(inlineRevision).toMatchObject({ isError: true })
    expect(inlineRevision.content[0].text).toMatch(/Input validation error/)
  })

  it('rejects oversized Customizer strings before response amplification', async () => {
    const { request } = await connectedServer()
    const called = (await request('tools/call', {
      name: 'openscad_customize',
      arguments: {
        source: 'label = "";',
        values: { label: 'x'.repeat(64 * 1024 + 1) },
      },
    })) as { isError: boolean; content: Array<{ text: string }> }

    expect(called).toMatchObject({ isError: true })
    expect(called.content[0].text).toMatch(/Input validation error/)
  })

  it('fails closed on every caller-supplied geometry backend override field', async () => {
    const { request } = await connectedServer()
    for (const [field, value] of [
      ['engine', 'brep'],
      ['engine_class', 'brep'],
      ['backend', 'rust'],
      ['kernel', 'rust-brep-reserved-v1'],
      ['provider', 'brep'],
      ['automatic_fallback', true],
    ] as const) {
      const called = (await request('tools/call', {
        name: 'openscad_check',
        arguments: { source: 'cube(1);', quality: 'preview', [field]: value },
      })) as { isError: boolean; content: Array<{ text: string }> }
      expect(called, field).toMatchObject({ isError: true })
      expect(called.content[0].text, field).toMatch(/Input validation error/)

      const customized = (await request('tools/call', {
        name: 'openscad_customize_model',
        arguments: {
          model_id: 'override:must-not-resolve',
          expected_revision: 0,
          values: {},
          [field]: value,
        },
      })) as { isError: boolean; content: Array<{ text: string }> }
      expect(customized, `customize_model:${field}`).toMatchObject({ isError: true })
      expect(customized.content[0].text, `customize_model:${field}`).toMatch(/Input validation error/)
    }
  })

  it('returns a machine-readable revision conflict with recovery details', async () => {
    const { request } = await connectedServer()
    const listed = (await request('tools/list')) as {
      tools: Array<{ name: string; outputSchema?: Record<string, unknown> }>
    }
    const outputSchema = listed.tools.find(tool => tool.name === 'openscad_save_model')?.outputSchema
    expect(outputSchema).toBeDefined()
    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: { id: 'conflict:part', name: 'Conflict', source: 'cube(1);' },
    })

    const conflict = (await request('tools/call', {
      name: 'openscad_save_model',
      arguments: {
        id: 'conflict:part',
        name: 'Conflict',
        source: 'cube(2);',
        expected_revision: 4,
      },
    })) as {
      isError: boolean
      structuredContent: {
        error: {
          code: string
          retryable: boolean
          details: Record<string, unknown>
        }
      }
    }

    expect(conflict).toMatchObject({
      isError: true,
      structuredContent: {
        error: {
          code: 'revision_conflict',
          retryable: true,
          details: {
            model_id: 'conflict:part',
            expected_revision: 4,
            actual_revision: 0,
          },
        },
      },
    })
    const validation = await fromJsonSchema(outputSchema!)['~standard'].validate(conflict.structuredContent)
    expect(validation).not.toHaveProperty('issues')
  })

  it('customizes and saves a model through one revision-guarded tool call', async () => {
    const { request } = await connectedServer()
    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: {
        id: 'customize:part',
        name: 'Customizer part',
        source: 'size = 1; // [1:1:5]\ncube(size);',
      },
    })

    const customized = (await request('tools/call', {
      name: 'openscad_customize_model',
      arguments: {
        model_id: 'customize:part',
        expected_revision: 0,
        values: { size: 3 },
      },
    })) as {
      structuredContent: {
        model: { revision: number }
        applied: string[]
        parameters: Array<{ name: string; value: number }>
      }
    }
    expect(customized.structuredContent).toMatchObject({
      model: { revision: 1 },
      applied: ['size'],
      parameters: [expect.objectContaining({ name: 'size', value: 3 })],
    })

    const stored = (await request('tools/call', {
      name: 'openscad_get_model',
      arguments: { id: 'customize:part' },
    })) as { structuredContent: { model: { source: string; revision: number } } }
    expect(stored.structuredContent.model).toMatchObject({ revision: 1 })
    expect(stored.structuredContent.model.source).toContain('size = 3;')

    const stale = (await request('tools/call', {
      name: 'openscad_customize_model',
      arguments: {
        model_id: 'customize:part',
        expected_revision: 0,
        values: { size: 4 },
      },
    })) as { isError: boolean; structuredContent: { error: { code: string } } }
    expect(stale).toMatchObject({
      isError: true,
      structuredContent: { error: { code: 'revision_conflict' } },
    })
  })

  it('lists immutable model revisions and serves encoded revision resources', async () => {
    const { request } = await connectedServer()
    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: { id: 'revision:part', name: 'Revision part', source: 'cube(1);' },
    })
    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: {
        id: 'revision:part',
        name: 'Revision part',
        source: 'cube(2);',
        expected_revision: 0,
      },
    })

    const listed = (await request('tools/call', {
      name: 'openscad_list_model_revisions',
      arguments: { id: 'revision:part', limit: 10 },
    })) as {
      structuredContent: {
        revisions: Array<{ revision: number; resource_uri: string }>
      }
    }
    expect(listed.structuredContent.revisions).toEqual([
      expect.objectContaining({ revision: 1 }),
      expect.objectContaining({
        revision: 0,
        resource_uri: 'openscad://models/revision%3Apart/revisions/0',
      }),
    ])

    const original = (await request('resources/read', {
      uri: 'openscad://models/revision%3Apart/revisions/0',
    })) as { contents: Array<{ text: string; mimeType: string }> }
    expect(original.contents).toEqual([
      expect.objectContaining({
        text: 'cube(1);',
        mimeType: 'text/x-openscad',
      }),
    ])

    const historical = (await request('tools/call', {
      name: 'openscad_get_model',
      arguments: { id: 'revision:part', revision: 0 },
    })) as { structuredContent: { model: { source: string; revision: number; resource_uri: string } } }
    expect(historical.structuredContent.model).toMatchObject({
      source: 'cube(1);',
      revision: 0,
      resource_uri: 'openscad://models/revision%3Apart/revisions/0',
    })
  })

  it('checks and rebuilds an exact historical revision without silently selecting HEAD', async () => {
    const { request } = await connectedServer()
    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: { id: 'history:part', name: 'History', source: 'cube(1);' },
    })
    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: {
        id: 'history:part',
        name: 'History',
        source: 'cube(2);',
        expected_revision: 0,
      },
    })

    const historical = (await request('tools/call', {
      name: 'openscad_check',
      arguments: { model_id: 'history:part', revision: 0, quality: 'full' },
    })) as {
      structuredContent: {
        model_revision: number
        analysis: { volume: number }
      }
    }
    expect(historical.structuredContent).toMatchObject({
      model_revision: 0,
      analysis: { volume: 1 },
    })

    const compared = (await request('tools/call', {
      name: 'openscad_compare',
      arguments: {
        left: { model_id: 'history:part', revision: 0 },
        right: { model_id: 'history:part', revision: 1 },
        quality: 'full',
      },
    })) as {
      structuredContent: {
        left: { volume: number }
        right: { volume: number }
        delta: { volume: number; surface_area: number; dimensions: number[] }
      }
    }
    expect(compared.structuredContent).toMatchObject({
      left: { volume: 1 },
      right: { volume: 8 },
      delta: { volume: 7, surface_area: 18, dimensions: [1, 1, 1] },
    })

    const failedComparison = (await request('tools/call', {
      name: 'openscad_compare',
      arguments: {
        left: { source: 'cube(1);' },
        right: { source: '// @language unsupported/future\ncube(2);' },
        quality: 'full',
      },
    })) as {
      isError: boolean
      structuredContent: {
        error: { code: string }
        comparison_failure: {
          failed_side: string
          completed_left: {
            execution: { engine_class: string; evidence: string }
            volume: number
          }
        }
      }
    }
    expect(failedComparison).toMatchObject({
      isError: true,
      structuredContent: {
        error: { code: 'language_contract_unsupported' },
        comparison_failure: {
          failed_side: 'right',
          completed_left: {
            execution: { engine_class: 'mesh', evidence: 'runtime' },
            volume: 1,
          },
        },
      },
    })

    const emptyHistory = (await request('tools/call', {
      name: 'openscad_build_history',
      arguments: { model_id: 'history:part' },
    })) as { structuredContent: { builds: unknown[] } }
    expect(emptyHistory.structuredContent.builds).toEqual([])

    const current = (await request('tools/call', {
      name: 'openscad_check',
      arguments: { model_id: 'history:part', quality: 'full' },
    })) as { structuredContent: { model_revision: number; analysis: { volume: number } } }
    expect(current.structuredContent).toMatchObject({
      model_revision: 1,
      analysis: { volume: 8 },
    })

    const recorded = (await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { model_id: 'history:part', revision: 0, quality: 'full' },
    })) as {
      structuredContent: {
        build: { model_revision: number }
        analysis: { volume: number }
      }
    }
    expect(recorded.structuredContent).toMatchObject({
      build: { model_revision: 0 },
      analysis: { volume: 1 },
    })
  })

  it('advertises guided review and customization prompts', async () => {
    const { request } = await connectedServer()
    const listed = (await request('prompts/list')) as {
      prompts: Array<{ name: string; description?: string }>
    }
    expect(listed.prompts.map(prompt => prompt.name).sort()).toEqual([
      'cad_step_iges_roundtrip_audit',
      'cae_structural_optimization',
      'cam_print_and_slice_workflow',
      'direct_brep_modeling_workflow',
      'openscad_customize_workflow',
      'openscad_review_model',
      'rush_assembly_clearance_review',
    ])

    const prompt = (await request('prompts/get', {
      name: 'openscad_review_model',
      arguments: { model_id: 'review:part', revision: '3', goal: 'Check dimensions' },
    })) as { messages: Array<{ content: { text: string } }> }
    expect(prompt.messages[0].content.text).toContain('{"model_id":"review:part","revision":3}')
    expect(prompt.messages[0].content.text).toContain('Do not save or export')
  })

  it('compiles through MCP and records a DuckDB build result', async () => {
    const { request } = await connectedServer()
    const called = (await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { source: 'cube(2);', quality: 'full' },
    })) as {
      structuredContent: {
        build: { status: string; resource_uri: string }
        analysis: { triangle_count: number; volume: number }
      }
      content: Array<{ type: string; text: string }>
    }
    expect(called.structuredContent.analysis).toMatchObject({ triangle_count: 12, volume: 8 })
    expect(called.structuredContent.build).toMatchObject({
      status: 'succeeded',
      execution: {
        language_contract: 'legacy/current',
        engine_class: 'mesh',
        evidence: 'runtime',
        automatic_fallback: false,
      },
    })
    expect(JSON.parse(called.content[0].text)).toMatchObject({
      build: { status: 'succeeded' },
      analysis: { triangle_count: 12, volume: 8 },
    })

    const history = (await request('tools/call', {
      name: 'openscad_build_history',
      arguments: { limit: 10 },
    })) as { structuredContent: { builds: Array<{ status: string }> } }
    expect(history.structuredContent.builds).toHaveLength(1)
    expect(history.structuredContent.builds[0].status).toBe('succeeded')
  })

  it('records own-rust runtime provenance on new executions', async () => {
    const { request } = await connectedServer()
    const source = 'cube(1);'
    const current = (await request('tools/call', {
      name: 'openscad_check',
      arguments: { source, quality: 'full' },
    })) as { structuredContent: { analysis: { execution: Record<string, unknown> } } }
    expect(current.structuredContent.analysis.execution).toMatchObject({
      capability_manifest_version: CURRENT_GEOMETRY_MANIFEST_VERSIONS.mesh,
      manifest_digest: GEOMETRY_MANIFEST_ARCHIVE[CURRENT_GEOMETRY_MANIFEST_VERSIONS.mesh].manifestDigest,
      evidence: 'runtime',
    })

    const listedTools = (await request('tools/list')) as {
      tools: Array<{ name: string; outputSchema?: Record<string, unknown> }>
    }
    const historySchema = listedTools.tools.find(tool => tool.name === 'openscad_build_history')?.outputSchema
    expect(historySchema).toBeDefined()
    const history = (await request('tools/call', {
      name: 'openscad_build_history',
      arguments: { limit: 10 },
    })) as { structuredContent: { builds: Array<{ execution: Record<string, unknown> }> } }
    const validation = await fromJsonSchema(historySchema!)['~standard'].validate(history.structuredContent)
    expect(validation).not.toHaveProperty('issues')
  })

  it('reports DuckDB catalog usage and quota limits without exposing SQL', async () => {
    const { request } = await connectedServer()
    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: { id: 'stats:part', name: 'Stats', source: 'cube(2);' },
    })
    await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { model_id: 'stats:part', quality: 'full' },
    })

    const result = (await request('tools/call', {
      name: 'openscad_catalog_stats',
      arguments: {},
    })) as {
      structuredContent: {
        stats: {
          models: number
          revisions: number
          builds: number
          builds_by_status: { succeeded: number }
          limits: { models: number; artifact_bytes: number }
        }
      }
    }
    expect(result.structuredContent.stats).toMatchObject({
      models: 1,
      revisions: 1,
      builds: 1,
      builds_by_status: { succeeded: 1 },
      limits: { models: 500, artifact_bytes: 64 * 1024 * 1024 },
    })
  })

  it('exports a bounded DuckDB artifact and serves it as an MCP resource', async () => {
    const { request } = await connectedServer()
    const called = (await request('tools/call', {
      name: 'openscad_export',
      arguments: { source: 'cube(1);', format: 'stl', file_name: 'cube' },
    })) as {
      structuredContent: {
        artifact: { resource_uri: string; file_name: string; byte_length: number }
      }
      content: Array<{ type: string; uri?: string }>
    }
    expect(called.structuredContent.artifact).toMatchObject({
      file_name: 'cube.stl',
      byte_length: 84 + 12 * 50,
    })
    expect(called.content).toContainEqual(
      expect.objectContaining({
        type: 'resource_link',
        uri: called.structuredContent.artifact.resource_uri,
      }),
    )

    const resource = (await request('resources/read', {
      uri: called.structuredContent.artifact.resource_uri,
    })) as { contents: Array<{ blob: string; mimeType: string }> }
    expect(resource.contents[0].mimeType).toBe('model/stl')
    expect(Buffer.from(resource.contents[0].blob, 'base64')).toHaveLength(84 + 12 * 50)
  })

  it('truncates long Unicode export names without splitting a surrogate pair', async () => {
    const { request } = await connectedServer()
    const called = (await request('tools/call', {
      name: 'openscad_export',
      arguments: {
        source: 'cube(1);',
        format: 'stl',
        file_name: `${'a'.repeat(250)}😀`,
      },
    })) as { structuredContent: { artifact: { file_name: string } } }

    expect(called.structuredContent.artifact.file_name).toBe(`${'a'.repeat(250)}.stl`)
  })

  it('returns positioned compiler failures and records them in build history', async () => {
    const { request } = await connectedServer()
    const called = (await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { source: 'cube(1);\nunsupported(); // SECRET_TOKEN' },
    })) as {
      isError: boolean
      content: Array<{ type: string; text: string }>
      structuredContent: { error: { code: string; line: number; column: number } }
    }
    expect(called.isError).toBe(true)
    expect(called.structuredContent.error).toMatchObject({
      code: 'source_syntax_error',
      line: 2,
      column: 1,
    })
    expect(JSON.parse(called.content[0].text)).toMatchObject({
      build: {
        status: 'failed',
        execution: { engine_class: 'mesh', evidence: 'runtime' },
      },
      error: { code: 'source_syntax_error', line: 2, column: 1 },
    })
    expect(called.content[0].text).not.toContain('SECRET_TOKEN')

    const history = (await request('tools/call', {
      name: 'openscad_build_history',
      arguments: {},
    })) as { structuredContent: { builds: Array<{ status: string; error: { line: number } }> } }
    expect(history.structuredContent.builds).toEqual([
      expect.objectContaining({ status: 'failed', error: expect.objectContaining({ line: 2 }) }),
    ])
    expect(JSON.stringify(history.structuredContent)).not.toContain('SECRET_TOKEN')
  })

  it('emits resource list_changed notifications after persisted MCP writes', async () => {
    const { request, notifications } = await connectedServer()
    const listChangedCount = () =>
      notifications.filter(method => method === 'notifications/resources/list_changed').length

    await request('tools/call', {
      name: 'openscad_save_model',
      arguments: { id: 'notify:part', name: 'Notify', source: 'cube(1);' },
    })
    await expect.poll(listChangedCount).toBe(1)

    await request('tools/call', {
      name: 'openscad_analyze',
      arguments: { model_id: 'notify:part', quality: 'full' },
    })
    await expect.poll(listChangedCount).toBe(2)

    await request('tools/call', {
      name: 'openscad_export',
      arguments: { model_id: 'notify:part', format: 'stl', file_name: 'notify.stl' },
    })
    await expect.poll(listChangedCount).toBe(3)
  })
})

describe('RushGraph MCP language workflow', () => {
  it('serves a model-ready schema and compiles, edits and checks a structured model', async () => {
    const { RUSH_GRAPH_EXAMPLE } = await import('../src/language/rushGraph')
    const { request, initialize } = await connectedServer()
    expect(initialize.instructions).toContain('openscad_check')
    expect(initialize.instructions).toContain('First call rush_language')
    const resource = (await request('resources/read', { uri: 'openscad://language/rush-1' })) as {
      contents: Array<{ text: string }>
    }
    const contract = JSON.parse(resource.contents[0].text)
    expect(contract.language).toBe('rush/ir-1')
    expect(contract.schema.additionalProperties).toBe(false)
    expect(contract.guide).toContain('lexical closures')
    expect(contract.guide).toContain('type_policy:')
    const modified = (await request('tools/call', {
      name: 'rush_modify',
      arguments: {
        document: {
          language: 'rush/ir-1',
          units: 'mm',
          parameters: [],
          nodes: [{ id: 'b', op: 'box', size: [10, 10, 10] }],
          root: 'b',
        },
        modification: { operation: 'split', axis: 'z', position: 4 },
      },
    })) as { isError?: boolean; structuredContent: { results: Array<{ analysis: { volume: number } }> } }
    expect(modified.isError).not.toBe(true)
    expect(modified.structuredContent.results[0].analysis.volume).toBeCloseTo(400, 6)
    expect(modified.structuredContent.results[1].analysis.volume).toBeCloseTo(600, 6)

    const assembly = (await request('tools/call', {
      name: 'rush_check',
      arguments: { document: contract.assembly_example },
    })) as {
      isError?: boolean
      structuredContent: {
        assembly_components: Array<{ id: string; matrix: number[] }>
        analysis: { meshCount: number }
      }
    }
    expect(assembly.isError).toBe(false)
    expect(assembly.structuredContent.analysis.meshCount).toBe(2)
    expect(assembly.structuredContent.assembly_components[1].matrix[11]).toBeCloseTo(5.3)
    const sketch = (await request('tools/call', {
      name: 'rush_check',
      arguments: { document: contract.sketch_example },
    })) as {
      isError?: boolean
      structuredContent: { sketch_solutions: Array<{ status: string }>; analysis: { volume: number } }
    }
    expect(sketch.isError).toBe(false)
    expect(sketch.structuredContent.sketch_solutions[0].status).toBe('solved')
    expect(sketch.structuredContent.analysis.volume).toBeCloseTo(600, 3)
    const typed = (await request('tools/call', {
      name: 'rush_compile',
      arguments: { document: contract.units_example },
    })) as {
      structuredContent: { document: unknown; document_sha256: string; constraint_report: Array<{ passed: boolean }> }
    }
    expect(typed.structuredContent.constraint_report[0].passed).toBe(true)
    const rejected = (await request('tools/call', {
      name: 'rush_set_parameters',
      arguments: {
        document: typed.structuredContent.document,
        expected_document_sha256: typed.structuredContent.document_sha256,
        updates: [{ id: 'wall', value: 0.6 }],
      },
    })) as { isError: boolean; structuredContent: { error: { code: string; details: unknown[] } } }
    expect(rejected.isError).toBe(true)
    expect(rejected.structuredContent.error.code).toBe('constraint_failed')
    expect(rejected.structuredContent.error.details).toContainEqual(
      expect.objectContaining({ id: 'minimumWall', actual: 0.6, expected: 1.2, passed: false }),
    )
    const functional = (await request('tools/call', {
      name: 'rush_check',
      arguments: { document: contract.functional_example },
    })) as { isError?: boolean; structuredContent: { analysis: { volume: number } } }
    expect(functional.isError).toBe(false)
    expect(functional.structuredContent.analysis.volume).toBeCloseTo(24)
    const report = (await request('tools/call', {
      name: 'rush_report',
      arguments: { document: contract.units_example, highlight: ['0:f1', '0:e99'] },
    })) as {
      content: Array<{ type: string }>
      structuredContent: {
        images_status: string
        references: Array<{ node_id: string | null }>
        faces: Array<{ id: string; node_ids: string[]; area_mm2: number }>
        edge_count: number
        unknown_highlights: string[]
      }
    }
    expect(report.structuredContent.faces).toHaveLength(6)
    expect(report.structuredContent.faces[0]).toMatchObject({ id: '0:f1', node_ids: ['plate'], area_mm2: 800 })
    expect(report.structuredContent.edge_count).toBe(12)
    expect(report.structuredContent.unknown_highlights).toEqual(['0:e99'])
    expect(report.structuredContent.images_status).toBe('rendered')
    expect(report.content.filter(item => item.type === 'image')).toHaveLength(3)
    expect(report.structuredContent.references.some(item => item.node_id === 'plate')).toBe(true)
    const compiled = (await request('tools/call', {
      name: 'rush_compile',
      arguments: { document: RUSH_GRAPH_EXAMPLE },
    })) as { structuredContent: { document: unknown; document_sha256: string } }
    const changed = (await request('tools/call', {
      name: 'rush_set_parameters',
      arguments: {
        document: compiled.structuredContent.document,
        expected_document_sha256: compiled.structuredContent.document_sha256,
        updates: [{ id: 'width', value: 50 }],
      },
    })) as { structuredContent: { document: unknown } }
    const checked = (await request('tools/call', {
      name: 'rush_check',
      arguments: { document: changed.structuredContent.document },
    })) as { isError?: boolean; structuredContent: { analysis: { volume: number } } }
    expect(checked.isError).toBe(false)
    expect(checked.structuredContent.analysis.volume).toBeGreaterThan(11000)
  })
})

describe('Mechanical generators over MCP', () => {
  it('generates readable models, returns individual planetary parts and exports a thread', async () => {
    const { request } = await connectedServer()
    const resource = (await request('resources/read', { uri: 'openscad://language/rush-mechanical' })) as {
      contents: Array<{ text: string }>
    }
    expect(JSON.parse(resource.contents[0].text).examples.thread).toBeTruthy()
    for (const kind of ['gear', 'planetary_gears', 'thread']) {
      const response = (await request('tools/call', { name: 'rush_generate', arguments: { kind } })) as {
        isError?: boolean
        content: Array<{ type: string }>
        structuredContent: {
          document: unknown
          analysis: { volume: number; meshCount: number; triangleCount: number }
          mechanical_reports: unknown[]
          mechanical_parts: Array<{ document: unknown }>
        }
      }
      expect(response.isError, JSON.stringify(response.structuredContent).slice(0, 500)).not.toBe(true)
      expect(response.structuredContent.analysis.volume).toBeGreaterThan(0)
      expect(
        response.content.filter(c => c.type === 'image'),
        `${kind}: ${JSON.stringify({
          images_status: Reflect.get(response.structuredContent, 'images_status'),
          image_error: Reflect.get(response.structuredContent, 'image_error'),
        })}`,
      ).toHaveLength(3)
      expect(response.structuredContent.mechanical_reports).toHaveLength(1)
      expect(response.structuredContent.document).toMatchObject({ segments: 48 })
      const primaryHash = Reflect.get(response.structuredContent, 'document_sha256')
      const previewHash = Reflect.get(response.structuredContent, 'preview_document_sha256')
      expect(previewHash).toMatch(/^[a-f0-9]{64}$/)
      const expectedPreview =
        response.structuredContent.analysis.triangleCount > RUSH_GRAPH_PREVIEW_TRIANGLE_LIMIT
          ? compileRushGraph({ ...(response.structuredContent.document as Record<string, unknown>), segments: 12 })
              .document_sha256
          : primaryHash
      expect(previewHash).toBe(expectedPreview)
      if (kind === 'planetary_gears') expect(response.structuredContent.mechanical_parts).toHaveLength(5)
      const exported = (await request('tools/call', {
        name: 'rush_export',
        arguments: { document: response.structuredContent.document, format: '3mf' },
      })) as { isError?: boolean; content: Array<{ resource: { blob: string } }> }
      expect(exported.isError).not.toBe(true)
      expect(Buffer.from(exported.content[0].resource.blob, 'base64').readUInt32LE(0)).toBe(0x04034b50)
    }
    const small = (await request('tools/call', { name: 'rush_generate', arguments: { kind: 'gear', teeth: 8 } })) as {
      isError?: boolean
      structuredContent: { mechanical_reports: unknown[] }
    }
    expect(small.isError).not.toBe(true)
    expect(small.structuredContent.mechanical_reports).toEqual([
      expect.objectContaining({
        teeth: 8,
        minimum_external_teeth_without_undercut: 18,
        root_transition: 'radial_below_base_circle',
      }),
    ])
    const rejected = (await request('tools/call', {
      name: 'rush_generate',
      arguments: { kind: 'gear', teeth: 2 },
    })) as { isError: boolean; structuredContent: { error: { code: string } } }
    expect(rejected.isError).toBe(true)
    expect(rejected.structuredContent.error.code).toBe('invalid_mechanical_geometry')
  }, 30000)
})

describe('mesh_convert tool', () => {
  const cubeObj = [
    'v 0 0 0',
    'v 1 0 0',
    'v 1 1 0',
    'v 0 1 0',
    'v 0 0 1',
    'v 1 0 1',
    'v 1 1 1',
    'v 0 1 1',
    'f 1 4 3 2',
    'f 5 6 7 8',
    'f 1 2 6 5',
    'f 2 3 7 6',
    'f 3 4 8 7',
    'f 4 1 5 8',
    '',
  ].join('\n')
  type Converted = {
    isError?: boolean
    structuredContent: {
      format: string
      file_name: string
      source: { format: string; triangle_count: number; vertex_count: number }
      error?: { code: string }
    }
    content: Array<{ type: string; resource?: { blob: string; mimeType: string } }>
  }

  it('converts an OBJ upload to 3MF and back to PLY through embedded resources', async () => {
    const { request } = await connectedServer()
    const to3mf = (await request('tools/call', {
      name: 'mesh_convert',
      arguments: { file_name: 'cube.obj', data_base64: Buffer.from(cubeObj).toString('base64'), format: '3mf' },
    })) as Converted
    expect(to3mf.isError).not.toBe(true)
    expect(to3mf.structuredContent).toMatchObject({
      format: '3mf',
      file_name: 'cube.3mf',
      source: { format: 'obj', triangle_count: 12, vertex_count: 8 },
    })
    const blob = to3mf.content.find(item => item.type === 'resource')?.resource
    expect(blob?.mimeType).toBe('model/3mf')
    expect(Buffer.from(blob!.blob, 'base64').readUInt32LE(0)).toBe(0x04034b50)
    const toPly = (await request('tools/call', {
      name: 'mesh_convert',
      arguments: { file_name: 'cube.3mf', data_base64: blob!.blob, format: 'ply' },
    })) as Converted
    expect(toPly.isError).not.toBe(true)
    expect(toPly.structuredContent.source).toMatchObject({ format: '3mf', triangle_count: 12, vertex_count: 8 })
    expect(
      Buffer.from(toPly.content.find(item => item.type === 'resource')!.resource!.blob, 'base64').toString(),
    ).toContain('element face 12')
  })

  it('reports typed errors for unsupported input and bad base64', async () => {
    const { request } = await connectedServer()
    const unsupported = (await request('tools/call', {
      name: 'mesh_convert',
      arguments: { file_name: 'model.gltf', data_base64: Buffer.from('{}').toString('base64'), format: 'stl' },
    })) as Converted
    expect(unsupported.isError).toBe(true)
    expect(unsupported.structuredContent.error?.code).toBe('unsupported-format')
    const garbage = (await request('tools/call', {
      name: 'mesh_convert',
      arguments: { file_name: 'cube.obj', data_base64: '!!!', format: 'stl' },
    })) as Converted
    expect(garbage.isError).toBe(true)
    expect(garbage.structuredContent.error?.code).toBe('invalid-data')
  })
})
