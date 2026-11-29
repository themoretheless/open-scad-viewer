export function normalizeClass(value: unknown): string {
  let res = ''
  if (typeof value === 'string') {
    res = value
  } else if (Array.isArray(value)) {
    for (let i = 0; i < value.length; i++) {
      const normalized = normalizeClass(value[i])
      if (normalized) res += `${normalized} `
    }
  } else if (value && typeof value === 'object') {
    for (const name of Object.keys(value as Record<string, unknown>)) {
      if ((value as Record<string, unknown>)[name]) res += `${name} `
    }
  }
  return res.trim()
}

export function normalizeStyle(value: unknown): Record<string, unknown> | string | undefined {
  if (!value) return undefined
  if (Array.isArray(value)) {
    const res: Record<string, unknown> = {}
    for (let i = 0; i < value.length; i++) {
      const item = value[i]
      const normalized = typeof item === 'string' ? parseStringStyle(item) : normalizeStyle(item)
      if (normalized && typeof normalized === 'object') Object.assign(res, normalized)
    }
    return res
  }
  if (typeof value === 'string' || typeof value === 'object') return value as Record<string, unknown> | string
  return undefined
}

function parseStringStyle(cssText: string): Record<string, unknown> {
  const ret: Record<string, unknown> = {}
  for (const item of cssText.split(';')) {
    if (item) {
      const idx = item.indexOf(':')
      if (idx > 0) {
        ret[item.slice(0, idx).trim()] = item.slice(idx + 1).trim()
      }
    }
  }
  return ret
}

export function mergeProps(...args: Array<Record<string, unknown> | null | undefined>): Record<string, unknown> {
  const ret: Record<string, unknown> = {}
  for (let i = 0; i < args.length; i++) {
    const toMerge = args[i]
    if (!toMerge) continue
    for (const key of Object.keys(toMerge)) {
      if (key === 'class') {
        if (ret.class !== toMerge.class) {
          ret.class = normalizeClass([ret.class, toMerge.class])
        }
      } else if (key === 'style') {
        ret.style = normalizeStyle([ret.style, toMerge.style])
      } else if (/^on[A-Z]/.test(key)) {
        const existing = ret[key]
        const incoming = toMerge[key]
        if (incoming && existing !== incoming && !(Array.isArray(existing) && existing.includes(incoming))) {
          ret[key] = existing ? ([] as unknown[]).concat(existing, incoming) : incoming
        }
      } else if (key !== '') {
        ret[key] = toMerge[key]
      }
    }
  }
  return ret
}
