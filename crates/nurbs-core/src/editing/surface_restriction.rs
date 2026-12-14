//! Rectangular restriction without rounding the intermediate tensor net.
//! The published error bounds the distance from the immutable source over
//! the entire retained rectangle in its original parameter coordinates.
use crate::{
    Error, Result, check,
    core::{bounded_rational::Work, exact_curve_arithmetic::Refusal, exact_surface_crop::crop},
    surface::Surface,
};
use num_rational::BigRational as Q;
use num_traits::{Signed, ToPrimitive, Zero};

type Checked<T> = std::result::Result<T, Refusal>;
type Net = Vec<Vec<Vec<Q>>>;

#[derive(Debug, Clone)]
pub struct Restriction {
    pub surface: Surface,
    pub deviation_upper: f64,
    pub work_used: u64,
}

fn valid(knots: &[f64], p: usize, n: usize, [lo, hi]: [f64; 2]) -> bool {
    knots[p] <= lo
        && lo < hi
        && hi <= knots[n]
        && knots[..=p].iter().all(|&t| t == knots[p])
        && knots[n..].iter().all(|&t| t == knots[n])
}

fn narrow(x: &Q) -> Checked<f64> {
    x.to_f64()
        .filter(|x| x.is_finite())
        .ok_or(Refusal::NotRepresentable)
}

// For exact data (P,w) and rounded data (R,v), with B nonnegative,
// S - T = sum B [w(P-R) + (w-v)(R-T)] / sum B w.
// T belongs to the convex hull of R. Its L1 box diameter bounds |R-T|
// independently of weight spread, translation, and knot multiplicity.
fn store(net: Net, output: &mut Surface, w: &mut Work) -> Checked<f64> {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let mut max_shift = Q::zero();
    let mut max_relative = Q::zero();
    for row in net {
        let mut points = Vec::with_capacity(row.len());
        let mut weights = Vec::with_capacity(row.len());
        for pole in row {
            let weight = &pole[3];
            let rounded = narrow(weight)?;
            if rounded <= 0. {
                return Err(Refusal::NonPositiveWeights);
            }
            let r = w.lift(rounded)?;
            let delta = w.op(weight, &r, |a, b| (a - b).abs())?;
            max_relative = max_relative.max(w.op(&delta, weight, |a, b| a / b)?);
            let mut shift = Q::zero();
            let mut point = Vec::with_capacity(3);
            for i in 0..3 {
                let x = w.op(&pole[i], weight, |a, b| a / b)?;
                let t = narrow(&x)?;
                let r = w.lift(t)?;
                let delta = w.op(&x, &r, |a, b| (a - b).abs())?;
                shift = w.op(&shift, &delta, |a, b| a + b)?;
                low[i] = low[i].min(t);
                high[i] = high[i].max(t);
                point.push(t);
            }
            max_shift = max_shift.max(shift);
            points.push(point);
            weights.push(rounded);
        }
        output.control_points.push(points);
        output.weights.push(weights);
    }
    let mut diameter = Q::zero();
    for (l, h) in low.into_iter().zip(high) {
        let (a, b) = (w.lift(l)?, w.lift(h)?);
        let length = w.op(&b, &a, |a, b| a - b)?;
        diameter = w.op(&diameter, &length, |a, b| a + b)?;
    }
    let relative = w.op(&max_relative, &diameter, |a, b| a * b)?;
    let error = w.op(&max_shift, &relative, |a, b| a + b)?;
    let upper = narrow(&error)?;
    let upper = if w.lift(upper)? < error {
        upper.next_up()
    } else {
        upper
    };
    if w.lift(upper)? < error {
        return Err(Refusal::NotRepresentable);
    }
    Ok(upper)
}

fn failed(r: Refusal) -> Error {
    if r == Refusal::ResourceLimit {
        crate::resource("Surface restriction exhausted its exact arithmetic budget")
    } else {
        Error::new(
            "NURBS_RESTRICTION_UNPROVEN",
            "The restricted tensor net cannot be represented",
        )
    }
}

/// A zero tolerance requests exact storage. No partial crop is returned.
pub fn restrict(
    source: &Surface,
    range: [f64; 4],
    tolerance: f64,
    max_work: u64,
) -> Result<Restriction> {
    source.validate()?;
    let [a, b, c, d] = range;
    check(
        tolerance.is_finite()
            && tolerance >= 0.
            && (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Surface restriction needs finite nonnegative tolerance and bounded work",
    )?;
    check(
        !source.periodic_u
            && !source.periodic_v
            && source.control_points[0][0].len() == 3
            && valid(
                &source.knots_u,
                source.degree_u,
                source.weights.len(),
                [a, b],
            )
            && valid(
                &source.knots_v,
                source.degree_v,
                source.weights[0].len(),
                [c, d],
            ),
        "Expected a positive rectangle in a clamped nonperiodic 3D surface",
    )?;
    if [
        source.knots_u[source.degree_u],
        source.knots_u[source.weights.len()],
        source.knots_v[source.degree_v],
        source.knots_v[source.weights[0].len()],
    ] == range
    {
        return Ok(Restriction {
            surface: source.clone(),
            deviation_upper: 0.,
            work_used: 0,
        });
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let (net, knots_u, knots_v) = crop(source, range, &mut work).map_err(failed)?;
    let mut surface = Surface {
        degree_u: source.degree_u,
        degree_v: source.degree_v,
        knots_u,
        knots_v,
        control_points: Vec::new(),
        weights: Vec::new(),
        periodic_u: false,
        periodic_v: false,
    };
    let deviation_upper = store(net, &mut surface, &mut work).map_err(failed)?;
    if deviation_upper > tolerance {
        return Err(Error::new(
            "NURBS_RESTRICTION_TOLERANCE",
            "The full rectangular restriction exceeds the requested error bound",
        ));
    }
    surface.validate()?;
    Ok(Restriction {
        surface,
        deviation_upper,
        work_used: work.used,
    })
}
