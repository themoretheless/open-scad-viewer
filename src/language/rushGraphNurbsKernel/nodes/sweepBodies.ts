import { buildDirectMiterNode } from '../buildDirectMiterNode'
import { readSweepCorrections } from '../readSweepCorrections'
import { reconstructCertifiedProgressiveStations } from '../../../kernel/geometry/brep'
import type { StationArguments } from '../../rushGraphNurbsKernel'
import type { BodyArguments, MiterArguments, Value } from '../../rushGraphNurbsKernel'
import {
  createCappedBrepLoftSurfaces,
  createCappedBrepLoftWithCaps,
  createNaturalBrepSectionLoft,
  createRationalBrepSectionLoft,
  createProgressiveBrepProfileBody,
  createProgressiveMiterBrepProfileBody,
  reconstructCertifiedMiterStations,
} from '../../../kernel/geometry/brep'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Mitered sweep bodies. */
export function buildMiterSweep(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { resolveMiter, needCurve, miterSources, exactMiterPlacements, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'brep_progressive_miter_sweep': {
      if (
        n.cap_correction_tolerance === undefined &&
        (n.cap_correction_quantum !== undefined ||
          n.cap_correction_max_work !== undefined ||
          n.cap_correction_authored_frame === true)
      )
        throw new Error('Miter cap correction requires a displacement tolerance')
      if (
        n.circle_correction_tolerance === undefined &&
        (n.circle_correction_quantum !== undefined || n.circle_correction_max_work !== undefined)
      )
        throw new Error('Miter circle correction requires a displacement tolerance')
      const args: MiterArguments = [
        n.loops.map(wire => wire.map(needCurve)),
        n.points,
        n.scale,
        n.twist,
        {
          ...(n.circle_correction_tolerance === undefined
            ? {}
            : {
                circleCorrection: {
                  tolerance: n.circle_correction_tolerance,
                  quantum: n.circle_correction_quantum ?? 2 ** -40,
                  maxWork: n.circle_correction_max_work ?? 1000000,
                },
              }),
          retainedWallMaxInjectivityCells: n.retained_wall_max_injectivity_cells,
          ...(n.cap_correction_tolerance === undefined
            ? {}
            : {
                capCorrection: {
                  tolerance: n.cap_correction_tolerance,
                  quantum: n.cap_correction_quantum ?? 2 ** -40,
                  maxWork: n.cap_correction_max_work ?? 1000000,
                  authoredFrame: n.cap_correction_authored_frame,
                },
              }),
          ...(n.orientation_guide ? { orientationGuide: needCurve(n.orientation_guide) } : {}),
          frameAxis: n.frame_axis,
          frameNormal: n.frame_normal,
          axisScale: n.axis_scale,
          centerLaw: n.center_law,
          normal: n.normal,
          closed: n.closed,
          miterLimit: n.miter_limit,
          initialSteps: n.initial_steps,
          maxSteps: n.max_steps,
          maxDeviation: n.max_deviation,
        },
      ]
      const body = resolveMiter ? resolveMiter(key, args) : createProgressiveMiterBrepProfileBody(...args)
      miterSources.set(key, body)
      constructionReports[key] = {
        ...body.approximation.report,
        sweepMiterReplay: body.sweepMiterReplay,
        continuousBound: body.boundaryCertificate.continuousBound,
        profileSmoothness: body.profileSmoothness,
        boundaryCertificate: body.boundaryCertificate,
        wallRegularityCertified: body.retainedWallCharts.allChartsCertified,
        levels: body.approximation.levels,
        sectionCorrection: body.sectionCorrection,
        retainedWallErrorUpper: body.retainedWallErrorUpper,
        capProjection: body.capProjection,
        capParallelism: body.capParallelism,
        retainedCapDecomposition: body.retainedCapDecomposition,
        retainedDecomposition: body.retainedDecomposition,
        idealCapDomains: body.idealCapDomains,
        filledCapErrorUpper: body.filledCapErrorUpper,
        boundaryErrorUpper: body.boundaryErrorUpper,
        boundaryErrorWithinBudget: body.boundaryErrorWithinBudget,
        wallAudit: body.wallAudit,
        retainedCorrespondence: body.retainedCorrespondence,
        retainedCaps: body.retainedCaps,
        retainedWallCharts: body.retainedWallCharts,
        capDomains: body.capDomains,
        capContacts: body.capContacts,
        capPairs: body.capPairs,
        embedding: body.embedding,
        volume: body.volume,
        globalEmbeddingCertified: false,
      }
      if (
        n.circle_correction_tolerance !== undefined ||
        n.cap_correction_tolerance !== undefined ||
        body.sectionCorrection?.reason === 'automatic-bounded-cap-planarity' ||
        body.sectionCorrection?.reason === 'bounded-periodic-profile-interpolation' ||
        body.sectionCorrection?.reason === 'bounded-rational-periodic-profile-interpolation'
      )
        exactMiterPlacements.set(key, {
          body,
          quantum: n.circle_correction_quantum ?? n.cap_correction_quantum ?? 2 ** -40,
          maxWork: n.circle_correction_max_work ?? n.cap_correction_max_work ?? 1000000,
        })
      result = { kind: 'brep', data: body.model }
      break
    }
    case 'brep_miter_sweep': {
      const { body, placement } = buildDirectMiterNode(n, needCurve)
      if (placement) {
        miterSources.set(key, placement.body)
        exactMiterPlacements.set(key, placement)
      }
      constructionReports[key] = body.report
      result = { kind: 'brep', data: body.model }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Bodies rebuilt from sweep stations and section lofts. */
export function buildSectionLoftBody(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const {
    resolveStations,
    needCurve,
    needSurface,
    needBrep,
    progressiveBodySources,
    miterSources,
    exactMiterPlacements,
    constructionReports,
  } = ctx
  let result: Value
  switch (n.op) {
    case 'brep_smooth_sweep_stations': {
      needBrep(n.input)
      const source = progressiveBodySources.get(n.input)
      if (!source) throw new Error('Missing owned progressive station source')
      const args: StationArguments = [
        source,
        {
          quantum: n.quantum,
          wallTolerance: n.wall_tolerance,
          maxWork: n.max_work,
          smoothnessMaxWork: n.smoothness_max_work,
        },
      ]
      const body = resolveStations ? resolveStations(key, args) : reconstructCertifiedProgressiveStations(...args)
      constructionReports[key] = body
      result = { kind: 'brep', data: body.model }
      break
    }
    case 'brep_smooth_miter_stations': {
      needBrep(n.input)
      const source = miterSources.get(n.input)
      if (!source)
        throw new Error('Station reconstruction requires a progressive miter source with owned retained sections')
      const body = reconstructCertifiedMiterStations(source, {
        quantum: n.quantum,
        maxWork: n.max_work,
        wallTolerance: n.wall_tolerance,
        maxDeviation: n.max_deviation,
      })
      constructionReports[key] = body
      exactMiterPlacements.set(key, { body, quantum: n.quantum, maxWork: n.max_work })
      result = { kind: 'brep', data: body.model }
      break
    }
    case 'brep_rational_loft':
      result = {
        kind: 'brep',
        data: createRationalBrepSectionLoft(n.sections.map(section => section.map(loop => loop.map(needCurve)))),
      }
      break
    case 'brep_natural_loft':
      result = {
        kind: 'brep',
        data: createNaturalBrepSectionLoft(
          n.sections.map(s => s.map(r => r.map(needCurve))),
          n.parameters,
        ),
      }
      break
    case 'brep_capped_loft': {
      const start = n.start.map(r => r.map(needCurve)),
        end = n.end.map(r => r.map(needCurve)),
        sides = n.sides.map(r => r.map(needSurface))
      if (n.cap_surfaces && n.cap_trims) {
        result = {
          kind: 'brep',
          data: createCappedBrepLoftWithCaps(
            start,
            end,
            sides,
            [
              { surface: needSurface(n.cap_surfaces[0]), trims: n.cap_trims[0].map(r => r.map(needCurve)) },
              { surface: needSurface(n.cap_surfaces[1]), trims: n.cap_trims[1].map(r => r.map(needCurve)) },
            ],
            n.embedding_limits,
            n.tolerance_uv,
          ),
        }
        constructionReports[key] = {
          method: 'authored-cap-loft',
          boundaryEmbedding: 'accepted',
          globalEmbedding: 'accepted',
          exact: false,
        }
      } else result = { kind: 'brep', data: createCappedBrepLoftSurfaces(start, end, sides) }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Progressive sweep bodies. */
export function buildProgressiveSweepBody(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { resolveBody, needCurve, progressiveBodySources, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'brep_progressive_sweep': {
      const corrections = readSweepCorrections(n)
      if (n.orientation === 'authored' && (!n.frame_axis || !n.frame_normal))
        throw new Error('Authored progressive body requires frame_axis and frame_normal')
      if (
        (n.contact_parameter !== undefined && !n.orientation_guide) ||
        (n.contact_profile !== undefined && n.contact_parameter === undefined)
      )
        throw new Error('Contact anchor requires orientation_guide and contact_parameter')
      const frameOptions =
        n.orientation === 'authored'
          ? { orientation: 'authored' as const, frameAxis: n.frame_axis!, frameNormal: n.frame_normal! }
          : { orientation: n.orientation }
      const makeBody = (...args: BodyArguments) =>
        resolveBody ? resolveBody(key, args) : createProgressiveBrepProfileBody(...args)
      const body = makeBody(
        n.loops.map(wire => wire.map(needCurve)),
        needCurve(n.inputs[0]),
        n.scale,
        n.twist,
        {
          annularCaps: { automatic: true },
          ...corrections,
          ...(n.orientation_guide
            ? {
                orientationGuide: needCurve(n.orientation_guide),
                ...(n.contact_parameter !== undefined
                  ? { contactAnchor: { profileIndex: n.contact_profile ?? 0, parameter: n.contact_parameter } }
                  : {}),
              }
            : {}),
          axisScale: n.axis_scale,
          centerLaw: n.center_law,
          normal: n.normal,
          ...frameOptions,
          spacing: n.spacing,
          initialSections: n.initial_sections,
          maxSections: n.max_sections,
          maxDeviation: n.max_deviation,
          lengthTolerance: n.length_tolerance,
          lengthMaxCells: n.length_max_cells,
          rmfTransportSteps: n.rmf_transport_steps,
          errorMaxCells: n.error_max_cells,
          errorMaxProducts: n.error_max_products,
        },
      )
      progressiveBodySources.set(key, body)
      constructionReports[key] = {
        ...body.approximation.report,
        levels: body.approximation.levels,
        profilePatchRanges: body.approximation.profilePatchRanges,
        globalEmbeddingCertified: body.globalEmbeddingCertified,
        bodyBoundaryEvidence: {
          capSelectionExactWork: body.capSelectionExactWork,
          capRepresentation: body.capRepresentation,
          capFaceGroups: body.capFaceGroups,
          capFaces: body.capFaces,
          planarCapFaces: body.planarCapFaces,
          retainedAnnularFilling: body.retainedAnnularFilling,
          retainedSmoothness: body.retainedSmoothness,
          profileCorrectionErrorUpper: body.profileCorrectionErrorUpper,
          profileSmoothness: body.profileSmoothness,
          capCorrectionErrorUpper: body.capCorrectionErrorUpper,
          retainedCaps: body.retainedCaps,
          retainedWalls: body.retainedWalls,
          capProjection: body.capProjection,
          bodyDecompositionErrorUpper: body.bodyDecompositionErrorUpper,
          bodyDecompositionProducts: body.bodyDecompositionProducts,
          filledCapErrorUpper: body.filledCapErrorUpper,
          boundaryErrorUpper: body.boundaryErrorUpper,
          boundaryErrorWithinBudget: body.boundaryErrorWithinBudget,
          boundaryContinuousBound: body.boundaryContinuousBound,
          boundaryErrorScope: body.boundaryErrorScope,
          budget: body.approximation.report.budget,
          closedPath: body.approximation.report.closedPath,
          globalEmbeddingCertified: false,
        },
      }
      result = { kind: 'brep', data: body.model }
      break
    }
    default:
      return undefined
  }
  return result
}
