// assetEvaluator: surfaceCallSource.
import type { CadKernelHandle } from '../../kernel/cadKernelOps'

import type { CallNode, ExpressionArgument, Value } from '../../language/openscadCompiler'

import {
  resolveOpenScadFragments,
  type OpenScadFragmentResolutionInput,
} from '../../language/semantic/openScadStableModuleSemantics'

import { OpenScadImportPositionedError, type OpenScadImportErrorCode } from '../../exchange/openScadImport'

import {
  OpenScadTextError,
  OpenScadTextPositionedError,
  type OpenScadTextErrorCode,
  type OpenScadTextParameters,
} from '../../language/openScadText'

import { nextColor } from '../../language/openscadColors'

import { type EvalContext, type Shape, type Vec2 } from '.././types'

import { callExpressionArguments } from '.././astDiscovery'

import { currentEntityId, evalExpression, resolveStableVariable, warn } from '.././expressionEvaluator'

import { stableModuleSemanticsContext } from '.././geometryEvaluator'

export function surfaceCallSource(
  node: CallNode,
  ctx: EvalContext,
): {
  readonly source: string
  readonly sourcePath: string
  /** The call in `source`. */
  readonly call: { readonly p: number; readonly end: number }
} {
  const sourcePath = node.sourcePath ?? ctx.project?.entrypoint ?? '<inline>'
  const file = ctx.project?.read(sourcePath)
  const base = file?.kind === 'source' ? (ctx.sourceLayout?.base(sourcePath) ?? 0) : 0
  return {
    source: file?.kind === 'source' ? file.source : ctx.source,
    sourcePath,
    call: { p: node.p - base, end: node.end - base },
  }
}

export const TEXT_POSITIONAL_PARAMETERS = Object.freeze(['text', 'size', 'font'] as const)

export const TEXT_NAMED_PARAMETERS = new Set([
  ...TEXT_POSITIONAL_PARAMETERS,
  'direction',
  'language',
  'script',
  'halign',
  'valign',
  'spacing',
  '$fn',
  '$fa',
  '$fs',
])

export function textArgumentValues(node: CallNode, ctx: EvalContext): Map<string, Value> {
  const resolved = new Map<string, ExpressionArgument>()
  for (const argument of callExpressionArguments(node)) {
    if (argument.name === undefined) {
      const name = TEXT_POSITIONAL_PARAMETERS.find(parameter => !resolved.has(parameter))
      if (name === undefined) {
        warn(ctx, 'Ignoring excess positional argument')
        continue
      }
      resolved.set(name, argument)
      continue
    }
    if (!TEXT_NAMED_PARAMETERS.has(argument.name)) {
      warn(ctx, `Ignoring unknown argument ${argument.name}`)
      continue
    }
    if (resolved.has(argument.name)) warn(ctx, `Argument ${argument.name} was specified more than once`)
    resolved.set(argument.name, argument)
  }

  const values = new Map<string, Value>()
  for (const [name, argument] of resolved) values.set(name, evalExpression(argument.value, ctx))
  return values
}

export function textCallError(
  node: CallNode,
  ctx: EvalContext,
  code: OpenScadTextErrorCode,
  message: string,
  details: Omit<ConstructorParameters<typeof OpenScadTextPositionedError>[4], 'sourcePath'> = {},
): never {
  const authored = surfaceCallSource(node, ctx)
  throw new OpenScadTextPositionedError(authored.source, authored.call, code, message, {
    sourcePath: authored.sourcePath,
    ...details,
  })
}

export function textStringParameter(
  values: ReadonlyMap<string, Value>,
  name: string,
  fallback: string,
  node: CallNode,
  ctx: EvalContext,
): string {
  const value = values.get(name) ?? fallback
  if (typeof value !== 'string') {
    return textCallError(node, ctx, 'E_TEXT_PARAMETER_INVALID', `text() ${name} must be a string.`)
  }
  return value
}

export function textNumberParameter(
  value: Value,
  name: string,
  fallback: number,
  node: CallNode,
  ctx: EvalContext,
): number {
  const selected = value ?? fallback
  if (typeof selected !== 'number' || !Number.isFinite(selected)) {
    return textCallError(node, ctx, 'E_TEXT_PARAMETER_INVALID', `text() ${name} must be a finite number.`)
  }
  return selected
}

export function makeText(node: CallNode, ctx: EvalContext): Shape[] {
  if (ctx.project === undefined || ctx.textAssets === undefined || ctx.projectRuntime === undefined) {
    return textCallError(
      node,
      ctx,
      'E_TEXT_PROJECT_REQUIRED',
      'text() requires an OpenSCAD project so fonts are resolved inside the bounded project VFS.',
    )
  }

  const authored = surfaceCallSource(node, ctx)
  const values = textArgumentValues(node, ctx)
  const size = textNumberParameter(values.get('size'), 'size', 10, node, ctx)
  const textSpecial = (name: '$fn' | '$fa' | '$fs'): { present: boolean; value: Value } => {
    if (values.has(name)) return { present: true, value: values.get(name) }
    const inherited = resolveStableVariable(name, ctx)
    return { present: inherited.found, value: inherited.value }
  }
  const textFn = textSpecial('$fn'),
    textFa = textSpecial('$fa'),
    textFs = textSpecial('$fs')
  const textFragmentInput: OpenScadFragmentResolutionInput = {
    radius: Math.max(0, size),
    quality: ctx.quality,
    ...(textFn.present ? { fn: textFn.value } : {}),
    ...(textFa.present ? { fa: textFa.value } : {}),
    ...(textFs.present ? { fs: textFs.value } : {}),
  }
  const textFragments = resolveOpenScadFragments(textFragmentInput, stableModuleSemanticsContext(ctx))
  if (textFragments.reduced) ctx.reduced.value = true
  const parameters: OpenScadTextParameters = {
    text: textStringParameter(values, 'text', '', node, ctx),
    size,
    font: textStringParameter(values, 'font', '', node, ctx),
    direction: textStringParameter(values, 'direction', '', node, ctx),
    language: textStringParameter(values, 'language', 'en', node, ctx),
    script: textStringParameter(values, 'script', '', node, ctx),
    halign: textStringParameter(values, 'halign', 'left', node, ctx),
    valign: textStringParameter(values, 'valign', 'baseline', node, ctx),
    spacing: textNumberParameter(values.get('spacing'), 'spacing', 1, node, ctx),
    // Passing the bounded integer as explicit $fn makes the text flattener a
    // consumer of the same 2021 fragment decision as geometric primitives.
    $fn: textFragments.fragments,
    $fa: textFragments.effectiveFa,
    $fs: textFragments.effectiveFs,
  }

  try {
    const layout = ctx.projectRuntime.renderOpenScadText(ctx.project, ctx.textAssets, parameters, authored.sourcePath)
    const sections: CadKernelHandle[] = []
    for (const glyph of layout.glyphs) {
      if (glyph.contours.length === 0) continue
      const section = ctx.kernel.polygon(
        glyph.contours.map(contour => contour.map(point => [point[0], point[1]] as Vec2)),
        'EvenOdd',
      )
      if (!ctx.kernel.isEmpty(section)) sections.push(section)
    }
    if (sections.length === 0) return []
    const [onlySection] = sections
    const geometry = sections.length === 1 && onlySection ? onlySection : ctx.kernel.boolean2('union', sections)
    if (ctx.kernel.isEmpty(geometry)) return []
    return [
      {
        dimension: 2,
        geometry,
        color: nextColor(),
        entityId: currentEntityId(ctx),
      },
    ]
  } catch (error) {
    if (error instanceof OpenScadTextPositionedError) throw error
    if (error instanceof OpenScadTextError) {
      const { sourcePath: _sourcePath, ...details } = error.details
      return textCallError(node, ctx, error.code, error.message, details)
    }
    return textCallError(
      node,
      ctx,
      'E_TEXT_SHAPING_FAILED',
      `text() could not construct valid 2D glyph geometry: ${error instanceof Error ? error.message : String(error)}`,
      { font: parameters.font },
    )
  }
}

export const IMPORT_POSITIONAL_PARAMETERS = Object.freeze(['file', 'layer', 'convexity', 'origin', 'scale'] as const)

export const IMPORT_NAMED_PARAMETERS = new Set([
  ...IMPORT_POSITIONAL_PARAMETERS,
  'width',
  'height',
  'center',
  'dpi',
  '$fn',
  '$fa',
  '$fs',
])

export function importArgumentValues(node: CallNode, ctx: EvalContext): Map<string, Value> {
  const resolved = new Map<string, ExpressionArgument>()
  for (const argument of callExpressionArguments(node)) {
    if (argument.name === undefined) {
      const name = IMPORT_POSITIONAL_PARAMETERS.find(parameter => !resolved.has(parameter))
      if (name === undefined) {
        warn(ctx, 'Ignoring excess positional argument')
        continue
      }
      resolved.set(name, argument)
      continue
    }
    if (!IMPORT_NAMED_PARAMETERS.has(argument.name)) {
      warn(ctx, `Ignoring unknown argument ${argument.name}`)
      continue
    }
    if (resolved.has(argument.name)) warn(ctx, `Argument ${argument.name} was specified more than once`)
    resolved.set(argument.name, argument)
  }

  const values = new Map<string, Value>()
  for (const [name, argument] of resolved) values.set(name, evalExpression(argument.value, ctx))
  return values
}

export function importCallError(
  node: CallNode,
  ctx: EvalContext,
  code: OpenScadImportErrorCode,
  message: string,
  details: {
    readonly specifier?: string
    readonly assetPath?: string
    readonly format?: ConstructorParameters<typeof OpenScadImportPositionedError>[4]['format']
    readonly limit?: number
    readonly actual?: number
  } = {},
): never {
  const authored = surfaceCallSource(node, ctx)
  throw new OpenScadImportPositionedError(authored.source, authored.call, code, message, {
    sourcePath: authored.sourcePath,
    specifier: details.specifier ?? '',
    ...(details.assetPath === undefined ? {} : { assetPath: details.assetPath }),
    ...(details.format === undefined ? {} : { format: details.format }),
    ...(details.limit === undefined ? {} : { limit: details.limit }),
    ...(details.actual === undefined ? {} : { actual: details.actual }),
  })
}
