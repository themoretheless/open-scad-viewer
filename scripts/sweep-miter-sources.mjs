import assert from 'node:assert/strict'
import { readdir } from 'node:fs/promises'

const bodyBoundarySources = [
  'closed-contact-hollow-body-boundary.r',
  'closed-arc-length-contact-hollow-body-boundary.r',
  'closed-arc-length-rational-phase-contact-hollow-body-boundary.r',
  'closed-antipodal-spatial-rmf-affine-hollow-body.r',
  'closed-rational-nonuniform-spatial-rmf-affine-hollow-body.r',
  'closed-periodic-spatial-rmf-multiple-holes-body.r',
  'closed-periodic-spatial-rmf-parameter-multiple-holes-body.r',
  'open-spatial-rmf-parameter-varying-affine-hollow-corrected-body.r',
  'closed-spatial-rmf-parameter-varying-affine-hollow-body.r',
  'closed-periodic-spatial-rmf-parameter-varying-affine-hollow-body.r',
  'open-spatial-rmf-varying-affine-hollow-corrected-body.r',
  'open-spatial-rmf-affine-corrected-body-certified.r',
  'closed-periodic-spatial-rmf-varying-affine-hollow-body.r',
  'closed-periodic-spatial-rmf-affine-body-certified.r',
  'closed-spatial-rmf-varying-affine-hollow-body.r',
  'closed-spatial-rmf-affine-hollow-body-certified.r',
  'closed-spatial-rmf-affine-body-certified.r',
  'closed-nonaxial-arc-length-rmf-tube-body-boundary.r',
  'closed-nonaxial-arc-length-corrected-tube-body-boundary.r',
  'closed-arc-length-corrected-planar-tube-body-boundary.r',
  'closed-arc-length-fixed-normal-tube-body-boundary.r',
  'closed-arc-length-rmf-tube-body-boundary.r',
  'closed-arc-length-guided-tube-body-boundary.r',
  'corrected-frenet-affine-zero-curvature-hollow-body-boundary.r',
  'arc-length-corrected-frenet-affine-zero-curvature-hollow-body-boundary.r',
  'corrected-frenet-affine-inflection-hollow-body-boundary.r',
  'arc-length-corrected-frenet-affine-inflection-hollow-body-boundary.r',
  'corrected-frenet-rational-straight-affine-hollow-body-boundary.r',
  'arc-length-corrected-frenet-rational-straight-affine-hollow-body-boundary.r',
  'rmf-rational-straight-affine-hollow-body-boundary.r',
  'arc-length-rmf-rational-straight-affine-hollow-body-boundary.r',
  'corrected-frenet-straight-affine-hollow-body-boundary.r',
  'corrected-frenet-inflection-hollow-body-boundary.r',
  'arc-length-corrected-frenet-inflection-hollow-body-boundary.r',
  'closed-arc-length-authored-tube-body-boundary.r',
  'closed-authored-tube-body-boundary.r',
  'authored-multispan-body-boundary.r',
  'arc-length-curved-nonaxial-planar-rmf-body-boundary.r',
  'arc-length-curved-planar-rmf-body-boundary.r',
  'arc-length-curved-contact-body-boundary.r',
  'arc-length-curved-guided-body-boundary.r',
  'arc-length-curved-frenet-body-boundary.r',
  'arc-length-curved-fixed-normal-body-boundary.r',
  'arc-length-curved-fixed-body-boundary.r',
  'arc-length-curved-authored-body-boundary.r',
  'progressive-hollow-boundary.r',
  'progressive-unsegmented-hollow-boundary.r',
  'planar-rmf-body-boundary.r',
  'closed-planar-rmf-body-boundary.r',
]

const surfaceSources = [
  'closed-antipodal-spatial-rmf-progressive-sweep.r',
  'closed-spatial-rmf-affine-certified.r',
  'closed-conic-direction-frame-c1-progressive-sweep.r',
  'closed-arc-length-guided-frame-c2-progressive-sweep.r',
  'closed-arc-length-guided-source-bound-progressive-sweep.r',
  'closed-planar-guided-frame-c2-progressive-sweep.r',
  'closed-planar-path-frame-c2-progressive-sweep.r',
  'corrected-frenet-sweep.r',
  'corrected-frenet-antiparallel-progressive-sweep.r',
  'authored-closed-cartesian-c2-progressive-sweep.r',
  'authored-closed-nonclamped-c2-progressive-sweep.r',
  'mixed-knots-curved-frenet-progressive-sweep.r',
  'authored-closed-piecewise-c2-progressive-sweep.r',
  'decomposed-profile-g1-progressive-sweep.r',
  'decomposed-profile-g2-progressive-sweep.r',
  'closed-authored-arc-length-progressive-sweep.r',
  'closed-authored-source-bound-progressive-sweep.r',
  'authored-closed-projective-c2-progressive-sweep.r',
  'authored-closed-multispan-c2-progressive-sweep.r',
  'authored-closed-c2-progressive-sweep.r',
  'nonaxial-planar-rmf-progressive-sweep.r',
  'arc-length-curved-nonaxial-planar-rmf-progressive-sweep.r',
  'arc-length-curved-planar-rmf-progressive-sweep.r',
  'arc-length-curved-contact-progressive-sweep.r',
  'arc-length-curved-guided-progressive-sweep.r',
  'arc-length-curved-frenet-progressive-sweep.r',
  'arc-length-curved-fixed-normal-progressive-sweep.r',
  'arc-length-curved-fixed-progressive-sweep.r',
  'arc-length-curved-authored-progressive-sweep.r',
  'arc-length-authored-progressive-sweep.r',
  'arc-length-guided-progressive-sweep.r',
  'arc-length-progressive-sweep.r',
  'arc-length-affine-progressive-sweep.r',
  'planar-rmf-progressive-sweep.r',
  'oblique-rmf-progressive-sweep.r',
  'progressive-sweep.r',
  'affine-progressive-sweep.r',
  'authored-progressive-sweep.r',
  'fixed-progressive-sweep.r',
  'fixed-normal-progressive-sweep.r',
  'frenet-progressive-sweep.r',
  'spatial-frenet-progressive-sweep.r',
  'spatial-frenet-affine-progressive-sweep.r',
  'guided-progressive-sweep.r',
  'contact-progressive-sweep.r',
  'closed-guided-progressive-sweep.r',
  'closed-contact-progressive-sweep.r',
  'closed-fixed-progressive-sweep.r',
  'closed-fixed-normal-progressive-sweep.r',
  'closed-fixed-normal-full-turn-progressive-sweep.r',
  'closed-planar-rmf-full-turn-progressive-sweep.r',
  'closed-frenet-progressive-sweep.r',
]

const miterSources = [
  'sharp-profile-nonuniform-station-g2-miter.r',
  'miter-moving-affine-full-boundary-refined.r',
  'closed-rational-frame-guide-affine-hollow-placed.r',
  'progressive-miter-reconstructed-rational-profile.r',
  'progressive-miter-reconstructed-periodic-profile.r',
  'progressive-miter-reconstructed-conic-half.r',
  'progressive-miter-reconstructed-conic-one.r',
  'progressive-miter-reconstructed-conic-two.r',
  'closed-periodic-frame-guide-affine-hollow.r',
  'closed-periodic-frame-guide-affine-hollow-placed.r',
  'closed-miter-frame-guide-affine-hollow-corrected.r',
  'closed-progressive-miter-reconstructed-frame-guide-affine-hollow.r',
  'progressive-miter-reconstructed-guide-frame-affine-hollow.r',
  'progressive-miter-reconstructed-moving-frame-guide-affine-hollow.r',
  'miter-combined-frame-affine-hollow.r',
  'miter-affine-hollow.r',
  'miter-periodic-moving-axis-guide-affine-hollow-authored-caps.r',
  'miter-periodic-moving-axis-guide-affine-hollow.r',
  'miter-periodic-moving-axis-guide-affine-hollow-placed.r',
  'miter-periodic-moving-axis-guide-affine-hollow-authored-caps-placed.r',
  'miter-combined-frame-guide-affine-hollow.r',
  'miter-combined-frame-guide-affine-hollow-corrected.r',
  'miter-moving-frame-guide-affine-hollow-corrected.r',
  'miter-authored-frame-hollow.r',
  'miter-guide-hollow.r',
  'miter-guide-affine-hollow.r',
  'miter-combined-frame-affine-hollow-corrected.r',
  'miter-authored-frame-hollow-corrected.r',
  'miter-guide-hollow-corrected.r',
  'miter-guide-affine-hollow-corrected.r',
  'miter-unsegmented-plain-hollow.r',
  'miter-unsegmented-affine-hollow.r',
  'miter-unsegmented-frame-affine-hollow.r',
  'miter-unsegmented-guide-affine-hollow.r',
  'miter-hollow-body.r',
  'miter-hollow-corrected.r',
  'closed-miter-hollow-body.r',
  'progressive-miter-certified-hollow.r',
  'progressive-miter-circle-corrected-hollow.r',
  'progressive-miter-spatial-circle-corrected-hollow.r',
  'progressive-miter-affine-circle-corrected-hollow.r',
  'progressive-miter-oblique-circle-corrected-hollow.r',
  'miter-rational-curved-guide-frame-affine-hollow.r',
  'progressive-miter-station-g2-hollow.r',
  'nonuniform-station-g2-hollow-miter.r',
  'progressive-miter-reconstructed-stations.r',
  'progressive-miter-reconstructed-sharp.r',
  'closed-miter-frame-guide-affine-hollow.r',
  'miter-g1-profile-frame-guide-affine.r',
]

export async function selectSweepMiterSources({
  bodyBoundaryMode,
  surfaceMode,
  lawMatrixMode,
  sourceDirectory,
  filter,
}) {
  const inventory = lawMatrixMode
    ? (await readdir(sourceDirectory)).filter(file => /^miter-laws-(open|closed)-[a-z-]+\.r$/.test(file)).sort()
    : bodyBoundaryMode
      ? bodyBoundarySources
      : surfaceMode
        ? surfaceSources
        : miterSources
  const selected = inventory.filter(file => !filter || file === filter)
  if (lawMatrixMode && !filter) {
    const expected = [false, true]
      .flatMap(closed =>
        Array.from({ length: 8 }, (_, bits) => {
          const laws =
            [bits & 1 ? 'affine' : null, bits & 2 ? 'authored' : null, bits & 4 ? 'guide' : null]
              .filter(Boolean)
              .join('-') || 'plain'
          return `miter-laws-${closed ? 'closed' : 'open'}-${laws}.r`
        }),
      )
      .sort()
    assert.deepEqual(
      selected,
      expected,
      'Complete law matrix requires each open/closed affine/authored/guide combination exactly once',
    )
  }
  assert.ok(selected.length, 'Unknown mode filter')
  return selected
}
