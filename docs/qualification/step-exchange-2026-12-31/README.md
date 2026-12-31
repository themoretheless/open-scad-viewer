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
