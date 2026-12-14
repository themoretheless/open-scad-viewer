/** Decimal commas are allowed in a single value. In min/max the top-level
 * commas separate arguments, including when one argument has a unit. */
export function normalizeDecimalCommas(text: string): string {
  if (!text.includes(',')) return text
  const list: boolean[] = []
  let out = ''
  for (let i = 0; i < text.length; i++) {
    const c = text[i]
    if (c === '(') list.push(/\b(?:min|max)\s*$/i.test(text.slice(0, i)))
    if (c === ')') list.pop()
    out += c === ',' && !list.at(-1) && /\d/.test(text[i + 1] ?? '') ? '.' : c
  }
  return out
}
