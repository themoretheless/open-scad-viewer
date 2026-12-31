# Where the faces of a body meet smoothly (T06.1)

`brep_core::seams::face_seams(model, reach, limit)` measures every edge between
two faces and every pair of free edges that run beside each other within
`reach`. For each it gives the largest gap, the angle between the tangent
planes, the step of the normal curvature across the edge, its part of the larger
curvature, and where each was found.

An edge is looked at in 17 even places and at the knots of its curves, between
which everything is smooth, then closer around the worst place by halving the
step. That finds a narrow defect at a knot. It is still a measurement and no
proof for the whole edge, and the panel says so.

The class follows from three limits the user may change: gap 0.01 mm, angle
0.1°, curvature 5 %. `none` is open, `G0` is a crease, `G1` a step of the
curvature, `G2` smooth. A step that bends the edge by less than 0.001 of its
length counts as none, or two almost flat faces would differ by a large part of
nothing.

In the app: «Стыки граней» under the exact body, coloured lines on the model and
counts in words. Edges sharper than 20° are left out unless asked for. The same
limits belong to the seams of a surface under editing.

The four pairs M3, as OCCT wrote them, give G2, a gap of 0.1 mm, an angle of 3°
and a step of 1/60 mm⁻¹. Tests: `crates/brep-core/tests/face_seams.rs`,
`crates/geometry-bridge/src/surface_shape.rs`, `tests/faceSeams.test.ts`.
