//! Continuous coverage of original one-sided shape fields, not joined G2 admission.
use super::*;
#[path = "span_fields/field.rs"]
mod field;
#[path = "span_fields/mean_value.rs"]
mod mean_value;
#[path = "span_fields/frontier.rs"]
mod frontier;
use frontier::Frontier;
/// Every original one-sided field is enclosed. No C2 chart join or pole
/// quotient follows; callers must prove those independently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldDecision {
    Enclosed,
    ExceedsTolerance,
    Unresolved,
}
pub struct FieldCoverage {
    pub positions: Positions,
    /// Closed normalized interval covered by the shape-field bounds.
    pub range: [f64; 2],
    pub decision: FieldDecision,
    pub branches: [BranchBounds; 2],
    pub orientation: Option<Orientation>,
    pub one_sided_regular: bool,
    pub cells: usize,
    /// Cells still missing a bound in any viable orientation. Zero alone
    /// does not establish one coherent whole-curve orientation.
    pub pending: usize,
}
struct Cell {
    t: [f64; 2],
    upper: Option<[[f64; 2]; 2]>,
}
fn cell(
    charts: super::SeamCharts<'_>,
    t: [f64; 2],
    tolerances: [f64; 2],
    witnesses: &mut [[f64; 2]; 2],
    work: &mut usize,
    max: usize,
) -> Result<Cell> {
    let super::SeamCharts { p, s, reverse } = charts;
    if t[1] - t[0] <= 1. / 16. && *work < max {
        if let Some((upper, lower)) = mean_value::bounds(p, s, reverse, t, work, max)? {
            for k in 0..2 {
                for j in 0..2 {
                    witnesses[k][j] = witnesses[k][j].max(lower[k][j]);
                }
            }
            return Ok(Cell {
                t,
                upper: Some(upper),
            });
        }
    }
    let upper = field::pair(p, s, reverse, t, work, max)?.map(|x| x.0);
    if *work < max
        && !upper.is_some_and(|u| {
            u.iter()
                .any(|b| b[0] <= tolerances[0] && b[1] <= tolerances[1])
        })
    {
        let mid = t[0] * 0.5 + t[1] * 0.5;
        if let Some((_, lower)) = field::pair(p, s, reverse, [mid, mid], work, max)? {
            for k in 0..2 {
                for j in 0..2 {
                    witnesses[k][j] = witnesses[k][j].max(lower[k][j]);
                }
            }
        }
    }
    Ok(Cell { t, upper })
}
/// Bound the complete original pcurve images, including every intersected
/// original span's one-sided shape. Positive source weights justify hull
/// clipping only; no cropped surface or sampled geometry is substituted.
/// `Enclosed` means field coverage within tolerances and fresh positions.
/// It deliberately does NOT certify chart joins, pole regularity or a solid.
pub fn inspect_span_fields(
    seam: super::PcurveSeam<'_>,
    tolerance: super::G2PcurveTolerance,
    max_cells: usize,
    max_exact: u64,
) -> Result<FieldCoverage> {
    inspect_span_fields_on_range(seam, tolerance, [0., 1.], max_cells, max_exact)
}

/// Prove shape-field coverage only on the given normalized edge interval.
/// Edge positions are still verified over the entire authored correspondence.
pub fn inspect_span_fields_on_range(
    seam: super::PcurveSeam<'_>,
    tolerance: super::G2PcurveTolerance,
    range: [f64; 2],
    max_cells: usize,
    max_exact: u64,
) -> Result<FieldCoverage> {
    let super::PcurveSeam { curve: c, pcurves: p, surfaces: s, reversed: reverse } = seam;
    let super::G2PcurveTolerance { position, normal, curvature } = tolerance;
    check(
        normal.is_finite()
            && (0. ..=2.).contains(&normal)
            && curvature.is_finite()
            && curvature >= 0.
            && 0. <= range[0]
            && range[0] < range[1]
            && range[1] <= 1.,
        "Invalid span field shape tolerances",
    )?;
    let positions = verify_positions(c, p, s, reverse, position, max_cells, max_exact)?;
    let mut work = positions.cells;
    let mut witnesses = [[0_f64; 2]; 2];
    let mut initial = Cell { t: range, upper: None };
    if positions.proven
        && work < max_cells
        && !s.iter().any(|s| s.periodic_u || s.periodic_v)
        && !p.iter().any(|p| p.periodic)
    {
        initial = cell(
            super::SeamCharts { p, s, reverse },
            range,
            [normal, curvature],
            &mut witnesses,
            &mut work,
            max_cells,
        )?;
    }
    let mut frontier = Frontier::default();
    frontier.push(initial);
    loop {
        let upper = frontier.maxima();
        let orientation = upper
            .and_then(|u| (0..2).find(|&k| u[k][0] <= normal && u[k][1] <= curvature))
            .map(|k| {
                if k == 0 {
                    Orientation::Same
                } else {
                    Orientation::Opposite
                }
            });
        let failed = witnesses.map(|b| b[0] > normal || b[1] > curvature);
        let decision = if failed[0] && failed[1] {
            Some(FieldDecision::ExceedsTolerance)
        } else if positions.proven && orientation.is_some() {
            Some(FieldDecision::Enclosed)
        } else if work == max_cells
            || !positions.proven
            || s.iter().any(|s| s.periodic_u || s.periodic_v)
            || p.iter().any(|p| p.periodic)
        {
            Some(FieldDecision::Unresolved)
        } else {
            None
        };
        let result = |decision, frontier: &Frontier| FieldCoverage {
            positions: positions.clone(),
            range,
            decision,
            branches: std::array::from_fn(|k| BranchBounds {
                normal_lower: witnesses[k][0],
                tensor_lower: witnesses[k][1],
                normal_upper: upper.map(|u| u[k][0]),
                tensor_upper: upper.map(|u| u[k][1]),
            }),
            orientation: if decision == FieldDecision::Enclosed {
                orientation
            } else {
                None
            },
            one_sided_regular: upper.is_some(),
            cells: work,
            pending: frontier
                .iter()
                .filter(|c| {
                    c.upper.is_none_or(|u| {
                        !(0..2).any(|k| !failed[k] && u[k][0] <= normal && u[k][1] <= curvature)
                    })
                })
                .count(),
        };
        if let Some(decision) = decision {
            return Ok(result(decision, &frontier));
        }
        let index = frontier.next(upper, failed, [normal, curvature]);
        let old = frontier.get(index);
        let mid = old.t[0] * 0.5 + old.t[1] * 0.5;
        if !(old.t[0] < mid && mid < old.t[1]) {
            return Ok(result(FieldDecision::Unresolved, &frontier));
        }
        let range = old.t;
        let left = cell(super::SeamCharts { p, s, reverse }, [range[0], mid], [normal, curvature], &mut witnesses, &mut work, max_cells)?;
        if work == max_cells && left.upper.is_none() {
            continue;
        }
        let right = cell(super::SeamCharts { p, s, reverse }, [mid, range[1]], [normal, curvature], &mut witnesses, &mut work, max_cells)?;
        if work == max_cells && right.upper.is_none() {
            continue;
        }
        frontier.replace(index, left, right);
    }
}

#[cfg(test)]
#[path = "span_fields/tests.rs"]
mod tests;
