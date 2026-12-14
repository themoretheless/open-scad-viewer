//! Exact rectangular Bernstein extraction shared by editing and integration.
use super::{
    bounded_rational::Work,
    exact_curve_arithmetic::{Refusal, clamp_curve_net, clamp_homogeneous_net},
};
use crate::{curve::Curve, surface::Surface};
use num_rational::BigRational as Q;

type Checked<T> = std::result::Result<T, Refusal>;
type Net = Vec<Vec<Vec<Q>>>;

pub(crate) fn crop(
    s: &Surface,
    [a, b, c, d]: [f64; 4],
    w: &mut Work,
) -> Checked<(Net, Vec<f64>, Vec<f64>)> {
    let mut v = Vec::new();
    let mut columns: Net = Vec::new();
    for (row, weights) in s.control_points.iter().zip(&s.weights) {
        let curve = Curve {
            degree: s.degree_v,
            knots: s.knots_v.clone(),
            control_points: row.clone(),
            weights: weights.clone(),
            periodic: false,
        };
        let (homogeneous, knots) = clamp_curve_net(&curve, [c, d], w)?;
        if columns.is_empty() {
            columns = vec![Vec::with_capacity(s.weights.len()); homogeneous.len()];
            v = knots;
        }
        for (col, pole) in columns.iter_mut().zip(homogeneous) {
            col.push(pole);
        }
    }
    let mut u = Vec::new();
    let mut rows: Net = Vec::new();
    for col in columns {
        let (homogeneous, knots) =
            clamp_homogeneous_net(col, s.knots_u.clone(), s.degree_u, [a, b], w)?;
        if rows.is_empty() {
            rows = vec![Vec::new(); homogeneous.len()];
            u = knots;
        }
        for (row, pole) in rows.iter_mut().zip(homogeneous) {
            row.push(pole);
        }
    }
    Ok((rows, u, v))
}
