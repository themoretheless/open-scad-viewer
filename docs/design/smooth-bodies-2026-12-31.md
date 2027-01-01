# Smooth bodies from cages

A cage is a mesh whose corners steer a smooth surface. The body here is the Catmull-Clark limit
surface of a cage as exact bicubic spline faces, so it takes part in Booleans, sections,
measurements and STEP export like any other solid.

- Core: `Cage::limit_faces` in `crates/subdivision-core/src/limit_faces.rs`.
- Kernel: `mesh_to_cage` and `subdivision_to_brep` in `crates/geometry-bridge/src/subdivision_body.rs`.
- App: «Гладкое тело по сетке» below a selected body. Rush text: `subdivision_to_brep` and
  `subdivision_cage`. MCP: `subdivision_to_brep`.

One face of the body stands for one four-sided face of the cage. A cage with other faces is
halved once first.

## Accuracy by region

| Region | Position | Normals | Editing |
| --- | --- | --- | --- |
| Four faces at every corner | exact, rounding only | exact, curvature continuous | the cage |
| Along sharp edges and an open rim | exact | exact on each side | the cage and its sharp edges |
| Corners where all edges are sharp, single-face corners | exact | exact on each side | the cage |
| Beside a corner where 3, 5 or more faces meet, or where one sharp edge ends | one replaced patch per face: the measured distance is reported | tangent to the exact rest of its own face; the turn across the seams of the corner is measured | the cage |
| A corner marked sharp between smooth edges | the body comes to a point there | the turn is large, 120° on a cube, and is reported as the turn at seams | the cage |
| The finished body | – | – | ordinary B-rep operations; the cage no longer follows |

The patch at an irregular corner shrinks with every halving. The halving goes on until the measured
distance is below the one asked for, at most five times, so the distance can stay above it; the
result says so. Measured with a 20 mm cube (three faces per corner): 0.0063 mm after two halvings,
0.00018 mm after four, 0.00003 mm after five.

| Cage | Deviation | Turn at seams |
| --- | --- | --- |
| cube, L prism, house, torus with one sharp edge | below the 0.01 mm asked for | 0.05° to 4.6° |
| rod, tube, plate with a round hole, torus made from their meshes | none, rounding only | none |
| hand-made lid with 12 faces at its centre | 0.013 mm | 3.8° |
| hand-made lid with 32 faces at its centre | 0.048 mm | 24° |

The seams of irregular corners are therefore close to smooth and not smooth. A body for optical or
class A work needs a cage without such corners.

## Rules and refusals

- Flat groups of triangles become one face; a face with an inward corner is cut there. The other
  triangles are joined in pairs into four-sided faces, up to a bend of 30° and never across a
  sharp edge.
- A flat face with more than six corners, or with holes, gets two bands of four-sided faces along
  its outlines. Only the band next to an edge is rounded, the middle stays flat, and no corner
  collects all the faces.
- Smooth faces that lie in one plane become one plane face, with its holes. Inside a plane only the
  outline counts, so folds there do no harm.
- At a corner between sharp edges that turns inwards the inner edges stay sharp too: the rule for
  smooth edges would draw them outside the face.
- Vertices of a flat group are put exactly into its plane when that moves them by no more than
  6e-5 of the largest coordinate. Files keep single precision or a few decimals, and a turned plate
  is otherwise not flat.
- An edge counts as sharp when it turns by more than the given angle plus 0.001°, so equal corners
  of a part get the same answer.
- Refused with a reason: faces that fold over themselves or look to the back of their cage face, a
  flat face whose hole runs across another outline or lies outside it, a closed part that faces
  inwards, a cage of more than 12,000 faces, a body of more than 2048 faces after flat ones are
  joined. The app also refuses a mesh that is not closed.
- A fully smooth plate with a hole close to its rounded edge is refused: the rounding of the long
  side takes the place of the hole. Keeping edges above 80° sharp helps.
- One flat face takes up to 1024 trim curves in a Boolean, that is about 250 square holes or 40
  round ones with 24 sides.
- Knots halve towards the irregular corners. A face with five halvings keeps 15 × 15 control points
  in place of 35 × 35, and the surface is the same.
