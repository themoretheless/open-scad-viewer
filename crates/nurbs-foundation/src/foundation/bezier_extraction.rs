//! Bézier extraction for B-spline curves and tensor-product NURBS surfaces
//! (checklist 591-594), after Borden/Scott et al., "Bézier extraction
//! operators for NURBS" — the dense small-degree variant.
//!
//! For each nonempty knot span (element) `e`, the extraction operator `C^e`
//! is the `(p+1) x n` matrix mapping the global control vector to the local
//! Bernstein coefficients of element `e`. The positive Cox–de Boor recurrence
//! runs in the local Bernstein basis. It works directly on an active interval,
//! including non-clamped ends and periodic seams. The dense representation
//! is at most 26 × 256 per span. Compact blocks have at most 26 × 26 entries.
//!
//! Recovery identity used in the tests: with `B_e` the local Bernstein basis
//! of element `e` restricted to its span, the global B-spline basis satisfies
//! `N = sum_e (C^e)^T B_e`; equivalently, evaluating the extracted rational
//! Bézier segment of the element owning `u` reproduces `curve.evaluate(u)`.
//! A discrete shadow of the identity is the partition-of-unity check: every
//! row of every `C^e` sums to one.
use crate::{Result, check, curve::Curve, foundation::guards::Budget, surface::Surface};

/// Per-element extraction operator: `matrix[i][j]` is the coefficient of the
/// global control point `j` inside the local Bernstein coefficient `i`.
#[derive(Clone, Debug)]
pub struct ExtractionOperator {
    /// Element parameter span `[t_e, t_{e+1}]` (nonempty).
    pub span: [f64; 2],
    /// Dense `(degree+1) x n_controls` operator.
    pub matrix: Vec<Vec<f64>>,
}

/// One element of a curve as a rational Bézier segment on its own parameter
/// span (the original parameter, not remapped to [0, 1]).
#[derive(Clone, Debug)]
pub struct BezierSegment {
    pub degree: usize,
    pub domain: [f64; 2],
    pub control_points: Vec<Vec<f64>>,
    pub weights: Vec<f64>,
}

impl BezierSegment {
    /// Rational Bernstein (de Casteljau) evaluation at `u in domain`.
    pub fn evaluate(&self, u: f64) -> Result<Vec<f64>> {
        let [a, b] = self.domain;
        check(
            a.is_finite() && b.is_finite() && a < b && u.is_finite() && a <= u && u <= b,
            "Bézier segment evaluation lies outside its span",
        )?;
        let t = if b > a { (u - a) / (b - a) } else { 0. };
        let dim = self.control_points.first().map_or(0, Vec::len);
        check(
            (1..=25).contains(&self.degree)
                && (2..=3).contains(&dim)
                && self.control_points.len() == self.degree + 1
                && self.weights.len() == self.degree + 1
                && self
                    .control_points
                    .iter()
                    .all(|p| p.len() == dim && p.iter().all(|x| x.is_finite()))
                && self.weights.iter().all(|w| w.is_finite() && *w > 0.),
            "Invalid Bézier segment control net",
        )?;
        // Homogeneous de Casteljau.
        let mut work: Vec<Vec<f64>> = self
            .control_points
            .iter()
            .zip(&self.weights)
            .map(|(p, &w)| {
                let mut h = p.iter().map(|&x| w * x).collect::<Vec<f64>>();
                h.push(w);
                h
            })
            .collect();
        for r in 1..=self.degree {
            for i in 0..=self.degree - r {
                for k in 0..=dim {
                    work[i][k] = (1. - t) * work[i][k] + t * work[i + 1][k];
                }
            }
        }
        let w = work[0][dim];
        check(
            w > 0. && work[0].iter().all(|x| x.is_finite()),
            "Invalid rational Bézier segment value",
        )?;
        Ok(work[0][..dim].iter().map(|&x| x / w).collect())
    }
}

/// One element of a tensor surface as a rational Bézier patch.
#[derive(Clone, Debug)]
pub struct BezierPatch {
    pub degree_u: usize,
    pub degree_v: usize,
    /// `[u0, u1, v0, v1]` in the original surface parameters.
    pub domain: [f64; 4],
    /// `(degree_u+1) x (degree_v+1)` grid of 3D points.
    pub control_points: Vec<Vec<[f64; 3]>>,
    pub weights: Vec<Vec<f64>>,
}

impl BezierPatch {
    /// Rational tensor Bernstein (de Casteljau) evaluation.
    pub fn evaluate(&self, u: f64, v: f64) -> Result<[f64; 3]> {
        let [u0, u1, v0, v1] = self.domain;
        check(
            u.is_finite() && v.is_finite() && u0 <= u && u <= u1 && v0 <= v && v <= v1,
            "Bézier patch evaluation lies outside its element",
        )?;
        let s = if u1 > u0 { (u - u0) / (u1 - u0) } else { 0. };
        let t = if v1 > v0 { (v - v0) / (v1 - v0) } else { 0. };
        check(
            u0.is_finite()
                && u1.is_finite()
                && u0 < u1
                && v0.is_finite()
                && v1.is_finite()
                && v0 < v1
                && (1..=25).contains(&self.degree_u)
                && (1..=25).contains(&self.degree_v)
                && self.control_points.len() == self.degree_u + 1
                && self.weights.len() == self.degree_u + 1
                && self.control_points.iter().all(|r| {
                    r.len() == self.degree_v + 1 && r.iter().flatten().all(|x| x.is_finite())
                })
                && self.weights.iter().all(|r| {
                    r.len() == self.degree_v + 1 && r.iter().all(|w| w.is_finite() && *w > 0.)
                }),
            "Invalid Bézier patch control net",
        )?;
        // Homogeneous grid.
        let mut work: Vec<Vec<[f64; 4]>> = self
            .control_points
            .iter()
            .zip(&self.weights)
            .map(|(row, wrow)| {
                row.iter()
                    .zip(wrow)
                    .map(|(p, &w)| [w * p[0], w * p[1], w * p[2], w])
                    .collect()
            })
            .collect();
        // Collapse v first, then u.
        for r in 1..=self.degree_v {
            for row in work.iter_mut() {
                for j in 0..=self.degree_v - r {
                    for k in 0..4 {
                        row[j][k] = (1. - t) * row[j][k] + t * row[j + 1][k];
                    }
                }
            }
        }
        for r in 1..=self.degree_u {
            for i in 0..=self.degree_u - r {
                for k in 0..4 {
                    work[i][0][k] = (1. - s) * work[i][0][k] + s * work[i + 1][0][k];
                }
            }
        }
        let h = work[0][0];
        check(
            h[3] > 0. && h.iter().all(|x| x.is_finite()),
            "Invalid rational Bézier patch value",
        )?;
        Ok([h[0] / h[3], h[1] / h[3], h[2] / h[3]])
    }
}

mod operators;
mod patches;
pub use operators::{LocalOperator, extraction_operators, local_operators};
pub use patches::{BezierGrid, extract_bezier_patches};

mod chain;
pub use chain::{BezierChain, extract_bezier_segments};

// Positive extraction rows are convex. Roundoff at a legal weight or
// coordinate limit must not make an extracted definition invalid.
fn weight_range<'a>(weights: impl Iterator<Item = &'a f64>) -> [f64; 2] {
    weights.fold([f64::INFINITY, 0.], |[lo, hi], &w| [lo.min(w), hi.max(w)])
}

/// Gauss-Legendre nodes and weights on `[-1, 1]` (Newton on the Legendre
/// polynomial, classic Golub-Welsch-free variant; `n <= 64`).
pub fn gauss_legendre(n: usize) -> Result<Vec<(f64, f64)>> {
    // Newton on the Legendre polynomial converges in a handful of steps;
    // 100 iterations per node is generous insurance (item 1065).
    gauss_legendre_with_budget(n, Budget::with_iterations(100)?)
}

/// [`gauss_legendre`] with an explicit unified [`Budget`] for the Newton
/// node refinement loops; exhaustion aborts with `BudgetExhausted`.
fn gauss_legendre_with_budget(n: usize, budget: Budget) -> Result<Vec<(f64, f64)>> {
    check((1..=64).contains(&n), "Gauss order must be in [1, 64]")?;
    let mut out = vec![(0., 0.); n];
    for i in 0..(n + 1) / 2 {
        // One budget per node: Newton converges in a handful of steps.
        let mut guard = budget.guard("gauss-legendre");
        let mut x = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
        loop {
            guard.tick()?;
            let (mut p0, mut p1) = (1., x);
            for j in 2..=n {
                let p2 = ((2 * j - 1) as f64 * x * p1 - (j - 1) as f64 * p0) / j as f64;
                p0 = p1;
                p1 = p2;
            }
            let dp = n as f64 * (x * p1 - p0) / (x * x - 1.);
            let dx = p1 / dp;
            x -= dx;
            if dx.abs() <= 1e-15 * (1. + x.abs()) {
                out[i] = (-x, 2. / ((1. - x * x) * dp * dp));
                out[n - 1 - i] = (x, 2. / ((1. - x * x) * dp * dp));
                break;
            }
        }
    }
    Ok(out)
}

/// Elementwise Gauss quadrature of a scalar field over a curve
/// (checklist 594): `sum_e sum_q w_q f(u_q, C(u_q))` with `n_gauss` nodes
/// per extracted Bézier element, using the original (unmapped) parameter.
/// Intended as the IGA assembly primitive; the field receives both the
/// parameter and the evaluated point.
pub fn gauss_quadrature_over_curve(
    curve: &Curve,
    n_gauss: usize,
    f: impl Fn(f64, &[f64]) -> f64,
) -> Result<f64> {
    let segments = extract_bezier_segments(curve)?;
    let rule = gauss_legendre(n_gauss)?;
    let mut sum = crate::curve::CompensatedSum::new();
    for seg in &segments {
        let [a, b] = seg.domain;
        let (half, mid) = ((b - a) / 2., (a + b) / 2.);
        for &(x, w) in &rule {
            let u = (mid + half * x).clamp(a, b);
            sum.add(w * half * f(u, &seg.evaluate(u)?));
        }
    }
    crate::numeric(sum.value().is_finite(), "Non-finite Bézier integral")?;
    Ok(sum.value())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
            z ^ (z >> 31)
        }
        fn f64(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
        fn range(&mut self, a: f64, b: f64) -> f64 {
            a + (b - a) * self.f64()
        }
    }

    #[test]
    fn gauss_legendre_budget_exhaustion_is_a_resource_error() {
        // A 1-iteration budget cannot refine any node: typed BudgetExhausted.
        let err = gauss_legendre_with_budget(8, Budget::with_iterations(1).unwrap()).unwrap_err();
        assert_eq!(err.code, crate::RESOURCE_LIMIT, "{err:?}");
        assert!(err.contains("gauss-legendre"), "{err}");
        // The default budget computes correct finite nodes.
        let rule = gauss_legendre(8).unwrap();
        assert_eq!(rule.len(), 8);
        assert!(rule.iter().all(|(x, w)| x.is_finite() && w.is_finite()));
    }

    fn random_curve(rng: &mut Rng) -> Curve {
        let p = 1 + (rng.next() % 4) as usize;
        let interior = 1 + (rng.next() % 5) as usize;
        let mut knots = vec![0.; p + 1];
        for i in 0..interior {
            knots.push((i + 1) as f64 / (interior + 1) as f64);
        }
        knots.extend(vec![1.; p + 1]);
        let n = knots.len() - p - 1;
        let control_points = (0..n)
            .map(|_| (0..3).map(|_| rng.range(-5., 5.)).collect::<Vec<f64>>())
            .collect();
        let weights = (0..n).map(|_| rng.range(0.5, 2.)).collect();
        let curve = Curve {
            degree: p,
            knots,
            control_points,
            weights,
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    }

    fn close(a: &[f64], b: &[f64], tol: f64) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert!(
                (x - y).abs() <= tol * (1. + x.abs().max(y.abs())),
                "|{x} - {y}| exceeds {tol}"
            );
        }
    }

    /// Segment owning `u` (right-hand owner at shared knots, last at `b`).
    fn owner<'a>(segments: &'a [BezierSegment], u: f64) -> &'a BezierSegment {
        segments
            .iter()
            .find(|s| s.domain[0] <= u && u < s.domain[1])
            .or_else(|| segments.last().filter(|s| u == s.domain[1]))
            .unwrap()
    }

    #[test]
    fn operators_preserve_partition_of_unity() {
        let mut rng = Rng(7);
        for _ in 0..20 {
            let c = random_curve(&mut rng);
            let ops = extraction_operators(c.degree, &c.knots, c.control_points.len()).unwrap();
            assert!(!ops.is_empty());
            for op in &ops {
                assert_eq!(op.matrix.len(), c.degree + 1);
                for (i, row) in op.matrix.iter().enumerate() {
                    let sum: f64 = row.iter().sum();
                    assert!(
                        (sum - 1.).abs() < 1e-12,
                        "row {i} of C^e sums to {sum}, not 1"
                    );
                }
            }
        }
    }

    #[test]
    fn extracted_segments_reproduce_the_curve() {
        let mut rng = Rng(13);
        for _ in 0..20 {
            let c = random_curve(&mut rng);
            let segments = extract_bezier_segments(&c).unwrap();
            // One segment per nonempty span.
            let spans = c
                .knots
                .windows(2)
                .filter(|w| w[1] > w[0] && w[0] >= 0. && w[1] <= 1.)
                .count();
            assert_eq!(segments.len(), spans);
            for _ in 0..64 {
                let u = rng.range(0., 1.);
                let reference = c.evaluate(u).unwrap().point;
                close(&owner(&segments, u).evaluate(u).unwrap(), &reference, 1e-9);
            }
            // Element endpoints agree with the curve at the knots.
            for seg in &segments {
                for &u in &seg.domain {
                    let reference = c.evaluate(u).unwrap().point;
                    close(&seg.evaluate(u).unwrap(), &reference, 1e-9);
                }
            }
        }
    }

    #[test]
    fn extraction_handles_c0_joints() {
        // Degree 2 with an interior knot at full multiplicity (C0 joint).
        let c = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 0.4, 0.4, 0.7, 0.7, 1., 1., 1.],
            control_points: vec![
                vec![0., 0., 0.],
                vec![1., 2., 0.],
                vec![2., -1., 1.],
                vec![3., 2., 0.],
                vec![4., 0., 1.],
                vec![5., 1., 0.],
                vec![6., -2., 0.],
            ],
            weights: vec![1., 1.2, 0.8, 1., 1.5, 0.9, 1.],
            periodic: false,
        };
        c.validate().unwrap();
        let segments = extract_bezier_segments(&c).unwrap();
        // Three nonempty spans: [0, 0.4], [0.4, 0.7], [0.7, 1].
        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0].domain, [0., 0.4]);
        assert_eq!(segments[1].domain, [0.4, 0.7]);
        assert_eq!(segments[2].domain, [0.7, 1.]);
        let mut rng = Rng(3);
        for _ in 0..64 {
            let u = rng.range(0., 1.);
            let reference = c.evaluate(u).unwrap().point;
            close(&owner(&segments, u).evaluate(u).unwrap(), &reference, 1e-9);
        }
    }

    #[test]
    fn disconnected_elements_require_separate_curve_nodes() {
        let curve = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 0.5, 0.5, 0.5, 1., 1., 1.],
            control_points: vec![
                vec![0., 0.],
                vec![1., 2.],
                vec![2., 0.],
                vec![8., 1.],
                vec![9., -2.],
                vec![10., 1.],
            ],
            weights: vec![1., 0.8, 1., 1., 1.2, 1.],
            periodic: false,
        };
        let error = extract_bezier_segments(&curve).unwrap_err();
        assert_eq!(error.code, "NURBS_INVALID_INPUT");
        assert!(
            error
                .message
                .contains("disconnected curves need separate nodes")
        );
    }

    #[test]
    fn extracted_patches_reproduce_the_surface() {
        let s = Surface {
            degree_u: 2,
            degree_v: 3,
            knots_u: vec![0., 0., 0., 0.5, 1., 1., 1.],
            knots_v: vec![0., 0., 0., 0., 0.3, 0.6, 1., 1., 1., 1.],
            control_points: (0..4)
                .map(|i| {
                    (0..6)
                        .map(|j| {
                            vec![
                                i as f64 + 0.1 * (i * j) as f64,
                                j as f64 * 0.7,
                                ((i * 3 + j) % 4) as f64 - 1.,
                            ]
                        })
                        .collect()
                })
                .collect(),
            weights: (0..4)
                .map(|i| (0..6).map(|j| 0.6 + 0.2 * ((i + j) % 3) as f64).collect())
                .collect(),
            periodic_u: false,
            periodic_v: false,
        };
        s.validate().unwrap();
        let patches = extract_bezier_patches(&s).unwrap();
        assert_eq!(patches.len(), 2 * 3);
        let mut rng = Rng(23);
        for _ in 0..128 {
            let u = rng.range(0., 1.);
            let v = rng.range(0., 1.);
            let reference = s.evaluate(u, v).unwrap().point;
            let patch = patches
                .iter()
                .find(|p| {
                    p.domain[0] <= u && u < p.domain[1] && p.domain[2] <= v && v < p.domain[3]
                })
                .or_else(|| {
                    // Right/top boundary: the closed corner element owns it.
                    patches.iter().find(|p| {
                        p.domain[0] <= u
                            && u <= p.domain[1]
                            && p.domain[2] <= v
                            && v <= p.domain[3]
                            && u >= p.domain[1] - (p.domain[1] - p.domain[0])
                            && v >= p.domain[3] - (p.domain[3] - p.domain[2])
                    })
                })
                .unwrap();
            let got = patch.evaluate(u, v).unwrap();
            close(&got, &reference, 1e-9);
        }
    }

    #[test]
    fn gauss_quadrature_integrates_over_elements() {
        // f == 1 integrates to the parameter-domain length.
        let mut rng = Rng(31);
        for _ in 0..10 {
            let c = random_curve(&mut rng);
            let total = gauss_quadrature_over_curve(&c, 8, |_, _| 1.).unwrap();
            assert!((total - 1.).abs() < 1e-12, "integral of 1 is {total}");
        }
        // Straight line (0,0,0) -> (2,0,0), parameter [0,1]: int x du = 1.
        let line = primitives::line([0., 0., 0.], [2., 0., 0.]).unwrap();
        let total = gauss_quadrature_over_curve(&line, 4, |_, p| p[0]).unwrap();
        assert!((total - 1.).abs() < 1e-12, "integral of x is {total}");
        // Parameter identity: int u du over [0,1] = 0.5.
        let total = gauss_quadrature_over_curve(&line, 4, |u, _| u).unwrap();
        assert!((total - 0.5).abs() < 1e-12);
    }
}
