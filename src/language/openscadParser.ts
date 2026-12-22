import { isRushFrontend } from './rushFrontendDetect'
import { evaluateRushGraphGeometry, requireRushGraphChecks } from './rushGraphChecks'
/**
 * Strict, intentionally documented OpenSCAD subset backed by the official geometry kernel.
 *
 * Supported language features: variables, arithmetic/boolean expressions,
 * ranges, for/if/let, statement assertions, user modules and children(). Supported geometry:
 * cube, sphere, cylinder, polyhedron, square, circle, polygon, transforms,
 * union/difference/intersection/hull, linear/rotate extrusion, projection and
 * 2D offset. Unsupported syntax fails loudly instead of rendering a wrong model.
 */
import type { MeshData, MeshSourceReference } from '../core/mesh'
import { AbortedError, OpenSCADParseError } from './openscadErrors'
import { createBrepRecordingKernelOps } from '../kernel/solid/brepRecorder'
import { bindOpenScad, prepareOpenScadFrontEnd } from './openscadBinder'
import {
  compileOpenSCAD,
  hasOpenScadViewportModifier,
  type CallNode,
  type ExpressionArgument,
  type ModuleNode,
  type Statement,
  type Value,
} from './openscadCompiler'
import { formatOpenScadValue, openScadTruthy } from './semantic/openScadValueSemantics'
import { resolveOpenScadChildrenSelection } from './semantic/openScadStableGeometrySemantics'
import { OpenScadStableScope } from './openScadStableScope'
import {
  MAX_EVAL_DEPTH,
  MAX_EVAL_OPS,
  MAX_RANGE_ITEMS,
  compactDiagnosticText,
  evaluationError,
  isStableProfile,
  overlayDynamicVariables,
  stableOverlayContext,
} from './openScadStableExpressionEval'
import { type OpenScadProject } from './openScadProject'
import { prepareOpenScadImportAssets } from '../exchange/openScadImport'
import { defaultGeometryKernel } from '../kernel/cadGeometryKernel'
import { createOpenScadStableRuntimeVariables } from './openScadStableRuntime'
import { nextColor, resetPalette } from './openscadColors'
import { compatibilityDeprecation, evalPrimitiveNode } from './openscadParser/primitiveNodes'
import { evalTransformNode } from './openscadParser/transformNodes'
import { createHierarchyTraceKernelOps, shapeToPartTrace } from './openscadParser/hierarchyTrace'
import { extractSceneMeshes } from './openscadParser/sceneMeshes'
import { evalViewerBend, evalViewerVoronoi } from './openscadViewerExtensions'
import {
  CooperativeCheckpoint,
  MAX_SHAPES,
  MAX_SOURCE_LENGTH,
  StableViewportRootSelection,
  YIELD_EVERY_STATEMENTS,
  type EvalContext,
  type ExportScenePartTrace,
  type ParseOpenScadProjectOptions,
  type ParseOptions,
  type ParseResult,
  type Shape,
  type Shape3D,
} from '../parser/types'
import {
  bindAssertArguments,
  callExpressionArguments,
  finiteNumber,
  identityValue,
  stableCompatibilityForcedAssets,
  truthy,
  valueToString,
} from '../parser/astDiscovery'
import {
  arg,
  enterStableStatementScope,
  evalExpression,
  evaluateSequentialBindings,
  evaluateStableBuiltinModuleArguments,
  resolveStableExpressionArguments,
  stableIterable,
  staticOperationId,
  warn,
} from '../parser/expressionEvaluator'
import {
  booleanShapes,
  booleanShapesCooperative,
  differenceChildren,
  dxfLinearExtrude,
  dxfRotateExtrude,
  hullShapes,
  linearExtrude,
  minkowskiShapes,
  requireStableProfile,
  rotateExtrude,
  stableGeometrySemanticsContext,
} from '../parser/geometryEvaluator'

export { AbortedError, OpenSCADParseError } from './openscadErrors'
export type { ExportScenePartTrace, ParseOpenScadProjectOptions, ParseOptions, ParseResult } from '../parser/types'

async function evalNodes(nodes: readonly Statement[], parent: EvalContext, scoped = true): Promise<Shape[]> {
  const ctx: EvalContext = isStableProfile(parent)
    ? enterStableStatementScope(nodes, parent)
    : { ...parent, env: scoped ? new Map(parent.env) : parent.env }
  return await evalPreparedNodes(nodes, ctx)
}

function stableViewportDisabled(statement: Statement, ctx: EvalContext): boolean {
  return isStableProfile(ctx) && statement.type === 'call' && hasOpenScadViewportModifier(statement, 'disable')
}

/**
 * GeometryEvaluationResult has one undifferentiated mesh collection, so it
 * cannot safely expose OpenSCAD's background preview layer as ordinary solid
 * geometry. Evaluate `%` for language effects in both qualities, omit its
 * shapes, and make the preview limitation explicit instead of claiming a
 * background layer that downstream consumers cannot distinguish.
 */
async function evalPreparedCall(node: CallNode, ctx: EvalContext): Promise<Shape[]> {
  const background =
    isStableProfile(ctx) && ctx.viewportRootOwner !== node && hasOpenScadViewportModifier(node, 'background')
  const shapes = await evalNode(node, ctx)
  if (!background) return shapes
  if (ctx.quality === 'preview' && shapes.length > 0) {
    warn(
      ctx,
      'Viewport background (%) geometry is omitted in preview because the mesh result contract has no background-layer metadata',
    )
  }
  return []
}

async function evalPreparedNodes(nodes: readonly Statement[], ctx: EvalContext): Promise<Shape[]> {
  const output: Shape[] = []
  let statementsSinceYield = 0
  for (const node of nodes) {
    if (ctx.control && statementsSinceYield >= YIELD_EVERY_STATEMENTS) {
      statementsSinceYield = 0
      await ctx.control.yieldIfDue()
    }
    statementsSinceYield++
    // Unlike every other viewport modifier, `*` suppresses argument, effect,
    // child, and geometry evaluation for the complete call subtree.
    if (stableViewportDisabled(node, ctx)) continue
    if (++ctx.budget.ops > MAX_EVAL_OPS)
      evaluationError(ctx, node.p, `Model exceeds the ${MAX_EVAL_OPS.toLocaleString()} evaluation step limit`)
    if (node.type === 'assign') {
      if (!isStableProfile(ctx)) ctx.env.set(node.name, evalExpression(node.value, ctx))
      continue
    }
    if (node.type === 'module' || node.type === 'function') continue
    output.push(...(await evalPreparedCall(node, ctx)))
    if (output.length > MAX_SHAPES)
      evaluationError(ctx, node.p, `Model exceeds the ${MAX_SHAPES.toLocaleString()} object limit`)
  }
  return output
}

/**
 * Top-level evaluation with cooperative cancellation. Nested `for` / `if` /
 * module bodies share the same checkpoint, so a Worker can receive cancel
 * mid-loop. A single enormous kernel/BVH call still cannot yield mid-WASM;
 * the coordinator grace timer remains that hard boundary.
 */
async function evalTopLevel(
  nodes: readonly Statement[],
  ctx: EvalContext,
  control: CooperativeCheckpoint,
): Promise<Shape[]> {
  control.poll()
  try {
    return await evalPreparedNodes(nodes, { ...ctx, control })
  } catch (error) {
    if (error instanceof StableViewportRootSelection) return error.shapes
    throw error
  }
}

function viewportRootActivates(node: CallNode, shapes: readonly Shape[]): boolean {
  if (shapes.length > 0) return true
  // OpenSCAD does not create an empty CSG container for these transparent
  // effect/branch calls. Every other evaluated module instantiation can win a
  // root selection even when its resulting geometry is empty.
  return !['if', 'assert', 'echo', 'children', 'child'].includes(node.name)
}

function passedCallChildren(ctx: EvalContext): {
  readonly statements: readonly Statement[]
  readonly context: EvalContext
} {
  const passed = ctx.callChildren
  const statements = Array.isArray(passed) ? passed : (passed?.statements ?? [])
  if (Array.isArray(passed) || passed === undefined) return { statements, context: ctx }
  return {
    statements,
    context: {
      ...ctx,
      env: new Map(passed.env),
      stableScope: passed.scope,
      scopeVisibleBefore: Number.POSITIVE_INFINITY,
      callChildren: passed.continuation,
    },
  }
}

async function evalAssert(node: CallNode, ctx: EvalContext): Promise<Shape[]> {
  if (isStableProfile(ctx)) {
    const args = callExpressionArguments(node)
    const resolved = resolveStableExpressionArguments(args, ['condition', 'message'], ctx)
    const conditionArgument = resolved.get('condition')
    const messageArgument = resolved.get('message')
    const condition = conditionArgument === undefined ? undefined : evalExpression(conditionArgument.value, ctx)
    const message = messageArgument === undefined ? undefined : evalExpression(messageArgument.value, ctx)
    if (!openScadTruthy(condition)) {
      const conditionText =
        conditionArgument === undefined
          ? 'undef'
          : compactDiagnosticText(ctx.source.slice(conditionArgument.p, conditionArgument.end))
      const detail = messageArgument === undefined ? '' : `: ${compactDiagnosticText(formatOpenScadValue(message))}`
      evaluationError(ctx, node.p, `Assertion '${conditionText}' failed${detail}`)
    }
    return await evalNodes(node.children, ctx)
  }
  const bound = bindAssertArguments(node, ctx)
  const condition = evalExpression(bound.condition, ctx)
  // OpenSCAD binds call arguments before executing the module. Evaluate a
  // supplied message even when the assertion passes, but never evaluate
  // child geometry when the condition fails.
  const message = bound.message ? evalExpression(bound.message, ctx) : undefined
  if (!truthy(condition)) {
    const detail = bound.message ? `: ${compactDiagnosticText(valueToString(message))}` : ''
    evaluationError(ctx, node.p, `Assertion '${bound.conditionText}' failed${detail}`)
  }
  return await evalNodes(node.children, ctx)
}

async function evalChildren(node: CallNode, ctx: EvalContext): Promise<Shape[]> {
  const passed = passedCallChildren(ctx)
  const all = passed.statements
  const childContext = passed.context
  if (isStableProfile(ctx)) {
    const selectorExpression = node.args._0
    const selected = resolveOpenScadChildrenSelection(
      {
        provided: selectorExpression !== undefined,
        value: selectorExpression === undefined ? undefined : evalExpression(selectorExpression, ctx),
        childCount: all.length,
        maximumRangeItems: MAX_RANGE_ITEMS,
      },
      stableGeometrySemanticsContext(ctx),
    )
    if (selectorExpression === undefined) return await evalNodes(all, childContext)
    const output: Shape[] = []
    for (const [occurrence, childIndex] of selected.entries()) {
      output.push(
        ...(await evalNodes([all[childIndex]!], {
          ...childContext,
          instancePath: `${childContext.instancePath}>children:${childIndex}#${occurrence}`,
        })),
      )
    }
    return output
  }
  const index = arg(node, '_0', 0, undefined, ctx)
  if (index === undefined) return await evalNodes(all, childContext)
  const childIndex = Math.trunc(finiteNumber(index, ctx, node.p, 'children index'))
  return all[childIndex] ? await evalNodes([all[childIndex]], childContext) : []
}

async function evalDeprecatedChild(node: CallNode, ctx: EvalContext): Promise<Shape[]> {
  requireStableProfile(ctx, node)
  compatibilityDeprecation(node, ctx, 'children()')
  const authored = callExpressionArguments(node)
  const indexValue = authored[0] === undefined ? 0 : evalExpression(authored[0].value, ctx)
  const index = typeof indexValue === 'number' && Number.isFinite(indexValue) ? Math.trunc(indexValue) : 0
  if (index < 0) {
    warn(ctx, `Negative child index (${index}) not allowed`)
    return []
  }
  const passed = passedCallChildren(ctx)
  const statement = passed.statements[index]
  if (statement === undefined) {
    if (ctx.callChildren !== undefined) {
      warn(ctx, `Child index (${index}) out of bounds (${passed.statements.length} children)`)
    }
    return []
  }
  return await evalNodes([statement], {
    ...passed.context,
    instancePath: `${passed.context.instancePath}>child:${index}`,
  })
}

async function evalNode(node: CallNode, parent: EvalContext): Promise<Shape[]> {
  if (isStableProfile(parent) && !parent.viewportRootLocked && hasOpenScadViewportModifier(node, 'root')) {
    const shapes = await evalNode(node, {
      ...parent,
      viewportRootLocked: true,
      viewportRootOwner: node,
    })
    if (viewportRootActivates(node, shapes)) throw new StableViewportRootSelection(shapes)
    return shapes
  }
  if (parent.depth >= MAX_EVAL_DEPTH)
    evaluationError(parent, node.p, `Evaluation exceeds ${MAX_EVAL_DEPTH} nested calls`)
  const operationId = staticOperationId(node)
  const ctx: EvalContext = {
    ...parent,
    depth: parent.depth + 1,
    instancePath: `${parent.instancePath}>${operationId}`,
  }
  const childShapes = async () => await evalNodes(node.children, ctx)

  const primitive = evalPrimitiveNode(node, ctx)
  if (primitive) return primitive
  const transformed = await evalTransformNode(node, ctx, evalNodes)
  if (transformed) return transformed

  switch (node.name) {
    case 'assign': {
      requireStableProfile(ctx, node)
      const env = new Map(ctx.env)
      for (const argument of callExpressionArguments(node)) {
        // Historical assign() ignores positional arguments without evaluating
        // them, and each named RHS sees the caller rather than earlier args.
        if (argument.name === undefined) continue
        env.set(argument.name, evalExpression(argument.value, ctx))
      }
      return booleanShapes(
        await evalNodes(node.children, stableOverlayContext(ctx, env), false),
        'union',
        ctx,
        node.p,
        'assign',
      )
    }
    case 'assert':
      return await evalAssert(node, ctx)
    case 'viewer_bend':
      return await evalViewerBend(node, ctx, childShapes)
    case 'viewer_voronoi':
      return evalViewerVoronoi(node, ctx, nextColor())
    case 'union':
      return await booleanShapesCooperative(await childShapes(), 'union', ctx, node.p)
    case 'difference':
      return await differenceChildren(node, ctx, evalNodes, evalPreparedNodes)
    case 'intersection':
      return await booleanShapesCooperative(await childShapes(), 'intersection', ctx, node.p)
    case 'minkowski': {
      requireStableProfile(ctx, node)
      return minkowskiShapes(await childShapes(), node, ctx)
    }
    case 'hull':
      return hullShapes(await childShapes(), node, ctx)
    case 'linear_extrude':
      return await linearExtrude(node, ctx, evalNodes)
    case 'rotate_extrude':
      return await rotateExtrude(node, ctx, evalNodes)
    case 'dxf_linear_extrude':
      requireStableProfile(ctx, node)
      compatibilityDeprecation(node, ctx, 'linear_extrude()')
      return await dxfLinearExtrude(node, ctx, evalNodes)
    case 'dxf_rotate_extrude':
      requireStableProfile(ctx, node)
      compatibilityDeprecation(node, ctx, 'rotate_extrude()')
      return await dxfRotateExtrude(node, ctx, evalNodes)
    case 'group': {
      const shapes = await childShapes()
      return isStableProfile(ctx) ? booleanShapes(shapes, 'union', ctx, node.p, 'group') : shapes
    }
    case 'render': {
      if (isStableProfile(ctx)) {
        evaluateStableBuiltinModuleArguments(node, ['convexity'], [], ctx)
        return await booleanShapesCooperative(await childShapes(), 'union', ctx, node.p, 'render')
      }
      return await childShapes()
    }
    case 'if': {
      const condition = arg(node, '_0', 0, false, ctx)
      const branch = isStableProfile(ctx) ? openScadTruthy(condition) : truthy(condition)
      return await evalNodes(branch ? node.children : node.alternative, ctx)
    }
    case 'let': {
      if (isStableProfile(ctx)) {
        const env = evaluateSequentialBindings(callExpressionArguments(node), ctx, 0)
        return await evalNodes(node.children, stableOverlayContext(ctx, env), false)
      }
      const env = new Map(ctx.env)
      for (const [name, expression] of Object.entries(node.args))
        if (!name.startsWith('_')) env.set(name, evalExpression(expression, ctx))
      return await evalNodes(node.children, { ...ctx, env }, false)
    }
    case 'for':
      return await evalFor(node, ctx, 'for')
    case 'intersection_for': {
      requireStableProfile(ctx, node)
      return booleanShapes(
        await evalFor(node, ctx, 'intersection_for'),
        'intersection',
        ctx,
        node.p,
        'intersection_for',
      )
    }
    case 'echo': {
      requireStableProfile(ctx, node)
      const values = Object.entries(node.args).map(([name, expression]) => {
        const value = formatOpenScadValue(evalExpression(expression, ctx))
        return node.argKinds[name] === 'named' ? `${name} = ${value}` : value
      })
      ctx.warnings.push(`ECHO:${values.length ? ` ${values.join(', ')}` : ''}`)
      return await childShapes()
    }
    case 'children':
      return await evalChildren(node, ctx)
    case 'child':
      return await evalDeprecatedChild(node, ctx)
  }

  if (isStableProfile(ctx)) {
    const declaration = ctx.stableScope?.moduleDeclaration(node.name)
    if (declaration !== undefined) return await evalUserModule(node, declaration.node, ctx, declaration.scope)
  } else {
    const module = ctx.modules.get(node.name)
    if (module) return await evalUserModule(node, module, ctx)
  }
  evaluationError(ctx, node.p, `Unsupported geometry operation ${node.name}()`)
}

async function evalFor(node: CallNode, ctx: EvalContext, diagnosticName: 'for' | 'intersection_for'): Promise<Shape[]> {
  const control = ctx.control
  if (isStableProfile(ctx)) {
    const bindings = callExpressionArguments(node)
    const output: Shape[] = []
    const occurrences = new Map<string, number>()
    let iterationsSinceYield = 0
    const visit = async (
      bindingIndex: number,
      iterationContext: EvalContext,
      path: readonly string[],
    ): Promise<void> => {
      if (bindingIndex >= bindings.length) {
        const valueKey = path.join(',')
        const occurrence = occurrences.get(valueKey) ?? 0
        occurrences.set(valueKey, occurrence + 1)
        if (control && iterationsSinceYield >= YIELD_EVERY_STATEMENTS) {
          iterationsSinceYield = 0
          await control.yieldIfDue()
        }
        iterationsSinceYield++
        control?.poll()
        output.push(
          ...(await evalNodes(
            node.children,
            {
              ...iterationContext,
              instancePath: `${ctx.instancePath}>loop:${valueKey}#${occurrence}`,
            },
            false,
          )),
        )
        if (output.length > MAX_SHAPES) {
          evaluationError(ctx, node.p, `Model exceeds the ${MAX_SHAPES.toLocaleString()} object limit`)
        }
        return
      }
      const binding = bindings[bindingIndex]!
      const values = stableIterable(evalExpression(binding.value, iterationContext), iterationContext, binding.p)
      if (binding.name === undefined) {
        warn(ctx, `Ignoring ${diagnosticName}() iterator without variable name`)
        return
      }
      for (const value of values) {
        if (++ctx.budget.ops > MAX_EVAL_OPS) {
          evaluationError(ctx, node.p, `Model exceeds the ${MAX_EVAL_OPS.toLocaleString()} evaluation step limit`)
        }
        const env = new Map(iterationContext.env)
        env.set(binding.name, value)
        const segment = `${encodeURIComponent(binding.name)}=${encodeURIComponent(identityValue(value))}`
        await visit(bindingIndex + 1, stableOverlayContext(iterationContext, env), [...path, segment])
      }
    }
    await visit(0, ctx, [])
    return output
  }
  const entries = Object.entries(node.args).filter(([name]) => !name.startsWith('_'))
  if (entries.length !== 1) evaluationError(ctx, node.p, `${diagnosticName}() currently requires one named iterator`)
  const [name, expression] = entries[0]!
  const values = evalExpression(expression, ctx)
  if (!Array.isArray(values)) evaluationError(ctx, node.p, `${diagnosticName}() iterator must be a vector or range`)
  const output: Shape[] = []
  const occurrences = new Map<string, number>()
  let iterationsSinceYield = 0
  for (const value of values) {
    if (control && iterationsSinceYield >= YIELD_EVERY_STATEMENTS) {
      iterationsSinceYield = 0
      await control.yieldIfDue()
    }
    iterationsSinceYield++
    control?.poll()
    if (++ctx.budget.ops > MAX_EVAL_OPS)
      evaluationError(ctx, node.p, `Model exceeds the ${MAX_EVAL_OPS.toLocaleString()} evaluation step limit`)
    const env = new Map(ctx.env)
    env.set(name, value)
    const valueKey = encodeURIComponent(identityValue(value))
    const occurrence = occurrences.get(valueKey) ?? 0
    occurrences.set(valueKey, occurrence + 1)
    output.push(
      ...(await evalNodes(
        node.children,
        {
          ...ctx,
          env,
          instancePath: `${ctx.instancePath}>loop:${encodeURIComponent(name)}=${valueKey}#${occurrence}`,
        },
        false,
      )),
    )
    if (output.length > MAX_SHAPES)
      evaluationError(ctx, node.p, `Model exceeds the ${MAX_SHAPES.toLocaleString()} object limit`)
  }
  return output
}

async function evalUserModule(
  call: CallNode,
  module: ModuleNode,
  ctx: EvalContext,
  definitionScope?: OpenScadStableScope,
): Promise<Shape[]> {
  let env = new Map(ctx.env)
  if (isStableProfile(ctx)) {
    if (definitionScope === undefined) {
      evaluationError(ctx, call.p, `Stable module ${module.name}() is missing its lexical scope`)
    }
    const moduleStack = [...ctx.moduleStack, module.name]
    const topModuleInstancePath = ctx.topModuleInstancePath ?? ctx.instancePath
    const definitionEnv = new Map(definitionScope.env)
    overlayDynamicVariables(definitionEnv, ctx.env)
    definitionEnv.set('$children', call.children.length)
    definitionEnv.set('$parent_modules', moduleStack.length)
    const definitionContext: EvalContext = {
      ...ctx,
      env: definitionEnv,
      stableScope: definitionScope,
      scopeVisibleBefore: Number.POSITIVE_INFINITY,
      moduleStack,
      topModuleInstancePath,
    }
    const args = callExpressionArguments(call)
    const resolved = resolveStableExpressionArguments(
      args,
      module.params.map(parameter => parameter.name),
      ctx,
    )
    const callerValues = new Map<ExpressionArgument, Value>()
    for (const argument of args) callerValues.set(argument, evalExpression(argument.value, ctx))
    const parameterValues = new Map<string, Value>()
    for (const parameter of module.params) {
      const supplied = resolved.get(parameter.name)
      const value =
        supplied !== undefined
          ? callerValues.get(supplied)
          : parameter.defaultValue !== undefined
            ? evalExpression(parameter.defaultValue, { ...definitionContext, env: new Map(definitionEnv) })
            : undefined
      parameterValues.set(parameter.name, value)
    }
    env = new Map(definitionEnv)
    for (const [name, value] of parameterValues) env.set(name, value)
    return await booleanShapesCooperative(
      await evalNodes(
        module.children,
        {
          ...definitionContext,
          env,
          callChildren: {
            statements: call.children,
            env: new Map(ctx.env),
            scope: ctx.stableScope ?? definitionScope,
            continuation: ctx.callChildren,
          },
        },
        false,
      ),
      'union',
      ctx,
      call.p,
      module.name,
    )
  } else {
    const positional = Object.entries(call.args)
      .filter(([name]) => name.startsWith('_'))
      .sort(([a], [b]) => Number(a.slice(1)) - Number(b.slice(1)))
    for (let i = 0; i < module.params.length; i++) {
      const param = module.params[i]!
      const expression = call.args[param.name] ?? positional[i]?.[1] ?? param.defaultValue
      env.set(param.name, expression ? evalExpression(expression, { ...ctx, env }) : undefined)
    }
  }
  return await evalNodes(
    module.children,
    {
      ...ctx,
      env,
      callChildren: call.children,
      moduleStack: [...ctx.moduleStack, module.name],
      topModuleInstancePath: ctx.topModuleInstancePath ?? ctx.instancePath,
    },
    false,
  )
}

/**
 * Warm the official geometry kernel, cached per JS realm. Exported so a
 * hosting worker can eagerly compile it at startup instead of paying the
 * download+compile cost on the first request. A rejected load is NOT cached:
 * one transient network failure must not brick every future parse, so the
 * cached promise is cleared on rejection and the next call retries.
 */

export function warmGeometryKernel(): Promise<void> {
  return defaultGeometryKernel.warm().then(() => undefined)
}

type LanguageProfile = NonNullable<ParseOptions['languageProfile']>

function prepareProgram(
  source: string,
  languageProfile: LanguageProfile,
  compileAst: () => readonly Statement[],
  now: () => number,
  startedAt: number,
  isProject: boolean,
) {
  if (!isProject) {
    const prepared = prepareOpenScadFrontEnd(source, { languageProfile, compile: () => compileAst(), now })
    return { ast: prepared.program, bound: prepared.bound, parseMs: prepared.compileMs, bindMs: prepared.bindMs }
  }
  const ast = compileAst()
  const compiledAt = now()
  const bound = bindOpenScad(ast, { languageProfile, source })
  const boundAt = now()
  return { ast, bound, parseMs: Math.max(0, compiledAt - startedAt), bindMs: Math.max(0, boundAt - compiledAt) }
}

function initialEnvironment(
  languageProfile: LanguageProfile,
  quality: NonNullable<ParseOptions['quality']>,
  animationTime: ParseOptions['animationTime'],
): Map<string, Value> {
  return languageProfile === 'openscad/stable-2021.01'
    ? new Map<string, Value>(
        Array.from(createOpenScadStableRuntimeVariables({ quality, animationTime }), ([name, value]) => [
          name,
          Array.isArray(value) ? [...value] : (value as Value),
        ]),
      )
    : new Map<string, Value>([
        ['$fn', 0],
        ['$fa', 12],
        ['$fs', 2],
      ])
}

async function parseInternal(
  source: string,
  options: ParseOptions,
  compileAst: () => readonly Statement[] = () =>
    compileOpenSCAD(source, {
      languageProfile: options.languageProfile,
    }),
  project?: OpenScadProject,
  projectRuntime?: typeof import('./openScadProjectRuntime'),
  collectTraces?: ExportScenePartTrace[],
): Promise<ParseResult> {
  const now = options.now ?? (() => performance.now())
  const startedAt = now()
  if (project === undefined && source.length > MAX_SOURCE_LENGTH) {
    throw new OpenSCADParseError(source, 0, `Source exceeds ${MAX_SOURCE_LENGTH.toLocaleString()} characters`)
  }
  resetPalette()
  const languageProfile = options.languageProfile ?? 'openscad-viewer-subset@1'
  const { ast, bound, parseMs, bindMs } = prepareProgram(
    source,
    languageProfile,
    compileAst,
    now,
    startedAt,
    project !== undefined,
  )
  const forcedImportAssets = project === undefined ? [] : stableCompatibilityForcedAssets(project, ast)
  const [importAssets, surfaceAssets, textAssets] =
    project === undefined || projectRuntime === undefined
      ? [undefined, undefined, undefined]
      : await Promise.all([
          prepareOpenScadImportAssets(project, { forcedAssets: forcedImportAssets }),
          projectRuntime.prepareOpenScadSurfaceAssets(project),
          projectRuntime.prepareOpenScadTextAssets(project),
        ])
  const parsedAt = now()
  const traceOps = options.traceHierarchyOnly === true ? createHierarchyTraceKernelOps() : null
  const kernelSession = traceOps ? null : await defaultGeometryKernel.openEvalSession()
  // Recording costs only a small JSON graph, but it is opt-in because the result
  // crosses a protocol that validates an exact set of keys.
  const exactRecorder =
    !traceOps && options.recordExactSolids === true ? createBrepRecordingKernelOps(kernelSession!.kernel) : null
  const warnings: string[] = []
  const modules = new Map(bound.modules)
  const functions = new Map(bound.functions)
  const quality = options.quality ?? 'full'
  const env = initialEnvironment(languageProfile, quality, options.animationTime)
  const sourceReferences = new Map<number, MeshSourceReference>()
  const reduced = { value: false }
  let ctx: EvalContext = {
    kernel: exactRecorder?.ops ?? traceOps ?? kernelSession!.kernel,
    source,
    project,
    importAssets,
    surfaceAssets,
    textAssets,
    projectRuntime,
    languageProfile,
    env,
    functions,
    modules,
    warnings,
    quality,
    exportQuality: options.exportQuality,
    traceHierarchyOnly: options.traceHierarchyOnly,
    sourceReferences,
    depth: 0,
    functionStack: [],
    moduleStack: [],
    budget: { ops: 0 },
    reduced,
    instancePath: 'root',
    valueBudget: { used: 0 },
    valueWeights: new WeakMap(),
    valueDepths: new WeakMap(),
  }
  if (isStableProfile(ctx)) ctx = enterStableStatementScope(ast, ctx)
  const initializedAt = now()
  const control = new CooperativeCheckpoint(options.shouldAbort, options.onYield, now, options.yieldControl)
  ctx = { ...ctx, control }

  try {
    let shapes = await evalTopLevel(ast, ctx, control)
    if (isStableProfile(ctx)) shapes = booleanShapes(shapes, 'union', ctx, 0, 'union')
    // A single giant statement may occupy a whole macrotask. Always yield
    // before post-processing so a queued cancel can skip mesh extraction.
    await control.yieldIfDue(true)
    const evaluatedAt = now()
    // Mesh extraction (normals/BVH/edges) is often the dominant cost — a
    // superseded request must not pay it in full before the newest starts.
    if (options.shouldAbort?.()) throw new AbortedError()
    const sections = shapes.filter(shape => shape.dimension === 2)
    if (sections.length)
      warn(
        ctx,
        `${sections.length} top-level 2D object(s) are not displayed; wrap them in linear_extrude() or rotate_extrude()`,
      )
    const solids = shapes.filter(
      (shape): shape is Shape3D => shape.dimension === 3 && !ctx.kernel.isEmpty(shape.geometry),
    )
    if (collectTraces) {
      for (const solid of solids) collectTraces.push(shapeToPartTrace(solid))
    }
    if (options.traceHierarchyOnly === true) {
      return {
        meshes: [],
        warnings,
        volume: 0,
        surfaceArea: 0,
        quality,
        reduced: reduced.value,
        timings: {
          parseMs,
          bindMs,
          initializeMs: Math.max(0, initializedAt - parsedAt),
          evaluateMs: Math.max(0, evaluatedAt - initializedAt),
          analyzeMs: 0,
        },
      }
    }
    const { meshes, volume, surfaceArea, exactRoots } = await extractSceneMeshes(
      solids,
      ctx,
      options,
      control,
      exactRecorder,
    )
    const analyzedAt = now()
    return {
      meshes,
      warnings,
      volume,
      surfaceArea,
      quality,
      reduced: reduced.value,
      ...(exactRecorder ? { exactSolids: { nodes: exactRecorder.recording.nodes, roots: exactRoots } } : {}),
      timings: {
        parseMs,
        bindMs,
        initializeMs: Math.max(0, initializedAt - parsedAt),
        evaluateMs: Math.max(0, evaluatedAt - initializedAt),
        analyzeMs: Math.max(0, analyzedAt - evaluatedAt),
      },
    }
  } finally {
    kernelSession?.dispose()
  }
}

let parseQueue: Promise<void> = Promise.resolve()

async function parseSceneWithTraces(
  source: string,
  options: ParseOptions,
  collectTraces?: ExportScenePartTrace[],
): Promise<ParseResult> {
  if (isRushFrontend(source)) {
    const { compileRushFrontend } = await import('./rushFrontend')
    const compiled = compileRushFrontend(source)
    if (compiled.execution_target === 'own-nurbs') {
      const { buildTextNurbsScene } = await import('./rushFrontendScene')
      if (options.shouldAbort?.()) throw new AbortedError()
      try {
        const result = await buildTextNurbsScene(compiled.document, options.quality, {
          shouldAbort: options.shouldAbort,
          onYield: options.onYield,
          onSweepPreview: options.onSweepPreview,
          exportQuality: options.exportQuality,
        })
        if (options.shouldAbort?.()) throw new AbortedError()
        return result
      } catch (error) {
        if (error instanceof DOMException && error.name === 'AbortError') throw new AbortedError()
        throw error
      }
    }
    const result = await parseInternal(compiled.source, options, undefined, undefined, undefined, collectTraces)
    requireRushGraphChecks(
      await evaluateRushGraphGeometry(
        compiled.geometry_assertions,
        result.meshes,
        async checkSource => (await parseInternal(checkSource, options)).meshes,
      ),
    )
    for (const mesh of result.meshes) for (const run of mesh.provenance) run.source = null
    return result
  }
  return parseInternal(source, options, undefined, undefined, undefined, collectTraces)
}

/** Parse and evaluate the supported OpenSCAD subset in a serialized WASM scope. */
export function parseOpenSCAD(source: string, options: ParseOptions = {}): Promise<ParseResult> {
  const run = () => parseSceneWithTraces(source, options)
  const result = parseQueue.then(run, run)
  parseQueue = result.then(
    () => undefined,
    () => undefined,
  )
  return result
}

/** Evaluate full export meshes alongside module/group call-stack traces. */
export async function evaluateOpenScadExportScene(
  source: string,
  exportQuality: 'high' | 'ultra',
): Promise<{ meshes: MeshData[]; partTraces: ExportScenePartTrace[] }> {
  const partTraces: ExportScenePartTrace[] = []
  const run = () => parseSceneWithTraces(source, { quality: 'full', exportQuality }, partTraces)
  const pending = parseQueue.then(run, run)
  parseQueue = pending.then(
    () => undefined,
    () => undefined,
  )
  const result = await pending
  return { meshes: result.meshes, partTraces }
}

/** Fast pure-JS module hierarchy pass (no WASM kernel or parseQueue wait). */
export async function traceOpenScadSceneParts(source: string): Promise<ExportScenePartTrace[]> {
  try {
    let evalSource = source
    if (isRushFrontend(source)) {
      const { compileRushFrontend } = await import('./rushFrontend')
      const compiled = compileRushFrontend(source)
      if (compiled.execution_target === 'own-nurbs') return []
      evalSource = compiled.source
    }
    const traces: ExportScenePartTrace[] = []
    await parseInternal(
      evalSource,
      { quality: 'full', traceHierarchyOnly: true },
      undefined,
      undefined,
      undefined,
      traces,
    )
    return traces
  } catch {
    return []
  }
}

/** Compile and evaluate one bounded project snapshot with the independent full profile. */
export function parseOpenScadProject(
  project: OpenScadProject,
  options: ParseOpenScadProjectOptions = {},
): Promise<ParseResult> {
  const run = async () => {
    // Project-only stages live in their own chunk; single-source builds never load it.
    const projectRuntime = await import('./openScadProjectRuntime')
    return parseInternal(
      project.readEntrypoint().source,
      { ...options, languageProfile: 'openscad/stable-2021.01' },
      () => projectRuntime.compileOpenScadProject(project, { libraryPaths: options.libraryPaths ?? [] }),
      project,
      projectRuntime,
    )
  }
  const result = parseQueue.then(run, run)
  parseQueue = result.then(
    () => undefined,
    () => undefined,
  )
  return result
}
