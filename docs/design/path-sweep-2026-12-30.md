# Exact pipes along lines and arcs (T09.1)

`brep_core::path_sweep(loops, path, wall, tolerance)` moves a flat profile along
a path of straight lines and circular arcs that join smoothly. Every wall over a
straight part is a shifted copy of the profile curve, every wall over an arc is
a turned one, so nothing is fitted: a round profile gives cylinders and tori.
The profile keeps its angle to the path; it does not twist.

- Lines and arcs are recognised per Bezier span of the path, joined again and
  cut into pieces of at most a quarter turn.
- An open path gets a flat cap with the holes of the profile at each end, a
  closed one gives a ring; a hole of the profile then is a closed cavity.
- `wall` keeps a layer of this thickness inside the outline and removes the
  rest. It is offset exactly for lines and arcs and with a proven bound for
  other outlines.

The volume of the control model M4 (outer diameter 10, wall 1, straight 40, a
quarter turn of radius 15, straight 30) is `9π(70 + 7.5π)` mm³ within 1e-6.
The same pipe is read from the STEP file OCCT wrote for it.

## Refused, with the reason

- `BREP_SWEEP_PATH_NOT_ARCS`: the path has a corner or a part that is neither a
  line nor an arc. The app then builds the pipe the former way, fitted; with a
  wall thickness it refuses instead.
- `BREP_UNSUPPORTED_SWEEP`: the profile reaches over the axis of an arc, the
  pipe meets itself, or the wall is too thick for the profile.

## Entry points

The sweep command in the app with the field «Толщина стенки», the bridge
operation `brep_nurbs_path_sweep`. Tests: `crates/brep-core/tests/path_sweep.rs`,
`tests/solidSweepExactPath.test.ts`.
