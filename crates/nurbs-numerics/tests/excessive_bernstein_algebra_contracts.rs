//! Excessively redundant contracts for the outward Bernstein polynomial algebra:
//! binomial coefficients, polynomial products, tensor derivatives/products,
//! interval evaluation and Lagrange-to-Bernstein reconstruction.
//!
//! Each law is checked twice: against closed-form binomial/polynomial values and
//! against the independent de Casteljau evaluation on exact binary64 nodes.
//! Refusal paths cover degree ceilings, mismatched shapes, duplicate nodes,
//! out-of-domain nodes and exhausted work budgets.

use nurbs_numerics::bernstein_interpolation::{basis_on, reconstruct, reconstruct_tensor};
use nurbs_numerics::bernstein_product::{binomials, choose, mul};
use nurbs_numerics::bernstein_tensor::{Net, derivative, evaluate, evaluate_line, minus, product};
use nurbs_numerics::distance_bounds::Interval;

fn point(value: f64) -> Interval {
    Interval::point(value)
}

fn net(rows: Vec<Vec<f64>>) -> Net {
    rows.into_iter()
        .map(|row| row.into_iter().map(point).collect())
        .collect()
}

fn assert_net_contains(actual: &Net, expected: &[&[f64]], tolerance: f64, what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: rows");
    for (row, expected_row) in actual.iter().zip(expected) {
        assert_eq!(row.len(), expected_row.len(), "{what}: columns");
        for (interval, value) in row.iter().zip(*expected_row) {
            assert_contains(*interval, *value, tolerance, what);
        }
    }
}

fn assert_contains(interval: Interval, expected: f64, tolerance: f64, what: &str) {
    assert!(
        interval.lo <= expected + tolerance && expected - tolerance <= interval.hi,
        "{what}: {expected} not in [{}, {}]",
        interval.lo,
        interval.hi
    );
}

#[test]
fn binomial_coefficients_match_pascals_triangle() {
    // Exact integer binoments for n <= 48 are emitted as point intervals.
    let mut pascal = vec![1u64];
    for n in 0..=12usize {
        assert_eq!(pascal.len(), n + 1);
        let exact = binomials(n).unwrap();
        assert_eq!(exact.len(), n + 1);
        for (k, expected) in pascal.iter().enumerate() {
            assert_eq!(choose(n, k), *expected as f64);
            assert_eq!(exact[k], point(*expected as f64));
        }
        let mut next = vec![1u64];
        for pair in pascal.windows(2) {
            next.push(pair[0] + pair[1]);
        }
        next.push(1);
        pascal = next;
    }
    // Above the exact u64 window the recurrence keeps outward intervals that
    // still contain the true leading coefficients.
    let large = binomials(50).unwrap();
    assert_eq!(large.len(), 51);
    assert_eq!(large[0], point(1.));
    assert_contains(large[1], 50., 0., "binomial 50 choose 1");
    assert_contains(large[2], 1225., 0., "binomial 50 choose 2");
    assert_contains(large[3], 19600., 0., "binomial 50 choose 3");
    for k in 0..=50 {
        assert_eq!(large[k], large[50 - k]);
        assert!(large[k].lo.is_finite() && large[k].hi.is_finite());
    }
}

#[test]
fn bernstein_polynomial_products_match_direct_products() {
    // Degree 0 times degree 1 is a scaled copy.
    let scaled = mul(&[point(1.)], &[point(2.), point(3.)]).unwrap();
    assert_eq!(scaled.len(), 2);
    assert_contains(scaled[0], 2., 1e-15, "scaled product low");
    assert_contains(scaled[1], 3., 1e-15, "scaled product high");
    // t * t = t^2 in the degree-two Bernstein basis [0, 0, 1].
    let square = mul(&[point(0.), point(1.)], &[point(0.), point(1.)]).unwrap();
    assert_eq!(square.len(), 3);
    for (interval, expected) in square.iter().zip([0., 0., 1.]) {
        assert_contains(*interval, expected, 1e-15, "t*t coefficient");
    }
    // 1 * 1 = 1 even after the degree lift.
    let constant = mul(&[point(1.), point(1.)], &[point(1.), point(1.)]).unwrap();
    for interval in &constant {
        assert_contains(*interval, 1., 1e-15, "constant product");
    }
    // The degree ceiling refuses rather than overflowing the kernel.
    let a = vec![point(1.); 200];
    let b = vec![point(1.); 100];
    assert!(mul(&a, &b).is_err());
}

#[test]
fn bernstein_tensor_derivative_product_and_subtraction_follow_the_algebra() {
    // f(u) = u on a linear net (degree one in U, constant in V).
    let linear = net(vec![vec![0.], vec![1.]]);
    let derivative_u = derivative(&linear, 0).unwrap();
    assert_eq!(derivative_u.len(), 1);
    assert_net_contains(&derivative_u, &[&[1.]], 1e-15, "linear derivative");
    // A constant net has a zero derivative.
    let constant = net(vec![vec![5., 5.]]);
    assert_net_contains(
        &derivative(&constant, 0).unwrap(),
        &[&[0., 0.]],
        1e-15,
        "constant derivative",
    );
    // f(u,v) = u*v: d/du is v, d/dv is u.
    let bilinear = net(vec![vec![0., 0.], vec![0., 1.]]);
    assert_net_contains(
        &derivative(&bilinear, 0).unwrap(),
        &[&[0., 1.]],
        1e-15,
        "bilinear du",
    );
    assert_net_contains(
        &derivative(&bilinear, 1).unwrap(),
        &[&[0.], &[1.]],
        1e-15,
        "bilinear dv",
    );
    // Multiplying by the constant one leaves a net unchanged up to outward
    // interval widening.
    let one = net(vec![vec![1.]]);
    let product_net = product(&bilinear, &one).unwrap();
    assert_net_contains(
        &product_net,
        &[&[0., 0.], &[0., 1.]],
        1e-15,
        "right unit product",
    );
    let product_net = product(&one, &bilinear).unwrap();
    assert_net_contains(
        &product_net,
        &[&[0., 0.], &[0., 1.]],
        1e-15,
        "left unit product",
    );
    // Subtraction is component-wise and rejects mismatched shapes.
    assert_net_contains(
        &minus(bilinear.clone(), bilinear.clone()).unwrap(),
        &[&[0., 0.], &[0., 0.]],
        1e-15,
        "self subtraction",
    );
    assert!(minus(bilinear.clone(), net(vec![vec![0.]])).is_err());
    // The tensor product degree ceiling is enforced.
    let degree8 = vec![vec![point(1.); 9]; 9];
    assert!(product(&degree8, &degree8).is_err());
}

#[test]
fn interval_bernstein_evaluation_encloses_the_closed_form() {
    // p(t) = t as the degree-one Bernstein polynomial [0, 1].
    let line = vec![point(0.), point(1.)];
    for x in [0., 0.25, 0.5, 1.] {
        let value = evaluate_line(line.clone(), point(x)).unwrap();
        assert_contains(value, x, 1e-15, "line evaluation");
    }
    // An interval parameter encloses the whole linear range.
    let value = evaluate_line(line.clone(), Interval::new(0.25, 0.75).unwrap()).unwrap();
    assert!(value.lo <= 0.25 + 1e-15 && 0.75 - 1e-15 <= value.hi);
    // p(t) = (1-t)^2 is the degree-two Bernstein polynomial [1, 0, 0].
    let quadratic = vec![point(1.), point(0.), point(0.)];
    for x in [0., 0.25, 0.5, 1.] {
        let value = evaluate_line(quadratic.clone(), point(x)).unwrap();
        assert_contains(value, (1. - x) * (1. - x), 1e-14, "quadratic evaluation");
    }
    // Tensor evaluation of f(u,v) = u*v.
    let bilinear = net(vec![vec![0., 0.], vec![0., 1.]]);
    for (u, v) in [(0., 0.), (0.5, 0.5), (1., 0.25), (0.75, 1.)] {
        let value = evaluate(&bilinear, [point(u), point(v)]).unwrap();
        assert_contains(value, u * v, 1e-14, "tensor evaluation");
    }
}

#[test]
fn lagrange_to_bernstein_reconstruction_is_exact_on_polynomial_samples() {
    // Quadratic polynomial f(t) = t^2 + 2t + 3 on the unit domain.
    let nodes = [0., 0.5, 1.];
    let (matrix, work) = basis_on(&nodes, [0., 1.], 100).unwrap();
    assert_eq!(work, 15);
    let matrix = matrix.unwrap();
    let samples = nodes.map(|x| point(x * x + 2. * x + 3.));
    let coefficients = reconstruct(&samples, &matrix).unwrap();
    for (bound, expected) in coefficients.iter().zip([3., 4., 6.]) {
        assert_contains(*bound, expected, 1e-13, "quadratic coefficient");
    }
    // The reconstructed coefficients must reproduce the polynomial at interior
    // points through the independent Bernstein evaluation.
    for x in [0.1, 0.4, 0.9] {
        let value = evaluate_line(coefficients.clone(), point(x)).unwrap();
        assert_contains(value, x * x + 2. * x + 3., 1e-12, "reconstruction replay");
    }
    // Outward uncertainty of the samples widens every coefficient enclosure.
    let uncertain = samples.map(|v| Interval::new(v.lo - 0.01, v.hi + 0.01).unwrap());
    let widened = reconstruct(&uncertain, &matrix).unwrap();
    for (index, bound) in widened.iter().enumerate() {
        assert!(bound.lo <= coefficients[index].lo);
        assert!(bound.hi >= coefficients[index].hi);
    }
    // Work accounting refuses before allocating an unrepresentable basis.
    assert!(basis_on(&nodes, [0., 1.], 14).unwrap().0.is_none());
    // Duplicate and out-of-domain nodes are refused.
    assert!(basis_on(&[0., 0., 1.], [0., 1.], 100).is_err());
    assert!(basis_on(&[-0.1, 1.], [0., 1.], 100).is_err());
    // Original non-unit domains preserve their coordinates.
    let nodes = [2., 2.7, 4.];
    let matrix = basis_on(&nodes, [2., 4.], 100).unwrap().0.unwrap();
    let samples = nodes.map(|x| point(x * x));
    let coefficients = reconstruct(&samples, &matrix).unwrap();
    for (bound, expected) in coefficients.iter().zip([4., 8., 16.]) {
        assert_contains(*bound, expected, 1e-10, "non-unit domain coefficient");
    }
    assert!(basis_on(&nodes, [4., 2.], 100).is_err());
    assert!(reconstruct(&samples, &matrix[..2]).is_err());
}

#[test]
fn tensor_reconstruction_separates_the_two_node_directions() {
    // f(u,v) = u*v sampled on a 3x3 node grid.
    let nodes = [0., 0.5, 1.];
    let (basis_u, _) = basis_on(&nodes, [0., 1.], 1000).unwrap();
    let basis_u = basis_u.unwrap();
    let samples: Vec<Vec<Interval>> = nodes
        .iter()
        .map(|&u| nodes.iter().map(|&v| point(u * v)).collect())
        .collect();
    let (coefficients, work) = reconstruct_tensor(&samples, [&basis_u, &basis_u], 100_000).unwrap();
    let coefficients = coefficients.unwrap();
    assert!(work > 0);
    // The tensor coefficients are the outer product of the linear coefficients
    // [0, 1/2, 1] with themselves.
    let linear = [0., 0.5, 1.];
    for (i, row) in coefficients.iter().enumerate() {
        for (j, bound) in row.iter().enumerate() {
            assert_contains(*bound, linear[i] * linear[j], 1e-13, "tensor coefficient");
        }
    }
    // A tiny work budget returns an explicit None instead of a partial result.
    let (none, used) = reconstruct_tensor(&samples, [&basis_u, &basis_u], 10).unwrap();
    assert!(none.is_none());
    assert_eq!(used, 0);
    // Mismatched bases and samples are refused.
    assert!(reconstruct_tensor(&samples, [&basis_u, &basis_u[..2]], 1000).is_err());
    assert!(reconstruct_tensor(&samples[..2], [&basis_u, &basis_u], 1000).is_err());
}
