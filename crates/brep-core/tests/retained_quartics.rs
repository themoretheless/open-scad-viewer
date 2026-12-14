//! Call the public core entry point directly. A bridge-only implementation
//! cannot pass these closed shell and material balance checks.
use brep_core::{Model, analysis::mass_properties, analytic, boolean, transform};

fn place(m: &Model, [x, y, z]: [f64; 3]) -> Model {
    transform::affine(
        m,
        [
            [1., 0., 0., x],
            [0., 1., 0., y],
            [0., 0., 1., z],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
fn checked(a: &Model, b: &Model, op: &str) -> Model {
    let result = boolean(a, b, op).unwrap_or_else(|e| panic!("{op}: {e:?}"));
    result.validate().unwrap();
    // Fitted curves and both UV uses share non-dyadic knot clocks. A full
    // physical trim must fit the same cell budget as the implicit interval.
    result.validate_continuous(4096).unwrap();
    assert_eq!(result.bodies.len(), 1);
    assert!(result.shells.iter().all(|s| s.closed));
    let initial = a.tolerance_mm.max(b.tolerance_mm);
    assert!(result.tolerance_mm >= initial && result.tolerance_mm <= 10. * initial);
    result
}
fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-5, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}
#[test]
fn off_axis_sphere_torus_union_uses_the_native_tolerance_contract() {
    let a = analytic::torus(3., 1.).unwrap();
    let b = place(&analytic::sphere(1.).unwrap(), [3.5, 0.4, 0.3]);
    let result = checked(&a, &b, "union");
    assert!(result.faces.len() > 16);
    assert!(volume(&result) > volume(&a));
}
#[test]
fn reversed_subtraction_retains_the_requested_material() {
    let a = analytic::torus(3., 1.).unwrap();
    let b = place(&analytic::sphere(1.).unwrap(), [4.5, 0., 0.]);
    let common = volume(&checked(&a, &b, "intersection"));
    assert!(common > 0. && common < volume(&b));
    for (x, y) in [(&a, &b), (&b, &a)] {
        let rest = volume(&checked(x, y, "difference"));
        assert!((volume(x) - rest - common).abs() < 5e-4);
    }
}
