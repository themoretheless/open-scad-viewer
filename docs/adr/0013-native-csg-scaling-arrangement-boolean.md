# ADR 0013: Native CSG scaling through an own arrangement Boolean

- Status: proposed
- Date: 2026-11-15
- Decision: proposed (needs repository-owner acceptance)
- Implementation: `polygon-core` `solid::boolean::arrangement`, 2026-12-27
- Evidence: `crates/polygon-core/examples/csg_ladder.rs`,
  `crates/polygon-core/examples/bench_csg_fixtures.rs` (rbench baseline in
  `tools/manifold-bench/rbench-baseline.macos-aarch64.json`),
  `crates/polygon-core/examples/bench_profile_triangulation.rs`,
  [`csg-scaling-2026-09-19.md`](../design/csg-scaling-2026-09-19.md),
  [`recommendation.md`](../recommendation.md) "Native P0 — CSG kernel scaling"

## Context

The `manifold` engine class (ADR 0002) evaluates OpenSCAD meshes with the own
`polygon-core` BSP Boolean, fronted by exact shortcuts (separated, nested and
identical operands, the prism arrangement for drilled plates) and n-ary
folding by bound connectivity. The roadmap asked to choose between two ways
of removing the remaining scaling limit:

1. an arrangement-based mesh Boolean on `cad-predicates` (exact orientation
   and incircle predicates already used by the profile triangulation);
2. depending on `manifold-rust` (a Rust port of Manifold 3.5).

## Measurements

Apple M4 Max, 16 cores, macOS, release build, single thread, 2026-11-15.
The machine was shared with other builds (load average 10 to 26 during the
runs), so treat single numbers as order of magnitude; the rbench baseline is
the median of 100 samples. Native numbers: `csg_ladder`, median of 3 after a
warmup. Manifold numbers: `manifold-3d` 3.5.1 WASM in Node from
`tools/manifold-bench` (the C++ library that `manifold-rust` ports; its
sphere tessellation has fewer triangles at the same `$fn`).

| Workload | Own kernel | manifold-3d |
| --- | --- | --- |
| `medium-csg`: panel minus 64 cylinders, `$fn=32`, bridge policy | 33 ms (44.7 ms with the previous ear clipper) | 34 ms |
| same, BSP only (no prism arrangement) | refused: work budget in result validation | — |
| panel minus 16 / 36 cylinders, BSP only | 46 / 228 ms (previous ear clipper: refused, stitch budget) | 9 / 20 ms |
| two overlapping spheres, union, `$fn=16 / 24 / 32` | 5.5 / 18 / 46 ms | 0.7 / — / 1.7 ms |
| same, `$fn=48 / 64` | refused: work budget in BSP construction | 2.7 / 4.7 ms |
| same, `$fn=96 / 128` | refused: input admission cap (10k triangles) | 9.5 / 16 ms |
| same, `$fn=256` | refused | 61 ms |
| three separated spheres, `$fn=128` | 0.4 ms (exact join, 48k triangles) | 17 ms |
| three separated spheres, `$fn=192 / 256` | refused: `MAX_MESH_TRIANGLES = 100 000` (250 000 since) | 72 ms at `$fn=256` |

Profile triangulation (`bench_profile_triangulation`, 3204 vertices, 10×10
holes): monotone sweep 2.0 ms, previous ear clipping 12.8 ms.

Reading:

- Planar workloads are solved: with the monotone triangulation the prism
  path and coplanar `simplify` no longer refuse multi-hole caps, so even the
  BSP-only drilled panel stops re-fragmenting (16 and 36 holes now pass) and
  the bridge path matches Manifold on `medium-csg`.
- Curved intersecting operands are not: BSP construction grows roughly
  quadratically (5.5 → 18 → 46 ms for 2.4× input steps) and refuses at
  `$fn=48` (4.4k input triangles), while Manifold stays near linear up to
  `$fn=256`. No budget change fixes this; it is the BSP representation.

## Decision (proposed)

Build an own arrangement-based mesh Boolean on `cad-predicates`; do not
depend on `manifold-rust`.

1. **Provenance.** ADR 0010 forbids translating foreign kernel code and
   requires a new ADR, upstream hash, notice and approved `LicenseRef` for
   any port or vendored module. `manifold-rust` is a derived port of a
   foreign kernel, so adopting it is a provenance decision, not an
   engineering one, and would put a second Boolean (with its own tolerance
   model, not ADR 0006 predicates) under the `manifold` engine class.
2. **Measured gap is local.** Only curved intersecting operands fail. The
   own kernel already handles planar, separated and nested workloads at or
   above Manifold speed, so the new algorithm replaces one stage (BSP
   clip/stitch), not the pipeline (admission, n-ary folding, audits,
   lineage, face ids).
3. **Algorithm, from published sources only.** Triangle-triangle
   intersection by exact `orient3d` signs, intersection segments inserted
   into each face as constrained edges, faces retriangulated with the
   monotone sweep plus constrained Delaunay flips already in
   `planar-geometry`, cells classified by winding number propagated across
   the arrangement (ray parity only to seed each component). Candidate
   pairs from the existing BVH. This keeps exact topology decisions with
   the snap/tolerance policy of ADR 0006.

## Consequences

- Implemented on 2026-12-27; see "What was built" below.
- `bench_csg_fixtures` gates `medium-csg` and the `dense-sphere` cases at the
  15% budget of `rbench-regression.mjs`, now with `$fn=64` and `$fn=128`
  overlapping spheres.
- `dense-sphere` as defined by `bench:cpu` (three `$fn=256` spheres in one
  mesh, 195k triangles) stays refused by `MAX_MESH_TRIANGLES`; raising that
  cap is tied to the 32 MiB transport limit and is a separate decision.
- If the owner later prefers `manifold-rust`, the prerequisite is an ADR
  under ADR 0010 (upstream hash, notice, licence) and a differential run of
  `tools/manifold-bench/differential.mjs` against it.

## What was built

`crates/polygon-core/src/solid/boolean` (own code, no foreign source). In
`arrangement`:

- `exact`: signs of 3×3 determinants of point differences. A rounding filter
  decides almost all of them; the rest are summed exactly. The second operand
  is displaced symbolically along its vertex normals by an infinitesimal, so
  coplanar, touching and coincident faces are decided like any other pair.
  It grows for union and difference (contact joins, coincident faces leave no
  film) and shrinks for intersection (contact is no volume).
- `crossings`: edges of each operand against the faces of the other, found
  through the box tree, and the winding of one vertex per component spread
  along the edges. An edge whose ends disagree gives the pair back.
- `fill`: the kept part of a cut face, first with zero-width strips resolved,
  then by the monotone sweep of `planar-geometry`. Constrained Delaunay flips
  turned out not to be needed. Its work is charged per point.
- `clean`: coincident vertices, opposite pairs, faces without a height and
  separate films left by contact.

Around it:

- **Rounding.** 0.1 + 0.2 is not 0.3, and such solids are meant to touch.
  Vertices, and then values along one axis, that differ by at most 1e-12 of
  the size of the pair become one. The value that most vertices of the first
  operand have stands for all of them, so a solid that grows step by step
  does not drift.
- **Contacts** (`contacts`). Solids that touch along an edge or at a corner
  are a valid result: every pass of the surface gets vertices of its own.
  Operands are admitted in the same way, so voxel models and cubes that meet
  at a corner take part in further operations. The audit counts vertices as
  common when they are at one place within its tolerance.
- **Joining faces** (`simplify`). Coplanar faces with the same tag are joined
  over common edges, their outlines followed by topology and filled again.
  Vertices are never moved or merged. A point stays only if some face needs
  it, and that is decided once for the whole surface, so neighbours always
  agree. A face whose outline does not work keeps its own triangles. The
  result no longer depends on the order in which many solids were added.
- **Two ways** (`intersecting`). Up to 1,500 input triangles the clipping tree
  goes first and the arrangement covers for it; from there to 10,000 it is the
  other way round. The second one starts with a fresh budget. Above 10,000
  there is only the arrangement, the tolerance audits are skipped and the
  report says `not_checked`, as for separated solids of that size. It says the
  same when a result of the arrangement passes every other check and only the
  budget of the audit has run out. A result is always a closed, oriented
  manifold.
- **Many solids** (`many`). Solids with separate bounds are one operand
  together, however many there are: a hundred holes, or every second sphere of
  a row. If such an operand is refused, its members come one by one.
- **Pauses** (`pause`). Every operation of the kernel jobs (Booleans of solids
  and profiles, hulls, Minkowski sums, render preparation) hands control back
  between its stages, so a host can show progress and cancel. One call and a
  job in steps run the same code.
- **Flat Minkowski sums** (`planar_geometry::rings::minkowski`). They went
  through solids of height one and refused every outline that bends inwards.
  Now each profile is split into convex pieces, triangles joined over their
  longest edges, and one planar arrangement joins the sums of all pairs.

| Case (`csg_ladder`, shared machine) | Before | Now |
| --- | --- | --- |
| panel minus 64 cylinders, `$fn=32`, bridge policy | 33 ms | 5.9 ms |
| same, without the prism arrangement | refused | 81 ms |
| two overlapping spheres, `$fn=32`, union | 46 ms | 8 ms |
| same, `$fn=48` / `$fn=64` | refused | 17 / 31 ms |
| same, `$fn=96` / `$fn=128` | refused | 26 / 48 ms |

| Many solids (native, shared machine) | One by one | Together |
| --- | --- | --- |
| plate minus 100 leaning holes, `$fn=24` | 2.8 s | 106 ms |
| sphere minus 100 leaning holes, `$fn=24` | 3.9 s | 18 ms |
| two crossed layers of 20 bars | 1.2 s | 121 ms |
| plate and 100 posts, `$fn=24` | 2.7 s | 88 ms |
| row of 100 overlapping spheres, `$fn=16` | 2.2 s | 60 ms |
| 400 overlapping cubes | 3.4 s | 104 ms |

Longest time between two pauses, measured in the browser's WebAssembly build:
112 ms for two spheres of `$fn=200` (430 ms in all), 100 ms for the crossed
bars (362 ms), 85 ms for a profile of 1,600 circles (854 ms), 58 ms for a hull
of `$fn=300` spheres (452 ms). Extrusion, revolution and the grouping of faces
for selection stay single calls: at the size limit of a mesh they take about
30 ms, less than the 50 ms after which the compiler looks at its messages.

Most of the time below 10,000 triangles is the audit of the operands and of
the result; the arrangement itself takes 7 ms at `$fn=64` and 80 ms at
`$fn=200`.

Checked against the clipping tree on 6,000 pairs of boxes on a common grid
(two orientations, all three operations, no refusals), by the balance of
volumes for spheres, drilled plates, coaxial cylinders and a chain of 24 cuts,
and by random groups of cubes joined, simplified and cut again.
