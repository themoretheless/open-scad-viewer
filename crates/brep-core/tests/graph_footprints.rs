//! Vertical integrals are analytic on each test rectangle. A matching volume
//! alone is insufficient. Also check the original carrier, incidence, trim
//! agreement and shell decomposition.
use brep_core::{
    Model,
    analysis::mass_properties,
    boolean,
    graph_columns::{GraphBooleanOperation as Op, column_boolean, column_xor, make_column},
};
use nurbs_core::patches::bezier;

const CUT: Op = Op::Difference { minuend: 0 };
const REVERSE: Op = Op::Difference { minuend: 1 };

fn column(x: [f64; 2], y: [f64; 2], bottom: f64, z: impl Fn(f64, f64) -> f64) -> Model {
    let axis = |[a, b]: [f64; 2]| [a, 0.5 * (a + b), b];
    let mut surface = bezier(
        axis(x)
            .into_iter()
            .map(|x| axis(y).into_iter().map(|y| vec![x, y, z(x, y)]).collect())
            .collect(),
        None,
    )
    .unwrap();
    surface.knots_u = vec![-5., -5., -5., 3., 3., 3.];
    surface.knots_v = vec![1., 1., 1., 2., 2., 2.];
    make_column(surface, bottom, 1e-7).unwrap()
}
fn volume(m: &Model, want: f64) {
    if want == 0. {
        assert!(m.is_empty());
        return;
    }
    m.validate_continuous(100_000).unwrap();
    assert!(m.shells.iter().all(|s| s.closed));
    let mass = mass_properties(m, 1e-8, 250_000).unwrap();
    let v = mass.signed_volume_mm3;
    assert!((v - want).abs() < 1e-7, "{v} != {want}");
}
fn check(a: &Model, b: &Model, av: f64, bv: f64, common: f64) {
    let saved = (a.clone(), b.clone());
    for (op, expected) in [
        (Op::Intersection, common),
        (Op::Union, av + bv - common),
        (CUT, av - common),
        (REVERSE, bv - common),
    ] {
        let r = column_boolean(a, b, op).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
        volume(&r, expected);
    }
    let xor = column_xor(a, b).unwrap();
    volume(&xor, av + bv - 2. * common);
    assert_eq!((&saved.0, &saved.1), (a, b));
}

#[test]
fn partial_overlap_keeps_original_charts_and_three_way_vertical_joints() {
    let a = column([0., 2.], [0., 2.], 0., |x, y| 3. + 0.25 * x * y);
    let b = column([3., 1.], [1., 3.], 1., |x, y| 5. + 0.25 * x * y);
    check(&a, &b, 13., 20., 2.5625);
    let union = boolean(&a, &b, "union").unwrap();
    assert_eq!(union.bodies.len(), 1);
    volume(&union, 30.4375);
    for parent in [&a, &b] {
        assert!(
            union
                .faces
                .iter()
                .any(|f| f.surface == parent.faces[0].surface)
        );
    }
    let common = column_boolean(&b, &a, Op::Intersection).unwrap();
    volume(&common, 2.5625);
    assert!(common.faces.iter().any(|f| f.surface == a.faces[0].surface));
}

#[test]
fn through_hole_blind_recess_and_enclosed_curved_cavity_have_distinct_boundaries() {
    let stock = column([0., 4.], [0., 4.], 0., |x, y| 4. + x * y / 16.);
    let cutter = |floor, base| column([1., 3.], [1., 3.], floor, |x, y| base + x * y / 8.);
    let inner = cutter(1., 2.);
    let cavity = column_boolean(&stock, &inner, CUT).unwrap();
    assert_eq!(cavity.bodies.len(), 1);
    assert_eq!(cavity.shells.len(), 2);
    assert_eq!(cavity.bodies[0].inner_shells, [1]);
    volume(&cavity, 62.);
    assert_eq!(cavity.faces.len(), 12);
    brep_core::solid_audit::audit_solid(&cavity).unwrap();
    assert_eq!(column_boolean(&stock, &inner, Op::Union).unwrap(), stock);
    assert_eq!(
        column_boolean(&stock, &inner, Op::Intersection).unwrap(),
        inner
    );
    for (z, want, chi) in [(-1., 51., 0), (2., 59., 2)] {
        let result = column_boolean(&stock, &cutter(z, 6.), CUT).unwrap();
        assert_eq!(result.bodies.len(), 1);
        assert_eq!(result.shells.len(), 1);
        assert!(result.bodies[0].inner_shells.is_empty());
        assert_eq!(
            result.faces.iter().map(|f| f.holes.len()).sum::<usize>(),
            if z < 0. { 2 } else { 1 }
        );
        assert_eq!(
            result.vertices.len() + result.faces.len(),
            result.edges.len() + result.faces.iter().map(|f| f.holes.len()).sum::<usize>() + chi
        );
        volume(&result, want);
    }
}

#[test]
fn opposite_roofs_change_order_along_an_interior_cut() {
    let left = column([0., 3.], [0., 2.], 0., |x, y| 3. + x * y / 4.);
    let right = column([1., 4.], [0., 2.], 0., |x, y| 1. + x + x * y / 4.);
    check(&left, &right, 20.25, 24.75, 13.);
}

#[test]
fn a_floor_crossing_the_opposite_roof_splits_and_rejoins_material() {
    let a = column([0., 2.], [0., 2.], 0., |x, _| 1. + x);
    let b = column([0., 2.], [0., 2.], 2., |x, y| 4. + x * y / 4.);
    check(&a, &b, 8., 9., 1.);
    assert_eq!(column_boolean(&a, &b, Op::Union).unwrap().bodies.len(), 1);
}

#[test]
fn only_a_shared_region_joins_volumes_not_an_edge_or_a_vertex() {
    let a = column([0., 1.], [0., 1.], 0., |x, y| 2. + x * y);
    for (y, z, n) in [(0., 1., 1), (1., 1., 2), (1., 3., 2), (0., 4., 2)] {
        let b = column([1., 2.], [y, y + 1.], z, |x, y| z + 1. + x * y);
        let union = column_boolean(&a, &b, Op::Union).unwrap();
        assert_eq!(union.bodies.len(), n);
        assert!(column_boolean(&a, &b, Op::Intersection).unwrap().is_empty());
        volume(&union, 2.25 + 1. + 1.5 * (y + 0.5));
    }
}

#[test]
fn cuts_through_the_whole_width_separate_two_material_components() {
    let a = column([0., 4.], [0., 2.], 0., |x, y| 2. + x * y / 4.);
    let b = column([1., 3.], [-1., 3.], -1., |_, _| 7.);
    let result = column_boolean(&a, &b, CUT).unwrap();
    assert_eq!(result.bodies.len(), 2);
    volume(&result, 10.);
    let mut forged = a.clone();
    forged.shells[0].faces[2].reversed ^= true;
    assert!(column_boolean(&forged, &b, Op::Union).is_err());
}

#[test]
fn the_four_corners_do_not_prove_a_curved_cavity_is_inside() {
    let stock = column([0., 4.], [0., 4.], 0., |x, y| 4. + x * y / 16.);
    let base = column([1., 3.], [1., 3.], 1., |x, y| 2. + x * y / 8.);
    let mut roof = base.faces[0].surface.clone();
    // Zero on all four edges of the inner chart, +3 mm at the centre.
    roof.control_points[1][1][2] += 12.;
    let bulge = make_column(roof, 1., 1e-7).unwrap();
    assert_eq!(base.vertices, bulge.vertices);
    let forged = brep_core::imprint_pipeline::cavity(&stock, &bulge, 1e-7).unwrap();
    assert!(brep_core::solid_audit::audit_solid(&forged).is_err());
    assert!(column_boolean(&stock, &bulge, CUT).is_err());
    let flush = column([1., 3.], [1., 3.], 0., |_, _| 2.);
    let forged = brep_core::imprint_pipeline::cavity(&stock, &flush, 1e-7).unwrap();
    assert!(brep_core::solid_audit::audit_solid(&forged).is_err());
}
