import type { DirectBody, DirectDocument } from '../app/directModeling'
import { isIdentityPlacement, isRigidPlacement } from '../app/placementRelations'
import { drawingJournals } from './drawingThreads'
import { outgrownThreads } from './importedThreads'
import { quoted } from './solidStepStrings'

export type StepLossKind =
  | 'shared-definition'
  | 'group'
  | 'colour'
  | 'opacity'
  | 'surface-finish'
  | 'group-frame'
  | 'drawing'
  | 'retained-data'
  | 'source-metadata'
  | 'thread'
  | 'history'
export interface StepLoss {
  readonly kind: StepLossKind
  /** Names of the bodies, groups or drawings concerned. */
  readonly names: readonly string[]
}

const names = (items: readonly { readonly name: string }[]) => items.map(item => item.name)
/** What an import already named as unread, or the data that only a saved original has. */
function sourceLosses(document: DirectDocument): StepLoss[] {
  const step = document.interchange?.step
  const original = step?.retained && step.route === 'retained-ap242-brep'
  return [
    { kind: 'retained-data', names: original ? ['AP242'] : [] },
    { kind: 'source-metadata', names: original ? [] : (step?.metadataLoss ?? []) },
  ]
}
const editable = (body: DirectBody) =>
  Boolean(body.featureHistory || body.directJournal || body.gearRecipe || body.livePattern || body.exactFullRound)
/** The losses that hold for any route, found in the document itself. */
function finishLosses(bodies: readonly DirectBody[]): StepLoss[] {
  return [
    { kind: 'opacity', names: names(bodies.filter(body => (body.material?.opacity ?? 1) < 1)) },
    {
      kind: 'surface-finish',
      names: names(
        bodies.filter(({ material }) => material?.metallic !== undefined || material?.roughness !== undefined),
      ),
    },
  ]
}

/**
 * Losses worth a question before the file is saved. The history of edits never fits into STEP,
 * so alone it asks nothing and only completes the list.
 */
function report(losses: readonly StepLoss[], history: readonly string[]): readonly StepLoss[] {
  const found = losses.filter(loss => loss.names.length)
  return found.length && history.length ? [...found, { kind: 'history', names: history }] : found
}

/** Writers code a run of letters together or one by one; both forms become the first. */
const joined = (text: string) => text.replaceAll('\\X0\\\\X2\\', '')
const written = (value: string) => joined(quoted(value))

/** Compares the scene with the written text: the writer may fall back to independent copies. */
export function stepAssemblyLosses(document: DirectDocument, step: string): readonly StepLoss[] {
  const text = joined(step)
  const definitions = new Map(
    Array.from(
      text.matchAll(/^#\d+=NEXT_ASSEMBLY_USAGE_OCCURRENCE\(('(?:[^']|'')*'),'(?:[^']|'')*','',#\d+,(#\d+),/gm),
      ([, id, definition]) => [id!, definition!],
    ),
  )
  const reshaped = new Set(
    drawingJournals(document, document.bodies)
      .filter(({ matrix }) => matrix && !isRigidPlacement(matrix))
      .map(({ bodyId }) => bodyId),
  )
  const definition = (id: string) => definitions.get(written(id))
  const groups = document.groups ?? []
  // Independent copies share one identity transformation, so their groups have no frames.
  const framed = (text.match(/^#\d+=ITEM_DEFINED_TRANSFORMATION\(/gm)?.length ?? 0) > 1
  return report(
    [
      {
        kind: 'shared-definition',
        names: names(
          document.bodies.filter(body => body.instance && definition(body.id) !== definition(body.instance.sourceId)),
        ),
      },
      {
        kind: 'colour',
        names: names(
          document.bodies.filter(body => body.material && !text.includes(`COLOUR_RGB(${written(body.material.name)},`)),
        ),
      },
      ...finishLosses(document.bodies),
      {
        kind: 'group-frame',
        names: names(
          groups.filter(
            ({ matrix }) => matrix && !isIdentityPlacement(matrix) && !(framed && isRigidPlacement(matrix)),
          ),
        ),
      },
      {
        // A scaled, mirrored or resized hole no longer matches the designation of its thread.
        kind: 'thread',
        names: names(document.bodies.filter(body => reshaped.has(body.id) || outgrownThreads(body))),
      },
      {
        kind: 'drawing',
        names: names([...document.sketches, ...(document.curves ?? []), ...(document.surfaces ?? [])]),
      },
      ...sourceLosses(document),
    ],
    [...names(document.bodies.filter(editable)), ...names(groups.filter(group => group.source))],
  )
}

/** A single body is written as bare geometry in world axes. */
export function stepBodyLosses(document: DirectDocument, body: DirectBody): readonly StepLoss[] {
  const linked = body.instance || document.bodies.some(other => other.instance?.sourceId === body.id)
  return report(
    [
      { kind: 'shared-definition', names: linked ? [body.name] : [] },
      { kind: 'group', names: body.group ? [body.group] : [] },
      { kind: 'colour', names: body.material ? [body.material.name] : [] },
      { kind: 'thread', names: outgrownThreads(body) ? [body.name] : [] },
      ...sourceLosses(document),
    ],
    editable(body) ? [body.name] : [],
  )
}
