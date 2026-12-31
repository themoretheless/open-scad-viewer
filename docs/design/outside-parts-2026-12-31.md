# Parts of other CAD systems in both directions

One original per STEP protocol goes through a changed wall and back.

| Original | Protocol | Written by | Changed wall | Added volume by hand |
| --- | --- | --- | --- | --- |
| [NIST FTC-11](../../crates/cad-step/tests/fixtures/nist-ftc-11-ap203.stp), 6 faces | AP203 | another CAD system | bore Ø32 → Ø31 | 350.5334 mm³ |
| [M4 elbow](../../tests/fixtures/step-occt/M4-elbow.step), 8 faces | AP214 | OpenCascade | bore of the bent tube Ø8 → Ø7 | 1102.2507 mm³ |
| [NIST CTC-01](../../crates/cad-step/tests/fixtures/nist-ctc-01-ap242-e1.stp), 117 faces | AP242 | another CAD system | bore Ø25 → Ø26 | −2002.7654 mm³ |

- `crates/cad-step/tests/outside_parts_step.rs` reads the original, moves the wall, compares
  the volume with the formula, writes AP242 and reads it again.
- The CI job `independent-step-occt` keeps the original, the unchanged part as this kernel
  writes it and the changed part. OpenCascade measures all three.
- The way back: `scripts/cut-step-outside.py` lets OpenCascade cut a box out of the changed
  part and write AP203, AP214 and AP242. The same Rust test reads those nine files and
  compares faces, volume and the bore.
- `tests/outsidePartEdits.cad-candidate.ts` repeats the change with undo, redo, reopening of
  the history and STEP export through the module that the app uses.

What the check found:

- a hole kept as one closed curve stopped the change of every flat face around it;
- a changed part could not be opened again when its file states a coarser accuracy than
  1e-5 mm: such curves are now compared at the accuracy that the file declares;
- a low cylinder passed for a sphere at a tolerance of 0.01 mm;
- a bore that only the general construction can change grew when its diameter was reduced.

The outer rounded rim of CTC-01 cannot be moved: its edges would run back over themselves.
