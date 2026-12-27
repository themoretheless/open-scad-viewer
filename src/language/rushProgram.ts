import type { ParseOptions, ParseResult } from '../parser/types'
import { AbortedError, OpenSCADParseError } from './openscadErrors'
import { rushProgramFailure, type RushErrorWords } from './rushErrors'
import { compileRushFrontend, type RushFrontendCompilation } from './rushFrontend'
import { evaluateRushGraphGeometry, requireRushGraphChecks, RushGraphCheckError } from './rushGraphChecks'
import { RushGraphError } from './rushGraphCompiler'
import { sourceMapEntry } from './rushSourceMap'

/**
 * An error names what the compiler made of the program: a step, a check, a line of the generated
 * text. Its author knows only the statement that each of them came from.
 */
function wordsForAuthor(error: Error, compiled: RushFrontendCompilation | undefined): RushErrorWords {
  if (error instanceof RushGraphError) return { message: error.message, line: error.line }
  const { node_lines = {}, check_lines = {}, source_map = [] } = compiled ?? {}
  if (error instanceof OpenSCADParseError) {
    const step = sourceMapEntry(source_map, error.line)
    return { message: error.detail, line: (step && node_lines[step.node_id]) ?? null }
  }
  if (error instanceof RushGraphCheckError) {
    const failed = error.checks.find(check => check.status !== 'passed')
    return { message: error.message, line: (failed && check_lines[failed.id]) ?? null }
  }
  // The kernel puts the steps that needed the failed one before it.
  const steps = [...error.message.matchAll(/Node (\w+): /gy)]
  const names = steps.reduce((length, [name]) => length + name.length, 0)
  return { message: error.message.slice(names), line: node_lines[steps.at(-1)?.[1] ?? ''] ?? null }
}

/**
 * Builds a Rush program. Exact geometry goes to its own kernel; anything else is evaluated as the
 * OpenSCAD text made from it (`shown` for the model, not for the parts its checks measure).
 */
export async function buildRushProgram(
  source: string,
  options: ParseOptions,
  evaluate: (openscad: string, shown: boolean) => Promise<ParseResult>,
): Promise<ParseResult> {
  let compiled: RushFrontendCompilation | undefined
  try {
    compiled = compileRushFrontend(source)
    if (compiled.execution_target === 'own-nurbs') {
      const { buildTextNurbsScene } = await import('./rushFrontendScene')
      if (options.shouldAbort?.()) throw new AbortedError()
      const result = await buildTextNurbsScene(compiled.document, options.quality, {
        shouldAbort: options.shouldAbort,
        onYield: options.onYield,
        onSweepPreview: options.onSweepPreview,
        exportQuality: options.exportQuality,
      })
      if (options.shouldAbort?.()) throw new AbortedError()
      return result
    }
    const result = await evaluate(compiled.source, true)
    requireRushGraphChecks(
      await evaluateRushGraphGeometry(
        compiled.geometry_assertions,
        result.meshes,
        async part => (await evaluate(part, false)).meshes,
      ),
    )
    for (const mesh of result.meshes) for (const run of mesh.provenance) run.source = null
    return result
  } catch (error) {
    throw rushProgramFailure(compiled ? 'geometry' : 'text', error, error => wordsForAuthor(error, compiled))
  }
}
