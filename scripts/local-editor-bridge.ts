import { randomUUID } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { basename } from 'node:path'
import type { IncomingMessage, ServerResponse } from 'node:http'
import type { Plugin } from 'vite'
import {
  LOCAL_EDITOR_HEADER,
  LOCAL_EDITOR_MAX_BYTES,
  LOCAL_EDITOR_PATH,
  LOCAL_EDITOR_TAB_HEADER,
  LOCAL_EDITOR_TIMEOUT_MS,
} from '../src/core/localEditorProtocol.ts'

const TAB_STALE_MS = 15_000
const VISIBLE_PRIORITY_MS = 1_200
const RECENT_BROADCAST_MS = 3_000

function respond(res: ServerResponse, status: number, value?: unknown) {
  res.writeHead(status, {
    'Cache-Control': 'no-store',
    'Content-Type': 'application/json',
    [LOCAL_EDITOR_HEADER]: 'bridge',
  })
  res.end(value === undefined ? undefined : JSON.stringify(value))
}

function parseTabHeader(raw: string | string[] | undefined): { tabId: string; visible: boolean } {
  const value = Array.isArray(raw) ? raw[0] : raw
  if (typeof value === 'string' && value.length > 0 && value.length <= 96) {
    const sep = value.lastIndexOf(':')
    const id = sep > 0 ? value.slice(0, sep) : value
    const vis = sep > 0 ? value.slice(sep + 1) : '1'
    if (/^[A-Za-z0-9_.-]+$/.test(id)) {
      return { tabId: id, visible: vis !== '0' }
    }
  }
  return { tabId: 'default', visible: true }
}

function isBroadcastPayload(command: string, value: unknown): boolean {
  if (command === 'open') return true
  if (command === 'command' && value && typeof value === 'object') {
    return (value as { action?: unknown }).action === 'open_document'
  }
  return false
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

interface PendingJob {
  id: string
  broadcast: boolean
  createdAt: number
  bundle?: unknown
  request?: unknown
  claimedBy?: string
  deliveredTo: Set<string>
  repliedBy: Set<string>
  fallbackResult?: { status: number; body?: unknown }
  fallbackTimer?: ReturnType<typeof setTimeout>
  finish: (status: number, body?: unknown) => void
}

interface RecentBroadcast {
  id: string
  bundle?: unknown
  request?: unknown
  expiresAt: number
  deliveredTo: Set<string>
}

/** Only the local Vite server brokers commands. The browser must acknowledge each one. */
export function localEditorBridge(): Plugin {
  let pending: PendingJob | undefined
  let recentBroadcast: RecentBroadcast | undefined
  let lastEditorPoll = 0
  let sendAnimate: ((payload: unknown) => void) | undefined
  const tabs = new Map<string, { lastPoll: number; visible: boolean }>()

  function pruneTabs(now: number) {
    for (const [id, info] of tabs) {
      if (now - info.lastPoll > TAB_STALE_MS) tabs.delete(id)
    }
    if (recentBroadcast && now >= recentBroadcast.expiresAt) {
      recentBroadcast = undefined
    }
  }

  function hasUnrepliedVisibleTab(job: PendingJob): boolean {
    for (const [id, info] of tabs) {
      if (info.visible && !job.repliedBy.has(id)) return true
    }
    return false
  }

  function hasAnyVisibleTab(): boolean {
    for (const info of tabs.values()) {
      if (info.visible) return true
    }
    return false
  }

  function recordCompletion(job: PendingJob, tabId: string, status: number, body?: unknown) {
    job.repliedBy.add(tabId)
    if (!job.broadcast) {
      job.finish(status, body)
      return
    }
    if (status === 200 || !job.fallbackResult) {
      job.fallbackResult = { status, body }
    }
    if (!hasUnrepliedVisibleTab(job)) {
      const winner = status === 200 ? { status, body } : job.fallbackResult!
      job.finish(winner.status, winner.body)
      return
    }
    job.fallbackTimer ??= setTimeout(() => {
      if (pending === job && job.fallbackResult) {
        job.finish(job.fallbackResult.status, job.fallbackResult.body)
      }
    }, VISIBLE_PRIORITY_MS)
  }

  async function middleware(req: IncomingMessage, res: ServerResponse, next: () => void) {
    if (req.url !== LOCAL_EDITOR_PATH) return next()
    const host = req.headers.host ?? ''
    const localHost = /^(?:127\.0\.0\.1|localhost|\[::1\])(?::\d{1,5})?$/.test(host)
    const localPeer = ['127.0.0.1', '::1', '::ffff:127.0.0.1'].includes(req.socket.remoteAddress ?? '')
    const origin = req.headers.origin
    if (!localHost || !localPeer || (origin && origin !== `http://${host}` && origin !== `https://${host}`)) {
      return respond(res, 403)
    }

    const now = Date.now()
    pruneTabs(now)
    const command = String(req.headers[LOCAL_EDITOR_HEADER] ?? '')
    const fetchSite = req.headers['sec-fetch-site']
    const { tabId, visible } = parseTabHeader(req.headers[LOCAL_EDITOR_TAB_HEADER])

    if (req.method === 'GET' && command === 'poll' && fetchSite === 'same-origin') {
      lastEditorPoll = now
      tabs.set(tabId, { lastPoll: now, visible })
      if (pending) {
        if (pending.broadcast) {
          if (!pending.deliveredTo.has(tabId)) {
            pending.deliveredTo.add(tabId)
            return respond(res, 200, {
              id: pending.id,
              ...(pending.bundle !== undefined ? { bundle: pending.bundle } : {}),
              ...(pending.request !== undefined ? { request: pending.request } : {}),
            })
          }
          return respond(res, 204)
        }
        if (pending.claimedBy) return respond(res, 204)
        if (!visible && hasAnyVisibleTab() && now - pending.createdAt < VISIBLE_PRIORITY_MS) {
          return respond(res, 204)
        }
        pending.claimedBy = tabId
        pending.deliveredTo.add(tabId)
        return respond(res, 200, {
          id: pending.id,
          ...(pending.bundle !== undefined ? { bundle: pending.bundle } : {}),
          ...(pending.request !== undefined ? { request: pending.request } : {}),
        })
      }
      if (recentBroadcast && !recentBroadcast.deliveredTo.has(tabId)) {
        recentBroadcast.deliveredTo.add(tabId)
        return respond(res, 200, {
          id: recentBroadcast.id,
          ...(recentBroadcast.bundle !== undefined ? { bundle: recentBroadcast.bundle } : {}),
          ...(recentBroadcast.request !== undefined ? { request: recentBroadcast.request } : {}),
        })
      }
      return respond(res, 204)
    }

    if (req.method === 'POST' && fetchSite === 'same-origin') {
      if (command.startsWith('reply:')) {
        const [, rawStatus, id] = command.split(':')
        const statusNum = Number(rawStatus)
        if (![200, 422, 500].includes(statusNum)) return respond(res, 409)
        if (pending && id === pending.id && pending.deliveredTo.has(tabId) && !pending.repliedBy.has(tabId)) {
          const parsed = await readBoundedJsonBody(req, res, true)
          if (!parsed.ok) return
          recordCompletion(pending, tabId, statusNum, parsed.value)
          return respond(res, 204)
        }
        if (recentBroadcast && id === recentBroadcast.id && recentBroadcast.deliveredTo.has(tabId)) {
          const parsed = await readBoundedJsonBody(req, res, true)
          if (!parsed.ok) return
          return respond(res, 204)
        }
        return respond(res, 409)
      }
      const [result, id] = command.split(':')
      if (!['opened', 'blocked'].includes(result)) return respond(res, 409)
      if (pending && id === pending.id && pending.deliveredTo.has(tabId) && !pending.repliedBy.has(tabId)) {
        recordCompletion(pending, tabId, result === 'opened' ? 200 : 422)
        return respond(res, 204)
      }
      if (recentBroadcast && id === recentBroadcast.id && recentBroadcast.deliveredTo.has(tabId)) {
        return respond(res, 204)
      }
      return respond(res, 409)
    }

    if (req.method === 'POST' && command === 'animate' && !origin && !fetchSite) {
      const parsed = await readBoundedJsonBody(req, res, false)
      if (!parsed.ok) return
      sendAnimate?.(parsed.value)
      return respond(res, 200, { ok: true, status: 'sent' })
    }
    if (req.method !== 'POST' || (command !== 'open' && command !== 'command') || origin || fetchSite) {
      return respond(res, 403)
    }
    if (now - lastEditorPoll > TAB_STALE_MS) return respond(res, 412)
    if (pending) return respond(res, 409)

    const parsed = await readBoundedJsonBody(req, res, false)
    if (!parsed.ok) return
    if (pending || res.destroyed) return respond(res, 409)
    const id = randomUUID()
    const broadcast = isBroadcastPayload(command, parsed.value)
    const deliveredTo = new Set<string>()
    const finish = (status: number, body?: unknown) => {
      clearTimeout(timer)
      if (pending?.fallbackTimer) clearTimeout(pending.fallbackTimer)
      if (broadcast && status === 200) {
        recentBroadcast = {
          id,
          ...(command === 'open' ? { bundle: parsed.value } : { request: parsed.value }),
          expiresAt: Date.now() + RECENT_BROADCAST_MS,
          deliveredTo,
        }
      }
      pending = undefined
      if (!res.destroyed) respond(res, status, body)
    }
    const timer = setTimeout(() => {
      if (pending?.fallbackResult) {
        finish(pending.fallbackResult.status, pending.fallbackResult.body)
      } else {
        finish(504)
      }
    }, LOCAL_EDITOR_TIMEOUT_MS)
    pending = {
      id,
      broadcast,
      createdAt: Date.now(),
      ...(command === 'open' ? { bundle: parsed.value } : { request: parsed.value }),
      deliveredTo,
      repliedBy: new Set<string>(),
      finish,
    }
    res.once('close', () => {
      if (pending?.finish === finish) finish(499)
    })
  }

  return {
    name: 'openscada-local-mcp-editor',
    configureServer(server) {
      sendAnimate = payload => server.ws.send('openscada:animate-meshes', payload)
      server.middlewares.use(middleware)
      const fileTimers = new Map<string, ReturnType<typeof setTimeout>>()
      const pushChangedSource = (filePath: string) => {
        if (!/\.(?:scad|r)$/i.test(filePath)) return
        const prev = fileTimers.get(filePath)
        if (prev) clearTimeout(prev)
        fileTimers.set(
          filePath,
          setTimeout(() => {
            fileTimers.delete(filePath)
            void readFile(filePath, 'utf8')
              .then(content => {
                if (!content || Buffer.byteLength(content, 'utf8') > LOCAL_EDITOR_MAX_BYTES) return
                const name = basename(filePath)
                const format = /\.r$/i.test(name) ? 'rush' : 'openscad'
                server.ws.send('openscada:file-change', { file_name: name, format, content })
              })
              .catch(() => {})
          }, 80),
        )
      }
      server.watcher.on('change', pushChangedSource)
      server.watcher.on('add', pushChangedSource)
    },
    configurePreviewServer(server) {
      server.middlewares.use(middleware)
    },
  }
}
