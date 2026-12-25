//! Lift stored polyline trims into one continuous periodic chart.
//! All returned curves are proposals. The caller must re-prove continuous
//! agreement with every retained spatial edge before publishing a face.
pub(crate) mod poles;
use brep_core::pcurve_repair::{
    PeriodicAxis, SurfacePeriods, TrimReplay, join_seam_polylines, relocate_seam_u,
};
use nurbs_core::{Error, Result, curve::Curve, surface::Surface};

const EPS: f64 = 1e-10;

fn refuse(reason: &'static str) -> Error {
    Error::new("BREP_PCURVE_REPAIR_AMBIGUOUS", reason)
}

pub(crate) fn periods(s: &Surface) -> Result<SurfacePeriods> {
    let axis = |on: bool, knots: &[f64], deg: usize, n: usize| {
        on.then(|| PeriodicAxis::new(knots[deg], knots[n]))
            .transpose()
    };
    Ok(SurfacePeriods {
        u: axis(s.periodic_u, &s.knots_u, s.degree_u, s.control_points.len())?,
        v: axis(
            s.periodic_v,
            &s.knots_v,
            s.degree_v,
            s.control_points[0].len(),
        )?,
    })
}

/// Periods for charts closed by coincident boundary rows, even when the
/// explicit periodic flag is unset. Seam joins use one whole chart period.
pub(crate) fn closed_periods(s: &Surface) -> Result<SurfacePeriods> {
    let axis = |on: bool, knots: &[f64], deg: usize, n: usize| {
        on.then(|| PeriodicAxis::new(knots[deg], knots[n]))
            .transpose()
    };
    Ok(SurfacePeriods {
        u: axis(
            s.periodic_u || s.closed_u(),
            &s.knots_u,
            s.degree_u,
            s.control_points.len(),
        )?,
        v: axis(
            s.periodic_v || s.closed_v(),
            &s.knots_v,
            s.degree_v,
            s.control_points[0].len(),
        )?,
    })
}

/// An authored discontinuity between two adjacent parameter curves is a
/// seam only when at least one whole period separates the two endpoints.
/// Do not allow nearest-period heuristics to shorten either component.
pub(crate) fn join(a: &Curve, b: &Curve, p: SurfacePeriods) -> Result<Option<Curve>> {
    if p.u.is_none() && p.v.is_none() {
        return Ok(None);
    }
    let left = a.evaluate(a.domain()[1])?.point;
    let right = b.evaluate(b.domain()[0])?.point;
    let periodic_jump = [p.u, p.v]
        .into_iter()
        .enumerate()
        .any(|(k, axis)| axis.is_some_and(|x| (left[k] - right[k]).abs() >= x.period() * 0.5));
    if !periodic_jump {
        return Ok(None);
    }
    if [a, b]
        .iter()
        .any(|c| c.periodic || c.degree != 1 || c.weights.iter().any(|x| *x != c.weights[0]))
    {
        return Err(refuse("Seam joining requires polynomial line segments"));
    }
    let proposal = join_seam_polylines(a, b, p, EPS, EPS)?;
    let points = &proposal.curve.control_points;
    if points.len() + 1 != a.control_points.len() + b.control_points.len() {
        return Err(refuse(
            "A seam join changed the number of nonzero polyline segments",
        ));
    }
    for (original, lifted) in [
        (a, &points[..a.control_points.len()]),
        (b, &points[a.control_points.len() - 1..]),
    ] {
        check_translation(original, lifted, p)?;
    }
    Ok(Some(proposal.curve))
}

fn check_translation(c: &Curve, points: &[Vec<f64>], p: SurfacePeriods) -> Result<()> {
    if c.control_points.len() != points.len() {
        return Err(refuse("Seam replay lost a control point"));
    }
    for (k, axis) in [p.u, p.v].into_iter().enumerate() {
        let shift = points[0][k] - c.control_points[0][k];
        let offset = axis.map_or(0., |a| (shift / a.period()).round() * a.period());
        if !offset.is_finite()
            || points
                .iter()
                .zip(&c.control_points)
                .any(|(a, b)| (a[k] - b[k] - offset).abs() > EPS)
        {
            return Err(refuse(
                "Seam replay must translate each trim by whole periods",
            ));
        }
    }
    Ok(())
}

fn seam(axis: PeriodicAxis, curves: &[Curve], k: usize) -> Result<Option<f64>> {
    let length = axis.period();
    let mut ranges = Vec::new();
    for c in curves {
        let (lo, hi) = c
            .control_points
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p[k]), b.max(p[k]))
            });
        if hi - lo >= length {
            return Ok(None);
        }
        let first = axis.wrap(lo)?;
        let last = first + (hi - lo);
        ranges.push([first, last.min(axis.max)]);
        if last > axis.max {
            ranges.push([axis.min, axis.min + (last - axis.max)]);
        }
    }
    ranges.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let Some(first) = ranges.first() else {
        return Ok(None);
    };
    let stop = first[0] + length;
    let mut cursor = first[0];
    let mut best = None;
    let mut gap = EPS * 2.;
    for [lo, hi] in ranges.into_iter().chain([[stop, stop]]) {
        if lo - cursor > gap {
            gap = lo - cursor;
            best = Some(axis.wrap(cursor.midpoint(lo))?);
        }
        cursor = cursor.max(hi);
    }
    Ok(best)
}

/// Choose the largest gap outside the projected supports of *all* loops.
/// This aligns holes with the outer ring even when the file lists them first.
/// A V relocation uses the same proof after transposition of UV only.
pub(crate) fn replay(curves: &mut [Curve], k: usize, axis: PeriodicAxis) -> Result<Option<f64>> {
    if curves.iter().all(|c| {
        c.control_points
            .iter()
            .all(|p| p[k] >= axis.min && p[k] <= axis.max)
    }) {
        // The two exact seam endpoints can still name the same 3D point.
        let at = |u: f64| {
            curves
                .iter()
                .any(|c| c.control_points.iter().any(|p| p[k] == u))
        };
        if !at(axis.min) || !at(axis.max) {
            return Ok(None);
        }
    }
    let Some(origin) = seam(axis, curves, k)? else {
        return Ok(None);
    };
    let trims = curves
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut pcurve = c.clone();
            for p in &mut pcurve.control_points {
                p.swap(0, k);
            }
            TrimReplay {
                persistent_id: i.to_string(),
                pcurve,
            }
        })
        .collect::<Vec<_>>();
    let proposal = relocate_seam_u(axis, origin, 0, &trims, EPS)?;
    let mut changed = false;
    for (c, replayed) in curves.iter_mut().zip(proposal.trims) {
        let mut points = replayed.pcurve.control_points;
        for p in &mut points {
            p.swap(0, k);
        }
        let periods = if k == 0 {
            SurfacePeriods {
                u: Some(axis),
                v: None,
            }
        } else {
            SurfacePeriods {
                v: Some(axis),
                u: None,
            }
        };
        check_translation(c, &points, periods)?;
        if (points[0][k] - c.control_points[0][k]).abs() > axis.period() * 0.5 {
            changed = true;
            // Keep knots, weights and degree. The proposal's reparameterized
            // polyline must not change the clock of the original trim.
            c.control_points = points;
        }
    }
    Ok(changed.then_some(origin))
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrimRepair {
    /// Original file entity, never an index into the rebuilt topology.
    pub entity: usize,
    pub curve: Option<usize>,
    pub action: &'static str,
    pub chart_origin: Option<f64>,
    pub agreement_cells: usize,
}

pub(crate) struct Replay {
    pub changes: Vec<TrimRepair>,
    pub work: usize,
}

/// One chart per face, including every inner loop. Check the candidate edge
/// paths in a private buffer before installing even the first translation.
pub(crate) fn replay_face(
    entity: usize,
    surface: &Surface,
    indices: &[usize],
    loops: &mut [brep_core::Loop],
    edges: &[brep_core::Edge],
    budget: usize,
) -> Result<Replay> {
    use nurbs_core::curve_surface_agreement::{Status, verify};
    let mut result = Replay {
        changes: vec![],
        work: 0,
    };
    let p = periods(surface)?;
    if p.u.is_none() && p.v.is_none() {
        return Ok(result);
    }
    let mut uses = Vec::new();
    let mut paths = Vec::new();
    let mut discontinuous = false;
    for &i in indices {
        let members = &loops[i].coedges;
        for (j, c) in members.iter().enumerate() {
            let path = &c.pcurve;
            let next = &members[(j + 1) % members.len()].pcurve;
            result.work += path.control_points.len();
            if result.work > budget {
                return Err(refuse("Periodic face path budget exhausted"));
            }
            let a = path.evaluate(path.domain()[1])?.point;
            let b = next.evaluate(next.domain()[0])?.point;
            discontinuous |= [p.u, p.v].into_iter().enumerate().any(|(k, axis)| {
                axis.is_some_and(|period| (a[k] - b[k]).abs() >= period.period() * 0.5)
            });
            uses.push((i, j));
            paths.push(path.clone());
        }
    }
    // Preserve already connected source charts, e.g. an authored cylinder
    // whose two seam coedges intentionally span the full period.
    if !discontinuous {
        return Ok(result);
    }
    for (k, axis) in [p.u, p.v].into_iter().enumerate() {
        let Some(axis) = axis else { continue };
        if let Some(origin) = replay(&mut paths, k, axis)? {
            result.changes.push(TrimRepair {
                entity,
                curve: None,
                action: if k == 0 {
                    "relocateSeamU"
                } else {
                    "relocateSeamV"
                },
                chart_origin: Some(origin),
                agreement_cells: 0,
            });
        }
    }
    if result.changes.is_empty() {
        return Ok(result);
    }
    let mut cells = 0;
    for (&(i, j), path) in uses.iter().zip(&paths) {
        let c = &loops[i].coedges[j];
        let limit = budget.saturating_sub(result.work + 1).min(100_000);
        if limit == 0 {
            return Err(refuse("Periodic agreement budget exhausted"));
        }
        let proof = verify(&edges[c.edge].curve, path, surface, c.reversed, 1e-7, limit)?;
        result.work += proof.cells + 1;
        if proof.status != Status::WithinTolerance {
            return Err(refuse("Unproved periodic trim replay"));
        }
        cells += proof.cells;
    }
    for ((i, j), path) in uses.into_iter().zip(paths) {
        loops[i].coedges[j].pcurve = path;
    }
    for change in &mut result.changes {
        change.agreement_cells = cells;
    }
    Ok(result)
}
