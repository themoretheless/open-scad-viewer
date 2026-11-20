# Native sewn corner STEP checks

The cyclic fan fixture uses distinct edge radii. Each file comes from the
closed body returned by `sew_corner_candidate`, including the retained faces,
fillet strips, planar stops and central panels.

From the repository root, use an empty output directory and a Python
environment with OCP installed.

```sh
d=$(mktemp -d)
CAD_SEWN_CORNER_OUTPUT="$d" cargo test --manifest-path crates/Cargo.toml \
  -p brep-core --test contact_topology cyclic_fans_preserve_five_six_and_eight_independent_radii
for arms in 5 6 8; do
  cargo run --manifest-path crates/Cargo.toml -p cad-step --example export_saved_model \
    -- "$d/corner-$arms.json" "$d/corner-$arms.step" || exit 1
  python scripts/verify-sewn-corner-step.py "$d/corner-$arms.step" "$arms" || exit 1
done
```

The reader checks one valid solid, one closed shell, the expected face count,
positive enclosed volume and numerical interferences through face/face.
Curvature, minimum wall thickness and G2 continuity require separate checks.

The additional `corner-8-saved-panels` result replays three archived
curvature-qualified control nets onto their exact original carriers in the
native body before STEP serialization. All sixteen original center nets
are matched. The model keeps its native loops and edges. To reproduce this
separate result after generating the native fixture:

```sh
python scripts/replay-eight-edge-panels.py "$d/corner-8.json" \
  docs/qualification/cad-eight-edge-curvature-2026-11-19/control-nets.json.gz "$d/replay.json"
cargo run --manifest-path crates/Cargo.toml -p cad-step --example export_saved_model \
  -- "$d/replay.json" "$d/replay.step"
python scripts/verify-sewn-corner-step.py "$d/replay.step" 8
```

The historical unrelaxed eight-edge candidate exceeds the curvature limit.
The current native builder adjusts the interior poles automatically. The
`automatic-eight-edge` folder contains its sewn native model, STEP export and
independent results. The native run for this fixture passes the original pole
and seam checks and enforces the 10/mm regression limit at the former peaks.

With python-flint installed, run each continuous check on the same native model:

```sh
python scripts/verify-eight-edge-panel-curvature.py --native-model "$d/corner-8.json"
python scripts/verify-eight-edge-spokes.py --native-model "$d/corner-8.json"
python scripts/verify-eight-edge-outer-rim.py --native-model "$d/corner-8.json"
```

These checks cover the sixteen center panels, internal spokes and outer rims
of this fixture. The planar stops still have sharp shoulders. Minimum wall
thickness, general edge geometry, and interactive performance remain open.
