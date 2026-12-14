# brep-intersect

This crate re-exports the public pair queries, component types and traced
Boolean functions from [brep-core](../brep-core/src/intersection/pairs/mod.rs).
The implementation lives next to the retained topology so
`brep_core::boolean`, the native CAD tools and the geometry bridge use a
single dispatch path. Existing `brep_intersect` imports remain valid.

Queries recognize retained analytic patches and report sections in the
`nurbs-intersect` schema. A section by itself cannot authorize a solid edit.
The Boolean path checks the lifts on both operands, sews the retained faces,
validates the model and enforces the output tolerance contract. A pair
outside the certified families can return an explicit refusal.
