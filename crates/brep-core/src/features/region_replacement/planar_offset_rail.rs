//! Cubic contact rail proposals with a whole-span position enclosure.
use super::refused;
use num_rational::BigRational;
use num_traits::{Signed, ToPrimitive};
use nurbs_core::{Result, curve::Curve, curve_offset};

pub struct OffsetRailSpan {
    pub curve: Curve,
    pub position_error_upper_mm: f64,
}

/// The source runs in XY; positive distance selects its left normal.
/// The bound includes the displacement of all four rounded cubic poles
/// relative to the already certified chord at the same source parameter.
pub fn cubic_offset_rail(
    source: &Curve,
    distance: f64,
    tolerance: f64,
    max_cells: usize,
) -> Result<Vec<OffsetRailSpan>> {
    let chord = curve_offset::approximate_curve(source, distance, tolerance * 0.4, max_cells)?;
    if chord.segments.is_empty() {
        return Err(refused("Expected an offset with bounded source spans"));
    }
    let jet = |t| -> Result<([f64; 2], [f64; 2])> {
        let j = source.derivatives(t, 2)?;
        let (vx, vy) = (j[1][0], j[1][1]);
        let speed = vx.hypot(vy);
        let scale = 1. - distance * (vx * j[2][1] - vy * j[2][0]) / speed.powi(3);
        if !scale.is_finite() || scale <= 0. {
            return Err(refused("Singular or reversed endpoint offset tangent"));
        }
        Ok((
            [
                j[0][0] - distance * (vy / speed),
                j[0][1] + distance * (vx / speed),
            ],
            [scale * vx, scale * vy],
        ))
    };
    let exact = |x| BigRational::from_float(x).ok_or_else(|| refused("Nonfinite offset rail"));
    chord
        .segments
        .into_iter()
        .map(|cell| {
            let [a, b] = cell.domain;
            let (start, v) = jet(a)?;
            let (end, w) = jet(b)?;
            let poles = [
                start,
                std::array::from_fn(|k| start[k] + (b - a) * v[k] / 3.),
                std::array::from_fn(|k| end[k] - (b - a) * w[k] / 3.),
                end,
            ];
            let mut extra = BigRational::from_integer(0.into());
            for (i, p) in poles.iter().enumerate() {
                let mut error = BigRational::from_integer(0.into());
                for (k, &x) in p.iter().enumerate() {
                    let left = exact(cell.points[0][k])? * num_bigint::BigInt::from(3 - i);
                    let right = exact(cell.points[1][k])? * num_bigint::BigInt::from(i);
                    error += (exact(x)? - (left + right) / num_bigint::BigInt::from(3)).abs();
                }
                extra = extra.max(error);
            }
            let upper = (exact(cell.error_upper_mm)? + extra)
                .to_f64()
                .ok_or_else(|| refused("Unrepresentable offset error bound"))?
                .next_up();
            if upper > tolerance {
                return Err(refused("Cubic rail exceeds its position tolerance"));
            }
            let curve = Curve {
                degree: 3,
                knots: vec![a, a, a, a, b, b, b, b],
                control_points: poles.iter().map(|p| p.to_vec()).collect(),
                weights: vec![1.; 4],
                periodic: false,
            };
            curve.validate()?;
            Ok(OffsetRailSpan {
                curve,
                position_error_upper_mm: upper,
            })
        })
        .collect()
}
