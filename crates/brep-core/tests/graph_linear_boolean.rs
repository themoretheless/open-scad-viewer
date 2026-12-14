use brep_core::{
    Model,
    analysis::mass_properties,
    graph_columns::{GraphBooleanOperation as Op, column_boolean, make_column},
};
use nurbs_core::{surface::Axis, surface_edit::reverse};
fn pair(f: impl Fn(usize, usize) -> f64, flip: bool) -> [Model; 2] {
    [true, false].map(|first| {
        let mut s = nurbs_core::patches::bezier(
            (0..3)
                .map(|i| {
                    (0..3)
                        .map(|j| {
                            vec![
                                i as f64 / 2.,
                                j as f64 / 2.,
                                2. + (i * j) as f64 / 16. + if first { f(i, j) } else { 0. },
                            ]
                        })
                        .collect()
                })
                .collect(),
            None,
        )
        .unwrap();
        if flip && !first {
            s = reverse(&s, Axis::V).unwrap();
            s.knots_u = vec![-2., -2., -2., 6., 6., 6.];
        }
        make_column(s, 0., 1e-7).unwrap()
    })
}
fn check(a: &Model, b: &Model, op: Op, n: usize, v: f64) -> Model {
    let m = column_boolean(a, b, op).unwrap();
    assert_eq!(m.bodies.len(), n);
    m.validate_continuous(100000).unwrap();
    if n > 0 {
        let mass = mass_properties(&m, 1e-9, 1_000_000).unwrap();
        let error = (mass.signed_volume_mm3 - v).abs();
        assert!(error < 1e-9, "{op:?}: {} vs {v}", mass.signed_volume_mm3);
        assert!(m.shells.iter().all(|s| s.closed));
    }
    m
}
const FIRST: Op = Op::Difference { minuend: 0 };
const SECOND: Op = Op::Difference { minuend: 1 };
#[test]
fn transverse_diagonal_with_a_common_curved_term_and_opposite_native_clock() {
    for flip in [true, false] {
        let [a, b] = pair(|i, j| (i + j) as f64 / 2. - 1., flip);
        let original = (a.clone(), b.clone());
        let u = check(&a, &b, Op::Union, 1, 2.0625 + 1. / 6.);
        check(&a, &b, Op::Intersection, 1, 2.0625 - 1. / 6.);
        check(&a, &b, FIRST, 1, 1. / 6.);
        check(&a, &b, SECOND, 1, 1. / 6.);
        for source in [&a, &b] {
            assert!(
                u.faces
                    .iter()
                    .any(|face| face.surface == source.faces[0].surface)
            );
        }
        assert_eq!(original, (a, b));
    }
}
#[test]
fn two_parallel_seams_do_not_merge_different_arcs_with_the_same_endpoints() {
    let [a, b] = pair(|i, _| [0.1875, -0.3125, 0.1875][i], false);
    check(&a, &b, Op::Union, 1, 2.0625 + 1. / 24.);
    check(&a, &b, Op::Intersection, 1, 2.0625 - 1. / 48.);
    check(&a, &b, FIRST, 2, 1. / 24.);
    check(&a, &b, SECOND, 1, 1. / 48.);
}
#[test]
fn crossing_saddle_lines_do_not_fuse_diagonally_incident_cells() {
    let [a, b] = pair(|i, j| (i as f64 - 1.) * (j as f64 - 1.) / 4., false);
    check(&a, &b, Op::Union, 1, 2.0625 + 1. / 32.);
    check(&a, &b, Op::Intersection, 1, 2.0625 - 1. / 32.);
    check(&a, &b, FIRST, 2, 1. / 32.);
    check(&a, &b, SECOND, 2, 1. / 32.);
}
#[test]
fn non_binary_intersection_vertex_is_shared_by_its_supports_and_side_wall() {
    let [a, b] = pair(|i, j| 1.5 * (i as f64) + j as f64 - 1., false);
    let result = check(&a, &b, SECOND, 1, 1. / 36.);
    assert_eq!(
        result
            .vertices
            .iter()
            .filter(|v| v.point[0] == 1. / 3. && v.point[1] == 0.)
            .count(),
        1
    );
}
#[test]
fn a_double_contact_separates_difference_interiors_without_selecting_the_wrong_roof() {
    let [a, b] = pair(|i, _| [0.25, -0.25, 0.25][i], false);
    check(&a, &b, Op::Union, 1, 2.0625 + 1. / 12.);
    check(&a, &b, Op::Intersection, 1, 2.0625);
    check(&a, &b, FIRST, 2, 1. / 12.);
    check(&a, &b, SECOND, 0, 0.);
}

#[test]
fn four_seams_isolate_a_middle_cell_and_four_disjoint_corner_interiors() {
    // The two positive intervals of (x-1/4)(x-3/4) integrate to 1/24
    // together. The middle interval integrates to -1/48.
    let z = [0.1875, -0.3125, 0.1875];
    let [a, b] = pair(|i, j| z[i] * z[j], false);
    check(&a, &b, Op::Union, 1, 2.0625 + 5. / 2304.);
    check(&a, &b, Op::Intersection, 1, 2.0625 - 1. / 576.);
    check(&a, &b, FIRST, 5, 5. / 2304.);
    check(&a, &b, SECOND, 4, 1. / 576.);
}

fn open_check([a, b]: [Model; 2], components: [usize; 2], positive: f64, negative: f64) {
    let joined = check(&a, &b, Op::Union, 1, 2.0625 + positive);
    let common = check(&a, &b, Op::Intersection, 1, 2.0625 - negative);
    let first = check(&a, &b, FIRST, components[0], positive);
    let second = check(&a, &b, SECOND, components[1], negative);
    for model in [&joined, &common, &first, &second] {
        assert!(
            model
                .loops
                .iter()
                .flat_map(|wire| &wire.coedges)
                .any(|c| c.pcurve.degree == 2)
        );
    }
}

#[test]
fn open_parabola_can_leave_a_corner_tangentially() {
    let pair = pair(|i, j| [0., 0., 1.][i] - j as f64 / 2., false);
    open_check(pair, [1, 1], 1. / 10., 4. / 15.);
}

#[test]
fn open_hyperbola_with_exact_rational_pcurves() {
    let pair = pair(|i, j| (i * j) as f64 / 4. - 0.25, false);
    let part = 3. / 64. + 4f64.ln() / 32.;
    open_check(pair, [1, 1], part, part);
}

#[test]
fn open_quarter_circle_intersection_and_complement() {
    let s = [0., 0., 1.];
    let pair = pair(|i, j| s[i] + s[j] - 0.25, false);
    let negative = std::f64::consts::PI / 128.;
    open_check(pair, [1, 1], 5. / 12. + negative, negative);
}

#[test]
fn open_four_disconnected_corner_pieces_keep_their_rational_seams() {
    let k = [0.25, -0.25, 0.25];
    let pair = pair(|i, j| k[i] + k[j] - 0.3125, false);
    let r2 = 0.3125_f64;
    let primitive = |x: f64| {
        let h = (r2 - x * x).sqrt();
        let arc = x * h * (5. * r2 - 2. * x * x) / 8. + 3. * r2 * r2 * (x / r2.sqrt()).asin() / 8.;
        x.powi(3) / 6. - r2 * x / 2. + x / 24. + 2. * arc / 3.
    };
    let positive = 4. * (primitive(0.5) - primitive(0.25));
    open_check(pair, [4, 1], positive, positive + 0.3125 - 1. / 6.);
}
