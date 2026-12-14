use nurbs_core::{
    surface::{Axis, Surface},
    surface_edit,
    surface_injectivity::{certify_nurbs_uv_equivalence, compare_parameterizations},
};

fn graph() -> Surface {
    let mut s = nurbs_core::patches::plane([0.; 3], [2., 0., 0.], [0., 4., 0.]).unwrap();
    s.control_points[1][1][2] = 1.;
    s
}

#[test]
fn scaled_offset_transposed_reversed_clocks_compare_in_their_natural_units() {
    let mut a = graph();
    a.knots_u = vec![-4., -4., 2., 2.];
    a.knots_v = vec![1., 1., 5., 5.];
    for transpose in [false, true] {
        for reverse_u in [false, true] {
            for reverse_v in [false, true] {
                let mut b = a.clone();
                if reverse_u {
                    b = surface_edit::reverse(&b, Axis::U).unwrap();
                }
                if reverse_v {
                    b = surface_edit::reverse(&b, Axis::V).unwrap();
                }
                if transpose {
                    b = surface_edit::transpose(&b).unwrap();
                }
                b.knots_u = vec![10., 10., 42., 42.];
                b.knots_v = vec![-3., -3., -2., -2.];
                b.weights.iter_mut().flatten().for_each(|w| *w *= 3.);
                let mapping = certify_nurbs_uv_equivalence(&a, &b).unwrap();
                assert_eq!(
                    (mapping.transpose, mapping.reverse_u, mapping.reverse_v),
                    (transpose, reverse_u, reverse_v)
                );
                assert_eq!(mapping.opposite_normals, transpose ^ reverse_u ^ reverse_v);
                for p in [[-4., 1.], [2., 5.], [-2.5, 3.5], [0.5, 2.]] {
                    let q = mapping.first_to_second(&a, &b, p);
                    assert_eq!(mapping.second_to_first(&b, &a, q), p);
                    assert_eq!(
                        a.evaluate(p[0], p[1]).unwrap().point,
                        b.evaluate(q[0], q[1]).unwrap().point
                    );
                }
            }
        }
    }
}

#[test]
fn normalized_rounded_weights_and_knots_are_not_proof_of_equality() {
    let mut a = graph();
    a.weights = vec![vec![3., 3.], vec![3., 1.]];
    let mut b = graph();
    b.weights[1][1] = 1. / 3.;
    assert!(certify_nurbs_uv_equivalence(&a, &b).is_none());
    let mut a = surface_edit::insert(&graph(), Axis::U, 0.25, 1).unwrap();
    let mut b = a.clone();
    a.knots_u = vec![0., 0., 1., 3., 3.];
    b.knots_u = vec![0., 0., 1. / 3., 1., 1.];
    assert!(certify_nurbs_uv_equivalence(&a, &b).is_none());
}

#[test]
fn different_degrees_and_knot_grids_require_all_original_cells() {
    let a = graph();
    let elevated = surface_edit::elevate(&a, Axis::V, 2).unwrap();
    let mut b = surface_edit::insert(&elevated, Axis::U, 0.25, 1).unwrap();
    b.knots_u = vec![-4., -4., -2., 4., 4.];
    b.knots_v = vec![10., 10., 10., 20., 20., 20.];
    let report = compare_parameterizations(&a, &b, 100000, 1000000).unwrap();
    assert!(report.cells > 0 && report.exact_work > 0);
    let map = report.mapping.unwrap();
    assert_eq!(map.second_to_first(&b, &a, [-2., 17.5]), [0.25, 0.75]);
    for (cells, work) in [(0, 1000000), (100000, 0)] {
        let report = compare_parameterizations(&a, &b, cells, work).unwrap();
        assert!(report.mapping.is_none());
        assert!(report.cells <= cells && report.exact_work <= work);
    }
    b.control_points[1][1][2] = b.control_points[1][1][2].next_up();
    assert!(certify_nurbs_uv_equivalence(&a, &b).is_none());
}
