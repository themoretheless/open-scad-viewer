//! Exact partition of freeform layers by an arrangement of rational seams.
//! A common *projection*, not a common flat floor, is required. The sign
//! proof runs on all knot cells before rounding any trim for storage.
//! The consumer must independently check the rounded edges and both lifts.
use super::*;
use crate::analytic_ss::partition::{minus, plus, product, scale};
mod alignment;
use alignment::Clocks;
mod columns;
mod events;
mod footprints;
pub use footprints::{RuledFootprint, RuledPolygon};
mod ovals;
mod profiles;
mod radical;
mod traces;
use profiles::Branch;

#[derive(Clone, Debug)]
pub struct RuledRim {
    /// The face-local curve in native (u,v), followed in this direction.
    pub uv: Curve,
    /// The same traversal in the native chart of every source surface.
    pub pcurves: Vec<Curve>,
    /// One lifted edge per original chart. They share the very same clock
    /// and weights, including on a nonlinear rational seam.
    pub images: Vec<Curve>,
    /// A nontrivial merge of levels occurs on this edge.
    pub seam: bool,
    pub adjacent_panel: Option<usize>,
    /// Rank of each input along the open trace, allowing equalities.
    pub ranks: Vec<usize>,
}

impl RuledRim {
    fn reverse(&mut self) {
        // All segments here are single Bezier arcs, clamped at 0 and 1.
        for c in std::iter::once(&mut self.uv)
            .chain(&mut self.pcurves)
            .chain(&mut self.images)
        {
            c.control_points.reverse();
            c.weights.reverse();
        }
    }
}

#[derive(Clone, Debug)]
pub struct RuledPartition {
    /// Graph ordinate, 0 for U or 1 for V.
    pub axis: usize,
    pub orientation: i8,
    /// From each input UV to the common chart, after domain normalization.
    pub maps: Vec<UvEquivalence>,
    /// Count each shared seam interval exactly once.
    pub seam_count: usize,
    /// Strict order on each open panel. Coincident subcharts share a level.
    pub levels: Vec<Vec<Vec<usize>>>,
    /// One counterclockwise outer loop per panel.
    pub panels: Vec<Vec<RuledRim>>,
    /// Clockwise inner rings, indexed by the same panel numbers.
    pub holes: Vec<Vec<Vec<RuledRim>>>,
    /// Indices of the native UV footprints covering each open panel.
    pub footprints: Vec<Vec<usize>>,
    pub work: usize,
}

impl RuledPartition {
    pub fn rims(&self, panel: usize) -> impl Iterator<Item = &RuledRim> {
        self.panels[panel]
            .iter()
            .chain(self.holes[panel].iter().flatten())
    }
}

fn refuse() -> Error {
    Error::new(
        "NURBS_RULED_PARTITION_UNRESOLVED",
        "No complete freeform partition on common projected rulings within the work limit",
    )
}
fn canonical(s: &Surface) -> bool {
    let clamped = |k: &[f64], p: usize| {
        let n = k.len() - 1 - p;
        k[..=p].iter().all(|&x| x == k[p])
            && k[n..].iter().all(|&x| x == k[n])
            && (1..n).all(|i| k[i] < k[i + p])
    };
    !s.periodic_u
        && !s.periodic_v
        && s.degree_u.max(s.degree_v) <= 12
        && clamped(&s.knots_u, s.degree_u)
        && clamped(&s.knots_v, s.degree_v)
        && s.weights.iter().flatten().all(|w| *w > 0.)
        && s.control_points
            .iter()
            .flatten()
            .all(|p| p.len() == 3 && p.iter().all(|x| x.abs() <= 1e6))
}

/// Resolve height order, coincident patches, contact and transverse cuts.
/// Handles rational graph arrangements and exact rational strip events.
/// Unisolated or unrepresentable events, excess work and chart folds refuse.
pub fn partition_ruled_surfaces(surfaces: &[&Surface], max_work: usize) -> Result<RuledPartition> {
    partition_ruled_footprints(surfaces, &[], max_work)
}

/// Insert finite polygonal or elliptic trims into the same arrangement as the surface
/// intersections. Their coordinates belong to the designated native charts.
pub fn partition_ruled_footprints(
    surfaces: &[&Surface],
    footprints: &[RuledFootprint],
    max_work: usize,
) -> Result<RuledPartition> {
    if !(2..=16).contains(&surfaces.len()) || !(1..=1_000_000).contains(&max_work) {
        return Err(Error::new(
            "NURBS_RULED_INPUT",
            "Expected 2..16 sections and 1..1000000 units of work",
        ));
    }
    for &s in surfaces {
        s.validate()?;
        if !canonical(s) {
            return Err(Error::new(
                "NURBS_RULED_INPUT",
                "Expected clamped positive rational 3D charts of degree 1..12",
            ));
        }
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    partition(surfaces, footprints, &mut work)
}

fn direction(s: &[&Surface], work: &mut Work) -> Option<(Vector, usize)> {
    let mut dir = None::<(Vector, usize)>;
    for &other in &s[1..] {
        for (a, b) in s[0]
            .control_points
            .iter()
            .flatten()
            .zip(other.control_points.iter().flatten())
        {
            work.charge(1)?;
            if a == b {
                continue;
            }
            let d = [
                q(b[0])? - q(a[0])?,
                q(b[1])? - q(a[1])?,
                q(b[2])? - q(a[2])?,
            ];
            if let Some((ray, k)) = &dir {
                if !(0..3).all(|l| &ray[l] * &d[*k] == d[l]) {
                    return None;
                }
            } else {
                let k = (0..3).max_by_key(|&i| d[i].abs())?;
                dir = Some((d.each_ref().map(|x| x / &d[k]), k));
            }
        }
    }
    dir
}

fn partition(s: &[&Surface], input: &[RuledFootprint], work: &mut Work) -> Result<RuledPartition> {
    let frame = alignment::prepare(s, work).ok_or_else(refuse)?;
    let windows = footprints::Windows::new(
        input,
        &Clocks::new(s, &frame.maps).ok_or_else(refuse)?,
        work,
    )?;
    for holes in [true, false] {
        for axis in [1, 0] {
            if let Some(division) =
                columns::arrange(&frame.cells, axis, frame.coordinate, holes, &windows, work)
                && let Some(p) = traces::boundaries(s, &frame, axis, &division, work)
            {
                return Ok(p);
            }
        }
    }
    Err(refuse())
}
