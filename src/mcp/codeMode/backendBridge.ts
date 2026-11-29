import { InMemoryTransport, type JSONRPCMessage, type McpServer } from '@modelcontextprotocol/server'
import { InvalidToolInputError } from '../publicError'
import type { McpToolsetProfile } from '../toolsetProfiles'
import { CodeModeSessionStash } from './sessionStash'
import { renderCodeModeTypeScriptDeclarations } from './typescriptDeclarations'
import {
  CODE_MODE_MAX_QUERY_CHARS,
  CODE_MODE_MAX_SANDBOX_ATTACHMENT_BYTES,
  inferToolDomain,
  type CodeModeAttachmentSummary,
  type CodeModeRawAttachment,
  type CodeModeResourceDescriptor,
  type CodeModeSandboxAttachment,
  type CodeModeSearchOptions,
  type CodeModeToolDescriptor,
} from './types'

interface JsonRpcReply {
  readonly jsonrpc: '2.0'
  readonly id: number
  readonly result?: Record<string, unknown>
  readonly error?: { readonly code: number; readonly message: string; readonly data?: unknown }
}

interface ListedToolWire {
  readonly name: string
  readonly title?: string
  readonly description?: string
  readonly inputSchema?: {
    readonly properties?: Record<string, unknown>
    readonly required?: readonly string[]
  } & Record<string, unknown>
  readonly outputSchema?: Record<string, unknown>
  readonly annotations?: {
    readonly readOnlyHint?: boolean
    readonly destructiveHint?: boolean
    readonly idempotentHint?: boolean
  }
}

export interface BackendToolInvokeOutcome {
  readonly ok: boolean
  readonly value: unknown
  readonly errorCode?: string | undefined
  readonly attachments: readonly CodeModeAttachmentSummary[]
  readonly rawAttachments: readonly CodeModeRawAttachment[]
  readonly sandboxAttachments: readonly CodeModeSandboxAttachment[]
}

function toDescriptor(tool: ListedToolWire, includeSchemas: boolean): CodeModeToolDescriptor {
  return {
    name: tool.name,
    domain: inferToolDomain(tool.name),
    ...(tool.title !== undefined ? { title: tool.title } : {}),
    description: tool.description ?? '',
    readOnly: tool.annotations?.readOnlyHint === true,
    destructive: tool.annotations?.destructiveHint === true,
    idempotent: tool.annotations?.idempotentHint === true,
    inputProperties: Object.keys(tool.inputSchema?.properties ?? {}),
    requiredProperties: [...(tool.inputSchema?.required ?? [])],
    ...(includeSchemas && tool.inputSchema ? { inputSchema: tool.inputSchema } : {}),
    ...(includeSchemas && tool.outputSchema ? { outputSchema: tool.outputSchema } : {}),
  }
}

/**
 * In-memory JSON-RPC bridge to an authoritative `McpServer` instance so Code Mode
 * reuses exact Zod schemas, execution descriptors, and host isolation contracts.
 */
export class CodeModeBackendBridge {
  readonly stash = new CodeModeSessionStash()
  private clientTransport: InMemoryTransport | null = null
  private nextId = 1
  private readonly pending = new Map<number, (reply: JsonRpcReply) => void>()
  private cachedTools: readonly ListedToolWire[] | null = null
  private cachedResources: readonly CodeModeResourceDescriptor[] | null = null

  private constructor(private readonly backendServer: McpServer) {}

  static async connect(backendServer: McpServer): Promise<CodeModeBackendBridge> {
    const bridge = new CodeModeBackendBridge(backendServer)
    const [client, server] = InMemoryTransport.createLinkedPair()
    bridge.clientTransport = client
    client.onmessage = message => {
      if ('id' in message && typeof message.id === 'number' && ('result' in message || 'error' in message)) {
        const resolver = bridge.pending.get(message.id)
        bridge.pending.delete(message.id)
        resolver?.(message as JsonRpcReply)
      }
    }
    await client.start()
    await backendServer.connect(server)
    await bridge.rpc('initialize', {
      protocolVersion: '2025-11-25',
      capabilities: {},
      clientInfo: { name: 'open-scad-viewer-codemode-bridge', version: '0.1.0' },
    })
    await client.send({ jsonrpc: '2.0', method: 'notifications/initialized' } as JSONRPCMessage)
    return bridge
  }

  private async rpc(
    method: string,
    params: Record<string, unknown> = {},
    signal?: AbortSignal,
  ): Promise<Record<string, unknown>> {
    if (!this.clientTransport) throw new Error('Code Mode backend bridge is closed')
    if (signal?.aborted) throw new DOMException('Cancelled', 'AbortError')
    const id = this.nextId++
    const replyPromise = new Promise<JsonRpcReply>((resolve, reject) => {
      const onAbort = () => {
        this.pending.delete(id)
        void this.clientTransport?.send({
          jsonrpc: '2.0',
          method: 'notifications/cancelled',
          params: { requestId: id, reason: 'Cancelled by caller' },
        } as JSONRPCMessage)
        reject(new DOMException('Cancelled', 'AbortError'))
      }
      signal?.addEventListener('abort', onAbort, { once: true })
      this.pending.set(id, reply => {
        signal?.removeEventListener('abort', onAbort)
        resolve(reply)
      })
    })
    await this.clientTransport.send({ jsonrpc: '2.0', id, method, params } as JSONRPCMessage)
    const reply = await replyPromise
    if (reply.error) {
      throw new InvalidToolInputError(reply.error.message)
    }
    return reply.result ?? {}
  }

  async listToolsRaw(signal?: AbortSignal): Promise<readonly ListedToolWire[]> {
    if (!this.cachedTools) {
      const result = await this.rpc('tools/list', {}, signal)
      this.cachedTools = ((result.tools ?? []) as ListedToolWire[]).slice()
    }
    return this.cachedTools
  }

  async listResources(signal?: AbortSignal): Promise<readonly CodeModeResourceDescriptor[]> {
    if (!this.cachedResources) {
      const result = await this.rpc('resources/list', {}, signal)
      const raw = (result.resources ?? []) as Array<{
        uri: string
        name: string
        title?: string
        description?: string
        mimeType?: string
      }>
      this.cachedResources = raw.map(entry => ({
        uri: entry.uri,
        name: entry.name,
        ...(entry.title !== undefined ? { title: entry.title } : {}),
        ...(entry.description !== undefined ? { description: entry.description } : {}),
        ...(entry.mimeType !== undefined ? { mimeType: entry.mimeType } : {}),
      }))
    }
    return this.cachedResources
  }

  async renderFullTypeScriptSdk(signal?: AbortSignal): Promise<string> {
    const rawTools = await this.listToolsRaw(signal)
    return renderCodeModeTypeScriptDeclarations(
      rawTools.map(tool => toDescriptor(tool, true)),
      true,
    )
  }

  async searchCatalog(options: CodeModeSearchOptions = {}, signal?: AbortSignal) {
    const query = (options.query ?? '').trim().toLowerCase()
    if (query.length > CODE_MODE_MAX_QUERY_CHARS) {
      throw new InvalidToolInputError(`Query exceeds ${CODE_MODE_MAX_QUERY_CHARS} characters`)
    }
    const tokens = query ? query.split(/\s+/).filter(Boolean) : []
    const rawTools = await this.listToolsRaw(signal)
    const domainCounts: Partial<Record<McpToolsetProfile | 'other', number>> = {}
    for (const tool of rawTools) {
      const domain = inferToolDomain(tool.name)
      domainCounts[domain] = (domainCounts[domain] ?? 0) + 1
    }
    const filtered = rawTools.filter(tool => {
      const domain = inferToolDomain(tool.name)
      if (options.domain && domain !== options.domain) return false
      const readOnly = tool.annotations?.readOnlyHint === true
      if (options.readOnlyOnly && !readOnly) return false
      if (tokens.length === 0) return true
      const haystack = [
        tool.name,
        domain,
        tool.title ?? '',
        tool.description ?? '',
        ...Object.keys(tool.inputSchema?.properties ?? {}),
      ]
        .join(' ')
        .toLowerCase()
      return tokens.every(token => haystack.includes(token))
    })
    const limit = Math.min(Math.max(options.limit ?? 25, 1), 100)
    const includeSchemas = options.includeSchemas === true
    const includeTypeScript = options.includeTypeScript === true
    const sliced = filtered.slice(0, limit)
    const tools: CodeModeToolDescriptor[] = sliced.map(tool => toDescriptor(tool, includeSchemas))
    const typescriptDeclarations = includeTypeScript
      ? renderCodeModeTypeScriptDeclarations(
          sliced.map(tool => toDescriptor(tool, true)),
          false,
        )
      : undefined
    const resources = await this.listResources(signal)
    const matchedResources =
      tokens.length === 0
        ? resources
        : resources.filter(res => {
            const haystack = `${res.uri} ${res.name} ${res.title ?? ''} ${res.description ?? ''}`.toLowerCase()
            return tokens.every(token => haystack.includes(token))
          })
    return {
      total_tools: rawTools.length,
      matched_tools: filtered.length,
      domains: domainCounts,
      tools,
      resources: matchedResources.slice(0, 32),
      ...(typescriptDeclarations !== undefined ? { typescript_declarations: typescriptDeclarations } : {}),
    }
  }

  async readResource(uri: string, signal?: AbortSignal): Promise<unknown> {
    const result = await this.rpc('resources/read', { uri }, signal)
    const contents = (result.contents ?? []) as Array<{
      uri: string
      mimeType?: string
      text?: string
      blob?: string
    }>
    const first = contents[0]
    if (!first) return null
    if (first.mimeType === 'application/json' && typeof first.text === 'string') {
      try {
        return JSON.parse(first.text)
      } catch {
        return first.text
      }
    }
    return first.text ?? first
  }

  async invokeTool(
    name: string,
    args: Record<string, unknown>,
    options: { readOnly?: boolean | undefined; signal?: AbortSignal | undefined } = {},
  ): Promise<BackendToolInvokeOutcome> {
    const tools = await this.listToolsRaw(options.signal)
    const meta = tools.find(entry => entry.name === name)
    if (!meta) {
      throw new InvalidToolInputError(`Unknown tool "${name}". Call search first to inspect available tool names.`)
    }
    if (options.readOnly && meta.annotations?.readOnlyHint !== true) {
      throw new InvalidToolInputError(`Tool "${name}" is blocked in readOnly Code Mode execution.`)
    }
    const result = await this.rpc('tools/call', { name, arguments: args }, options.signal)
    const isError = result.isError === true
    const structured = result.structuredContent as Record<string, unknown> | undefined
    const content = (result.content ?? []) as Array<{
      type: string
      text?: string
      data?: string
      mimeType?: string
      resource?: { uri: string; mimeType?: string; text?: string; blob?: string }
    }>
    const attachments: CodeModeAttachmentSummary[] = []
    const rawAttachments: CodeModeRawAttachment[] = []
    const sandboxAttachments: CodeModeSandboxAttachment[] = []
    let sandboxBytes = 0
    for (const item of content) {
      if (item.type === 'image' && typeof item.data === 'string' && typeof item.mimeType === 'string') {
        const byteLength = Buffer.from(item.data, 'base64').byteLength
        attachments.push({ kind: 'image', tool: name, mime_type: item.mimeType, byte_length: byteLength })
        rawAttachments.push({ type: 'image', data: item.data, mimeType: item.mimeType })
        const canInline = sandboxBytes + byteLength <= CODE_MODE_MAX_SANDBOX_ATTACHMENT_BYTES
        if (canInline) sandboxBytes += byteLength
        sandboxAttachments.push({
          kind: 'image',
          tool: name,
          mime_type: item.mimeType,
          byte_length: byteLength,
          ...(canInline ? { data_base64: item.data } : {}),
        })
      } else if (item.type === 'resource' && item.resource) {
        const byteLength =
          typeof item.resource.blob === 'string'
            ? Buffer.from(item.resource.blob, 'base64').byteLength
            : Buffer.byteLength(item.resource.text ?? '', 'utf8')
        attachments.push({
          kind: 'resource',
          tool: name,
          uri: item.resource.uri,
          ...(item.resource.mimeType !== undefined ? { mime_type: item.resource.mimeType } : {}),
          byte_length: byteLength,
        })
        const canInline = sandboxBytes + byteLength <= CODE_MODE_MAX_SANDBOX_ATTACHMENT_BYTES
        if (canInline) sandboxBytes += byteLength
        sandboxAttachments.push({
          kind: 'resource',
          tool: name,
          uri: item.resource.uri,
          ...(item.resource.mimeType !== undefined ? { mime_type: item.resource.mimeType } : {}),
          byte_length: byteLength,
          ...(canInline && typeof item.resource.blob === 'string' ? { data_base64: item.resource.blob } : {}),
          ...(canInline && typeof item.resource.text === 'string' ? { text: item.resource.text } : {}),
        })
        if (typeof item.resource.blob === 'string') {
          rawAttachments.push({
            type: 'resource',
            resource: {
              uri: item.resource.uri,
              ...(item.resource.mimeType !== undefined ? { mimeType: item.resource.mimeType } : {}),
              blob: item.resource.blob,
            },
          })
        } else if (typeof item.resource.text === 'string') {
          rawAttachments.push({
            type: 'resource',
            resource: {
              uri: item.resource.uri,
              ...(item.resource.mimeType !== undefined ? { mimeType: item.resource.mimeType } : {}),
              text: item.resource.text,
            },
          })
        }
      }
    }
    const errorCode =
      isError && structured && typeof (structured.error as { code?: unknown } | undefined)?.code === 'string'
        ? (structured.error as { code: string }).code
        : undefined
    const value =
      structured ??
      (() => {
        const textBlock = content.find(item => item.type === 'text' && typeof item.text === 'string')?.text
        if (!textBlock) return null
        try {
          return JSON.parse(textBlock)
        } catch {
          return textBlock
        }
      })()
    return { ok: !isError, value, errorCode, attachments, rawAttachments, sandboxAttachments }
  }

  async close(): Promise<void> {
    this.pending.clear()
    this.stash.clear()
    await Promise.allSettled([this.backendServer.close(), this.clientTransport?.close()])
    this.clientTransport = null
  }
}
