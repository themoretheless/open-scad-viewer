import { lowerOpenSCADToSemanticProgramUnchecked, type SemanticLoweringOptions } from './openscadSemanticLowerer'
import type { SemanticLoweringSuccess } from './semanticProgramTrust'
import type { OpenScadProject } from '../openScadProject'

// The minting capability is deliberately lexical: no importable function can
// add an arbitrary object to this set.
const TRUSTED_SEMANTIC_LOWERINGS = new WeakSet<object>()
const addTrustedSemanticLowering = TRUSTED_SEMANTIC_LOWERINGS.add.bind(TRUSTED_SEMANTIC_LOWERINGS)
const hasTrustedSemanticLowering = TRUSTED_SEMANTIC_LOWERINGS.has.bind(TRUSTED_SEMANTIC_LOWERINGS)

export function lowerOpenSCADToSemanticProgram(
  source: string,
  options: SemanticLoweringOptions = {},
): SemanticLoweringSuccess {
  const artifact = lowerOpenSCADToSemanticProgramUnchecked(source, options)
  addTrustedSemanticLowering(artifact)
  return artifact
}

/**
 * Lowers a project. The source of the program is the text of all its files, the entrypoint
 * first, so positions of the entrypoint are its own and every other file is attested too.
 */
export async function lowerOpenScadProjectToSemanticProgram(
  project: OpenScadProject,
  options: Omit<SemanticLoweringOptions, 'languageProfile'> & { readonly libraryPaths?: readonly string[] } = {},
): Promise<SemanticLoweringSuccess> {
  // Project-only stages live in their own chunk; single-source builds never load it.
  const { compileOpenScadProject, openScadProjectLayout } = await import('../openScadProjectRuntime')
  const { libraryPaths = [], ...lowering } = options
  const layout = openScadProjectLayout(project)
  try {
    const artifact = lowerOpenSCADToSemanticProgramUnchecked(
      layout.text,
      { ...lowering, languageProfile: 'openscad/stable-2021.01' },
      compileOpenScadProject(project, { libraryPaths, layout }),
    )
    addTrustedSemanticLowering(artifact)
    return artifact
  } catch (error) {
    throw layout.localize(error)
  }
}

export function requireTrustedSemanticLowering(value: unknown): SemanticLoweringSuccess {
  if (value === null || typeof value !== 'object' || !hasTrustedSemanticLowering(value)) {
    throw new TypeError('Semantic execution requires an artifact minted by lowerOpenSCADToSemanticProgram')
  }
  return value as SemanticLoweringSuccess
}

export type { SemanticLoweringOptions } from './openscadSemanticLowerer'
export type { SemanticLoweringReport, SemanticLoweringSuccess } from './semanticProgramTrust'
