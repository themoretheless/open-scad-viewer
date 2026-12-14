//! Exact factorization of homogeneous plane residuals on a tensor-product
//! surface. For Fᵢⱼ = wᵢⱼ(n·Pᵢⱼ-d), prove Fᵢⱼ Fₐᵦ = Fᵢᵦ Fₐⱼ on the original
//! binary64 data. A nonzero pivot reduces every zero and sign question to
//! two univariate problems, even with nonseparable weights. The denominators
//! of the source and both profile curves remain strictly positive.
use super::{Classification, inspect_with_exact_budget};
use crate::{
    Result, check, curve::Curve, normal_alignment::derivative_path_bounds, resource,
    surface::Surface,
};
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub parameter_tolerance: f64,
    pub distance_tolerance: f64,
    pub max_cells: usize,
    pub max_exact_work: u64,
}

#[derive(Clone, Debug)]
pub struct Root {
    pub bounds: [f64; 2],
    pub parameter: f64,
    /// One entry per contributing span, in source order.
    pub orders: Vec<Option<usize>>,
    /// Along the entire output isocurve, even at the fastest opposite edge.
    pub displacement_bound: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Band {
    /// Endpoints at the published representatives of the adjacent roots.
    /// Sign is proved on the open interval between the true roots.
    pub range: [f64; 2],
    pub sign: i8,
}

#[derive(Clone, Debug)]
pub struct Partition {
    pub roots: Vec<Root>,
    pub bands: Vec<Band>,
}

#[derive(Clone, Debug)]
pub struct TensorPartition {
    /// Multiply both band signs by this sign to recover the original side.
    /// A zero pivot denotes an everywhere coincident patch.
    pub pivot_sign: i8,
    pub axes: [Partition; 2],
    pub cells: usize,
    pub exact_work: u64,
}

struct Budget {
    limits: Limits,
    used: usize,
    exact: u64,
}
impl Budget {
    fn charge(&mut self, work: usize) -> Result<()> {
        self.used = self.used.saturating_add(work);
        if self.used > self.limits.max_cells {
            return Err(resource("Tensor plane partition exceeded its cell limit"));
        }
        Ok(())
    }
    fn remaining(&self) -> Result<usize> {
        let n = self.limits.max_cells - self.used;
        if n == 0 {
            Err(resource("Tensor plane partition exhausted its cell limit"))
        } else {
            Ok(n)
        }
    }
}

fn sign(x: &Q) -> i8 {
    if x.is_positive() {
        1
    } else if x.is_negative() {
        -1
    } else {
        0
    }
}

fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| crate::input("Expected a finite tensor coefficient"))
}

fn domain(s: &Surface) -> [[f64; 2]; 2] {
    [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ]
}

/// Evaluate the homogeneous scalar spline exactly in a cell already proved
/// root-free (or coincident). One interior sign therefore determines it all.
fn side(c: &Curve, values: &[Q], t: f64, budget: &mut Budget) -> Result<i8> {
    let p = c.degree;
    let k = &c.knots;
    let i = k.partition_point(|x| *x <= t) - 1;
    budget.charge(p * (p + 1) / 2)?;
    let mut h = values[i - p..=i].to_vec();
    let t = q(t)?;
    for level in 1..=p {
        for j in (level..=p).rev() {
            let index = i - p + j;
            let (a, b) = (q(k[index])?, q(k[index + p + 1 - level])?);
            if a >= b {
                return Err(crate::input("Degenerate tensor span"));
            }
            h[j] = ((&b - &t) * &h[j - 1] + (&t - &a) * &h[j]) / (&b - &a);
        }
    }
    Ok(sign(&h[p]))
}

fn displacement(s: &Surface, axis: usize, b: [f64; 2], budget: &mut Budget) -> Result<f64> {
    if b[0] == b[1] {
        return Ok(0.);
    }
    let mut rectangle = domain(s);
    rectangle[axis] = b;
    let (bounds, count) = derivative_path_bounds(s, rectangle, axis, budget.remaining()?)?;
    budget.charge(count)?;
    let bounds = bounds.ok_or_else(|| resource("Cannot enclose every tensor root strip"))?;
    let norm2 = bounds.components().into_iter().fold(0_f64, |sum, [a, b]| {
        let d = a.abs().max(b.abs());
        (sum + (d * d).next_up()).next_up()
    });
    Ok((norm2.sqrt().next_up() * (b[1] - b[0]).next_up()).next_up())
}

struct Factor<'a> {
    surface: &'a Surface,
    axis: usize,
    profile: Curve,
    values: Vec<Q>,
}

impl Factor<'_> {
    fn partition(
        &self,
        normal: [f64; 3],
        offset: f64,
        budget: &mut Budget,
    ) -> Result<Option<Partition>> {
        let c = &self.profile;
        let tol = budget.limits;
        let report = inspect_with_exact_budget(
            c,
            normal,
            offset,
            tol.parameter_tolerance,
            budget.remaining()?,
            tol.max_exact_work - budget.exact,
        )?;
        budget.charge(report.work)?;
        budget.exact += report.exact_predicate_work;
        if !report.coverage_resolved {
            if report.exact_predicate_budget_exhausted || budget.used == tol.max_cells {
                return Err(resource(
                    "Tensor plane isolation exhausted its proof allowance",
                ));
            }
            return Ok(None);
        }
        let mut roots = Vec::new();
        let mut cuts = Vec::from(c.domain().map(|t| [t, t]));
        for event in report.root_events() {
            let bounds = event.parameter_bounds;
            if bounds[1] - bounds[0] > tol.parameter_tolerance {
                return Ok(None);
            }
            let movement = displacement(self.surface, self.axis, bounds, budget)?;
            if !movement.is_finite() || movement > tol.distance_tolerance {
                return Ok(None);
            }
            roots.push(Root {
                bounds,
                parameter: bounds[0].midpoint(bounds[1]),
                orders: event
                    .cells
                    .iter()
                    .map(|&i| report.cells[i].root_multiplicity)
                    .collect(),
                displacement_bound: movement,
            });
            cuts.push(bounds);
        }
        for cell in report
            .cells
            .iter()
            .filter(|r| r.classification == Classification::Coincident)
        {
            cuts.extend(cell.domain.map(|t| [t, t]));
        }
        cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        cuts.dedup_by(|a, b| *a == *b && a[0] == a[1]);
        let mut bands: Vec<Band> = Vec::new();
        for pair in cuts.windows(2) {
            let [a, b] = [pair[0][1], pair[1][0]];
            let t = a.midpoint(b);
            if !(a < t && t < b) {
                return Ok(None);
            }
            let sign = side(c, &self.values, t, budget)?;
            if sign == 0
                && !report.cells.iter().any(|r| {
                    r.classification == Classification::Coincident
                        && r.domain[0] <= t
                        && t <= r.domain[1]
                })
            {
                return Ok(None);
            }
            let range = [pair[0][0].midpoint(a), b.midpoint(pair[1][1])];
            if let Some(last) = bands.last_mut()
                && last.sign == sign
            {
                last.range[1] = range[1];
            } else {
                bands.push(Band { range, sign });
            }
        }
        Ok(Some(Partition { roots, bands }))
    }
}

fn continuous(k: &[f64], p: usize, n: usize) -> bool {
    (p + 1..n).all(|i| k[i] == k[p] || k[i] == k[n] || k[i] != k[i - p])
}

/// Partition the finite UV rectangle using the actual original coefficients.
/// None means that separability, isolation, or the requested physical error
/// could not be established. A nonseparable field is never chordized.
pub fn partition(
    s: &Surface,
    normal: [f64; 3],
    offset: f64,
    limits: Limits,
) -> Result<Option<TensorPartition>> {
    s.validate()?;
    check(
        normal.iter().all(|x| x.is_finite())
            && normal.iter().any(|x| *x != 0.)
            && offset.is_finite()
            && (1..=100_000).contains(&limits.max_cells)
            && limits.max_exact_work <= cad_predicates::MAX_WORK
            && [limits.parameter_tolerance, limits.distance_tolerance]
                .iter()
                .all(|x| x.is_finite() && *x > 0.),
        "Invalid tensor plane, tolerance or budget",
    )?;
    let [n, m] = [s.control_points.len(), s.control_points[0].len()];
    if s.periodic_u
        || s.periodic_v
        || n > 256
        || m > 256
        || s.degree_u > 25
        || s.degree_v > 25
        || !continuous(&s.knots_u, s.degree_u, n)
        || !continuous(&s.knots_v, s.degree_v, m)
    {
        return Ok(None);
    }
    let mut budget = Budget {
        limits,
        used: 0,
        exact: 0,
    };
    budget.charge(n * m)?;
    let [x, y, z] = normal.map(q);
    let (x, y, z, d) = (x?, y?, z?, q(offset)?);
    let mut field = Vec::with_capacity(n * m);
    for (p, &w) in s
        .control_points
        .iter()
        .flatten()
        .zip(s.weights.iter().flatten())
    {
        field.push((&x * q(p[0])? + &y * q(p[1])? + &z * q(p[2])? - &d) * q(w)?);
    }
    let Some(index) = field.iter().position(|f| !f.is_zero()) else {
        return Ok(Some(TensorPartition {
            pivot_sign: 0,
            axes: domain(s).map(|range| Partition {
                roots: vec![],
                bands: vec![Band { range, sign: 0 }],
            }),
            cells: budget.used,
            exact_work: 0,
        }));
    };
    let (a, b) = (index / m, index % m);
    let pivot = &field[index];
    for (i, f) in field.iter().enumerate() {
        if f * pivot != &field[(i / m) * m + b] * &field[a * m + i % m] {
            return Ok(None);
        }
    }
    let factor = |axis: usize| {
        let (degree, knots, count) = if axis == 0 {
            (s.degree_u, &s.knots_u, n)
        } else {
            (s.degree_v, &s.knots_v, m)
        };
        let pair = |i| if axis == 0 { (i, b) } else { (a, i) };
        Factor {
            surface: s,
            axis,
            profile: Curve {
                degree,
                knots: knots.clone(),
                periodic: false,
                control_points: (0..count)
                    .map(pair)
                    .map(|(i, j)| s.control_points[i][j].clone())
                    .collect(),
                weights: (0..count).map(pair).map(|(i, j)| s.weights[i][j]).collect(),
            },
            values: (0..count)
                .map(pair)
                .map(|(i, j)| field[i * m + j].clone())
                .collect(),
        }
    };
    let Some(u) = factor(0).partition(normal, offset, &mut budget)? else {
        return Ok(None);
    };
    let Some(v) = factor(1).partition(normal, offset, &mut budget)? else {
        return Ok(None);
    };
    Ok(Some(TensorPartition {
        pivot_sign: sign(pivot),
        axes: [u, v],
        cells: budget.used,
        exact_work: budget.exact,
    }))
}
