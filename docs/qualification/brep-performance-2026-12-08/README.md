# B-rep performance: point-only sampling and validate-once mass properties

Date: 2026-12-08. Host: Apple M4 Max, macOS 27.3, nightly Rust. Measurements
are local development evidence, not a hosted-CI claim.

Status: native performance evidence complete. Qualified WASM/distribution
rebuild is tracked separately and is not claimed here.

## Scope

1. `Model::validate` for the canonical gear fixtures (12/32/60 teeth), via
   `cargo run --release -p brep-core --example bench_validation`.
2. `analysis::mass_properties` for a 32-tooth herringbone gear and a box.

The optimization reuses validate-once curve/surface samplers and adds
point-only / first-derivative-only NURBS evaluation paths. Every returned
value is covered by bit-identity tests against the full evaluation path:

- `crates/nurbs-geometry/src/tests/curve.rs`
- `crates/nurbs-geometry/src/surface/numeric_tests.rs`

## Validation

Command:

```sh
cargo run --release -p brep-core --example bench_validation -- --profile quick
```

Five alternating baseline/optimized runs, median rbench wall per case:

| fixture | before | after | speedup |
|---|---:|---:|---:|
| 12 teeth | 3.2107 ms | 1.4341 ms | 2.24x |
| 32 teeth | 8.6345 ms | 3.9003 ms | 2.21x |
| 60 teeth | 12.0170 ms | 5.2641 ms | 2.28x |

The baseline binary was built from the commit before
`perf(brep): validate-once mass properties and cached edge validation samples`;
the optimized binary contains the point-only path, cached edge samples and
validate-once mass-property samplers.

### Follow-up: shared UV endpoint cache (2026-12-09)

Sampled validation evaluates the same surface point twice at every shared
coedge endpoint. `model_validation` now reuses the last exact (bit-identical)
UV image within one face. Command and profile are the same as above; eight
alternating baseline/optimized quick runs (median wall):

| fixture | before | after | speedup |
|---|---:|---:|---:|
| 12 teeth | 1.410 ms | 1.356 ms | 3.9% |
| 32 teeth | 3.804 ms | 3.691 ms | 3.0% |
| 60 teeth | 5.166 ms | 5.036 ms | 2.5% |

The cache is per validated surface and only hits when both UV coordinates are
bit-identical, so it cannot bridge distinct pcurve endpoints or surfaces.

## Mass properties

Reproducible benchmark:

```sh
cargo run --release -p brep-core --example bench_mass_properties -- --profile quick
```

A quick run on 2026-12-09 measured 69.2 ms (gear, 32 teeth) and 0.220 ms
(box) p50 wall under mixed host load.

Historical local A/B probe, three alternating runs, p50 wall:

| case | before | after | speedup |
|---|---:|---:|---:|
| gear, 32 teeth | 197.0 ms | 69.5 ms | 2.84x |
| box | 0.41 ms | 0.22 ms | 1.85x |

A follow-up removed a per-quadrature-node `Vec` allocation in `face_integral`
and hoisted face/coedge invariants. Alternating old/new probe runs measured
69.98 ms -> 68.4 ms p50 for the gear fixture (~2.3% additional gain).

## Caveats

- The host ran other workloads during parts of the session; baseline and
  optimized binaries were alternated to reduce drift, but these are not
  isolated-machine numbers.
- The mass table above comes from the historical A/B probe. The checked-in
  `bench_mass_properties` example is the reproducible target for future
  regression measurements; its absolute numbers drift with host load and
  unrelated evaluator changes, so compare same-machine revisions only.
- No WASM/qualified-distribution artifact was rebuilt in this change.
