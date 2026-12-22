import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'

// N5: a length field without `unit` would show and read millimetres in an inch document.
it('passes the document unit to every length input', () => {
  const files = execFileSync('git', ['ls-files', 'src/**/*.svt', 'forma-studio/project/*.html'], { encoding: 'utf8' })
    .trim()
    .split('\n')
  const missing: string[] = []
  let inputs = 0
  for (const file of files) {
    const source = readFileSync(file, 'utf8')
    for (const { 1: attributes, index } of source.matchAll(/<CadQuantityInput\b((?:"[^"]*"|'[^']*'|[^>"'])*)>/g)) {
      inputs++
      const kind = attributes!.match(/(?<!:)\bkind="(\w+)"/)?.[1] ?? 'length'
      if (kind === 'length' && !/\sunit=|:unit=/.test(attributes!))
        missing.push(`${file}:${source.slice(0, index).split('\n').length}`)
    }
  }
  expect(inputs).toBeGreaterThan(100)
  // The PMI panel edits a STEP file and labels its value in millimetres.
  expect(missing.filter(place => !place.startsWith('src/components/StepPmiPanel.svt'))).toEqual([])
})
