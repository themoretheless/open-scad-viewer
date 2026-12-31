# Check of a finished body

`brep_core::through::faces_through_each_other` looks for faces of one body that
go through each other or lie on each other away from their common edges. A
closed shell in which every edge has two faces can still do that: a top that
hangs through the floor, a hole pushed out of the far side. The audit of a solid
does not see it.

For every two faces that come near each other:

1. A face lies on another one along it: a contact of the kind "lying".
2. Faces that cannot cross are set aside. Planes divide their pieces, or the
   equation of the sphere, cylinder, cone or torus of one keeps its sign along
   the other. The equation along a rational patch is a polynomial; its Bernstein
   coefficients bound it, so a smooth round beside its wall is settled at once.
3. Places on a grid of one face change the side of the other: the step between
   them is halved to the point where the faces meet.
4. The edges of each face are followed through the other, then the section of
   both insides is traced.

5. An edge that lies inside of a foreign face, with its own two faces on both sides
   of it, is a meeting too. A cavity centred exactly on a wall has its seams there,
   and each of its patches alone stays on one side.
6. Two flat faces in one plane are also compared along their outlines: every piece
   of one outline that runs inside of the other face is a contact, however small.

Neighbours that go on into each other smoothly (a fillet and a flank) come apart so
slowly that cells tell nothing soon. For them step 4 gets a small share of the work;
steps 3 and 5 still find a meeting. A helical gear of 12 teeth takes seconds, before
it took minutes.

A meeting counts when the point lies 100 tolerances away from everything both
faces share and the faces get 5 tolerances deep on both sides.

Pairs for which the work does not suffice are named as undecided. An empty list
is a numerical check, not a proof; the inspection of face contacts gives proofs
for smaller bodies.

Used by: closing of gaps (a shell whose faces go through each other becomes no
body, and the reason names the faces and the place), the button "Check the body",
and `brep_check_faces` for assistants. Tests:
`crates/brep-core/tests/faces_through_each_other.rs`, `wide_gaps.rs`,
`tests/bodyCheck.test.ts`.

On 17 parts of the NIST set no false meeting is found.
