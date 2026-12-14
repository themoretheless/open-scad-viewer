use num_rational::BigRational as Q;
use num_traits::Signed;
use nurbs_core::{
    editing::surface_restriction::restrict,
    patches,
    surface::{Axis, Surface},
    surface_edit,
};

const WORK: u64 = 1_000_000;

fn example() -> Surface {
    patches::bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64, j as f64, (i * i + i * j + j * j) as f64])
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn compare(a: &Surface, b: &Surface, [x, y, u, v]: [f64; 4], eps: f64) {
    for i in 0..=12 {
        for j in 0..=12 {
            let p = x + (y - x) * (i as f64 / 12.);
            let q = u + (v - u) * (j as f64 / 12.);
            let actual = a.evaluate(p, q).unwrap().point;
            let expected = b.evaluate(p, q).unwrap().point;
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() <= eps + 2e-13)
            );
        }
    }
}

#[test]
fn exact_dyadic_crop_retains_internal_knots_and_an_unshifted_domain() {
    let a = surface_edit::insert(&example(), Axis::U, 0.5, 2).unwrap();
    let mut a = surface_edit::insert(&a, Axis::V, 0.5, 1).unwrap();
    for t in &mut a.knots_u {
        *t = 8. * *t - 4.;
    }
    for t in &mut a.knots_v {
        *t = 4. * *t + 2.;
    }
    let domain = [-2., 2., 3., 5.];
    let r = restrict(&a, domain, 0., WORK).unwrap();
    assert_eq!(r.surface.knots_u, vec![-2., -2., -2., 0., 0., 2., 2., 2.]);
    assert_eq!(r.surface.knots_v, vec![3., 3., 3., 4., 5., 5., 5.]);
    assert_eq!(r.deviation_upper, 0.);
    assert!(r.work_used > 0 && r.work_used < WORK);
    assert!(restrict(&a, domain, 0., r.work_used - 1).is_err());
    assert_eq!(
        restrict(&a, domain, 0., r.work_used).unwrap().surface,
        r.surface
    );
    compare(&a, &r.surface, domain, 0.);
    assert_eq!(
        restrict(&r.surface, domain, 0., 1).unwrap().surface,
        r.surface
    );
}

#[test]
fn a_nonrepresentable_corner_has_a_true_outward_error_bound() {
    let mut a = patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    a.weights[1] = vec![2.; 2];
    let domain = [0.5, 1., 0., 1.];
    let r = restrict(&a, domain, 1e-12, WORK).unwrap();
    let x = r.surface.control_points[0][0][0];
    let error = (Q::new(2.into(), 3.into()) - Q::from_float(x).unwrap()).abs();
    assert!(Q::from_float(r.deviation_upper).unwrap() >= error);
    assert!(Q::from_float(r.deviation_upper.next_down()).unwrap() < error);
    assert_eq!(
        restrict(&a, domain, 0., WORK).unwrap_err().code,
        "NURBS_RESTRICTION_TOLERANCE"
    );
    assert!(restrict(&a, domain, r.deviation_upper.next_down(), WORK).is_err());
    compare(&a, &r.surface, domain, r.deviation_upper);
}

#[test]
fn rational_crop_commutes_with_axis_exchange_even_for_unequal_weights() {
    let mut a = example();
    a.weights = vec![vec![1., 0.125, 2.], vec![4., 3., 0.75], vec![1., 0.5, 1.5]];
    let range = [0.1, 0.75, 0.375, 0.9];
    let r = restrict(&a, range, 1e-9, WORK).unwrap();
    let transposed = surface_edit::transpose(&a).unwrap();
    let t = restrict(&transposed, [0.375, 0.9, 0.1, 0.75], 1e-9, WORK).unwrap();
    assert_eq!(r.surface, surface_edit::transpose(&t.surface).unwrap());
    assert_eq!(r.deviation_upper, t.deviation_upper);
    assert!(r.deviation_upper > 0. && r.deviation_upper < 1e-13);
    compare(&a, &r.surface, range, r.deviation_upper);
}

#[test]
fn no_unbounded_crop_or_partial_edit_for_invalid_requests() {
    let a = example();
    let saved = a.clone();
    for range in [
        [-0.1, 0.5, 0.2, 0.3],
        [0., 0.5, 0.7, 0.7],
        [0., f64::NAN, 0., 1.],
        [0., 1., 0.8, 0.3],
    ] {
        assert!(restrict(&a, range, 0., WORK).is_err());
    }
    for (eps, work) in [
        (f64::INFINITY, WORK),
        (-1e-8, WORK),
        (0., WORK + 1),
        (0., 0),
        (0., 1),
    ] {
        assert!(restrict(&a, [0.125, 0.875, 0., 1.], eps, work).is_err());
    }
    assert_eq!(a, saved);
}
