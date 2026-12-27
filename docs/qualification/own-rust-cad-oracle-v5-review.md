# Own-Rust CAD oracle v5 review

The cube with a spherical cavity is the only fixture with changed mesh and scene bytes. The Boolean of kernel v257 no longer moves vertices when it simplifies flat faces: the cavity now has exactly the 114 points of the authored sphere, checked point by point against `sphere(r=1,$fn=16)`. V4 had recorded vertices that the simplification had moved.

The exterior still has volume 64 and area 96. The cavity retains 114 vertices, 336 edges and 224 triangles with negative orientation. Its measured signed volume returns from −3.9265963384427134 to −3.926596337169617, the value of v2 and v3 within the last digit. The total mesh area changed by less than 0.00000000000002. Mesh and scene lengths remain 11334 and 11568 bytes.

The recorder checks bounds, geometry, connected components, identities and provenance, and requires identical captures in two fresh processes. All four other fixtures must preserve their previous bytes. The previous oracle remains available with its original checksum.
