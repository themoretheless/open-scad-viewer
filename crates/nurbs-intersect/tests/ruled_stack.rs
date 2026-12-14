//! Section ordering must be an identity of the surfaces, not of a finite
//! subset of generators or of corresponding control polygon segments.
use nurbs_core::{patches::bezier, surface::Surface};
use nurbs_intersect::inspect_ruled_stack as inspect;

fn surface(x: [f64; 3], z: [f64; 3]) -> Surface {
    bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        vec![
                            4. * i as f64 + x[i],
                            4. * j as f64,
                            (i * j) as f64 / 8. + z[i],
                        ]
                    })
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn base() -> Surface {
    surface([0.; 3], [0.; 3])
}

#[test]
fn varying_fraction_of_varying_ruling_field_is_proved_as_a_polynomial() {
    // D=(u/2,0,4), M-A=(1+u)/4*D.
    let a = base();
    let b = surface([0., 0.25, 0.5], [4.; 3]);
    let m = surface([0., 0.0625, 0.25], [1., 1.5, 2.]);
    let p = inspect(&[&b, &a, &m, &b], 1e-6, 4096).unwrap();
    assert_eq!(p.levels, [vec![1], vec![2], vec![0, 3]]);
    assert_eq!(p.orientation, 1);
    // The three corresponding pole segments all intersect at the expected
    // fractions, but their weighted average is not the same generator.
    let wrong = surface([0., 0.09375, 0.25], [1., 1.5, 2.]);
    assert!(inspect(&[&a, &wrong, &b], 0., 4096).is_err());
    let mut near = m;
    near.control_points[1][1][1] = near.control_points[1][1][1].next_up();
    assert!(inspect(&[&a, &near, &b], 1e-4, 4096).is_err());
}

#[test]
fn mixed_control_hull_signs_require_a_strict_bernstein_gap() {
    let a = base();
    let b = surface([0.; 3], [4.; 3]);
    // The minimum at u=1/2 is 1/4 despite a negative middle pole.
    let m = surface([0.; 3], [1., -0.5, 1.]);
    let proof = inspect(&[&a, &m, &b], 0.125, 1000).unwrap();
    assert!(proof.order_cells > 1);
    let total = proof.order_cells + proof.volume_cells;
    assert_eq!(inspect(&[&a, &m, &b], 0.125, total).unwrap(), proof);
    assert!(inspect(&[&a, &m, &b], 0.125, total - 1).is_err());
    assert!(inspect(&[&a, &m, &b], 0.25, 1000).is_err());
    for height in [-1., -1.00000000001, -2.] {
        let middle = surface([0.; 3], [1., height, 1.]);
        assert!(inspect(&[&a, &b, &middle], 0., 1000).is_err());
    }
}

#[test]
fn mismatched_weights_coincident_corner_fold_and_limits_refuse() {
    let a = base();
    let b = surface([0.; 3], [2.; 3]);
    let mut c = surface([0.; 3], [0., 1., 1.]);
    assert!(inspect(&[&a, &b, &c], 0., 1000).is_err());
    c.weights[1][1] = 1.25;
    assert!(inspect(&[&a, &b, &c], 0., 1000).is_err());
    assert!(inspect(&[&a, &a], 0., 1000).is_err());
    assert!(inspect(&[&a, &b], f64::NAN, 1000).is_err());
    assert!(inspect(&[&a, &b], 0., 0).is_err());
    assert!(inspect(&[&a; 33], 0., 1).is_err());
    let mut fold = b.clone();
    fold.control_points.reverse();
    assert!(inspect(&[&a, &fold], 0., 1000).is_err());
}

#[test]
fn oblique_nonplanar_layers_are_independent_of_axis_and_input_permutation() {
    for shift in 0..3 {
        let map = |z: f64| {
            let mut s = surface([z * 0.125; 3], [z; 3]);
            for p in s.control_points.iter_mut().flatten() {
                p[1] -= z * 0.25;
                p.rotate_left(shift);
            }
            s
        };
        let [a, b, c] = [0., 2., 4.].map(map);
        let proof = inspect(&[&c, &b, &a, &a], 1e-6, 200).unwrap();
        assert_eq!(proof.levels, [vec![2, 3], vec![1], vec![0]]);
        assert_eq!(proof.orientation, 1);
    }
}

#[test]
fn curved_seam_has_identical_lifts_with_a_rational_clock() {
    // The difference is y(1+x) - (1/4 + 3x/4 + x²/4).
    let a = base();
    let mut b = a.clone();
    for (i, row) in b.control_points.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            p[2] += j as f64 * 0.5 * (1. + 0.5 * i as f64) - [0.25, 0.625, 1.25][i];
        }
    }
    let p = nurbs_intersect::partition_ruled_surfaces(&[&a, &b], 10000).unwrap();
    assert_eq!(p.axis, 1);
    assert_eq!(p.levels, [vec![vec![1], vec![0]], vec![vec![0], vec![1]]]);
    let arc = p.panels[1].iter().find(|r| r.seam).unwrap();
    assert_eq!(arc.images[0], arc.images[1]);
    assert!(arc.uv.weights[0] != arc.uv.weights[arc.uv.degree]);
    for i in 0..=12 {
        let t = i as f64 / 12.;
        let uv = arc.uv.evaluate(t).unwrap().point;
        let xyz = arc.images[0].evaluate(t).unwrap().point;
        for sheet in [&a, &b] {
            let p = sheet.evaluate(uv[0], uv[1]).unwrap().point;
            assert!(p.iter().zip(&xyz).all(|(a, b)| (a - b).abs() < 1e-12));
        }
    }
}
