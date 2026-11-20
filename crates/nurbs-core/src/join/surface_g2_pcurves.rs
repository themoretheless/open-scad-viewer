//! Whole owned-curve G2 evidence on original face-local pcurves, including trims.
use crate::{
    Result, check,
    curve::Curve,
    curve_surface_agreement::{self, Status},
    distance_bounds::{Interval as I, box_distance},
    surface::Surface,
    surface_g2::{self, BranchBounds, Orientation},
    surface_join::Decision,
};
#[path = "surface_g2_pcurves/trace_mean_value.rs"]
mod trace_mean_value;
#[path="surface_g2_pcurves/common_basis.rs"]
mod common_basis;
#[path="surface_g2_pcurves/section_jets.rs"]
mod section_jets;
#[path="surface_g2_pcurves/flat_endpoint.rs"]
mod flat_endpoint;
#[path = "surface_g2_pcurves/graph_owned.rs"]
mod graph_owned;
pub use graph_owned::{OwnedGraphInspection,inspect_owned_graph,inspect_owned_graph_oriented};
#[derive(Clone)]
pub struct PositionEvidence {
    pub exact: Option<cad_predicates::BezierIdentityDecision>,
    pub interval: Option<curve_surface_agreement::Report>,
}
#[derive(Clone)]
pub struct Positions {
    pub proven: bool,
    pub upper: Option<f64>,
    pub cells: usize,
    pub exact_work: u64,
    pub sides: [PositionEvidence; 2],
}
pub struct Report {
    pub positions: Positions,
    pub geometric: surface_g2::Report,
}
pub fn verify_positions(
    c: &Curve,
    p: [&Curve; 2],
    s: [&Surface; 2],
    reverse: [bool; 2],
    tol: f64,
    max_cells: usize,
    max_exact: u64,
) -> Result<Positions> {
    verify_positions_impl(c, p, s, reverse, tol, max_cells, max_exact, None)
}

/// Verify the original 3D carrier and both independently authored UV clocks.
/// The common world interval is in natural order and UV intervals follow each
/// coedge traversal. Curves and knots stay in their original representation.
pub fn verify_trimmed_positions(
    c: &Curve,
    p: [&Curve; 2],
    s: [&Surface; 2],
    reverse: [bool; 2],
    intervals: ([f64; 2], [[f64; 2]; 2]),
    tol: f64,
    max_cells: usize,
    max_exact: u64,
) -> Result<Positions> {
    verify_positions_impl(c, p, s, reverse, tol, max_cells, max_exact, Some(intervals))
}

fn verify_positions_impl(
    c: &Curve,
    p: [&Curve; 2],
    s: [&Surface; 2],
    reverse: [bool; 2],
    tol: f64,
    max_cells: usize,
    max_exact: u64,
    intervals: Option<([f64; 2], [[f64; 2]; 2])>,
) -> Result<Positions> {
    c.validate()?;
    for k in 0..2 {
        p[k].validate()?;
        s[k].validate()?;
    }
    check(
        tol.is_finite() && tol >= 0. && max_cells <= 100000 && max_exact <= 1000000,
        "Owned seam position budgets/tolerance are invalid",
    )?;
    check(
        c.control_points[0].len() == 3
            && (0..2)
                .all(|k| p[k].control_points[0].len() == 2 && s[k].control_points[0][0].len() == 3),
        "Owned seam needs a 3D curve, 2D pcurves and 3D surfaces",
    )?;
    if let Some((world, uv)) = intervals {
        let inside = |range: [f64; 2], domain: [f64; 2]| {
            range[0] != range[1]
                && range.into_iter().all(|value| domain[0] <= value && value <= domain[1])
        };
        check(
            world[0] < world[1] && inside(world, c.domain())
                && (0..2).all(|i| inside(uv[i], p[i].domain())),
            "Owned seam intervals must lie inside their original carriers",
        )?;
    }
    let mut out = Positions {
        proven: false,
        upper: None,
        cells: 0,
        exact_work: 0,
        sides: std::array::from_fn(|_| PositionEvidence {
            exact: None,
            interval: None,
        }),
    };
    let mut bounds = [None; 2];
    let half = (tol * 0.5).next_down().max(0.);
    for k in 0..2 {
        let window = intervals.map(|(mut world, uv)| {
            if reverse[k] {
                world.reverse();
            }
            (world, uv[k])
        });
        if out.exact_work < max_exact {
            let remaining = max_exact - out.exact_work;
            let proof = if let Some((world, uv)) = window {
                curve_surface_agreement::verify_exact_trimmed(c, p[k], s[k], false, world, uv, remaining)?
            } else {
                curve_surface_agreement::verify_exact(c, p[k], s[k], reverse[k], remaining)?
            };
            if let Some(r) = &proof {
                out.exact_work += r.work_used;
                if r.outcome == cad_predicates::BezierIdentity::Equal {
                    bounds[k] = Some(0.);
                }
            }
            out.sides[k].exact = proof;
        }
        if bounds[k].is_none() && half > 0. && out.cells < max_cells {
            let remaining = max_cells - out.cells;
            let proof = if let Some((world, uv)) = window {
                let nodes = [[world[0], uv[0]], [world[1], uv[1]]];
                let report = curve_surface_agreement::verify_parameter_correspondence(
                    c, p[k], s[k], &nodes, false, half, remaining,
                )?;
                curve_surface_agreement::Report {
                    status: report.status, cells: report.cells, witness: None, witness_distance: None,
                }
            } else {
                curve_surface_agreement::verify(c, p[k], s[k], reverse[k], half, remaining)?
            };
            out.cells += proof.cells;
            if proof.status == Status::WithinTolerance {
                bounds[k] = Some(half);
            }
            out.sides[k].interval = Some(proof);
        }
    }
    if let [Some(a), Some(b)] = bounds {
        out.upper = Some(if a == 0. && b == 0. {
            0.
        } else {
            (a + b).next_up()
        });
        out.proven = out.upper.is_some_and(|u| u <= tol);
    }
    Ok(out)
}
fn uv_box(
    p: &Curve,
    t: [f64; 2],
    reverse: bool,
    work: &mut usize,
    max: usize,
) -> Result<Option<[[f64; 2]; 2]>> {
    let mut fraction = I::new(t[0], t[1])?;
    if reverse {
        fraction = I::point(1.).sub(fraction)?.intersect(0., 1.)?;
    }
    uv_box_range(p, fraction, p.domain(), work, max)
}
fn uv_box_range(
    p: &Curve,
    fraction: I,
    d: [f64; 2],
    work: &mut usize,
    max: usize,
) -> Result<Option<[[f64; 2]; 2]>> {
    let natural = I::point(d[0])
        .add(I::point(d[1]).sub(I::point(d[0]))?.mul(fraction)?)?
        .intersect(d[0].min(d[1]), d[0].max(d[1]))?;
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    let mut found = false;
    for span in p.degree..p.control_points.len() {
        let lo = natural.lo.max(p.knots[span]);
        let hi = natural.hi.min(p.knots[span + 1]);
        if p.knots[span] == p.knots[span + 1] || lo > hi {
            continue;
        }
        if *work == max {
            return Ok(None);
        }
        *work += 1;
        let box_ = crate::curve_distance::enclosure(p, span, I::new(lo, hi)?)?;
        found = true;
        for k in 0..2 {
            bounds[k][0] = bounds[k][0].min(box_[k].lo);
            bounds[k][1] = bounds[k][1].max(box_[k].hi);
        }
    }
    if !found {
        return Ok(None);
    }
    // Positive rational convex hull also preserves exact constant coordinates,
    // especially a trim on the original chart's natural boundary.
    for k in 0..2 {
        let (lo, hi) = p
            .control_points
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v[k]), hi.max(v[k]))
            });
        let clipped = I::new(bounds[k][0], bounds[k][1])?.intersect(lo, hi)?;
        bounds[k] = [clipped.lo, clipped.hi];
    }
    Ok(Some(bounds))
}
type Distances = [[[f64; 2]; 2]; 2];
fn same_original_trace(p: [&Curve; 2], s: [&Surface; 2], reverse: [bool; 2]) -> bool {
    if s[0] != s[1] {
        return false;
    }
    for (knots, degree, n) in [
        (&s[0].knots_u, s[0].degree_u, s[0].control_points.len()),
        (&s[0].knots_v, s[0].degree_v, s[0].control_points[0].len()),
    ] {
        let max_mult = degree.saturating_sub(2);
        let mut i = 0;
        while i < knots.len() {
            let k = knots[i];
            let mut j = i + 1;
            while j < knots.len() && knots[j] == k {
                j += 1;
            }
            if knots[degree] < k && k < knots[n] && (j - i) > max_mult {
                return false;
            }
            i = j;
        }
    }
    if reverse[0] == reverse[1] {
        return p[0] == p[1];
    }
    let (a, b) = (p[0], p[1]);
    if a.degree != b.degree
        || a.periodic != b.periodic
        || a.control_points.len() != b.control_points.len()
        || a.knots.len() != b.knots.len()
        || !a.control_points.iter().rev().eq(b.control_points.iter())
        || !a.weights.iter().rev().eq(b.weights.iter())
    {
        return false;
    }
    // A rounded reversed knot vector cannot grant identity. Every reflected
    // knot must be exactly representable and equal to the actual other knot.
    let d = a.domain();
    let Some(sum) = crate::exact_curve_segments::exact_add(d[0], d[1]) else {
        return false;
    };
    a.knots
        .iter()
        .rev()
        .zip(&b.knots)
        .all(|(&x, &y)| crate::exact_curve_segments::exact_add(sum, -x) == Some(y))
}
fn pair(
    p: [&Curve; 2],
    s: [&Surface; 2],
    reverse: [bool; 2],
    t: [f64; 2],
    work: &mut usize,
    max: usize,
    windows: Option<[[f64; 2]; 2]>,
) -> Result<Option<Distances>> {
    let mut normals = [[I::point(0.); 3]; 2];
    let mut tensors = [[I::point(0.); 9]; 2];
    for k in 0..2 {
        let uv = if let Some(windows) = windows {
            uv_box_range(p[k], I::new(t[0], t[1])?, windows[k], work, max)?
        } else {
            uv_box(p[k], t, reverse[k], work, max)?
        };
        let Some(uv) = uv else {
            return Ok(None);
        };
        let report = crate::surface_shape_operator::rectangle_bounds(s[k], uv, max - *work)?;
        *work += report.cells;
        let (Some(n), Some(b)) = (report.shape.normal, report.shape.tensor) else {
            return Ok(None);
        };
        for i in 0..3 {
            normals[k][i] = I::new(n[i][0], n[i][1])?;
        }
        for i in 0..3 {
            for j in 0..3 {
                tensors[k][3 * i + j] = I::new(b[i][j][0], b[i][j][1])?;
            }
        }
    }
    let mut distances = [[[0.; 2]; 2]; 2];
    for sign in 0..2 {
        let mut y_n = [I::point(0.); 3];
        for i in 0..3 {
            let x = normals[1][i];
            y_n[i] = if sign == 0 {
                x
            } else {
                I::new(-x.hi, -x.lo)?
            };
        }
        let (lo_n, hi_n) = box_distance(&normals[0], &y_n)?;
        distances[sign][0] = [lo_n, hi_n.min(2.)];

        let mut y_b = [I::point(0.); 9];
        for i in 0..9 {
            let x = tensors[1][i];
            y_b[i] = if sign == 0 {
                x
            } else {
                I::new(-x.hi, -x.lo)?
            };
        }
        let (lo_b, hi_b) = box_distance(&tensors[0], &y_b)?;
        distances[sign][1] = [lo_b, hi_b];
    }
    // Whole original chart/trace identity correlates the shape fields exactly.
    // Both original regularity enclosures above remain mandatory, and position
    // agreement with the actual common 3D curve is checked separately.
    let same_trace = match windows {
        Some([a, b]) => a == b && same_original_trace(p, s, [false; 2]),
        None => same_original_trace(p, s, reverse),
    };
    if same_trace {
        distances[0] = [[0.; 2]; 2];
    }
    Ok(Some(distances))
}
struct Cell {
    t: [f64; 2],
    upper: Option<[[f64; 2]; 2]>,
    lower: [[f64; 2]; 2],
}
/// The two pcurves of a seam, their surfaces and whether each runs reversed.
#[derive(Clone, Copy)]
struct SeamCharts<'a> {
    p: [&'a Curve; 2],
    s: [&'a Surface; 2],
    reverse: [bool; 2],
}
fn cell(
    charts: SeamCharts<'_>,
    t: [f64; 2],
    normal: f64,
    curvature: f64,
    work: &mut usize,
    max: usize,
    windows: Option<[[f64; 2]; 2]>,
) -> Result<Cell> {
    let SeamCharts { p, s, reverse } = charts;
    if windows.is_none() && let Some(bound) = section_jets::upper(charts, t, work, max)? {
        if bound[0] <= normal && bound[1] <= curvature {
            return Ok(Cell {t, upper:Some([bound,[2.,f64::INFINITY]]), lower:[[0.;2];2]});
        }
    }
    if windows.is_none() && let Some(bound)=common_basis::upper(p,s,reverse,t,work,max)? {
        if bound[0]<=normal && bound[1]<=curvature {
            return Ok(Cell {t,upper:Some([bound,[2.,f64::INFINITY]]),lower:[[0.;2];2]});
        }
    }
    // A finite mean-value enclosure supplies whole-cell regularity/upper
    // bounds and midpoint lower witnesses. Reuse this group on short traces
    // instead of querying an independent rectangle pair and midpoint again.
    // Missing mean-value evidence still falls back to the rectangle operator.
    let early_mean_value=windows.is_none() && t[1]-t[0]<=1./16. && !same_original_trace(p,s,reverse) && *work<max;
    if early_mean_value {
        if let Some((upper,lower))=trace_mean_value::bounds(p,s,reverse,t,work,max)? {
            return Ok(Cell {t,upper:Some(upper),lower});
        }
    }
    let full = pair(p, s, reverse, t, work, max, windows)?;
    let mut upper = full.map(|d| d.map(|b| b.map(|x| x[1])));
    if windows.is_none() && !early_mean_value && !upper.is_some_and(|u| u.iter().any(|b| b[0] <= normal && b[1] <= curvature)) && *work < max {
        if let Some(bound) = trace_mean_value::upper(p, s, reverse, t, work, max)? {
            upper = Some(match upper {
                Some(old) => std::array::from_fn(|k| std::array::from_fn(|j| old[k][j].min(bound[k][j]))),
                None => bound,
            });
        }
    }
    let mut lower = [[0.; 2]; 2];
    if !upper.is_some_and(|u| u.iter().any(|b| b[0] <= normal && b[1] <= curvature)) && *work < max
    {
        let middle = t[0] * 0.5 + t[1] * 0.5;
        if let Some(d) = pair(p, s, reverse, [middle, middle], work, max, windows)? {
            lower = d.map(|b| b.map(|x| x[0]));
        }
    }
    Ok(Cell { t, upper, lower })
}
/// A seam curve with its pcurve on each of the two surfaces and whether each pcurve runs reversed.
#[derive(Clone, Copy)]
pub struct PcurveSeam<'a> {
    pub curve: &'a Curve,
    pub pcurves: [&'a Curve; 2],
    pub surfaces: [&'a Surface; 2],
    pub reversed: [bool; 2],
}
/// Position, normal and curvature tolerances with the shared cell and
/// exact-work budgets of one G2 boundary inspection.
#[derive(Clone, Copy, Debug)]
pub struct G2Budget {
    pub tolerances: [f64; 3],
    pub max_cells: usize,
    pub max_exact: u64,
}
/// Position, normal and curvature tolerances of a G2 pcurve seam check.
#[derive(Clone, Copy, Debug)]
pub struct G2PcurveTolerance {
    pub position: f64,
    pub normal: f64,
    pub curvature: f64,
}
/// Position agreement is checked against the actual common curve, not a supplied
/// claim. Shape boxes evaluate original rational jets over complete pcurve image
/// enclosures. Only whole-interval upper bounds grant G2; point boxes can prove
/// violations. One coherent sign applies to normal AND signed curvature tensor
/// over the entire seam. No exact strip, corner, thickness or solid claim follows.
pub fn inspect(
    seam: PcurveSeam<'_>,
    tolerance: G2PcurveTolerance,
    max_cells: usize,
    max_exact: u64,
) -> Result<Report> {
    inspect_impl(seam, tolerance, max_cells, max_exact, None)
}

/// Check position, regularity and shape over both authored UV intervals.
/// The shared world interval is in natural order and both UV intervals follow
/// their respective coedge traversal.
pub fn inspect_trimmed(
    seam: PcurveSeam<'_>,
    world: [f64; 2],
    uv: [[f64; 2]; 2],
    tolerance: G2PcurveTolerance,
    max_cells: usize,
    max_exact: u64,
) -> Result<Report> {
    inspect_impl(seam, tolerance, max_cells, max_exact, Some((world, uv)))
}

#[cfg(test)]
#[test]
fn trimmed_seam_checks_surface_shape_after_matching_independent_clocks() {
    let plane = Surface {
        degree_u: 1, degree_v: 1,
        knots_u: vec![0., 0., 1., 1.], knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2], periodic_u: false, periodic_v: false,
    };
    let mut tilted = plane.clone();
    for row in &mut tilted.control_points {
        row[1][2] = 1.;
    }
    let curve = Curve::from_polyline(vec![vec![0., 0., 0.], vec![1., 0., 0.]]).unwrap();
    let p = Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.]]).unwrap();
    let reverse = Curve::from_polyline(vec![vec![1.5, 0.], vec![-0.5, 0.]]).unwrap();
    let inspect = |support| inspect_trimmed(
        PcurveSeam { curve: &curve, pcurves: [&p, &reverse],
            surfaces: [&plane, support], reversed: [false, true] },
        [0.25, 0.75], [[0.25, 0.75], [0.375, 0.625]],
        G2PcurveTolerance { position: 0., normal: 1e-8, curvature: 1e-8 },
        10_000, 100_000,
    ).unwrap();
    let smooth = inspect(&plane);
    assert!(smooth.positions.proven);
    assert_eq!(smooth.geometric.decision, Decision::WithinTolerance);
    let crease = inspect(&tilted);
    assert!(crease.positions.proven);
    assert_eq!(crease.geometric.decision, Decision::CorrespondenceExceedsTolerance);
}

fn inspect_impl(
    seam: PcurveSeam<'_>,
    tolerance: G2PcurveTolerance,
    max_cells: usize,
    max_exact: u64,
    intervals: Option<([f64; 2], [[f64; 2]; 2])>,
) -> Result<Report> {
    let PcurveSeam { curve: c, pcurves: p, surfaces: s, reversed: reverse } = seam;
    let G2PcurveTolerance { position, normal, curvature } = tolerance;
    check(
        normal.is_finite()
            && (0. ..=2.).contains(&normal)
            && curvature.is_finite()
            && curvature >= 0.,
        "Owned seam shape tolerances are invalid",
    )?;
    let positions = verify_positions_impl(c, p, s, reverse, position, max_cells, max_exact, intervals)?;
    let windows = intervals.map(|(_, mut uv)| {
        for k in 0..2 {
            if reverse[k] {
                uv[k].reverse();
            }
        }
        uv
    });
    let pos_upper = positions.upper.unwrap_or(f64::INFINITY);
    let mut work = positions.cells;
    let make = |decision, work, upper: Option<[[f64; 2]; 2]>, lower: [[f64; 2]; 2], orientation| {
        surface_g2::Report {
            position_bounds: [0., pos_upper],
            branches: std::array::from_fn(|k| BranchBounds {
                normal_lower: lower[k][0],
                tensor_lower: lower[k][1],
                normal_upper: upper.map(|u| u[k][0]),
                tensor_upper: upper.map(|u| u[k][1]),
            }),
            orientation,
            regularity_proven: upper.is_some(),
            decision,
            cells: work,
        }
    };
    if !positions.proven || work == max_cells || s.iter().any(|s| s.periodic_u || s.periodic_v) {
        let geometric = make(Decision::Unresolved, work, None, [[0.; 2]; 2], None);
        return Ok(Report {
            positions,
            geometric,
        });
    }
    if windows.is_none() && let Some(orientation)=flat_endpoint::orientation(s,p) {
        work+=1;
        let bounds=if orientation==Orientation::Same {[[0.,0.],[2.,0.]]}else{[[2.,0.],[0.,0.]]};
        let geometric=make(Decision::WithinTolerance,work,Some(bounds),bounds,Some(orientation));
        return Ok(Report{positions,geometric});
    }
    let charts = SeamCharts { p, s, reverse };
    let mut cells = vec![cell(charts, [0., 1.], normal, curvature, &mut work, max_cells, windows)?];
    // A midpoint counterexample remains valid for the original whole seam
    // after its containing cell is refined or restored on work exhaustion.
    let mut witnesses=[[0_f64;2];2];
    loop {
        let upper = cells.iter().try_fold([[0_f64; 2]; 2], |mut u, c| {
            let x = c.upper?;
            for k in 0..2 {
                for j in 0..2 {
                    u[k][j] = u[k][j].max(x[k][j]);
                }
            }
            Some(u)
        });
        let mut lower = witnesses;
        for c in &cells {
            for k in 0..2 {
                for j in 0..2 {
                    lower[k][j] = lower[k][j].max(c.lower[k][j]);
                }
            }
        }
        witnesses=lower;
        let orientation = upper
            .and_then(|u| (0..2).find(|&k| u[k][0] <= normal && u[k][1] <= curvature))
            .map(|k| if k == 0 { Orientation::Same } else { Orientation::Opposite });
        let failed = lower.map(|b| b[0] > normal || b[1] > curvature);
        let decision = if failed[0] && failed[1] {
            Some(Decision::CorrespondenceExceedsTolerance)
        } else if orientation.is_some() {
            Some(Decision::WithinTolerance)
        } else if work == max_cells {
            Some(Decision::Unresolved)
        } else {
            None
        };
        if let Some(d) = decision {
            let kept = if d == Decision::WithinTolerance { orientation } else { None };
            return Ok(Report { positions, geometric: make(d, work, upper, lower, kept) });
        }
        let at = next_unresolved_cell(&cells, upper, failed, normal, curvature);
        let old = cells.swap_remove(at);
        let mid = old.t[0] * 0.5 + old.t[1] * 0.5;
        if !(old.t[0] < mid && mid < old.t[1]) {
            return Ok(Report { positions, geometric: make(Decision::Unresolved, work, upper, lower, None) });
        }
        let left = cell(charts, [old.t[0], mid], normal, curvature, &mut work, max_cells, windows)?;
        for k in 0..2 {for j in 0..2 {witnesses[k][j]=witnesses[k][j].max(left.lower[k][j]);}}
        if work==max_cells && left.upper.is_none() {cells.push(old);continue;}
        let right = cell(charts, [mid, old.t[1]], normal, curvature, &mut work, max_cells, windows)?;
        for k in 0..2 {for j in 0..2 {witnesses[k][j]=witnesses[k][j].max(right.lower[k][j]);}}
        // Do not erase a valid whole-parent enclosure with an uninspected
        // child merely because the final query consumed the remaining work.
        if work==max_cells && right.upper.is_none() {cells.push(old);continue;}
        cells.push(left);cells.push(right);
    }
}

fn next_unresolved_cell(
    cells: &[Cell],
    upper: Option<[[f64; 2]; 2]>,
    failed: [bool; 2],
    normal: f64,
    curvature: f64,
) -> usize {
    // Spend work on cells that still prevent a coherent orientation from
    // qualifying. Previously the longest already-qualified cells were
    // subdivided again while a short difficult interval remained unresolved.
    // This changes scheduling only: the final all-cell maximum and original
    // position/regularity evidence above remain the admission conditions.
    let ratio = |bound: f64, tolerance: f64| {
        if bound == 0. { 0. } else if tolerance == 0. { f64::INFINITY } else { bound / tolerance }
    };
    let target = upper.and_then(|u| {
        (0..2).filter(|&k| !failed[k]).min_by(|&a, &b| {
            let score = |k: usize| ratio(u[k][0], normal).max(ratio(u[k][1], curvature));
            score(a).total_cmp(&score(b))
        })
    });
    cells
        .iter()
        .enumerate()
        .filter(|(_, c)| match (c.upper, target) {
            (None, _) => true,
            (Some(u), Some(k)) => u[k][0] > normal || u[k][1] > curvature,
            (Some(_), None) => false,
        })
        .max_by(|(_, a), (_, b)| (a.t[1] - a.t[0]).total_cmp(&(b.t[1] - b.t[0])))
        .unwrap()
        .0
}

#[cfg(test)]
mod trace_identity_tests {
    use super::*;
    #[test]
    fn chart_trace_identity_requires_exact_knots_and_fresh_regularity_and_positions() {
        let s = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let pc = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![0.25, 0.5], vec![0.5, 0.25], vec![0.75, 0.5]],
            weights: vec![1.; 3],
            periodic: false,
        };
        let back = pc.reverse().unwrap();
        assert!(same_original_trace([&pc, &back], [&s, &s], [false, true]));
        assert!(!same_original_trace([&pc, &back], [&s, &s], [false, false]));
        let mut changed = back.clone();
        changed.control_points[1][0] += 1e-12;
        assert!(!same_original_trace(
            [&pc, &changed],
            [&s, &s],
            [false, true]
        ));
        let mut changed = back.clone();
        changed.knots[0] = 1e-16;
        assert!(!same_original_trace(
            [&pc, &changed],
            [&s, &s],
            [false, true]
        ));
        let spline = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 0.1, 1., 1., 1.],
            control_points: vec![
                vec![0.25, 0.5],
                vec![0.4, 0.25],
                vec![0.6, 0.25],
                vec![0.75, 0.5],
            ],
            weights: vec![1.; 4],
            periodic: false,
        };
        let rounded_back = spline.reverse().unwrap();
        spline.validate().unwrap();
        rounded_back.validate().unwrap();
        assert!(!same_original_trace(
            [&spline, &rounded_back],
            [&s, &s],
            [false, true]
        ));
        let curve = Curve {
            control_points: pc
                .control_points
                .iter()
                .map(|p| vec![p[0], p[1], 0.])
                .collect(),
            ..pc.clone()
        };
        let proof = inspect(
            PcurveSeam { curve: &curve, pcurves: [&pc, &back], surfaces: [&s, &s], reversed: [false, true] },
            G2PcurveTolerance { position: 1e-7, normal: 1e-5, curvature: 1e-4 },
            100000,
            1000000,
        )
        .unwrap();
        assert_eq!(proof.geometric.decision, Decision::WithinTolerance);
        let mut wrong = curve.clone();
        wrong.control_points[1][2] = 0.01;
        let proof = inspect(
            PcurveSeam { curve: &wrong, pcurves: [&pc, &back], surfaces: [&s, &s], reversed: [false, true] },
            G2PcurveTolerance { position: 1e-7, normal: 1e-5, curvature: 1e-4 },
            100000,
            1000000,
        )
        .unwrap();
        assert!(!proof.positions.proven);
        assert_ne!(proof.geometric.decision, Decision::WithinTolerance);
        let mut singular = s.clone();
        singular.control_points[1] = singular.control_points[0].clone();
        let mut work = 0;
        assert!(
            pair(
                [&pc, &back],
                [&singular, &singular],
                [false, true],
                [0., 1.],
                &mut work,
                100000,
                None,
            )
            .unwrap()
            .is_none()
        );
    }
}

/// Native ownership of positions proved on literal original coefficients.
/// Public report fields cannot construct this token. This is positional
/// admission only: a new G2 decision still requires fresh geometric inspection.
#[derive(Clone)]
pub struct OwnedPositions {
    curve: Curve,
    pcurves: [Curve; 2],
    surfaces: [Surface; 2],
    reversed: [bool; 2],
    tolerance: f64,
}
impl OwnedPositions {
    /// Only the actual stored definition/orientation may reuse admission.
    /// Coefficient equality establishes identity of the inspected input, not
    /// exact equality between different curve and surface representations.
    pub fn matches(&self,c:&Curve,p:&Curve,s:&Surface,reversed:bool,tolerance:f64)->bool {
        tolerance.is_finite() && self.tolerance<=tolerance && &self.curve==c
            && (0..2).any(|k|&self.pcurves[k]==p && &self.surfaces[k]==s && self.reversed[k]==reversed)
    }
    pub fn reverify(&self)->Result<()> {
        let proof=verify_positions(&self.curve,[&self.pcurves[0],&self.pcurves[1]],
            [&self.surfaces[0],&self.surfaces[1]],self.reversed,self.tolerance,100000,1000000)?;
        check(proof.proven,"Original owned seam positions remain unproven")
    }
}
pub struct OwnedInspection {
    pub report: Report,
    pub positions: Option<OwnedPositions>,
}
/// Inspect actual coefficients once; retain private positional snapshots only
/// after fresh full-curve admission. The G2 report is computed by inspect with
/// the same caller limits, without trusting a stored report or Boolean flag.
pub fn inspect_owned(
    seam: PcurveSeam<'_>,
    tolerance: G2PcurveTolerance,
    max_cells: usize,
    max_exact: u64,
)->Result<OwnedInspection> {
    let PcurveSeam { curve: c, pcurves: p, surfaces: s, reversed } = seam;
    let G2PcurveTolerance { position, normal, curvature } = tolerance;
    let report=inspect(
        PcurveSeam { curve: c, pcurves: p, surfaces: s, reversed },
        G2PcurveTolerance { position, normal, curvature },
        max_cells,
        max_exact,
    )?;
    let positions=report.positions.proven.then(||OwnedPositions {
        curve:c.clone(),pcurves:p.map(Clone::clone),surfaces:s.map(Clone::clone),reversed,tolerance:position,
    });
    Ok(OwnedInspection {report,positions})
}

#[path="surface_g2_pcurves/collar_owned.rs"]
mod collar_owned;
pub use collar_owned::{CollarSource,OwnedCollarInspection,inspect_owned_collar};

#[path = "surface_g2_pcurves/span_fields.rs"]
mod span_fields;
pub use span_fields::{FieldCoverage, FieldDecision, inspect_span_fields, inspect_span_fields_on_range};

#[path = "surface_g2_pcurves/jet_join.rs"]
mod jet_join;
pub use jet_join::{inspect_original_patch_pair, SpanJoinReport, inspect_original_span_join, inspect_original_geometric_span_join};

pub use jet_join::{ExtrusionBoundaryReport,inspect_extrusion_boundary,inspect_planar_boundary};
