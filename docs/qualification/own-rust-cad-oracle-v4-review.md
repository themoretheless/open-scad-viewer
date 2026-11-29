# Own-Rust CAD oracle v4 review

The cube with a spherical cavity is the only fixture with changed mesh and scene bytes in the shipped kernel. The exterior still has volume 64 and area 96. The cavity retains 114 vertices, 336 edges and 224 triangles with negative orientation. The measured signed cavity volume changed from −3.9265963371696175 to −3.9265963384427134. The total mesh area changed by less than 0.00000000000002. Mesh and scene lengths remain 11334 and 11568 bytes. The Ubuntu Node 20 qualification fragment and the local capture produced the same new mesh hash.

The recorder checks bounds, geometry, connected components, identities and provenance, and requires identical captures in two fresh processes. All four other fixtures must preserve their previous bytes. The previous oracle remains available with its original checksum.
