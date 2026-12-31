# Change of a round's radius

`brep_core` function `resize_rounds` gives finished rounds another radius or takes
them away. The body needs no history: an imported part works as well.

1. A chosen face must be a strip of a cylinder or torus that leaves two different
   walls smoothly. Bosses and holes are refused as no rounds. Strips that go on
   smoothly and balls in corners are found from it.
2. A round that rolls around the end of the chosen one is taken out first and put
   back last, up to eight layers.
3. The strips are taken out: both walls go on to their common edge. A corner stands
   where the steepest of its edges meets the wall across it; an edge that runs almost
   along that wall ends in the same place. A cut arc that was only approximate in the
   parameters of a wall is fitted again there.
   Strips that a corner had split are joined again, also along several faces of one
   wall. The body between the steps must not swallow another part of itself.
4. The edges are rounded anew, the largest radius first. With `connected` every round
   that meets the chosen one changes, otherwise only its smooth chain does.

A new round that would go on along an edge that is sharp now is refused. So is a
radius that does not fit; the reason names what stands in the way and the body stays
as it was.

## Tips and pits of more than three planes

One ball seldom touches four or more planes. `edge_finish/tip.rs` finds the balls that
do and the lines between them along which the round rolls without an edge of the body
below it. A ball may stand level with its corner along an edge or behind it, as at the
ridge of a hip roof with equal slopes; the neighbours are then cut by the plane of the
ball. Nodes of 3, 4 and 5 edges are checked, as tips and as pits.

## Where to find it

- Solid: "Change a round" in the panel of direct edits; radius 0 takes the round away.
- Rush: `brep_resize_round(members, radius_mm, connected)`.
- Assistants: the kind `resize-round` of the direct edit tool.

## What is refused

- Rounds that fade out into another face or end on a smooth continuation of a wall.
- A round where another part of the body (a post, a rod, a bore, a cavity) stands
  between it and the edge that its walls would form.
- A hole through the round, a bevel over its end, a full round on a rib.
- One strip of a ball corner alone, with `connected` off.
- All edges of a tip whose faces rise by less than about 10 degrees.
- Balls that touch a face which is no strip of the same round.
- Bodies whose own tolerance is above a hundredth of a millimetre, for radii of about
  a millimetre: the size must be 160 tolerances at least.

Tests: `crates/brep-core/tests/resize_round.rs`, `edge_finish_tips.rs`,
`tests/directEdit.cad-candidate.ts`, `tests/directRush.cad-candidate.ts`.
