import { describe, expect, it } from 'vitest'
import * as z from 'zod/v4'
import { withSharedDefinitions } from '../src/mcp/sharedDefinitions'
import { rushGraphNurbsSchema } from '../src/language/rushGraphNurbs'

type Json = Record<string, unknown>

/** Puts the shared parts back where they are referred to. */
function expanded(schema: Json, original: Json): Json {
  const defs = (schema.$defs ?? {}) as Record<string, Json>
  const own = new Set(Object.keys((original.$defs ?? {}) as Json))
  const walk = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(walk)
    if (typeof value !== 'object' || value === null) return value
    const ref = (value as Json).$ref
    if (typeof ref === 'string' && ref.startsWith('#/$defs/') && !own.has(ref.slice(8))) {
      return walk(defs[ref.slice(8)])
    }
    return Object.fromEntries(Object.entries(value).map(([key, part]) => [key, walk(part)]))
  }
  const { $defs, ...rest } = walk(schema) as Json
  const kept = Object.entries(($defs ?? {}) as Json).filter(([name]) => own.has(name))
  return kept.length ? { ...rest, $defs: Object.fromEntries(kept) } : rest
}

describe('shared definitions of a tool contract', () => {
  it('writes the NURBS contract in less than half the length and loses nothing', () => {
    const original = z.toJSONSchema(rushGraphNurbsSchema) as Json
    const short = withSharedDefinitions(original)
    expect(JSON.stringify(short).length).toBeLessThan(0.5 * JSON.stringify(original).length)
    expect(expanded(short, original)).toEqual(original)
  })

  it('leaves a short contract and data that look like schemas as they are', () => {
    const small = z.toJSONSchema(z.object({ a: z.string(), b: z.string() })) as Json
    expect(withSharedDefinitions(small)).toBe(small)
    const data = { type: 'object', text: 'x'.repeat(400) }
    const part = { type: 'string', enum: ['y'.repeat(9_000)] }
    const schema = { type: 'object', properties: { a: part, b: part }, default: { first: data, second: data } }
    const short = withSharedDefinitions(schema)
    expect(short.default).toEqual(schema.default)
    expect(short.properties).toEqual({ a: { $ref: '#/$defs/s0' }, b: { $ref: '#/$defs/s0' } })
    expect(expanded(short, schema)).toEqual(schema)
  })

  it('keeps the names that a contract already uses', () => {
    const part = { type: 'string', enum: ['z'.repeat(9_000)] }
    const schema = {
      type: 'object',
      properties: { a: part, b: part, c: { $ref: '#/$defs/s0' } },
      $defs: { s0: { type: 'number' } },
    }
    const short = withSharedDefinitions(schema)
    expect(short.$defs).toEqual({ s0: { type: 'number' }, s1: part })
    expect(expanded(short, schema)).toEqual(schema)
  })
})
