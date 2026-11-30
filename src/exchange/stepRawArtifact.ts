import { scanStepPart21, type ParserInputBudgets, type ParserPreflightStats } from '../language/parserInputBudgets'

export interface RawStepEntity {
  readonly id: number
  readonly type: string
  readonly args: string
  readonly source: string
  readonly references: readonly number[]
}

export interface StepRawDiagnostic {
  readonly code: 'duplicate-entity' | 'dangling-reference'
  readonly entityId: number
  readonly referenceId?: number
  readonly message: string
}

/** Pass 1: syntax and references only; no units, topology, or geometry choices. */
export interface StepRawArtifact {
  readonly version: 1
  readonly format: 'step-part21'
  readonly source: string
  readonly entities: readonly RawStepEntity[]
  readonly entityIndex: Readonly<Record<number, RawStepEntity>>
  readonly diagnostics: readonly StepRawDiagnostic[]
  readonly stats: ParserPreflightStats
}

export function buildStepRawArtifact(text: string, budgets?: ParserInputBudgets): StepRawArtifact {
  const { stats, entities: scanned } = scanStepPart21(text, budgets)
  const entities: RawStepEntity[] = []
  const index: Record<number, RawStepEntity> = {}
  const diagnostics: StepRawDiagnostic[] = []
  for (let i = 0; i < scanned.length; i++) {
    const raw = scanned[i]!
    const entity: RawStepEntity = Object.freeze({
      id: raw.id,
      type: raw.type,
      args: raw.args,
      source: raw.source,
      references: raw.references,
    })
    if (index[raw.id]) {
      diagnostics.push(
        Object.freeze({
          code: 'duplicate-entity' as const,
          entityId: raw.id,
          message: `Duplicate STEP entity #${raw.id}`,
        }),
      )
      continue
    }
    entities.push(entity)
    index[raw.id] = entity
  }
  for (const entity of entities) {
    for (const referenceId of entity.references) {
      if (!index[referenceId])
        diagnostics.push(
          Object.freeze({
            code: 'dangling-reference' as const,
            entityId: entity.id,
            referenceId,
            message: `STEP entity #${entity.id} references missing #${referenceId}`,
          }),
        )
    }
  }
  return Object.freeze({
    version: 1 as const,
    format: 'step-part21' as const,
    source: text,
    entities: Object.freeze(entities),
    entityIndex: Object.freeze(index),
    diagnostics: Object.freeze(diagnostics),
    stats,
  })
}

export function rawStepEntity(artifact: StepRawArtifact, id: string | number): RawStepEntity | undefined {
  return artifact.entityIndex[Number(id)]
}

/** Diagnostics do not silently erase malformed identity at the semantic boundary. */
export function assertStepRawIdentity(artifact: StepRawArtifact): void {
  const duplicate = artifact.diagnostics.find(diagnostic => diagnostic.code === 'duplicate-entity')
  if (duplicate) throw new Error(duplicate.message)
}
