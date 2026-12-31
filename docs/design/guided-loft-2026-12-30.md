# Solid through sections that follows guide curves (T08.1)

`brep_core::guided_loft(sections, guides, tolerance)` makes one closed body
through 2 to 64 closed outlines, each in its own plane, with a smooth wall that
passes through up to 32 guide curves.

## Matching

Every guide has to meet every section, in order. A guide that does not is named
with the section and the distance ("Guide 2 misses section 3 by 1.5 mm"). The
places where guides meet the outlines are joined to each other along the body,
so the seam, the direction and the starting point of an outline do not matter.
Corners of outlines are joined too, by their order from the first guide.
Without guides the outlines are turned to lie nearest to each other.

## The way through leaning sections

Without guides the way goes through the middles of the sections and leaves each
along the normal of its plane. Between two sections that lean to each other it
is an arc where one fits, so a bend through three or more sections keeps its
width instead of growing thin between them. The planes in between turn evenly
along the way. The normals of the sections have to follow one another: two
neighbours that look in opposite directions are refused, a ring may be open but
not closed.

Guides that lie close together move only the part of the outline beside them;
the far side keeps its own shape.

## The wall

Between sections each outline is moved to the next one by the map that takes
the guide points of one to those of the other: a shift for one guide, a
similarity for two, an affine map with a remainder spread along the outline for
more. Two sections are blended by a monotone quintic, the guides give the way.
So circles that follow two opposite guides stay circles.

The wall is one bicubic spline around the body, fitted by Hermite slopes and
refined cell by cell until it is within 1e-6 mm of that shape; 1e-5 mm is
accepted when the grid would grow above 24,000 cells. It is divided into faces
at the guides and at the corners.

## What is checked

The wall is proven not to cut itself: its pieces are separated by projections
or planes and divided further where they are not. It must stay between the
planes of the first and the last section. The body goes through the audit of a
solid.

## Refused, with the reason

- sections with holes or several outlines when there are guides;
- a guide with a corner, one that misses a section or meets sections in another
  order, two guides that change places;
- walls that would run into each other or beyond an end section.

## Entry points

The loft command in the app: open sketches and curves in the selection are the
guides. `guides:[[curve]]` of `brep_profile_loft` in Rush. Tests:
`crates/brep-core/tests/guided_loft.rs`, `tests/guidedLoft.test.ts`.
