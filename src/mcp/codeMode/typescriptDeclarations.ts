import type { CodeModeToolDescriptor } from './types'

const VALID_TS_IDENTIFIER = /^[A-Za-z_$][A-Za-z0-9_$]*$/
const MAX_SCHEMA_DEPTH = 6

function formatPropertyKey(key: string): string {
  return VALID_TS_IDENTIFIER.test(key) ? key : JSON.stringify(key)
}

function isPublicErrorBranch(branch: Record<string, unknown>): boolean {
  if (branch.type !== 'object' || !branch.properties || typeof branch.properties !== 'object') return false
  const props = branch.properties as Record<string, unknown>
  const keys = Object.keys(props)
  return keys.length === 1 && keys[0] === 'error'
}

function unwrapOutputSuccessSchema(schema: Record<string, unknown> | undefined): Record<string, unknown> | undefined {
  if (!schema) return undefined
  const variants = (schema.anyOf ?? schema.oneOf) as Array<Record<string, unknown>> | undefined
  if (!Array.isArray(variants) || variants.length === 0) return schema
  const nonError = variants.filter(branch => !isPublicErrorBranch(branch))
  if (nonError.length === 1) return nonError[0]
  if (nonError.length > 1) return { anyOf: nonError }
  return schema
}

export function jsonSchemaToTypeScript(schema: Record<string, unknown> | undefined, depth = 0): string {
  if (!schema || depth > MAX_SCHEMA_DEPTH) return 'unknown'
  if ('const' in schema) return JSON.stringify(schema.const)
  if (Array.isArray(schema.enum) && schema.enum.length > 0) {
    return schema.enum.map(item => JSON.stringify(item)).join(' | ')
  }
  const union = (schema.anyOf ?? schema.oneOf) as Array<Record<string, unknown>> | undefined
  if (Array.isArray(union) && union.length > 0) {
    const parts = [...new Set(union.map(branch => jsonSchemaToTypeScript(branch, depth + 1)))]
    return parts.join(' | ')
  }
  const rawType = schema.type
  if (Array.isArray(rawType)) {
    return rawType.map(t => jsonSchemaToTypeScript({ ...schema, type: t }, depth + 1)).join(' | ')
  }
  if (rawType === 'string') return 'string'
  if (rawType === 'number' || rawType === 'integer') return 'number'
  if (rawType === 'boolean') return 'boolean'
  if (rawType === 'null') return 'null'
  if (rawType === 'array') {
    if (Array.isArray(schema.prefixItems) && schema.prefixItems.length > 0) {
      const tupleItems = (schema.prefixItems as Array<Record<string, unknown>>).map(item =>
        jsonSchemaToTypeScript(item, depth + 1),
      )
      return `[${tupleItems.join(', ')}]`
    }
    const items = schema.items as Record<string, unknown> | undefined
    const inner = jsonSchemaToTypeScript(items, depth + 1)
    return inner.includes(' | ') ? `Array<${inner}>` : `${inner}[]`
  }
  if (rawType === 'object' || schema.properties !== undefined || schema.additionalProperties !== undefined) {
    const props = schema.properties as Record<string, Record<string, unknown>> | undefined
    if (!props || Object.keys(props).length === 0) {
      if (schema.additionalProperties && typeof schema.additionalProperties === 'object') {
        const valType = jsonSchemaToTypeScript(schema.additionalProperties as Record<string, unknown>, depth + 1)
        return `Record<string, ${valType}>`
      }
      return 'Record<string, unknown>'
    }
    const required = new Set(Array.isArray(schema.required) ? (schema.required as string[]) : [])
    const fields = Object.entries(props).map(([key, propSchema]) => {
      const opt = required.has(key) ? '' : '?'
      return `${formatPropertyKey(key)}${opt}: ${jsonSchemaToTypeScript(propSchema, depth + 1)}`
    })
    return `{ ${fields.join('; ')} }`
  }
  return 'unknown'
}

function sanitizeDocComment(text: string): string {
  return text.replace(/\*\//g, '* /').replace(/\s+/g, ' ').trim()
}

/**
 * Render compact TypeScript ambient declarations for matched CAD tools so LLMs
 * can author strongly typed Code Mode scripts with ~80% fewer schema tokens.
 */
export function renderCodeModeTypeScriptDeclarations(
  tools: readonly CodeModeToolDescriptor[],
  includeHeader = true,
): string {
  const lines: string[] = []
  if (includeHeader) {
    lines.push('// Auto-generated Code Mode TypeScript SDK declarations')
    lines.push('interface CadSandboxAttachment {')
    lines.push('  readonly kind: "image" | "resource";')
    lines.push('  readonly tool: string;')
    lines.push('  readonly mime_type?: string;')
    lines.push('  readonly uri?: string;')
    lines.push('  readonly byte_length: number;')
    lines.push('  readonly text?: string;')
    lines.push('  readonly data_base64?: string;')
    lines.push('}')
    lines.push('interface CadStashEntry { key: string; sha256: string; byte_length: number; updated_at: string; }')
    lines.push('declare const input: Readonly<Record<string, unknown>>;')
    lines.push('declare const cad: {')
    lines.push('  call<T = unknown>(toolName: string, args?: Record<string, unknown>): Promise<T>;')
    lines.push(
      '  callWithAttachments<T = unknown>(toolName: string, args?: Record<string, unknown>): Promise<{ data: T; attachments: CadSandboxAttachment[] }>;',
    )
    lines.push('  readResource<T = unknown>(uri: string): Promise<T>;')
    lines.push(
      '  search(options?: { query?: string; domain?: string; include_schemas?: boolean; include_typescript?: boolean; limit?: number }): Promise<unknown>;',
    )
    lines.push('  stash: {')
    lines.push('    put(key: string, value: unknown): Promise<CadStashEntry>;')
    lines.push('    get<T = unknown>(key: string): Promise<T | null>;')
    lines.push('    list(): Promise<CadStashEntry[]>;')
    lines.push('    delete(key: string): Promise<boolean>;')
    lines.push('    clear(): Promise<{ cleared: number }>;')
    lines.push('  };')
    lines.push('};')
  }
  lines.push('declare namespace tools {')
  for (const tool of tools) {
    const summary = sanitizeDocComment(tool.title ? `${tool.title} — ${tool.description}` : tool.description)
    const flags = [tool.domain, tool.readOnly ? 'readOnly' : 'mutating'].join(', ')
    if (summary) lines.push(`  /** [${flags}] ${summary} */`)
    const inputType = tool.inputSchema
      ? jsonSchemaToTypeScript(tool.inputSchema)
      : tool.inputProperties.length === 0
        ? 'Record<string, never>'
        : `{ ${tool.inputProperties
            .map(k => `${formatPropertyKey(k)}${tool.requiredProperties.includes(k) ? '' : '?'}: unknown`)
            .join('; ')} }`
    const unwrappedOut = unwrapOutputSuccessSchema(tool.outputSchema)
    const outputType = unwrappedOut ? jsonSchemaToTypeScript(unwrappedOut) : 'Record<string, unknown>'
    const optionalArg = tool.requiredProperties.length === 0 ? '?' : ''
    lines.push(`  function ${formatPropertyKey(tool.name)}(args${optionalArg}: ${inputType}): Promise<${outputType}>;`)
  }
  lines.push('}')
  return lines.join('\n')
}
