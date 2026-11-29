import { readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { createConnection } from 'node:net'
import type { McpServer } from '@modelcontextprotocol/server'
import { z } from 'zod/v4'
import { errorResult, textResult } from './createServer/persistedFailureStatus'
import { InvalidToolInputError } from './publicError'

interface Action { parameter?: string, type?: string | [string, ...string[]] }
const actions: Record<string, Action> = JSON.parse(readFileSync(
  new URL('../../forma-studio/src/actions.json', import.meta.url), 'utf8',
))

async function invoke(action: string, args: unknown[], signal: AbortSignal) {
  const socketPath = process.env.OPENSCAD_NATIVE_EDITOR_SOCK || join(homedir(), '.openscad-viewer', 'native.sock')
  return new Promise<Record<string, unknown>>((resolve, reject) => {
    const socket = createConnection({ path: socketPath, signal })
    const chunks: Buffer[] = []
    let bytes = 0
    socket.setTimeout(60_000, () => socket.destroy(new Error('Native editor timed out')))
    socket.on('connect', () => socket.write(JSON.stringify({ action, args }) + '\n'))
    socket.on('data', (chunk: Buffer) => {
      bytes += chunk.length
      if (bytes > 32 * 1024 * 1024) socket.destroy(new Error('Native editor response exceeds 32 MiB'))
      else chunks.push(chunk)
    })
    socket.on('error', reject)
    socket.on('end', () => {
      socket.destroy()
      try {
        const reply = JSON.parse(Buffer.concat(chunks).toString('utf8'))
        if (reply.error) throw new InvalidToolInputError(reply.error)
        resolve(reply.result)
      } catch (error) { reject(error) }
    })
  })
}

// The MCP server, Code Mode discovery and the generated OpenCLI spec use this registration.
export function registerNativeEditorTools(server: McpServer) {
  for (const [action, spec] of Object.entries(actions)) {
    const parameter = spec.parameter
    const value = Array.isArray(spec.type) ? z.enum(spec.type)
      : spec.type === 'boolean' ? z.boolean() : spec.type === 'integer' ? z.number().int().nonnegative()
      : z.string().max(250_000)
    const schema = z.object(parameter ? { [parameter]: value } : {}).strict()
    const name = action.replace(/[A-Z]/g, c => '_' + c.toLowerCase())
    server.registerTool('editor_native_' + name, {
      description: `Run ${action} in the open Rust OpenSCAD Studio window.`,
      inputSchema: schema,
      annotations: { readOnlyHint: action === 'inspect' || action === 'exportStl' },
    }, async (input, context) => {
      try { return textResult(await invoke(action, parameter ? [input[parameter]] : [], context.mcpReq.signal)) }
      catch (error) { return errorResult(error) }
    })
  }
}
