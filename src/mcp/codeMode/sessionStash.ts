import { createHash } from 'node:crypto'
import { InvalidToolInputError } from '../publicError'
import {
  CODE_MODE_STASH_MAX_ENTRIES,
  CODE_MODE_STASH_MAX_ENTRY_BYTES,
  CODE_MODE_STASH_MAX_KEY_CHARS,
  CODE_MODE_STASH_MAX_TOTAL_BYTES,
  type CodeModeStashEntrySummary,
} from './types'

interface StoredStashRecord {
  readonly key: string
  readonly json: string
  readonly sha256: string
  readonly byteLength: number
  readonly updatedAt: string
}

const VALID_KEY_PATTERN = /^[a-zA-Z0-9._:/-]+$/

function validateStashKey(key: string): string {
  if (typeof key !== 'string' || key.length === 0 || key.length > CODE_MODE_STASH_MAX_KEY_CHARS) {
    throw new InvalidToolInputError(`Stash key must be 1..${CODE_MODE_STASH_MAX_KEY_CHARS} characters.`)
  }
  if (!VALID_KEY_PATTERN.test(key)) {
    throw new InvalidToolInputError('Stash key may contain only ASCII letters, digits, ".", "_", ":", "/", and "-".')
  }
  return key
}

/**
 * Bounded LRU session scratchpad shared across `cad_code_execute` calls within
 * one MCP / CLI session so multi-megabyte STEP, DirectDocument, or mesh payloads
 * stay in host memory without traversing the LLM prompt.
 */
export class CodeModeSessionStash {
  private readonly entries = new Map<string, StoredStashRecord>()
  private totalBytes = 0

  constructor(
    private readonly maxEntries = CODE_MODE_STASH_MAX_ENTRIES,
    private readonly maxEntryBytes = CODE_MODE_STASH_MAX_ENTRY_BYTES,
    private readonly maxTotalBytes = CODE_MODE_STASH_MAX_TOTAL_BYTES,
  ) {}

  put(rawKey: string, value: unknown): CodeModeStashEntrySummary {
    const key = validateStashKey(rawKey)
    if (value === undefined) {
      throw new InvalidToolInputError('Stash value must be JSON-serializable (not undefined).')
    }
    let json: string
    try {
      json = JSON.stringify(value)
    } catch {
      throw new InvalidToolInputError('Stash value must be JSON-serializable.')
    }
    const byteLength = Buffer.byteLength(json, 'utf8')
    if (byteLength > this.maxEntryBytes) {
      throw new InvalidToolInputError(`Stash entry "${key}" (${byteLength} bytes) exceeds limit ${this.maxEntryBytes}.`)
    }
    const existing = this.entries.get(key)
    if (existing) {
      this.entries.delete(key)
      this.totalBytes -= existing.byteLength
    }
    while (
      this.entries.size >= this.maxEntries ||
      (this.entries.size > 0 && this.totalBytes + byteLength > this.maxTotalBytes)
    ) {
      const oldestKey = this.entries.keys().next().value as string | undefined
      if (oldestKey === undefined) break
      const oldest = this.entries.get(oldestKey)!
      this.entries.delete(oldestKey)
      this.totalBytes -= oldest.byteLength
    }
    const sha256 = createHash('sha256').update(json, 'utf8').digest('hex')
    const updatedAt = new Date().toISOString()
    this.entries.set(key, { key, json, sha256, byteLength, updatedAt })
    this.totalBytes += byteLength
    return { key, sha256, byte_length: byteLength, updated_at: updatedAt }
  }

  get(rawKey: string): unknown {
    const key = validateStashKey(rawKey)
    const record = this.entries.get(key)
    if (!record) return null
    // Refresh LRU order.
    this.entries.delete(key)
    this.entries.set(key, record)
    return JSON.parse(record.json) as unknown
  }

  list(): CodeModeStashEntrySummary[] {
    return [...this.entries.values()].map(rec => ({
      key: rec.key,
      sha256: rec.sha256,
      byte_length: rec.byteLength,
      updated_at: rec.updatedAt,
    }))
  }

  delete(rawKey: string): boolean {
    const key = validateStashKey(rawKey)
    const existing = this.entries.get(key)
    if (!existing) return false
    this.entries.delete(key)
    this.totalBytes -= existing.byteLength
    return true
  }

  clear(): { cleared: number } {
    const cleared = this.entries.size
    this.entries.clear()
    this.totalBytes = 0
    return { cleared }
  }
}
