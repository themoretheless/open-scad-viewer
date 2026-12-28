/** JSON Schema of a tool with its repeated parts written once. */
type Json = Record<string, unknown>

/** Schemas shorter than this stay flat: they are easier to read as they are. */
const LONG_SCHEMA = 8_192
/** A part shorter than this costs less than a reference to it. */
const SHORT_PART = 160

const ONE = ['items', 'additionalProperties', 'not', 'contains', 'propertyNames', 'if', 'then', 'else'] as const
const LIST = ['anyOf', 'oneOf', 'allOf', 'prefixItems'] as const
const MAP = ['properties', 'patternProperties', '$defs', 'dependentSchemas'] as const

const isObject = (value: unknown): value is Json => typeof value === 'object' && value !== null && !Array.isArray(value)

/** The same schema with every subschema replaced; other values are data and stay. */
function mapSubschemas(schema: Json, map: (part: Json) => Json): Json {
  const out: Json = { ...schema }
  for (const key of ONE) if (isObject(schema[key])) out[key] = map(schema[key])
  for (const key of LIST) {
    const list = schema[key]
    if (Array.isArray(list)) out[key] = list.map(part => (isObject(part) ? map(part) : part))
  }
  for (const key of MAP) {
    const parts = schema[key]
    if (!isObject(parts)) continue
    out[key] = Object.fromEntries(
      Object.entries(parts).map(([name, part]) => [name, isObject(part) ? map(part) : part]),
    )
  }
  return out
}

/**
 * Moves parts that occur more than once into `$defs`. The library writes a shared
 * validator out at each use, which made one tool contract 1.4 MB long.
 */
export function withSharedDefinitions(schema: Json): Json {
  if (JSON.stringify(schema).length < LONG_SCHEMA) return schema
  const uses = new Map<string, number>()
  const count = (part: Json): Json => {
    const key = JSON.stringify(part)
    const seen = uses.get(key) ?? 0
    uses.set(key, seen + 1)
    // The parts inside a repeated part are counted once, at its first use.
    return seen > 0 ? part : mapSubschemas(part, count)
  }
  mapSubschemas(schema, count)

  const taken = new Set(isObject(schema.$defs) ? Object.keys(schema.$defs) : [])
  const names = new Map<string, string>()
  const shared: Json = {}
  let next = 0
  const share = (part: Json): Json => {
    const key = JSON.stringify(part)
    if ((uses.get(key) ?? 0) < 2 || key.length < SHORT_PART) return mapSubschemas(part, share)
    let name = names.get(key)
    if (!name) {
      do name = `s${next++}`
      while (taken.has(name))
      names.set(key, name)
      shared[name] = mapSubschemas(part, share)
    }
    return { $ref: `#/$defs/${name}` }
  }
  const out = mapSubschemas(schema, share)
  if (next === 0) return schema
  return { ...out, $defs: { ...(isObject(out.$defs) ? out.$defs : {}), ...shared } }
}
