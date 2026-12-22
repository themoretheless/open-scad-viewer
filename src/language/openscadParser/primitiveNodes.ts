import { brepGearFaceCount, gearDisplaySegments } from '../../kernel/geometry/brep'
import { type CallNode } from '../openscadCompiler'
import { evaluationError, isStableProfile } from '../openScadStableExpressionEval'
import { nextColor } from '../openscadColors'
import { type EvalContext, type Shape, type Vec2, type Vec3 } from '../../parser/types'
import { finiteNumber, vectorValue } from '../../parser/astDiscovery'
import { arg, currentEntityId, kernelCall, trackedSolid, warn } from '../../parser/expressionEvaluator'
import {
  makeCylinder,
  makeImport,
  makePolygon,
  makePolyhedron,
  makeStableCircle,
  makeStableCube,
  makeStableCylinder,
  makeStablePolygon,
  makeStablePolyhedron,
  makeStableSphere,
  makeStableSquare,
  makeSurface,
  makeText,
  requireStableProfile,
  segments,
} from '../../parser/geometryEvaluator'

export function compatibilityDeprecation(node: CallNode, ctx: EvalContext, replacement: string): void {
  const message =
    node.name === 'child'
      ? 'child() will be removed in future releases. Use children() instead.'
      : `The ${node.name}() module will be removed in future releases. Use ${replacement} instead.`
  warn(ctx, message)
}

/** Shapes of a call that creates geometry on its own; `undefined` when the call is not a primitive. */
export function evalPrimitiveNode(node: CallNode, ctx: EvalContext): Shape[] | undefined {
  switch (node.name) {
    case 'cube': {
      if (isStableProfile(ctx)) return makeStableCube(node, ctx)
      const raw = arg(node, 'size', 0, 1, ctx)
      const size = Array.isArray(raw)
        ? vectorValue(raw, ctx, node.p, 'cube size')
        : [finiteNumber(raw, ctx, node.p, 'cube size')]
      const dimensions: Vec3 = [size[0] ?? 1, size[1] ?? size[0] ?? 1, size[2] ?? size[0] ?? 1]
      if (dimensions.some(value => value <= 0)) evaluationError(ctx, node.p, 'Cube dimensions must be positive')
      const geometry = kernelCall(ctx, node.p, () =>
        ctx.kernel.box(dimensions, arg(node, 'center', 1, false, ctx) === true),
      )
      return [trackedSolid(geometry, nextColor(), node, ctx)]
    }
    case 'sphere': {
      if (isStableProfile(ctx)) return makeStableSphere(node, ctx)
      let radius = arg(node, 'r', 0, undefined, ctx)
      const diameter = arg(node, 'd', -1, undefined, ctx)
      if (radius === undefined)
        radius = diameter === undefined ? 1 : finiteNumber(diameter, ctx, node.p, 'sphere diameter') / 2
      const r = finiteNumber(radius, ctx, node.p, 'sphere radius')
      if (r <= 0) evaluationError(ctx, node.p, 'Sphere radius must be positive')
      return [
        trackedSolid(
          kernelCall(ctx, node.p, () => ctx.kernel.sphere(r, segments(node, ctx, 32, 4, r))),
          nextColor(),
          node,
          ctx,
        ),
      ]
    }
    case 'brep_gear': {
      // Involute gear as an exact NURBS body (spur, helical, herringbone; external
      // with a bore or internal with a rim). Mesh gets the tessellation, Solid the body.
      const num = (name: string, position: number, fallback: number) =>
        finiteNumber(arg(node, name, position, fallback, ctx), ctx, node.p, `brep_gear ${name}`)
      const spec = {
        module: num('module', 0, 1),
        teeth: Math.round(num('teeth', 1, 20)),
        height: num('height', 2, 5),
        pressureAngle: num('pressure_angle', -1, 20),
        helixAngle: num('helix', -1, 0),
        herringbone: arg(node, 'herringbone', -1, false, ctx) === true,
        bore: num('bore', -1, 0),
        internal: arg(node, 'internal', -1, false, ctx) === true,
        rimWidth: num('rim_width', -1, 2),
        clearance: num('clearance', -1, 0.25),
        backlash: num('backlash', -1, 0),
      }
      if (spec.module <= 0 || spec.teeth < 3 || spec.height <= 0)
        evaluationError(ctx, node.p, 'brep_gear needs a positive module and height and at least 3 teeth')
      // Six wall faces per tooth (twice for a herringbone), each tessellated into
      // about 2*detail^2 triangles: keep every gear under the bridge's tessellation
      // budget instead of letting a large ring gear fail at the user's $fn.
      const faces = brepGearFaceCount(spec)
      const isUltra = ctx.exportQuality === 'ultra'
      const isHigh = ctx.exportQuality === 'high'
      const maxDetail = isUltra ? 20 : isHigh ? 15 : 12
      const divisor = isUltra ? 3 : isHigh ? 4 : 5
      const requestedDetail = Math.max(
        1,
        Math.min(maxDetail, Math.round(segments(node, ctx, 64, 16, (spec.module * spec.teeth) / 2) / divisor)),
      )
      const detail = gearDisplaySegments(faces, requestedDetail, isHigh || isUltra)
      return [
        trackedSolid(
          kernelCall(ctx, node.p, () => ctx.kernel.gear(spec, detail)),
          nextColor(),
          node,
          ctx,
        ),
      ]
    }
    case 'cylinder':
      return isStableProfile(ctx) ? makeStableCylinder(node, ctx) : makeCylinder(node, ctx)
    case 'polyhedron':
      return isStableProfile(ctx) ? makeStablePolyhedron(node, ctx) : makePolyhedron(node, ctx)
    case 'import': {
      requireStableProfile(ctx, node)
      return makeImport(node, ctx)
    }
    case 'import_stl':
      requireStableProfile(ctx, node)
      compatibilityDeprecation(node, ctx, 'import()')
      return makeImport(node, ctx, 'stl')
    case 'import_off':
      requireStableProfile(ctx, node)
      compatibilityDeprecation(node, ctx, 'import()')
      return makeImport(node, ctx, 'off')
    case 'import_dxf':
      requireStableProfile(ctx, node)
      compatibilityDeprecation(node, ctx, 'import()')
      return makeImport(node, ctx, 'dxf')
    case 'surface': {
      requireStableProfile(ctx, node)
      return makeSurface(node, ctx)
    }
    case 'text': {
      requireStableProfile(ctx, node)
      return makeText(node, ctx)
    }
    case 'square': {
      if (isStableProfile(ctx)) return makeStableSquare(node, ctx)
      const raw = arg(node, 'size', 0, 1, ctx)
      const size = Array.isArray(raw)
        ? vectorValue(raw, ctx, node.p, 'square size')
        : [finiteNumber(raw, ctx, node.p, 'square size')]
      const dimensions: Vec2 = [size[0] ?? 1, size[1] ?? size[0] ?? 1]
      if (dimensions.some(value => value <= 0)) evaluationError(ctx, node.p, 'Square dimensions must be positive')
      return [
        {
          dimension: 2,
          geometry: ctx.kernel.rectangle(dimensions, arg(node, 'center', 1, false, ctx) === true),
          color: nextColor(),
          entityId: currentEntityId(ctx),
        },
      ]
    }
    case 'circle': {
      if (isStableProfile(ctx)) return makeStableCircle(node, ctx)
      let radius = arg(node, 'r', 0, undefined, ctx)
      const diameter = arg(node, 'd', -1, undefined, ctx)
      if (radius === undefined)
        radius = diameter === undefined ? 1 : finiteNumber(diameter, ctx, node.p, 'circle diameter') / 2
      const r = finiteNumber(radius, ctx, node.p, 'circle radius')
      if (r <= 0) evaluationError(ctx, node.p, 'Circle radius must be positive')
      return [
        {
          dimension: 2,
          geometry: ctx.kernel.circle(r, segments(node, ctx, 48, 3, r)),
          color: nextColor(),
          entityId: currentEntityId(ctx),
        },
      ]
    }
    case 'polygon':
      return isStableProfile(ctx) ? makeStablePolygon(node, ctx) : makePolygon(node, ctx)
    default:
      return undefined
  }
}
