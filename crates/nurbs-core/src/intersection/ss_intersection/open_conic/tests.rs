use super::*;
use crate::surface::Axis;

fn pair(f: impl Fn(usize, usize) -> f64) -> [Surface; 2] {
    [true, false].map(|top| {
        crate::patches::bezier(
            (0..3)
                .map(|i| {
                    (0..3)
                        .map(|j| {
                            let h = 1.
                                + (i * j) as f64 / 16.
                                + if i == 2 && j == 2 { 0.25 } else { 0. };
                            vec![
                                i as f64 / 2.,
                                j as f64 / 2.,
                                h + if top { f(i, j) } else { 0. },
                            ]
                        })
                        .collect()
                })
                .collect(),
            None,
        )
        .unwrap()
    })
}
fn qualify([a, b]: &[Surface; 2]) -> Result<OpenGraphConic> {
    qualify_open_graph_conic(
        a,
        b,
        GraphCurveTolerances {
            world: 1e-9,
            uv: 1e-11,
        },
        QuadraticGraphSSLimits {
            max_operations: 4096,
        },
        Default::default(),
    )
}
fn check(pair: &[Surface; 2], n: usize) {
    let r = qualify(pair).unwrap();
    assert_eq!(r.branches.len(), n);
    assert_eq!(r.vertices.len(), r.edges.len() + n);
    for branch in &r.branches {
        assert!(!branch.closed);
        for ij in branch.edges.windows(2) {
            assert_eq!(r.endpoints[ij[0]][1], r.endpoints[ij[1]][0]);
        }
    }
    for edge in &r.edges {
        for k in 0..=24 {
            let t = k as f64 / 24.;
            let p = edge.world.evaluate(t).unwrap().point;
            for (s, uv) in pair.iter().zip(&edge.pcurves) {
                let st = uv.evaluate(t).unwrap().point;
                let x = s.evaluate(st[0], st[1]).unwrap().point;
                for axis in 0..3 {
                    assert!((p[axis] - x[axis]).abs() < 1e-12);
                }
            }
        }
    }
}
const X2: [f64; 3] = [0., 0., 1.];
const CENTERED: [f64; 3] = [0.25, -0.25, 0.25];
#[test]
fn complete_parabola_quarter_circle_and_hyperbola_on_quartic_roofs() {
    check(&pair(|i, j| X2[i] - j as f64 / 2.), 1);
    check(&pair(|i, j| X2[i] + X2[j] - 0.25), 1);
    check(&pair(|i, j| (i * j) as f64 / 4. - 0.25), 1);
}
#[test]
fn four_elliptic_arcs_and_both_saddle_branches_are_enumerated() {
    check(&pair(|i, j| CENTERED[i] + CENTERED[j] - 0.3125), 4);
    check(
        &pair(|i, j| (i as f64 - 1.) * (j as f64 - 1.) / 4. - 0.0625),
        2,
    );
}
#[test]
fn opposite_clocks_keep_both_original_uv_domains() {
    let mut p = pair(|i, j| X2[i] + X2[j] - 0.25);
    p[0] = crate::surface_edit::reverse(&p[0], Axis::U).unwrap();
    p[1].knots_v = vec![-3., -3., -3., 5., 5., 5.];
    check(&p, 1);
}
#[test]
fn no_partial_coverage_for_tangent_or_nonrational_rim_and_degenerate_conics() {
    for p in [
        pair(|i, j| CENTERED[i] + CENTERED[j] - 0.25),
        pair(|i, j| X2[i] + X2[j] - 0.125),
        pair(|i, j| X2[i] - X2[j]),
        pair(|_, _| 0.),
    ] {
        assert!(qualify(&p).is_err());
    }
    let [a, b] = pair(|i, j| X2[i] + X2[j] - 0.25);
    for (class, build) in [(1, 100000), (4096, 1)] {
        assert!(
            qualify_open_graph_conic(
                &a,
                &b,
                GraphCurveTolerances {
                    world: 1e-8,
                    uv: 1e-9
                },
                QuadraticGraphSSLimits {
                    max_operations: class
                },
                GraphCurveBuildLimits {
                    max_operations: build
                }
            )
            .is_err()
        );
    }
}
