# Blend between two surfaces and comparison part by part

## Blend

`nurbs_core::surface_blend` joins an edge of one surface to an edge of another one
with a new surface that keeps position, direction and curvature at both seams. The
sources stay as they are. The kernel request `nurbs_surface_blend` with `measureOnly`
also measures the seams on dense points: gap in millimetres, angle, difference of
curvature, and whether the new surface turns over. A blend that folds or whose seams
are not smooth is shown with the reason and cannot be created.

In Solid: choose two surfaces, "Smooth G2 blend between A and B". The edges that face
each other are suggested. The tension says how far the blend follows each surface.

Refused: edges that touch, an edge that is one point, a closed side without a free
edge, a tension that would give negative weights.

## Comparison

`surface_deviation_regions` divides each surface into up to 8 by 8 parts and gives for
every part the largest distance to the other surface along its normal, above and below,
and how many points lie past its border. It measures both ways: one way alone misses
what only one of the surfaces has.

These are distances at points, not a proved bound; between the points the surfaces may
differ more. The proved bounds of Rebuild and Match stay where they were.

It is offered for two chosen surfaces, after Rebuild (before and after) and after Match
(B before and after). Tests: `crates/nurbs-core/tests/surface_blend.rs`,
`tests/surfaceBlend.cad-candidate.ts`, `tests/surfaceDeviation.cad-candidate.ts`,
`tests/surfacePairPanels.test.ts`.
