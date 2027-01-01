# STEP exchange by requirement, 31 December 2026

Files: the public NIST archive `NIST-PMI-STEP-Files.zip`, SHA-256
`8fa78429e6d8d9b0d7681d223b6aa9ec98c3772185c55b1a0e3679b21c181911`. Every file has its own
hash in [the table](report.md) and in [report.json](report.json).

| Practice | Read | Written | How it is checked |
| --- | --- | --- | --- |
| Geometry (AP203, AP214, AP242) | 32 of 33 files; the last one holds a mesh and no exact solid | AP242 | faces and solids of our copy; OpenCascade in CI |
| [Validation properties 4.6](https://www.mbx-if.org/home/wp-content/uploads/2024/05/rec_prac_gvp_v46.pdf): volume, area, centroid of a solid | yes, in the unit of the file | yes, for a file of solids only | against the numbers of the authoring system; OpenCascade in CI |
| Validation properties of assemblies, curves, sheets, PMI | no | no | – |
| [Styles 1.10](https://www.mbx-if.org/home/wp-content/uploads/2026/08/rec_prac_styling_org_v1.10.pdf): colours of parts, bodies and faces, layers | yes | yes | step_semantic_metadata tests |
| [PMI 4.1](https://www.mbx-if.org/home/wp-content/uploads/2024/06/rec_pracs_pmi_v41.pdf): tolerances and datums | yes, item by item: one that is not understood is named, the others stay | yes, for one face each | retained_pmi tests, the NIST files |
| PMI: sizes and distances with limits and fits | yes | diameters, radii, distances and angles with deviations | retained_pmi tests, the NIST files; OpenCascade in CI |
| [Persistent ids 1.8](https://www.mbx-if.org/home/wp-content/uploads/2026/03/rec_pracs_PID_v1.8.pdf) | no | no | no NIST file has them |
| [Tessellated geometry 1.1](https://www.mbx-if.org/home/wp-content/uploads/2024/05/rec_prac_3dtess_geo_v11.pdf) | as a mesh | as a mesh | step_tessellated tests |

## Volume, area and centroid

Sixteen files state them. In fourteen they agree with the body that we read within 1e-4.
The two others are wrong themselves:

- `nist_stc_09_asme1_ap242-e3.stp` states 8.3276 mm³ for a part of 136 445 mm³: the number is in
  cubic inches (the ratio is 25.4³), the unit in the file says millimetres;
- `nist_stc_06_asme1_ap242-e3.stp` states zeros.

The app shows the result after an import: that the numbers agree, or both of them.

## Files that miss their own accuracy

A writer may state 1e-7 mm while its vertices lie further from its curves. Such a file is tried
again with coarser tolerances, up to 0.01 mm and never coarser than a thousandth of the part.
Every curve on a face is compared with the space curve of its edge at 36 places, and the way it
takes between them is looked at too:

- all agree within 0.001 mm, or within the accuracy that the file states if that is larger: the
  curves on the faces are left out, the space curves decide, and the tolerance grows up to 0.01 mm.
  The report says `geometry.surface_curves_rebuilt`;
- one is off by more than that but by no more than 0.01 mm: the file has to open as it is written,
  with the tolerance grown to cover the difference. The report says `geometry.tolerance_widened`.
  If that fails and nothing is off by more than 0.003 mm, the curves on the faces are left out;
- some could not be compared: the same, but only when a vertex misses its curve;
- one runs further apart, the other way round, or out of its surface, or a vertex is more than 0.1 mm from
  its curve: the file is refused and the edge is named.

Tried with files that plain OpenCascade 8 writes: 74 of 76 bodies open, 34 did before. The files
are cylinders, cones, balls and tori, cut and bored, also turned in space and with vertices moved
by up to 0.009 mm. Still refused: edges on a `HYPERBOLA` (a cone cut along its axis).

A seam that lies beside its surface by more than half of the tolerance needs a coarser one, so no
strip of the face is lost. A face whose only bound is written the wrong way round is turned when
its neighbours agree; the report says `turnBound`.

Bodies written as splines throughout were tried too, whole and cut by planes: 192 of 210 files open
with the volume that OpenCascade gives. `SURFACE_OF_LINEAR_EXTRUSION` and `SURFACE_OF_REVOLUTION`
of a spline are read exactly; those of a line, a circle or an ellipse are refused.
The importer closes the tip of a cone that is a spline, and reads edges that take a part of a closed
spline, also across its start. Of 1366 prisms and turned bodies of closed splines with uniform and
uneven knots, whole, cut and drilled, 1348 open; 898 of them have faces simple enough for an exact
reference and all of those agree with it. Rebuilt curves on faces are
accurate to 1e-5 mm wherever that is possible, not only to the tolerance of the file. Still
refused: most balls written as splines, and balls with a hole that goes through beside the centre.
A ring of a closed spline whose only face has no edge gets its two seams (`ringVertexLoop`). A file
whose bodies state different accuracies opens with the finest of them at which every body holds
together.

## Negative examples

`crates/cad-step/src/tests/step_semantic_metadata.rs` and
`crates/cad-step/tests/validation_properties_step.rs` change one thing in a good file: the volume
or the area by a hundredth, the centroid by 0.1 mm, the unit of the volume to that of an area.
Each is found. The OpenCascade script has to find the wrong volume too.

## Not done

- Test cases 7 and 8 of CAx-IF (UUID between STEP and QIF) need files that are not in the archive.
- Written dimensions (diameter, radius, distance, angle, with deviations) take the nominal value from the body. A drawing does not show them yet.
- The unequal zone of a profile tolerance (`UNEQUALLY_DISPOSED_GEOMETRIC_TOLERANCE`) and the unit
  area or length of a flatness are not read. The tolerance itself is, with a note.
- A PMI picture made of triangles or of curves other than polylines is not shown.

Repeat:

```
cd crates && cargo run --release -p cad-step --example exchange_report -- <files> <out>
node scripts/step-exchange-report.mjs <files> <out> report.json report.md
```
