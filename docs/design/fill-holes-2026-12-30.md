# One face over a hole with any number of sides (T08.2)

`brep_core::direct_edit::fill_holes` closes outlines of free edges in open
shells, `reface` takes faces out of a body and fills what they leave. Each hole
gets one trimmed face, whatever the number of its sides.

## The surface

The face is the height of a thin plate over a plane through the outline: a
bicubic spline with uniform knots, linear in both plane coordinates. The edges
of the hole therefore have the same places in the plane as in the parameter
domain of the face, and the face cannot fold. The plate has the least bending
energy among the splines that hold the outline; the conditions are held by a
spring and corrected in 10 rounds (a multiplier iteration), with a banded
Cholesky factor that is made once per grid. A much stiffer spring bends the
plate for conditions that its cells cannot meet: the ball corner of a cube with
4 mm rounds then stood out by up to 1.5 mm, now by 0.14 to 0.18 mm at any
tolerance.

- The grid starts at 12 cells, has at least 24 unless the face is flat, and is
  refined up to 90 while the face is off the edges by more than a fifth of the
  tolerance. The error falls as the fourth
  power of the cell size.
- A smooth face also holds the slope of each neighbour along its edge. That is
  possible only where neighbours agree at the corners; `best` goes back to sharp
  edges for the whole hole when one does not.
- The tolerance of the model grows only when the finest grid does not reach the
  given one, and never above `max_tolerance_mm` (1e-4 mm through the bridge).

- Outlines in one plane, one inside the other, are the edges of one face with
  holes. `reface` tries the same for the outlines around one region of faces
  when separate faces do not fit.

## What is left of a body

Taking faces out can part a shell. Its closed pieces are sorted by their signed
volume: a piece that looks outwards is a body, one that looks inwards a cavity
of the body around it. So the wall of a vent leaves a closed cavity, the sides
of a bar leave two bodies, and all faces of a cavity leave a full body. When
only a hollow is left, the edit is refused.

## What is checked

Offsets and angles that a report names are measured between the conditions, not
taken from the solver. The new face must stand free of all other faces: faces
that share an edge have to lie wholly on one side of it, all others may not
come in contact. A shell that becomes closed is turned outwards by its volume
and goes through the audit of a solid. When this fails, the closed shell stays
a sheet and the report says why.

## Which outlines count as holes

A closed outline of free edges is a hole when the sheet around it does not look
to one side only. The outer edge of a flat or slightly curved sheet stays open
unless its edges are picked.

## Refused, with the reason

- a face that would swell beyond its edges by more than a quarter of its size
  with sharp edges, or a half with smooth ones;
- an outline that runs steeply against the plane, crosses itself in the
  projection, or has a tangent plane at a corner that stands upright;
- a smooth face where a neighbour looks out of the plane or two neighbours
  disagree at a corner;
- a face that would run through another part of the body.

## Entry points

`brep_fill_holes` (open shells; the button beside "Close gaps"), the direct edit
`reface` with a list of faces, `brep_reface` in Rush, and the same two through
MCP. Tests: `crates/brep-core/tests/fill_holes.rs`,
`tests/geometryFillHoles.test.ts`.
