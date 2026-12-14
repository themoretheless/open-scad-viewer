//! Render the retained Boolean, including all hole edges and coplanar cuts,
//! without replacing the product by a CSG triangulation of its operands.
use brep_core::{
    Model,
    graph_columns::{GraphBooleanOperation as Op, column_boolean, make_column},
};
use geometry_bridge::brep;
use nurbs_core::patches::bezier;

fn column(x: [f64; 2], y: [f64; 2], bottom: f64, top: f64, slope: f64) -> Model {
    let axis = |[a, b]: [f64; 2]| [a, (a + b) / 2., b];
    let patch = bezier(
        axis(x)
            .into_iter()
            .map(|x| {
                axis(y)
                    .into_iter()
                    .map(|y| vec![x, y, top + slope * x * y])
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap();
    make_column(patch, bottom, 1e-7).unwrap()
}

#[test]
fn holes_cavities_and_blind_cuts_remain_manifold_at_each_level() {
    let first = column([0., 4.], [0., 4.], 0., 4., 1. / 16.);
    let mut failures = vec![];
    for (bottom, top) in [(1., 2.), (-1., 6.), (2., 6.)] {
        let second = column([1., 3.], [1., 3.], bottom, top, 1. / 8.);
        let m = column_boolean(&first, &second, Op::Difference { minuend: 0 }).unwrap();
        for n in [2, 3, 4, 5, 8, 12] {
            match brep::nurbs(&m, n) {
                Ok(t) => {
                    assert!(t.built.report.closed);
                    assert_eq!(t.built.report.degenerate_triangles, 0);
                    assert_eq!(t.built.report.non_manifold_edges, 0);
                    assert_eq!(t.built.report.orientation_conflicts, 0);
                    assert_eq!(
                        t.face_ids
                            .iter()
                            .collect::<std::collections::BTreeSet<_>>()
                            .len(),
                        m.faces.len()
                    );
                }
                Err(e) => failures.push((bottom, n, e.message)),
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn asymmetric_and_differently_partitioned_sides_keep_all_boundary_samples() {
    let a = column([0., 4.], [0., 4.], 0., 4., 1. / 16.);
    for (x, y) in [
        ([0.5, 2.], [1., 2.5]),
        ([2., 5.], [1., 2.]),
        ([-1., 2.], [0., 3.]),
    ] {
        let b = column(x, y, 2., 6., 1. / 8.);
        for op in [
            Op::Intersection,
            Op::Union,
            Op::Difference { minuend: 0 },
            Op::Difference { minuend: 1 },
        ] {
            let m = column_boolean(&a, &b, op).unwrap();
            for n in [3, 6, 8] {
                let t =
                    brep::nurbs(&m, n).unwrap_or_else(|e| panic!("{x:?} {y:?} {op:?} {n}: {e:?}"));
                assert!(t.built.report.closed);
                assert_eq!(t.built.report.orientation_conflicts, 0);
            }
        }
    }
}

#[test]
fn directed_pcurve_subranges_are_sampled_on_the_authored_face() {
    let mut m = column([0., 4.], [0., 4.], 0., 4., 1. / 16.);
    let expected = brep::nurbs(&m, 8).unwrap();
    let domains = m.edges.iter().map(|e| e.curve.domain()).collect::<Vec<_>>();
    for wire in &mut m.loops {
        for (j, c) in wire.coedges.iter_mut().enumerate() {
            let p = &c.pcurve;
            assert_eq!(p.degree, 1);
            let mut extended = p.clone();
            let at = |t: f64| {
                p.control_points[0]
                    .iter()
                    .zip(&p.control_points[1])
                    .map(|(a, b)| a + (b - a) * t)
                    .collect()
            };
            extended.control_points = vec![at(-1.), at(3.)];
            extended.knots = vec![2., 2., 6., 6.];
            let range = if j % 2 == 0 {
                [3., 4.]
            } else {
                extended.control_points.reverse();
                [5., 4.]
            };
            *c = brep_core::Coedge::new(c.edge, c.reversed, extended)
                .with_trim(brep_topology::CoedgeTrim {
                    curve_parameter: domains[c.edge],
                    pcurve_parameter: range,
                    periodic_lift: [[0; 2]; 2],
                })
                .unwrap();
        }
    }
    let t = brep::nurbs(&m, 8).unwrap();
    assert_eq!(t.built.mesh.indices, expected.built.mesh.indices);
    assert_eq!(t.built.mesh.positions, expected.built.mesh.positions);
    let c = &m.loops[0].coedges[0];
    for x in [-1., 1.01, f64::NAN] {
        assert!(m.coedge_uv_sampler(c).unwrap()(x).is_err());
    }
}
