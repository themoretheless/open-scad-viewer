use super::*;
use crate::{analysis::mass_properties, cuboid, torus, transform};
use std::f64::consts::PI;

fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-6, 1_000_000)
        .unwrap()
        .signed_volume_mm3
}
fn placed(m: &Model) -> Model {
    transform::affine(
        m,
        [
            [0.6, 0., 0.8, 13.],
            [0.8, 0., -0.6, 23.],
            [0., 1., 0., -49.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
fn check(a: &Model, b: &Model, op: &str, expected: f64) -> Model {
    let out = boolean(a, b, op)
        .unwrap_or_else(|e| panic!("{op}: {e:?}"))
        .expect("seam cut");
    out.validate_continuous(100_000).unwrap();
    assert!(out.shells.iter().all(|s| s.closed));
    assert_eq!(out.tolerance_mm, a.tolerance_mm.max(b.tolerance_mm));
    let v = volume(&out);
    assert!((v - expected).abs() < 1e-6, "{op}: {v} vs {expected}");
    out
}
#[test]
fn corner_preserves_the_original_arcs_and_material_for_every_operation() {
    let t = torus(4., 1.).unwrap();
    let b = cuboid([0.; 3], [10.; 3]).unwrap();
    let v = PI * PI;
    let common = check(&b, &t, "intersection", v);
    assert_eq!(common.bodies.len(), 1);
    assert_eq!(common.faces.len(), 5);
    assert_eq!(
        common
            .faces
            .iter()
            .filter(|f| t.faces.iter().any(|source| source.surface == f.surface))
            .count(),
        2
    );
    assert!(
        common
            .edges
            .iter()
            .filter(|e| e.curve.degree > 1)
            .all(|e| t.edges.iter().any(|orig| orig.curve == e.curve))
    );
    check(&t, &b, "difference", 7. * v);
    check(&b, &t, "difference", 1000. - v);
    check(&b, &t, "union", 1000. + 7. * v);
    let xor = check(&t, &b, "xor", 1000. + 6. * v);
    assert_eq!(xor.bodies.len(), 2);
}
#[test]
fn axis_cut_makes_two_disks_and_equator_keeps_the_hole() {
    let t = torus(4., 1.).unwrap();
    let b = cuboid([0., -10., -10.], [10.; 3]).unwrap();
    let half = check(&t, &b, "intersection", 4. * PI * PI);
    assert_eq!(half.faces.len(), 10);
    let b = cuboid([-10., -10., 0.], [10.; 3]).unwrap();
    let annulus = check(&b, &t, "intersection", 4. * PI * PI);
    assert_eq!(annulus.faces.len(), 9);
    assert_eq!(
        annulus.faces.iter().map(|f| f.holes.len()).sum::<usize>(),
        1
    );
    check(&t, &b, "union", 4000. + 4. * PI * PI);
}
#[test]
fn rigid_placements_and_negative_octants() {
    let t = placed(&torus(4., 1.).unwrap());
    for (lo, hi, slices) in [
        ([-10.; 3], [0.; 3], 8.),
        ([-10., 0., -10.], [0., 10., 10.], 4.),
        ([-10., 0., 0.], [10.; 3], 4.),
        ([-10., -10., -10.], [10., 10., 0.], 2.),
    ] {
        let b = placed(&cuboid(lo, hi).unwrap());
        check(&b, &t, "intersection", 8. * PI * PI / slices);
    }
}
#[test]
fn offset_near_aligned_tangent_or_crossed_interiors_are_not_seams() {
    let t = torus(4., 1.).unwrap();
    for x in [-1e-9, 1e-9, 0.1, 3., 4., 5., 6.] {
        let b = cuboid([x, 0., 0.], [10.; 3]).unwrap();
        assert!(boolean(&b, &t, "union").unwrap().is_none(), "{x}");
    }
}
