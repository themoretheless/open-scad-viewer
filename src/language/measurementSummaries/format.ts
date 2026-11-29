export function summaryFormat(operation: string, parsed: ReturnType<typeof JSON.parse>, russian: boolean) {
  const unit = russian ? 'мм' : 'mm'
  const format = (value: number) => value.toLocaleString(russian ? 'ru' : 'en', { maximumSignificantDigits: 17 })
  const bounds = (pair: number[]) => (pair[0] === pair[1] ? format(pair[0]!) : pair.map(format).join(' … '))
  const pair = (value: unknown): value is number[] =>
    Array.isArray(value) && value.length === 2 && value.every(Number.isFinite)
  return { operation, parsed, russian, unit, format, bounds, pair }
}

export type SummaryFormat = ReturnType<typeof summaryFormat>
