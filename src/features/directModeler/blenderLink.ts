import { ref, shallowRef } from 'svet'
import type { DirectDocument } from '../../app/directModeling'

/** What a link needs of a file that the user picked; the write replaces it as a whole. */
export interface LinkedFile {
  name: string
  createWritable(): Promise<{ write(text: string): Promise<void>; close(): Promise<void>; abort?(): Promise<void> }>
}
export type PickFile = (options: {
  suggestedName: string
  types: { description: string; accept: Record<string, string[]> }[]
}) => Promise<LinkedFile>

/** Edits that follow each other faster than this arrive as one. */
const PAUSE_MS = 250

/** Keeps a file equal to the bodies of the document, for programs that follow it. */
export function createBlenderLink(options: { projectId: () => string; pauseMs?: number }) {
  const file = shallowRef<LinkedFile | null>(null)
  const status = ref<'waiting' | 'writing' | 'saved' | 'failed'>('waiting')
  const omitted = ref(0)
  const error = ref('')
  let latest: DirectDocument | null = null
  let timer: ReturnType<typeof setTimeout> | undefined
  let busy = false

  async function flush() {
    const target = file.value
    if (busy || !target || !latest) return
    const document = latest
    latest = null
    busy = true
    status.value = 'writing'
    try {
      const { liveBlenderSnapshot } = await import('../../kernel/solidBlenderExchange')
      const snapshot = liveBlenderSnapshot(document, options.projectId())
      const out = await target.createWritable()
      try {
        await out.write(snapshot.text)
        await out.close()
      } catch (reason) {
        await out.abort?.().catch(() => {})
        throw reason
      }
      if (file.value !== target) return
      omitted.value = snapshot.omitted
      error.value = ''
      status.value = 'saved'
    } catch (reason) {
      if (file.value !== target) return
      error.value = reason instanceof Error ? reason.message : String(reason)
      status.value = 'failed'
    } finally {
      busy = false
      // What changed while the file was being written.
      if (latest) void flush()
    }
  }

  function push(document: DirectDocument) {
    if (!file.value) return
    latest = document
    clearTimeout(timer)
    timer = setTimeout(() => void flush(), options.pauseMs ?? PAUSE_MS)
  }

  async function start(pick: PickFile, document: () => DirectDocument) {
    error.value = ''
    try {
      const chosen = await pick({
        suggestedName: 'solid-live.osv-blender.json',
        types: [{ description: 'Blender link', accept: { 'application/json': ['.json'] } }],
      })
      file.value = chosen
      latest = document()
      await flush()
    } catch (reason) {
      // The dialog was closed.
      if (reason instanceof DOMException && reason.name === 'AbortError') return
      error.value = reason instanceof Error ? reason.message : String(reason)
    }
  }

  function stop() {
    clearTimeout(timer)
    latest = file.value = null
    status.value = 'waiting'
    error.value = ''
  }

  return { file, status, omitted, error, start, push, stop }
}
