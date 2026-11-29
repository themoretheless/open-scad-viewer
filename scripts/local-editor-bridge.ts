import { randomUUID } from 'node:crypto'
import type { IncomingMessage, ServerResponse } from 'node:http'
import type { Plugin } from 'vite'
import {
  LOCAL_EDITOR_HEADER,
  LOCAL_EDITOR_MAX_BYTES,
  LOCAL_EDITOR_PATH,
  LOCAL_EDITOR_TIMEOUT_MS,
} from '../src/core/localEditorProtocol.ts'

function respond(res: ServerResponse, status: number, value?: unknown) {
  res.writeHead(status, {
    'Cache-Control': 'no-store',
    'Content-Type': 'application/json',
    [LOCAL_EDITOR_HEADER]: 'bridge',
  })
  res.end(value === undefined ? undefined : JSON.stringify(value))
}

async function readBoundedJsonBody(
  req: IncomingMessage,
  res: ServerResponse,
  allowEmpty = false,
): Promise<{ ok: true; value: unknown } | { ok: false }> {
  let bytes = 0
  const chunks: Buffer[] = []
  try {
    // Leaving the stream intact lets the HTTP client receive a typed size error.
    for await (const chunk of req.iterator({ destroyOnReturn: false })) {
      bytes += chunk.length
      if (bytes > LOCAL_EDITOR_MAX_BYTES) {
        respond(res, 413)
        return { ok: false }
      }
      chunks.push(chunk)
    }
    if (bytes === 0 && allowEmpty) return { ok: true, value: undefined }
    return { ok: true, value: JSON.parse(Buffer.concat(chunks).toString('utf8')) }
  } catch {
    if (!res.destroyed) respond(res, 400)
    return { ok: false }
  }
}

/** Only the local Vite server brokers commands. The browser must acknowledge each one. */
export function localEditorBridge(): Plugin {
  let pending:
    | {
        id: string
        bundle?: unknown
        request?: unknown
        claimed: boolean
        finish: (status: number, body?: unknown) => void
      }
    | undefined
  let lastEditorPoll = 0

  async function middleware(req: IncomingMessage, res: ServerResponse, next: () => void) {
    if (req.url !== LOCAL_EDITOR_PATH) return next()
    const host = req.headers.host ?? ''
    const localHost = /^(?:127\.0\.0\.1|localhost|\[::1\])(?::\d{1,5})?$/.test(host)
    const localPeer = ['127.0.0.1', '::1', '::ffff:127.0.0.1'].includes(req.socket.remoteAddress ?? '')
    const origin = req.headers.origin
    if (!localHost || !localPeer || (origin && origin !== `http://${host}` && origin !== `https://${host}`)) {
      return respond(res, 403)
    }

    const command = String(req.headers[LOCAL_EDITOR_HEADER] ?? '')
    const fetchSite = req.headers['sec-fetch-site']
    if (req.method === 'GET' && command === 'poll' && fetchSite === 'same-origin') {
      lastEditorPoll = Date.now()
      if (!pending || pending.claimed) return respond(res, 204)
      pending.claimed = true
      return respond(res, 200, {
        id: pending.id,
        ...(pending.bundle !== undefined ? { bundle: pending.bundle } : {}),
        ...(pending.request !== undefined ? { request: pending.request } : {}),
      })
    }
    if (req.method === 'POST' && fetchSite === 'same-origin') {
      if (command.startsWith('reply:')) {
        const [, rawStatus, id] = command.split(':')
        const statusNum = Number(rawStatus)
        if (!pending || !pending.claimed || id !== pending.id || ![200, 422, 500].includes(statusNum)) {
          return respond(res, 409)
        }
        const parsed = await readBoundedJsonBody(req, res, true)
        if (!parsed.ok) return
        pending.finish(statusNum, parsed.value)
        return respond(res, 204)
      }
      const [result, id] = command.split(':')
      if (!pending || !pending.claimed || id !== pending.id || !['opened', 'blocked'].includes(result)) {
        return respond(res, 409)
      }
      pending.finish(result === 'opened' ? 200 : 422)
      return respond(res, 204)
    }
    if (req.method !== 'POST' || (command !== 'open' && command !== 'command') || origin || fetchSite) {
      return respond(res, 403)
    }
    if (Date.now() - lastEditorPoll > 15_000) return respond(res, 412)
    if (pending) return respond(res, 409)

    const parsed = await readBoundedJsonBody(req, res, false)
    if (!parsed.ok) return
    if (pending || res.destroyed) return respond(res, 409)
    const finish = (status: number, body?: unknown) => {
      clearTimeout(timer)
      pending = undefined
      if (!res.destroyed) respond(res, status, body)
    }
    const timer = setTimeout(() => finish(504), LOCAL_EDITOR_TIMEOUT_MS)
    pending = {
      id: randomUUID(),
      ...(command === 'open' ? { bundle: parsed.value } : { request: parsed.value }),
      claimed: false,
      finish,
    }
    res.once('close', () => {
      if (pending?.finish === finish) finish(499)
    })
  }

  return {
    name: 'openscada-local-mcp-editor',
    configureServer(server) {
      server.middlewares.use(middleware)
    },
    configurePreviewServer(server) {
      server.middlewares.use(middleware)
    },
  }
}
