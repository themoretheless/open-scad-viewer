//! Excessively redundant contracts for the `nurbs_ss` admission predicates and
//! uniform-bicubic elevation helpers.
//!
//! These predicates gate the certified surface/surface lane, so each positive
//! case is checked against a directly constructed admitted patch (single-span
//! Bezier degree ≤ 3, unit or bounded weights) and each negative case against
//! the documented obstruction (periodic storage, multi-span, degree > 3,
//! weights out of the bounded window).

use nurbs_core::core::curve::Curve;
use nurbs_core::surface::{Axis, Surface};
use nurbs_intersect::nurbs_ss::{
    active_breaks, as_uniform_bicubic, is_bezier_le3_positive, is_uniform_bicubic_positive,
    positive_multispan_graph, rational_weight_bounds, rational_weights_constant_on_fixed_axis,
};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn knots(degree: usize) -> Vec<f64> {
    let mut knots = vec![0.; degree + 1];
    knots.extend(std::iter::repeat_n(1., degree + 1));
    knots
}

fn degree2_surface(weights: [[f64; 3]; 3]) -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: knots(2),
        knots_v: knots(2),
        control_points: (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| p([i as f64 * 0.5, j as f64 * 0.5, (i + j) as f64 * 0.1]))
                    .collect()
            })
            .collect(),
        weights: weights.iter().map(|row| row.to_vec()).collect(),
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn bilinear() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: knots(1),
        knots_v: knots(1),
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn elevate(surface: &Surface, axis: Axis, degree: usize) -> Surface {
    let elevated = surface
        .edit_axis(axis, |curve| curve.elevate(degree))
        .unwrap();
    elevated.validate().unwrap();
    elevated
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn bezier_and_uniform_bicubic_admission_predicates() {
    let plane = bilinear();
    assert!(is_bezier_le3_positive(&plane));
    assert!(!is_uniform_bicubic_positive(&plane));
    // Degree-2 patches are admitted; uniform bicubic requires degree 3x3.
    let quadratic = degree2_surface([[1., 1., 1.], [1., 1., 1.], [1., 1., 1.]]);
    assert!(is_bezier_le3_positive(&quadratic));
    assert!(!is_uniform_bicubic_positive(&quadratic));
    // Elevate to a cubic in both axes: uniform bicubic admission holds.
    let bicubic = elevate(&elevate(&plane, Axis::U, 3), Axis::V, 3);
    assert!(is_bezier_le3_positive(&bicubic));
    assert!(is_uniform_bicubic_positive(&bicubic));
    assert_eq!(bicubic.degree_u, 3);
    assert_eq!(bicubic.degree_v, 3);
    // Degree four is outside the Bezier-le3 admission.
    let quartic = elevate(&elevate(&plane, Axis::U, 4), Axis::V, 4);
    assert!(!is_bezier_le3_positive(&quartic));
    assert!(!is_uniform_bicubic_positive(&quartic));
    // Periodic storage is not a Bezier patch.
    let mut periodic = quadratic.clone();
    periodic.periodic_u = true;
    assert!(!is_bezier_le3_positive(&periodic));
    // Multi-span patches are outside the single-Bezier admission.
    let multi = degree2_surface([[1., 1., 1.], [1., 1., 1.], [1., 1., 1.]]);
    let multi = multi
        .edit_axis(Axis::U, |curve| curve.insert(0.5, 1))
        .unwrap();
    multi.validate().unwrap();
    assert!(!is_bezier_le3_positive(&multi));
    // Non-unit weights are not a polynomial Bezier patch.
    let rational = degree2_surface([[1., 1., 1.], [1., 1.5, 1.], [1., 1., 1.]]);
    assert!(!is_bezier_le3_positive(&rational));
}

#[test]
fn uniform_bicubic_elevation_preserves_geometry() {
    // A bilinear patch elevates through the historical 1x1 path.
    let plane = bilinear();
    let elevated = as_uniform_bicubic(&plane).expect("bilinear must elevate");
    assert!(is_uniform_bicubic_positive(&elevated));
    elevated.validate().unwrap();
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            assert!(
                distance(
                    &plane.evaluate(u, v).unwrap().point,
                    &elevated.evaluate(u, v).unwrap().point
                ) <= 1e-12
            );
        }
    }
    // Already-uniform bicubic input is returned as a copy.
    let again = as_uniform_bicubic(&elevated).unwrap();
    assert_eq!(again.control_points, elevated.control_points);
    // Degree-2 patches elevate through Bernstein elevation in both axes.
    let quadratic = degree2_surface([[1., 1., 1.], [1., 1., 1.], [1., 1., 1.]]);
    let elevated = as_uniform_bicubic(&quadratic).expect("quadratic must elevate");
    assert!(is_uniform_bicubic_positive(&elevated));
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            assert!(
                distance(
                    &quadratic.evaluate(u, v).unwrap().point,
                    &elevated.evaluate(u, v).unwrap().point
                ) <= 1e-12
            );
        }
    }
    // Outside the admitted classes the helper refuses.
    let quartic = elevate(&elevate(&plane, Axis::U, 4), Axis::V, 4);
    assert!(as_uniform_bicubic(&quartic).is_none());
    let rational = degree2_surface([[1., 1., 1.], [1., 1.5, 1.], [1., 1., 1.]]);
    assert!(as_uniform_bicubic(&rational).is_none());
    let mut periodic = quadratic.clone();
    periodic.periodic_u = true;
    assert!(as_uniform_bicubic(&periodic).is_none());
}

#[test]
fn rational_weight_window_is_bounded_and_nonuniform() {
    // Unit weights have no usable bounded window: they are polynomial.
    let unit = degree2_surface([[1., 1., 1.], [1., 1., 1.], [1., 1., 1.]]);
    assert!(rational_weight_bounds(&unit).is_none());
    // A modest nonuniform window is admitted with exact min/max.
    let modest = degree2_surface([[1., 1., 1.], [1., 1.5, 1.], [1., 1., 1.]]);
    let (min, max) = rational_weight_bounds(&modest).expect("bounded weight window");
    assert_eq!((min, max), (1., 1.5));
    // Ratios above eight and windows below 0.25 are rejected.
    let wide = degree2_surface([[1., 1., 1.], [1., 9., 1.], [1., 1., 1.]]);
    assert!(rational_weight_bounds(&wide).is_none());
    let small = degree2_surface([[0.1, 0.1, 0.1], [0.1, 1., 0.1], [0.1, 0.1, 0.1]]);
    assert!(rational_weight_bounds(&small).is_none());
    // Degree-1 storage is outside the rational certification cell.
    let plane = bilinear();
    assert!(rational_weight_bounds(&plane).is_none());
    // Multi-span and periodic patches are refused.
    let multi = degree2_surface([[1., 1., 1.], [1., 1.5, 1.], [1., 1., 1.]]);
    let multi = multi
        .edit_axis(Axis::U, |curve| curve.insert(0.5, 1))
        .unwrap();
    multi.validate().unwrap();
    assert!(rational_weight_bounds(&multi).is_none());
    let mut periodic = modest;
    periodic.periodic_u = true;
    assert!(rational_weight_bounds(&periodic).is_none());
}

#[test]
fn multispan_graph_and_fixed_axis_weight_predicates() {
    let quadratic = degree2_surface([[1., 1., 1.], [1., 1., 1.], [1., 1., 1.]]);
    assert!(positive_multispan_graph(&quadratic));
    let multi = quadratic
        .clone()
        .edit_axis(Axis::U, |curve| curve.insert(0.5, 1))
        .unwrap();
    multi.validate().unwrap();
    assert!(positive_multispan_graph(&multi));
    let plane = bilinear();
    assert!(positive_multispan_graph(&plane));
    // Negative weights, periodic storage and degree > 3 are refused.
    let mut negative = quadratic.clone();
    negative.weights[1][1] = -1.;
    assert!(!positive_multispan_graph(&negative));
    let mut periodic = quadratic.clone();
    periodic.periodic_u = true;
    assert!(!positive_multispan_graph(&periodic));
    let quartic = elevate(&elevate(&plane, Axis::U, 4), Axis::V, 4);
    assert!(!positive_multispan_graph(&quartic));
    // Fixed-axis weight constancy: rows identical means constant along U.
    let rows_constant = degree2_surface([[1., 2., 3.], [1., 2., 3.], [1., 2., 3.]]);
    assert!(rational_weights_constant_on_fixed_axis(
        &rows_constant,
        true
    ));
    assert!(!rational_weights_constant_on_fixed_axis(
        &rows_constant,
        false
    ));
    // Columns identical means constant along V.
    let columns_constant = degree2_surface([[1., 1., 1.], [2., 2., 2.], [3., 3., 3.]]);
    assert!(!rational_weights_constant_on_fixed_axis(
        &columns_constant,
        true
    ));
    assert!(rational_weights_constant_on_fixed_axis(
        &columns_constant,
        false
    ));
    let varying = degree2_surface([[1., 2., 1.], [2., 4., 2.], [1., 2., 1.]]);
    assert!(!rational_weights_constant_on_fixed_axis(&varying, true));
    assert!(!rational_weights_constant_on_fixed_axis(&varying, false));
}

#[test]
fn active_breaks_enumerates_the_authored_span_boundaries() {
    // Degree three with four controls has the active domain [k3,k4].
    let breaks = active_breaks(&[0., 0., 0., 0.5, 1., 1., 1.], 3, 4).unwrap();
    assert_eq!(breaks, vec![0.5, 1.]);
    // A real interior break needs n = p + 2 controls.
    let breaks = active_breaks(&[0., 0., 0., 0., 0.5, 1., 1., 1., 1.], 3, 5).unwrap();
    assert_eq!(breaks, vec![0., 0.5, 1.]);
    let breaks = active_breaks(&[0., 0., 1., 1.], 1, 2).unwrap();
    assert_eq!(breaks, vec![0., 1.]);
    // Non-monotone or non-finite authored breaks are refused.
    assert!(active_breaks(&[0.7, 0.7, 0.3, 0.3], 1, 2).is_err());
    assert!(active_breaks(&[0., 0., 0., f64::NAN, 1., 1., 1.], 3, 4).is_err());
    // The helper keeps absolute domains beyond the unit interval.
    let breaks = active_breaks(&[2., 2., 2., 2., 3., 4., 4., 4., 4.], 3, 5).unwrap();
    assert_eq!(breaks, vec![2., 3., 4.]);
    let _ = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([1., 0., 0.])],
        weights: vec![1., 1.],
        periodic: false,
    };
}
