import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, dirname, extname, resolve } from 'node:path'
import type { BackendToolInvokeOutcome, CodeModeBackendBridge } from '../codeMode/backendBridge'
import { splineFamily } from '../../language/stepSplineFamily'
import { InvalidToolInputError } from '../publicError'

const MESH_EXTENSIONS = new Set(['.stl', '.obj', '.3mf', '.ply', '.off', '.amf'])

function parseSmartValue(raw: string, cwd: string): unknown {
  if (raw.startsWith('@base64:')) {
    return readFileSync(resolve(cwd, raw.slice('@base64:'.length))).toString('base64')
  }
  if (raw.startsWith('@json:')) {
    return JSON.parse(readFileSync(resolve(cwd, raw.slice('@json:'.length)), 'utf8')) as unknown
  }
  if (raw.startsWith('@')) {
    return readFileSync(resolve(cwd, raw.slice(1)), 'utf8')
  }
  if (raw === 'true') return true
  if (raw === 'false') return false
  if (raw === 'null') return null
  if (/^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(raw)) {
    const num = Number(raw)
    if (Number.isFinite(num)) return num
  }
  if ((raw.startsWith('{') && raw.endsWith('}')) || (raw.startsWith('[') && raw.endsWith(']'))) {
    try {
      return JSON.parse(raw) as unknown
    } catch {
      return raw
    }
  }
  return raw
}

export function applyDotPathAssignment(target: Record<string, unknown>, assignment: string, cwd: string): void {
  const eq = assignment.indexOf('=')
  if (eq <= 0) throw new TypeError(`Invalid --set "${assignment}": expected key=value`)
  const pathParts = assignment.slice(0, eq).trim().split('.').filter(Boolean)
  if (pathParts.length === 0) throw new TypeError(`Invalid --set key in "${assignment}"`)
  const parsedValue = parseSmartValue(assignment.slice(eq + 1), cwd)
  let cursor: Record<string, unknown> = target
  for (let i = 0; i < pathParts.length - 1; i++) {
    const seg = pathParts[i]!
    const next = cursor[seg]
    if (!next || typeof next !== 'object' || Array.isArray(next)) {
      const created: Record<string, unknown> = {}
      cursor[seg] = created
      cursor = created
    } else {
      cursor = next as Record<string, unknown>
    }
  }
  cursor[pathParts[pathParts.length - 1]!] = parsedValue
}

export function expandAtFileReferences(value: unknown, cwd: string): unknown {
  if (typeof value === 'string') {
    if (value.startsWith('@base64:') || value.startsWith('@json:') || value.startsWith('@')) {
      return parseSmartValue(value, cwd)
    }
    return value
  }
  if (Array.isArray(value)) return value.map(item => expandAtFileReferences(item, cwd))
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {}
    for (const [k, v] of Object.entries(value)) out[k] = expandAtFileReferences(v, cwd)
    return out
  }
  return value
}

export function writeFirstOutcomeAttachment(
  outcome: BackendToolInvokeOutcome,
  outputPath: string,
): { path: string; byte_length: number; mime_type?: string } | null {
  const first = outcome.sandboxAttachments[0]
  if (!first) return null
  mkdirSync(dirname(outputPath), { recursive: true })
  if (typeof first.data_base64 === 'string') {
    const buf = Buffer.from(first.data_base64, 'base64')
    writeFileSync(outputPath, buf)
    return { path: outputPath, byte_length: buf.byteLength, ...(first.mime_type ? { mime_type: first.mime_type } : {}) }
  }
  if (typeof first.text === 'string') {
    writeFileSync(outputPath, first.text, 'utf8')
    return {
      path: outputPath,
      byte_length: Buffer.byteLength(first.text, 'utf8'),
      ...(first.mime_type ? { mime_type: first.mime_type } : {}),
    }
  }
  return null
}

function detectInputKind(filePath: string): 'rush' | 'openscad' | 'step' | 'iges' | 'json' | 'mesh' {
  const ext = extname(filePath).toLowerCase()
  if (ext === '.r') return 'rush'
  if (ext === '.scad') return 'openscad'
  if (ext === '.step' || ext === '.stp') return 'step'
  if (ext === '.igs' || ext === '.iges') return 'iges'
  if (ext === '.json') return 'json'
  if (MESH_EXTENSIONS.has(ext)) return 'mesh'
  const sample = readFileSync(filePath, 'utf8').slice(0, 512)
  if (/^\s*\/\/\s*@rush\/1\b/m.test(sample)) return 'rush'
  if (/ISO-10303-21/i.test(sample)) return 'step'
  return 'openscad'
}

function requireOutcomeOk(outcome: BackendToolInvokeOutcome, tool: string): Record<string, unknown> {
  if (!outcome.ok) {
    const errObj = (outcome.value as { error?: { message?: string; code?: string } } | null)?.error
    throw new InvalidToolInputError(errObj?.message ?? `Tool "${tool}" failed`, {
      ...(errObj?.code ? { code: errObj.code as never } : {}),
    })
  }
  return (outcome.value ?? {}) as Record<string, unknown>
}

function parseGraphFile(text: string) {
  const data: unknown = JSON.parse(text)
  if (!data || typeof data !== 'object' || Array.isArray(data))
    throw new InvalidToolInputError('A document must be a JSON object.')
  const { schema, ...graph } = data as Record<string, unknown>
  const rush = (v: unknown) => v === 'rush/nurbs-1' || v === 'rush/ir-1'
  if (
    (rush(schema) || rush(graph.language)) &&
    schema !== undefined &&
    graph.language !== undefined &&
    schema !== graph.language
  )
    throw new InvalidToolInputError('Conflicting Rush language and schema versions.')
  if (rush(schema)) graph.language = schema
  return graph
}

export async function runSmartFileCheck(bridge: CodeModeBackendBridge, rawPath: string, cwd = process.cwd()) {
  const filePath = resolve(cwd, rawPath)
  const kind = detectInputKind(filePath)
  if (kind === 'mesh') {
    const data_base64 = readFileSync(filePath).toString('base64')
    const res = requireOutcomeOk(
      await bridge.invokeTool('mesh_inspect', { target: { file_name: basename(filePath), data_base64 } }),
      'mesh_inspect',
    )
    return { kind: 'mesh', file: filePath, report: res }
  }
  const text = readFileSync(filePath, 'utf8')
  if (kind === 'rush') {
    const compiled = requireOutcomeOk(
      await bridge.invokeTool('rush_frontend_compile', { source: text }),
      'rush_frontend_compile',
    )
    const own = compiled.execution_target === 'own-nurbs'
    const tool = own ? 'rush_nurbs_compile' : 'rush_check'
    const checked = requireOutcomeOk(await bridge.invokeTool(tool, { document: compiled.document }), tool)
    return { kind: own ? 'rush-nurbs' : 'rush', file: filePath, report: checked }
  }
  if (kind === 'step') {
    if (splineFamily(text)) {
      const tool = 'nurbs_import_step_splines'
      return { kind: 'step', file: filePath, report: requireOutcomeOk(await bridge.invokeTool(tool, { text }), tool) }
    }
    const imported = requireOutcomeOk(
      await bridge.invokeTool('cad_import_step', { step_text: text, include_mesh_preview: true }),
      'cad_import_step',
    )
    return { kind: 'step', file: filePath, report: imported }
  }
  if (kind === 'iges') {
    const imported = requireOutcomeOk(
      await bridge.invokeTool('cad_import_iges', { iges_text: text, include_mesh_preview: true }),
      'cad_import_iges',
    )
    return { kind: 'iges', file: filePath, report: imported }
  }
  if (kind === 'json') {
    const parsed = parseGraphFile(text)
    if (parsed.language === 'rush/nurbs-1') {
      const built = requireOutcomeOk(
        await bridge.invokeTool('rush_nurbs_compile', { document: parsed }),
        'rush_nurbs_compile',
      )
      return { kind: 'rush-nurbs', file: filePath, report: built }
    }
    if (parsed.language === 'rush/ir-1') {
      const checked = requireOutcomeOk(await bridge.invokeTool('rush_check', { document: parsed }), 'rush_check')
      return { kind: 'rush-ir', file: filePath, report: checked }
    }
    const inspected = requireOutcomeOk(
      await bridge.invokeTool('direct_inspect_document', { document: text }),
      'direct_inspect_document',
    )
    return { kind: 'direct', file: filePath, report: inspected }
  }
  const checked = requireOutcomeOk(
    await bridge.invokeTool('openscad_check', { source: text, quality: 'full' }),
    'openscad_check',
  )
  return { kind: 'openscad', file: filePath, report: checked }
}

function inferExportFormat(outputPath: string, explicitFormat?: string): string {
  if (explicitFormat) return explicitFormat.toLowerCase()
  const ext = extname(outputPath).toLowerCase()
  if (ext === '.step' || ext === '.stp') return 'step'
  if (ext === '.igs' || ext === '.iges') return 'iges'
  if (ext === '.3mf') return '3mf'
  if (ext === '.obj') return 'obj'
  if (ext === '.ply') return 'ply'
  if (ext === '.off') return 'off'
  if (ext === '.amf') return 'amf'
  if (ext === '.svg') return 'svg'
  if (ext === '.json') return 'json'
  return 'stl'
}

async function exportNurbsDocument(
  bridge: CodeModeBackendBridge,
  document: unknown,
  input: string,
  output: string,
  format: string,
) {
  const exp = await bridge.invokeTool('rush_nurbs_export', { document, format })
  requireOutcomeOk(exp, 'rush_nurbs_export')
  const saved = writeFirstOutcomeAttachment(exp, output)
  if (!saved) throw new InvalidToolInputError('rush_nurbs_export returned no resource.')
  return { kind: 'rush-nurbs', format, input, ...saved }
}

async function exportJsonDocument(
  bridge: CodeModeBackendBridge,
  text: string,
  inputPath: string,
  outputPath: string,
  targetFormat: string,
) {
  const parsed = parseGraphFile(text)
  if (parsed.language === 'rush/nurbs-1')
    return exportNurbsDocument(bridge, parsed, inputPath, outputPath, targetFormat)
  if (parsed.language === 'rush/ir-1') {
    const exp = await bridge.invokeTool('rush_export', { document: parsed, format: targetFormat })
    requireOutcomeOk(exp, 'rush_export')
    const saved = writeFirstOutcomeAttachment(exp, outputPath)
    if (!saved) throw new InvalidToolInputError('rush_export returned no resource.')
    return { kind: 'rush-ir', format: targetFormat, input: inputPath, ...saved }
  }
  const exp = await bridge.invokeTool('direct_export', { document: text, format: targetFormat })
  requireOutcomeOk(exp, 'direct_export')
  const saved = writeFirstOutcomeAttachment(exp, outputPath)
  if (!saved) throw new InvalidToolInputError('direct_export returned no resource.')
  return { kind: 'direct', format: targetFormat, input: inputPath, ...saved }
}

async function exportOpenScadText(
  bridge: CodeModeBackendBridge,
  text: string,
  inputPath: string,
  outputPath: string,
  targetFormat: string,
) {
  if (targetFormat !== 'stl' && targetFormat !== 'obj' && targetFormat !== 'step') {
    const stlExport = requireOutcomeOk(
      await bridge.invokeTool('openscad_export', { source: text, format: 'stl' }),
      'openscad_export',
    )
    const artifactUri = String((stlExport.artifact as { resource_uri: string }).resource_uri)
    const stlText = String(await bridge.readResource(artifactUri))
    const converted = await bridge.invokeTool('mesh_convert', {
      file_name: 'model.stl',
      data_base64: Buffer.from(stlText, 'utf8').toString('base64'),
      format: targetFormat,
    })
    requireOutcomeOk(converted, 'mesh_convert')
    const saved = writeFirstOutcomeAttachment(converted, outputPath)
    if (!saved) throw new InvalidToolInputError('OpenSCAD mesh conversion returned no resource.')
    return { kind: 'openscad', format: targetFormat, input: inputPath, ...saved }
  }
  const exp = requireOutcomeOk(
    await bridge.invokeTool('openscad_export', { source: text, format: targetFormat }),
    'openscad_export',
  )
  const artifact = exp.artifact as { resource_uri: string }
  const exportedContent = String(await bridge.readResource(artifact.resource_uri))
  writeFileSync(outputPath, exportedContent, 'utf8')
  return {
    kind: 'openscad',
    format: targetFormat,
    input: inputPath,
    path: outputPath,
    byte_length: Buffer.byteLength(exportedContent, 'utf8'),
  }
}

export async function runSmartFileExport(
  bridge: CodeModeBackendBridge,
  rawInput: string,
  rawOutput: string,
  explicitFormat?: string,
  cwd = process.cwd(),
) {
  const inputPath = resolve(cwd, rawInput)
  const outputPath = resolve(cwd, rawOutput)
  const targetFormat = inferExportFormat(outputPath, explicitFormat)
  const kind = detectInputKind(inputPath)
  mkdirSync(dirname(outputPath), { recursive: true })

  if (kind === 'mesh') {
    const data_base64 = readFileSync(inputPath).toString('base64')
    const out = await bridge.invokeTool('mesh_convert', {
      file_name: basename(inputPath),
      data_base64,
      format: targetFormat,
    })
    requireOutcomeOk(out, 'mesh_convert')
    const saved = writeFirstOutcomeAttachment(out, outputPath)
    if (!saved) throw new InvalidToolInputError('mesh_convert returned no attachment payload.')
    return { kind, format: targetFormat, input: inputPath, ...saved }
  }

  const text = readFileSync(inputPath, 'utf8')
  if (kind === 'rush') {
    const compiled = requireOutcomeOk(
      await bridge.invokeTool('rush_frontend_compile', { source: text }),
      'rush_frontend_compile',
    )
    if (compiled.execution_target === 'own-nurbs')
      return exportNurbsDocument(bridge, compiled.document, inputPath, outputPath, targetFormat)
    if (targetFormat === 'svg') {
      const val = requireOutcomeOk(
        await bridge.invokeTool('rush_svg_export', { document: compiled.document, axis: 'z' }),
        'rush_svg_export',
      )
      const svgText = String(val.svg ?? '')
      writeFileSync(outputPath, svgText, 'utf8')
      return {
        kind,
        format: 'svg',
        input: inputPath,
        path: outputPath,
        byte_length: Buffer.byteLength(svgText, 'utf8'),
      }
    }
    const exp = await bridge.invokeTool('rush_export', { document: compiled.document, format: targetFormat })
    requireOutcomeOk(exp, 'rush_export')
    const saved = writeFirstOutcomeAttachment(exp, outputPath)
    if (!saved) throw new InvalidToolInputError('rush_export returned no binary resource.')
    return { kind, format: targetFormat, input: inputPath, ...saved }
  }

  if (kind === 'step') {
    if (targetFormat === 'iges' || targetFormat === 'step') {
      const tool = targetFormat === 'iges' ? 'cad_export_iges' : 'cad_export_step'
      const res = requireOutcomeOk(await bridge.invokeTool(tool, { model: { step_text: text } }), tool)
      const outText = String(targetFormat === 'iges' ? res.iges_text : res.step_text)
      writeFileSync(outputPath, outText, 'utf8')
      return { kind, format: targetFormat, input: inputPath, path: outputPath, byte_length: Buffer.byteLength(outText) }
    }
    const imp = await bridge.invokeTool('cad_import_step', { step_text: text, export_mesh_format: targetFormat })
    requireOutcomeOk(imp, 'cad_import_step')
    const saved = writeFirstOutcomeAttachment(imp, outputPath)
    if (!saved) throw new InvalidToolInputError('STEP mesh export returned no resource.')
    return { kind, format: targetFormat, input: inputPath, ...saved }
  }

  if (kind === 'iges') {
    if (targetFormat === 'step') {
      const res = requireOutcomeOk(
        await bridge.invokeTool('cad_export_step', { model: { iges_text: text } }),
        'cad_export_step',
      )
      const stepText = String(res.step_text)
      writeFileSync(outputPath, stepText, 'utf8')
      return { kind, format: 'step', input: inputPath, path: outputPath, byte_length: Buffer.byteLength(stepText) }
    }
    const imp = await bridge.invokeTool('cad_import_iges', { iges_text: text, export_mesh_format: targetFormat })
    requireOutcomeOk(imp, 'cad_import_iges')
    const saved = writeFirstOutcomeAttachment(imp, outputPath)
    if (!saved) throw new InvalidToolInputError('IGES mesh export returned no resource.')
    return { kind, format: targetFormat, input: inputPath, ...saved }
  }

  if (kind === 'json') {
    return exportJsonDocument(bridge, text, inputPath, outputPath, targetFormat)
  }
  return exportOpenScadText(bridge, text, inputPath, outputPath, targetFormat)
}
