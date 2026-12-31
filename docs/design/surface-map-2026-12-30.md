# Curvature and slope on the model (T06.3)

`brep_core::surface_values(model, faces, points, direction)`
takes places near the faces of a body and reads both principal curvatures, the
slope against a direction and the distance of the place from the face. The
numbers come from the surface under the place, not from the display mesh, so a
finer mesh shows them at more places and changes none of them.

- Curvature is positive where the material bulges and negative where it is
  hollow, whichever way the surface of the face runs.
- Slope is 90° where the face looks along the direction, 0° beside it and
  negative where it overhangs.
- Where a face has no tangent plane, as at the tip of a cone, there is no
  number; the map shows violet and the panel says so.

In the app: «Карта кривизны и уклона» under the exact body. The user picks the
quantity, the direction, the detail and the ends of the scale. A click on the
part reads the face there and writes both curvatures with their radii and the
slope.

The place under a click is looked for from the nearest corner of the map; a
place far from its face is not a reliable foot and is not used.

Tests: `crates/brep-core/tests/surface_values.rs`, `tests/surfaceMap.test.ts`
(cone, bore, four mesh densities, turned faces, the click on a mesh corner).
