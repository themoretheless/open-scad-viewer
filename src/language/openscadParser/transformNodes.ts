import { clamp01 } from '../../kernel/geometry/math3d'
import { type CallNode } from '../openscadCompiler'
import { resolveOpenScadColor, resolveOpenScadOffset } from '../semantic/openScadStableModuleSemantics'
import { evaluationError, isStableProfile } from '../openScadStableExpressionEval'
import { type RGBA } from '../openscadColors'
import { type EvalContext, type Shape, type Shape3D } from '../../parser/types'
import { finiteNumber, vectorValue } from '../../parser/astDiscovery'
import {
  arg,
  currentEntityId,
  evalExpression,
  evaluateStableBuiltinModuleArguments,
  warn,
} from '../../parser/expressionEvaluator'
import {
  parseLegacyColor,
  requireStableProfile,
  resizeChildren,
  rotateShapes,
  segments,
  stableModuleSemanticsContext,
  transformByMatrix,
  transformStableChildren,
} from '../../parser/geometryEvaluator'
import type { EvalNodesFn } from '../../parser/geometryEvaluator'

async function offsetShapes(node: CallNode, ctx: EvalContext, childShapes: () => Promise<Shape[]>): Promise<Shape[]> {
  if (isStableProfile(ctx)) {
    const rExpression = node.args.r ?? node.args._0
    const deltaExpression = node.args.delta
    const chamferExpression = node.args.chamfer
    const resolved = resolveOpenScadOffset(
      {
        ...(rExpression === undefined ? {} : { r: evalExpression(rExpression, ctx) }),
        ...(deltaExpression === undefined ? {} : { delta: evalExpression(deltaExpression, ctx) }),
        ...(chamferExpression === undefined ? {} : { chamfer: evalExpression(chamferExpression, ctx) }),
      },
      stableModuleSemanticsContext(ctx),
    )
    const circularSegments =
      resolved.joinType === 'Round' ? segments(node, ctx, 48, 3, Math.abs(resolved.distance)) : undefined
    return (await childShapes()).map(shape => {
      if (shape.dimension !== 2) evaluationError(ctx, node.p, 'offset() requires 2D children')
      return {
        ...shape,
        geometry: ctx.kernel.offset(
          shape.geometry,
          resolved.distance,
          resolved.joinType,
          resolved.joinType === 'Miter' ? 1_000_000_000 : 2,
          circularSegments,
        ),
        entityId: currentEntityId(ctx),
      }
    })
  }
  const distance = finiteNumber(arg(node, 'r', 0, arg(node, 'delta', 0, 1, ctx), ctx), ctx, node.p, 'offset distance')
  const hasRoundOption = node.args.r !== undefined || node.args._0 !== undefined || node.args.delta === undefined
  const hasRoundSegments =
    hasRoundOption &&
    (node.args.$fn !== undefined ||
      node.args.$fa !== undefined ||
      node.args.$fs !== undefined ||
      ctx.env.get('$fn') !== undefined)
  const circularSegments = hasRoundSegments ? segments(node, ctx, 48, 3, Math.abs(distance)) : undefined
  return (await childShapes()).map(shape => {
    if (shape.dimension !== 2) evaluationError(ctx, node.p, 'offset() requires 2D children')
    return {
      ...shape,
      geometry:
        circularSegments === undefined
          ? ctx.kernel.offset(shape.geometry, distance)
          : ctx.kernel.offset(shape.geometry, distance, 'Round', 2, circularSegments),
      entityId: currentEntityId(ctx),
    }
  })
}

/** Transformed, coloured, projected or offset children; `undefined` when the call is not such a node. */
export async function evalTransformNode(
  node: CallNode,
  ctx: EvalContext,
  evalNodes: EvalNodesFn,
): Promise<Shape[] | undefined> {
  const childShapes = async () => await evalNodes(node.children, ctx)
  switch (node.name) {
    case 'translate': {
      if (isStableProfile(ctx)) return await transformStableChildren(node, ctx, evalNodes)
      const vector = vectorValue(arg(node, 'v', 0, [0, 0, 0], ctx), ctx, node.p, 'translate vector')
      return (await childShapes()).map(shape => ({
        ...shape,
        geometry: ctx.kernel.translate(
          shape.geometry,
          shape.dimension === 3 ? [vector[0] ?? 0, vector[1] ?? 0, vector[2] ?? 0] : [vector[0] ?? 0, vector[1] ?? 0],
        ),
      }))
    }
    case 'rotate':
      return isStableProfile(ctx)
        ? await transformStableChildren(node, ctx, evalNodes)
        : rotateShapes(await childShapes(), node, ctx)
    case 'scale': {
      if (isStableProfile(ctx)) return await transformStableChildren(node, ctx, evalNodes)
      const raw = arg(node, 'v', 0, [1, 1, 1], ctx)
      const values = Array.isArray(raw)
        ? vectorValue(raw, ctx, node.p, 'scale vector')
        : [finiteNumber(raw, ctx, node.p, 'scale')]
      const sx = values[0] ?? 1,
        sy = values[1] ?? sx,
        sz = values[2] ?? sx
      if ([sx, sy, sz].some(value => value === 0)) evaluationError(ctx, node.p, 'Scale values cannot be zero')
      return (await childShapes()).map(shape => ({
        ...shape,
        geometry: ctx.kernel.scale(shape.geometry, shape.dimension === 3 ? [sx, sy, sz] : [sx, sy]),
      }))
    }
    case 'resize': {
      requireStableProfile(ctx, node)
      return await resizeChildren(node, ctx, evalNodes)
    }
    case 'mirror': {
      if (isStableProfile(ctx)) return await transformStableChildren(node, ctx, evalNodes)
      const vector = vectorValue(arg(node, 'v', 0, [1, 0, 0], ctx), ctx, node.p, 'mirror normal')
      return (await childShapes()).map(shape => ({
        ...shape,
        geometry: ctx.kernel.mirror(
          shape.geometry,
          shape.dimension === 3 ? [vector[0] ?? 0, vector[1] ?? 0, vector[2] ?? 0] : [vector[0] ?? 0, vector[1] ?? 0],
        ),
      }))
    }
    case 'multmatrix':
      return isStableProfile(ctx)
        ? await transformStableChildren(node, ctx, evalNodes)
        : transformByMatrix(await childShapes(), arg(node, 'm', 0, undefined, ctx), node, ctx)
    case 'color': {
      const colorValue = arg(node, 'c', 0, isStableProfile(ctx) ? undefined : [0.5, 0.5, 0.5], ctx)
      const alpha = arg(node, 'alpha', 1, undefined, ctx)
      const color = isStableProfile(ctx)
        ? ([...resolveOpenScadColor(colorValue, alpha, stableModuleSemanticsContext(ctx)).rgba] as RGBA)
        : parseLegacyColor(colorValue, ctx, node.p)
      if (!isStableProfile(ctx) && alpha !== undefined) {
        color[3] = clamp01(finiteNumber(alpha, ctx, node.p, 'color alpha'))
      }
      return (await childShapes()).map(shape => ({ ...shape, color: [...color] as RGBA }))
    }
    case 'projection': {
      if (isStableProfile(ctx)) {
        const values = evaluateStableBuiltinModuleArguments(node, ['cut', 'convexity'], [], ctx)
        const cut = values.get('cut') === true
        const children = await childShapes()
        const solids = children.filter((shape): shape is Shape3D => shape.dimension === 3)
        if (solids.length !== children.length) {
          warn(ctx, 'projection() ignored non-3D child geometry')
        }
        if (solids.length === 0) return []
        const color = solids[0]!.color
        const geometry = cut
          ? ctx.kernel.projection(
              ctx.kernel.boolean3(
                'union',
                solids.map(shape => shape.geometry),
              ),
              true,
            )
          : ctx.kernel.boolean2(
              'union',
              solids.map(shape => ctx.kernel.projection(shape.geometry, false)),
            )
        return [{ dimension: 2, geometry, color, entityId: currentEntityId(ctx) }]
      }
      const cut = arg(node, 'cut', 0, false, ctx) === true
      return (await childShapes()).map(shape => {
        if (shape.dimension !== 3) evaluationError(ctx, node.p, 'projection() requires 3D children')
        return {
          dimension: 2,
          geometry: ctx.kernel.projection(shape.geometry, cut),
          color: shape.color,
          entityId: currentEntityId(ctx),
        }
      })
    }
    case 'offset':
      return await offsetShapes(node, ctx, childShapes)
    default:
      return undefined
  }
}
