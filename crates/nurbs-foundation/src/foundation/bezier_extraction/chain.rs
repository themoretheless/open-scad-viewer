//! Rational Bézier elements in the original parameterization.
use super::{BezierSegment, Curve, LocalOperator, Result, local_operators, weight_range};
use crate::curve::CompensatedSum;

/// Validated random access to curve elements and their assembly operators.
pub struct BezierChain<'a> {
    curve: &'a Curve,
    operators: Vec<LocalOperator>,
    weights: [f64; 2],
}

impl<'a> BezierChain<'a> {
    pub fn new(curve: &'a Curve) -> Result<Self> {
        curve.validate()?;
        Ok(Self {
            curve,
            weights: weight_range(curve.weights.iter()),
            operators: local_operators(curve.degree, &curve.knots, curve.control_points.len())?,
        })
    }

    pub fn operators(&self) -> &[LocalOperator] {
        &self.operators
    }

    /// Zero-based index among the nonempty spans of the natural interval.
    pub fn segment(&self, index: usize) -> Result<BezierSegment> {
        let op = self
            .operators
            .get(index)
            .ok_or_else(|| crate::input("Bézier element index is outside the curve"))?;
        let c = self.curve;
        let dim = c.control_points[0].len();
        let mut weights = Vec::with_capacity(c.degree + 1);
        let mut control_points = Vec::with_capacity(c.degree + 1);
        for row in &op.matrix {
            let mut sums: [CompensatedSum; 4] = std::array::from_fn(|_| CompensatedSum::new());
            for (j, &coefficient) in row.iter().enumerate() {
                if coefficient == 0. {
                    continue;
                }
                let source = op.first + j;
                let w = coefficient * c.weights[source];
                for (axis, &x) in c.control_points[source].iter().enumerate() {
                    sums[axis].add(x * w);
                }
                sums[3].add(w);
            }
            let w = sums[3].value();
            crate::numeric(w > 0. && w.is_finite(), "Invalid homogeneous Bézier weight")?;
            control_points.push(
                sums[..dim]
                    .iter()
                    .map(|a| (a.value() / w).clamp(-1e9, 1e9))
                    .collect(),
            );
            weights.push(w.clamp(self.weights[0], self.weights[1]));
        }
        Ok(BezierSegment {
            degree: c.degree,
            domain: op.span,
            control_points,
            weights,
        })
    }
}

/// Every element of `curve` as a rational Bézier segment (593).
/// Periodic inputs produce one complete natural period.
pub fn extract_bezier_segments(curve: &Curve) -> Result<Vec<BezierSegment>> {
    let chain = BezierChain::new(curve)?;
    (0..chain.operators.len())
        .map(|i| chain.segment(i))
        .collect()
}
