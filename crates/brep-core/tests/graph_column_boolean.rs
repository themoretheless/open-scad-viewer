use brep_core::{
    Model,
    analysis::mass_properties,
    boolean,
    graph_columns::{GraphBooleanOperation as Op, column_boolean, make_column},
};
use nurbs_core::{patches::bezier, surface::Surface};

const CUT: Op = Op::Difference { minuend: 0 };
const REVERSE_CUT: Op = Op::Difference { minuend: 1 };
fn graph(z: impl Fn(usize, usize) -> f64) -> Surface {
    bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64 / 2., j as f64 / 2., z(i, j)])
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn column(height: f64, floor: f64) -> Model {
    make_column(graph(|i, j| height + (i * j) as f64 / 16.), floor, 1e-7).unwrap()
}
fn volume(m: &Model) -> f64 {
    if m.is_empty() {
        return 0.;
    }
    m.validate_continuous(100_000).unwrap();
    assert!(m.shells.iter().all(|s| s.closed));
    mass_properties(m, 1e-8, 100_000).unwrap().signed_volume_mm3
}
fn expect_volume(m: &Model, v: f64) {
    let got = volume(m);
    assert!((got - v).abs() < 2e-8, "got {got} instead of {v}");
}
#[test]
fn unequal_bases_can_leave_two_disconnected_difference_components() {
    let a = column(2., 0.);
    let b = column(1., 0.25);
    let saved = (a.clone(), b.clone());
    assert_eq!(column_boolean(&a, &b, Op::Union).unwrap(), a);
    assert_eq!(column_boolean(&a, &b, Op::Intersection).unwrap(), b);
    let r = column_boolean(&a, &b, CUT).unwrap();
    assert_eq!((r.bodies.len(), r.shells.len(), r.faces.len()), (2, 2, 12));
    expect_volume(&r, 1.25);
    assert!(column_boolean(&a, &b, REVERSE_CUT).unwrap().is_empty());
    assert_eq!(saved, (a, b));
}

#[test]
fn staggered_bases_preserve_the_four_material_intervals_and_volume_identity() {
    let a = column(1., 0.);
    let b = column(2., 0.25);
    for (op, v) in [
        (Op::Union, 2.0625),
        (Op::Intersection, 0.8125),
        (CUT, 0.25),
        (REVERSE_CUT, 1.),
    ] {
        let result = column_boolean(&a, &b, op).unwrap();
        expect_volume(&result, v);
        assert_eq!(result.bodies.len(), 1);
    }
}
#[test]
fn separated_columns_have_no_spurious_wall_between_the_roofs() {
    let a = column(1., 0.);
    let b = column(2., 1.5);
    let union = column_boolean(&a, &b, Op::Union).unwrap();
    expect_volume(&union, 1.625);
    assert_eq!(union.bodies.len(), 2);
    assert!(column_boolean(&a, &b, Op::Intersection).unwrap().is_empty());
    assert_eq!(column_boolean(&a, &b, CUT).unwrap(), a);
    assert_eq!(column_boolean(&a, &b, REVERSE_CUT).unwrap(), b);
}

#[test]
fn ordinary_boolean_routes_a_separated_roof_difference_without_losing_the_source_surfaces() {
    let a = column(2., 0.);
    let b = column(1., 0.);
    let slab = boolean(&a, &b, "difference").unwrap();
    expect_volume(&slab, 1.);
    for input in [&a, &b] {
        assert!(
            slab.faces
                .iter()
                .any(|f| f.surface == input.faces[0].surface)
        );
    }
}

#[test]
fn elliptic_cut_handles_lens_annulus_and_both_envelopes() {
    let k = [0.25, -0.25, 0.25];
    let a = make_column(graph(|i, j| 2. + k[i] + k[j] - 0.0625), 0., 1e-7).unwrap();
    let b = make_column(graph(|_, _| 2.), 0., 1e-7).unwrap();
    // Integral of r^2 - x^2 - y^2 over the disk of radius 1/4.
    let lens = std::f64::consts::PI / 512.;
    for (op, v) in [
        (Op::Union, 2. + 1. / 6. - 0.0625 + lens),
        (Op::Intersection, 2. - lens),
        (CUT, 1. / 6. - 0.0625 + lens),
        (REVERSE_CUT, lens),
    ] {
        let r = column_boolean(&a, &b, op).unwrap();
        assert_eq!(r.bodies.len(), 1);
        expect_volume(&r, v);
    }
}

#[test]
fn no_positive_separation_or_forged_source_may_authorize_a_slab() {
    let a = column(2., 0.);
    let tiny = column(2. - 1e-9, 0.);
    assert!(column_boolean(&a, &tiny, CUT).is_err());
    let mut b = column(1., 0.);
    b.shells[0].faces[1].reversed = true;
    assert!(column_boolean(&a, &b, CUT).is_err());
    assert!(column_boolean(&a, &a, Op::Difference { minuend: 2 }).is_err());
}

#[test]
fn exclusive_parts_share_only_contact_rims_without_fusing_their_shells() {
    use brep_core::graph_columns::column_xor;
    let a = column(1., 0.);
    let b = column(2., 0.25);
    let saved = (a.clone(), b.clone());
    for (first, second) in [(&a, &b), (&b, &a)] {
        let result = column_xor(first, second).unwrap();
        assert_eq!((result.bodies.len(), result.shells.len()), (2, 2));
        expect_volume(&result, 1.25);
        expect_volume(&boolean(first, second, "xor").unwrap(), 1.25);
    }
    assert!(column_xor(&a, &a).unwrap().is_empty());
    assert_eq!(saved, (a, b));

    let k = [0.25, -0.25, 0.25];
    let curved = make_column(graph(|i, j| 2. + k[i] + k[j] - 0.0625), 0., 1e-7).unwrap();
    let level = make_column(graph(|_, _| 2.), 0., 1e-7).unwrap();
    let cut = column_xor(&curved, &level).unwrap();
    assert_eq!(cut.bodies.len(), 2);
    expect_volume(&cut, 1. / 6. - 0.0625 + std::f64::consts::PI / 256.);
}

#[test]
fn public_boolean_preserves_the_tolerance_of_flat_bilinear_columns() {
    let roof = bezier(
        vec![
            vec![vec![0., 0., 2.], vec![0., 3., 2.]],
            vec![vec![3., 0., 2.], vec![3., 3., 2.]],
        ],
        None,
    )
    .unwrap();
    let a = make_column(roof.clone(), -2., 1e-6).unwrap();
    let b = make_column(roof, 0., 1e-6).unwrap();
    for (op, want) in [
        ("intersection", 18.),
        ("difference", 18.),
        ("union", 36.),
        ("xor", 18.),
    ] {
        let model = boolean(&a, &b, op).unwrap();
        assert_eq!(model.tolerance_mm, a.tolerance_mm);
        expect_volume(&model, want);
    }
    assert!(boolean(&b, &a, "difference").unwrap().is_empty());
}
