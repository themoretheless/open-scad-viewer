//! Contact on rational sheets via algebraic factors and regular implicit charts.
//! Signs and multiplicities are computed before rounding. Published UV curves
//! and points have continuous storage error bounds. These geometry queries
//! supply no incidence, side-of-material or topology-change certificate.
use super::*;
use crate::analytic_ss::partition::{Chart, Marks, Poly, value};
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};
use nurbs_core::surface_injectivity::{ExactAffineChart, UvEquivalence, certify_chart};

mod atlas;
pub use atlas::{RuledFootprint, RuledPolygon, RuledPartition, RuledRim, partition_ruled_footprints, partition_ruled_surfaces};
pub use atlas::{RuledStack,inspect_ruled_stack};
mod equation;
mod events;
mod reports;
mod storage;
pub(super) use reports::{paired_section, plane_section};

fn q(x: f64) -> Option<Q> {
    Q::from_float(x)
}

struct Law {
    controls: Poly,
    num: Poly,
    top: Poly,
    multiplicity: u32,
}

/// One nonconstant rational arc. The second UV curve (if any) has the
/// same normalized clock, including across transposed and reversed charts.
#[derive(Clone, Debug)]
pub struct QuadraticBranch {
    /// Locally solved parameter (0 = u, 1 = v) on the first sheet.
    pub axis: usize,
    pub first: Curve,
    pub second: Option<Curve>,
    pub multiplicity: u32,
    pub uv_error_upper: f64,
    pub image_error_upper: f64,
}

/// Isolated solution on the closed chart. Multiplicity is the order of the
/// first nonzero term of the bivariate residual at this point.
#[derive(Clone, Debug)]
pub struct QuadraticPoint {
    pub first: [f64; 2],
    pub second: Option<[f64; 2]>,
    pub multiplicity: u32,
    pub uv_error_upper: f64,
    pub image_error_upper: f64,
}

/// Exhaustive on the supported domain. Image bounds concern the exact
/// images of the stored coordinates, excluding roundoff in a later evaluator.
#[derive(Clone, Debug)]
pub struct QuadraticSection {
    /// Preferred solved parameter (0 = u, 1 = v). Regular charts and
    /// entire knot lines may switch direction. Inspect the axis of each arc.
    pub axis: usize,
    pub boxes_visited: usize,
    pub points: Vec<QuadraticPoint>,
    pub branches: Vec<QuadraticBranch>,
}

fn eligible(s: &Surface) -> bool {
    fn clamped(p: usize, k: &[f64]) -> bool {
        (1..=12).contains(&p)
            && k.len() == 2 * p + 2
            && k[..=p].iter().all(|x| *x == k[p])
            && k[p + 1..].iter().all(|x| *x == k[p + 1])
    }
    !s.periodic_u
        && !s.periodic_v
        && s.degree_u.max(s.degree_v) >= 2
        && clamped(s.degree_u, &s.knots_u)
        && clamped(s.degree_v, &s.knots_v)
}

fn solve(
    a: &Surface,
    b: Option<(&Surface, UvEquivalence)>,
    options: Options,
    mut used: usize,
    ruled_first: bool,
    height: impl Fn(usize, usize, &[f64]) -> Option<Q>,
) -> Result<Option<QuadraticSection>> {
    let count = (a.degree_u + 1) * (a.degree_v + 1);
    if used + count >= options.max_boxes {
        return Ok(None);
    }
    used += count;
    let mut net = Vec::with_capacity(a.control_points.len());
    for (i, row) in a.control_points.iter().enumerate() {
        let mut v = Vec::with_capacity(row.len());
        for (j, p) in row.iter().enumerate() {
            let Some(h) = height(i, j, p) else {
                return Ok(None);
            };
            v.push(q(a.weights[i][j]).ok_or_else(|| invalid("Invalid Bezier weight"))? * h);
        }
        net.push(v);
    }
    let Some(storage) = storage::Storage::new(a, b, options) else {
        return Ok(None);
    };
    solve_net(&net, storage, options, used, ruled_first)
}

fn solve_net(
    net: &[Poly],
    storage: storage::Storage,
    options: Options,
    mut used: usize,
    ruled_first: bool,
) -> Result<Option<QuadraticSection>> {
    let mut candidate = None;
    let count = net.len() * net[0].len();
    let degrees = [net.len() - 1, net[0].len() - 1];
    // Standalone contact queries expose the quadratic projection when it
    // exists. The general section also has to support spatial lifting, so
    // keep the simpler rational clock there if the patch is ruled.
    for (axis, linear) in [
        (1, ruled_first),
        (0, ruled_first),
        (1, !ruled_first),
        (0, !ruled_first),
    ] {
        if linear != (degrees[axis] == 1) || (linear && candidate.is_some()) {
            continue;
        }
        used += count;
        if used >= options.max_boxes {
            return Ok(None);
        }
        let eq = if linear {
            equation::ruled(net, axis)
        } else {
            equation::build(net, axis)
        };
        if let Some(eq) = eq {
            let factored = !eq.laws.is_empty();
            candidate = Some((axis, eq));
            if factored {
                break;
            }
        }
    }
    let Some((axis, eq)) = candidate else {
        return atlas::regular_square(net, storage, options, used);
    };
    Ok(events::resolve(axis, eq, storage, options, used)?.map(|c| c.section))
}

/// Returns None for unsupported, overlapping or unresolved input. Only a
/// returned section with no points or arcs classifies the contact as empty.
pub fn quadratic_plane_contacts(
    s: &Surface,
    p: Plane,
    options: Options,
) -> Result<Option<QuadraticSection>> {
    solve_plane(s, p, options, false)
}

fn solve_plane(
    s: &Surface,
    p: Plane,
    options: Options,
    ruled_first: bool,
) -> Result<Option<QuadraticSection>> {
    s.validate()?;
    let options = options.validate()?;
    p.normalized()?;
    let n = [
        q(p.normal[0]).ok_or_else(|| invalid("Invalid plane normal"))?,
        q(p.normal[1]).ok_or_else(|| invalid("Invalid plane normal"))?,
        q(p.normal[2]).ok_or_else(|| invalid("Invalid plane normal"))?,
    ];
    let offset = q(p.offset).ok_or_else(|| invalid("Invalid plane offset"))?;
    if !eligible(s) {
        return atlas::plane(s, n, offset, options, ruled_first);
    }
    solve(s, None, options, 0, ruled_first, |_, _, x| {
        Some(&n[0] * q(x[0])? + &n[1] * q(x[1])? + &n[2] * q(x[2])? - &offset)
    })
}

/// Two charts with a common, proven one-to-one projection. The weights may
/// differ by a positive global factor. Knot origins and scales are independent.
pub fn quadratic_sheet_contacts(
    a: &Surface,
    b: &Surface,
    options: Options,
) -> Result<Option<QuadraticSection>> {
    a.validate()?;
    b.validate()?;
    let options = options.validate()?;
    if !eligible(a) || !eligible(b) {
        return atlas::pair(a, b, options);
    }
    let Some((alignment, Some(h))) = super::graph_pair::alignment::find(a, b, options) else {
        return atlas::pair(a, b, options);
    };
    let mut projection = a.clone();
    for p in projection.control_points.iter_mut().flatten() {
        p[h] = 0.;
    }
    let mut used = (a.degree_u + 1) * (a.degree_v + 1);
    if used >= options.max_boxes {
        return Ok(None);
    }
    if ExactAffineChart::new(&projection).is_none() {
        let report = certify_chart(&projection, options.max_boxes - used)?;
        if !report.proven {
            return Ok(None);
        }
        used += report.spans;
    }
    solve(
        a,
        Some((b, alignment.mapping)),
        options,
        used,
        false,
        |i, j, p| {
            let [k, l] = alignment.indices(i, j);
            Some(q(p[h])? - q(b.control_points[k][l][h])?)
        },
    )
}
