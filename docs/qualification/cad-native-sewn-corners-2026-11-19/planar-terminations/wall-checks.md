# Wall coverage of the eight-edge corner

The Rust diagonal control-hull bounds reduce the zero-bound inventory from
420 to 254 of the 1176 original face pairs, including same-face pairs. The
native material-volume gate is unresolved.

A separate exact-polynomial calculation checks all 1176 pairs directly on the
saved binary64 control nets. Under the shell's recorded orientations and the
squared-sine alignment threshold of 0.000001, 1121 pairs have incompatible
endpoint normals. For the other 55 pairs, projections of the entire control
hulls give a length lower bound. The smallest such bound is 11.983804416961854 mm
on faces 11 and 33. This bound applies to regular opposing-normal chords of
the oriented boundary. Eight independent STEP measurements through the center
give 13.57196689091694 mm. A certified minimum of the native material still
requires the material-domain checks.

All 216 coedge uses have a whole-span bound below the model tolerance of
0.0000001 mm. Of these, 113 have identically zero polynomial discrepancy.
The largest upper bound is 0.000000044105215399041797 mm at face 19,
edge 68. Exact equality remains a distinct native gate.

Run the independent checks with python-flint from the repository root.
The first command reads the retained baseline wall inventory for comparison.
The pair certificates use the control nets directly.

```sh
d=docs/qualification/cad-native-sewn-corners-2026-11-19/planar-terminations
python scripts/verify-corner-wall-normal-cones.py "$d"
python scripts/verify-corner-edge-agreement.py "$d/corner-8.json.gz"
```

## Trimmed faces and local normal directions

The refined check bounds bilinear face projections on their actual UV trims.
For close pairs it subdivides a curved chart (up to 12 binary splits along
each search path), rechecks compatible endpoint normals, and bounds the
distance on each surviving subdomain using exact rational support intervals.
All 1176 pairs are represented in `oriented-wall-refined.json.gz`. The new
lower bound for regular opposing-normal chords is 13.571654413214924 mm.
Faces 7 and 34 determine this bound.

OpenCascade independently intersects a ray through the curved strip with the
exchanged solid. Both hits are inside their faces, satisfy the specified
squared-sine limit, and have opposite outward orientation. The midpoint is in
material. The measured length is 13.571959180999112 mm. The difference from
the oriented-boundary lower bound is about 0.000305 mm. The lower bound and
the measurement belong to the saved native and exchanged models respectively.
Native material-volume qualification remains unresolved.

The normal-cone script uses NumPy to propose directions. Rational arithmetic
checks each accepted direction. To reproduce the STEP measurement, decompress
`corner-8.step.gz` and run `scripts/verify-eight-edge-wall-chords.py` with
the decompressed file using the Python environment with OCP.

The native whole-body audit proves injectivity of all 48 face charts with the
4,096-unit chart budget. Debug and release runs on the saved model produced
identical reports. The grid certificate identifies only the declared pole.
See [native boundary status](native-boundary-status.json).

At edge 68 the strip boundary on face 18 agrees exactly with the stored edge.
The opposing stop boundary on face 19 runs in reverse and differs at both
endpoints. Their distances from the corresponding edge endpoints are about
4.41e-8 mm. The stop construction rounds its two basis directions before
sewing. Exact shared-edge agreement and inter-face contacts remain open.
