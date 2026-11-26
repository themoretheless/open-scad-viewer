//! Complete rectangular quotient charts with authored rational holes.
use super::*;
use crate::root_model::{
    face_periods, overlapping_period_offsets, translate_uv_box, visit_period_offsets,
};
use num_rational::BigRational;
use nurbs_core::trim_domain::Location;

type UvBox = [[f64; 2]; 2];

pub(crate) struct PeriodicRectangleDomain {
    bounds: UvBox,
    periodic: [bool; 2],
    periods: [BigRational; 2],
    holes: Vec<(UvBox, TrimDomain)>,
    tolerance: f64,
}

impl PeriodicRectangleDomain {
    pub(crate) fn new(model: &Model, face_index: usize, tolerance: f64) -> Result<Option<Self>> {
        let face = &model.faces[face_index];
        let surface = &face.surface;
        let periodic = [surface.periodic_u, surface.periodic_v];
        let natural = [
            [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
        ];
        let outer = wire_pcurves(surface, &model.loops[face.outer])?;
        let Some(bounds) = rectangle_closure::inspect(&outer) else {
            return Ok(None);
        };
        for (axis, enabled) in periodic.into_iter().enumerate() {
            if enabled
                && (bounds[axis] != natural[axis]
                    || nurbs_core::periodic_trim::verify_surface_seam_identity(surface, axis)?
                        .is_none())
            {
                return Ok(None);
            }
        }
        let mut holes = Vec::with_capacity(face.holes.len());
        for &id in &face.holes {
            let hole = wire_pcurves(surface, &model.loops[id])?;
            // An open lift does not enclose a bounded hole on its own.
            if nurbs_core::trim_domain::exact_loop_joins(&hole)? != Some(true) {
                return Ok(None);
            }
            let mut hull = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
            for p in hole.iter().flat_map(|curve| &curve.control_points) {
                for axis in 0..2 {
                    hull[axis][0] = hull[axis][0].min(p[axis]);
                    hull[axis][1] = hull[axis][1].max(p[axis]);
                }
            }
            holes.push((hull, TrimDomain::new(&[hole], tolerance)?));
        }
        Ok(Some(Self {
            bounds,
            periodic,
            periods: face_periods(surface),
            holes,
            tolerance,
        }))
    }

    pub(crate) fn qualified_for_rays(
        model: &Model,
        face: usize,
        tolerance: f64,
    ) -> Result<Option<Self>> {
        let face_ref = &model.faces[face];
        let (_, periodic) = face_pcurves(model, face_ref, false)?;
        if !periodic {
            return Ok(None);
        }
        let Some(relocated) = quotient_audit_chart(model, face_ref)? else {
            return Ok(None);
        };
        let audit = nurbs_core::trim_region_audit::inspect(
            &relocated, tolerance, 4096, 100_000, 100_000,
        )?;
        if audit.valid != Some(true) {
            return Ok(None);
        }
        Self::new(model, face, tolerance)
    }

    pub(crate) fn contains_outer_interior(&self, query: UvBox) -> bool {
        query.iter().enumerate().all(|(axis, &[lo, hi])| {
            lo.is_finite()
                && hi.is_finite()
                && lo <= hi
                && (self.periodic[axis] || (self.bounds[axis][0] < lo && hi < self.bounds[axis][1]))
        })
    }

    pub(crate) fn classify(
        &self,
        query: UvBox,
        max_cells: usize,
    ) -> Result<Option<(Location, usize)>> {
        if !self.contains_outer_interior(query) {
            return Ok(None);
        }
        self.classify_holes(query, max_cells).map(Some)
    }

    /// For area integrals the original outer boundary can be included.
    /// Classification of a hole boundary still requires subdivision.
    pub(crate) fn classify_closed_outer(
        &self,
        query: UvBox,
        max_cells: usize,
    ) -> Result<Option<(Location, usize)>> {
        if !query.iter().enumerate().all(|(axis, &[lo, hi])| {
            lo.is_finite() && hi.is_finite() && lo <= hi
                && (self.periodic[axis] || (self.bounds[axis][0] <= lo && hi <= self.bounds[axis][1]))
        }) {
            return Ok(None);
        }
        self.classify_holes(query, max_cells).map(Some)
    }

    fn classify_holes(&self, query: UvBox, max_cells: usize) -> Result<(Location, usize)> {
        let band = query.map(|[lo, hi]| {
            [
                (lo - self.tolerance).next_down(),
                (hi + self.tolerance).next_up(),
            ]
        });
        let mut cells = 0;
        let mut location = Location::Inside;
        for (hull, hole) in &self.holes {
            let ranges = overlapping_period_offsets(band, *hull, &self.periods, self.periodic)?;
            visit_period_offsets(ranges, |offset| {
                if location != Location::Inside {
                    return Ok(());
                }
                let remaining = max_cells.saturating_sub(cells).min(100000);
                if remaining == 0 {
                    location = Location::Unresolved;
                    return Ok(());
                }
                let shift = std::array::from_fn(|axis| {
                    &self.periods[axis] * BigRational::from_integer(offset[axis].into())
                });
                let result = hole.classify(translate_uv_box(query, &shift)?, remaining)?;
                cells += result.cells;
                location = match result.location {
                    Location::Inside => Location::Outside,
                    Location::Outside => Location::Inside,
                    _ => Location::Unresolved,
                };
                Ok(())
            })?;
            if location != Location::Inside {
                break;
            }
        }
        Ok((location, cells))
    }
}

/// Roll a complete rectangular chart to an exact gap between the hulls of
/// its authored holes. The resulting loops are for quotient trim auditing;
/// their artificial outer shores do not become physical BRep boundaries.
pub(super) fn relocate_audit_chart(model: &Model, face: &crate::Face) -> Result<Option<Vec<Vec<Curve>>>> {
    use num_rational::BigRational as Q;
    use num_traits::{ToPrimitive, Zero};

    let surface = &face.surface;
    // The caller has already checked the pairing of the original seam uses.
    // Recover the complete outer rectangle before those uses were opened.
    let loops = std::iter::once(face.outer).chain(face.holes.iter().copied())
        .map(|id| wire_pcurves(surface, &model.loops[id]))
        .collect::<Result<Vec<_>>>()?;
    let Some((outer, holes)) = loops.split_first() else { return Ok(None) };
    let Some(bounds) = rectangle_closure::inspect(outer) else { return Ok(None) };
    let periodic = [surface.periodic_u, surface.periodic_v];
    let natural = [
        [surface.knots_u[surface.degree_u], surface.knots_u[surface.control_points.len()]],
        [surface.knots_v[surface.degree_v], surface.knots_v[surface.control_points[0].len()]],
    ];
    let q = |x| Q::from_float(x).unwrap();
    let binary = |x: Q| x.to_f64().filter(|&v| Q::from_float(v).as_ref() == Some(&x));
    let mut relocated = loops.to_vec();
    for axis in 0..2 {
        if !periodic[axis] {
            continue;
        }
        if bounds[axis] != natural[axis]
            || nurbs_core::periodic_trim::verify_surface_seam_identity(surface, axis)?.is_none()
        {
            return Ok(None);
        }
        let [base, end] = bounds[axis].map(q);
        let period = &end - &base;
        let hulls: Vec<_> = holes.iter().map(|hole| {
            let mut values = hole.iter().flat_map(|c| &c.control_points).map(|point| q(point[axis]));
            let first = values.next()?;
            Some(values.fold([first.clone(), first], |[lo, hi], x| [lo.min(x.clone()), hi.max(x)]))
        }).collect::<Option<_>>().unwrap_or_default();
        if hulls.len() != holes.len() {
            return Ok(None);
        }
        let mut covered = Vec::new();
        for [lo, hi] in &hulls {
            let width = hi - lo;
            if width >= period {
                return Ok(None);
            }
            let start = lo - ((lo - &base) / &period).floor() * &period;
            let stop = &start + width;
            if stop > end {
                covered.push([start, end.clone()]);
                covered.push([base.clone(), stop - &period]);
            } else {
                covered.push([start, stop]);
            }
        }
        covered.sort();
        let mut gaps = Vec::new();
        let mut cursor = base.clone();
        for [lo, hi] in covered {
            if cursor < lo {
                gaps.push([cursor.clone(), lo]);
            }
            cursor = cursor.max(hi);
        }
        if cursor < end {
            gaps.push([cursor, end]);
        }
        let Some(shifts) = gaps.into_iter().find_map(|[lo, hi]| {
            let start = (&lo + &hi) / Q::from_integer(2.into());
            let shifts = std::iter::once(&start - &base)
                .chain(hulls.iter().map(|[lo, _]| ((&start - lo) / &period).ceil() * &period))
                .collect::<Vec<_>>();
            let safe = hulls.iter().zip(&shifts[1..]).all(|([lo, hi], shift)| {
                lo + shift > start && hi + shift < &start + &period
            });
            let exact = loops.iter().zip(&shifts).all(|(wire, shift)| {
                shift.is_zero() || wire.iter().flat_map(|c| &c.control_points)
                    .all(|point| binary(q(point[axis]) + shift).is_some())
            });
            (safe && exact).then_some(shifts)
        }) else {
            return Ok(None);
        };
        for (wire, shift) in relocated.iter_mut().zip(shifts) {
            for point in wire.iter_mut().flat_map(|c| &mut c.control_points) {
                point[axis] = binary(q(point[axis]) + &shift).unwrap();
            }
        }
    }
    Ok(Some(relocated))
}

/// A planar audit surrogate for a singly periodic rectangle: each hole is
/// embedded in its own axial band, and is narrower than one exact period.
/// Enlarging only the audit rectangle therefore preserves hole interactions.
pub(super) fn quotient_audit_chart(model: &Model, face: &crate::Face) -> Result<Option<Vec<Vec<Curve>>>> {
    if let Some(chart) = relocate_audit_chart(model, face)? {
        return Ok(Some(chart));
    }
    let surface = &face.surface;
    let axis = match (surface.periodic_u, surface.periodic_v) {
        (true, false) => 0, (false, true) => 1, _ => return Ok(None),
    };
    let axial = 1 - axis;
    let mut chart = std::iter::once(face.outer).chain(face.holes.iter().copied())
        .map(|id| wire_pcurves(surface, &model.loops[id])).collect::<Result<Vec<_>>>()?;
    let Some(mut bounds) = rectangle_closure::inspect(&chart[0]) else { return Ok(None) };
    let (knots, degree, count) = if axis == 0 {
        (&surface.knots_u, surface.degree_u, surface.control_points.len())
    } else { (&surface.knots_v, surface.degree_v, surface.control_points[0].len()) };
    if bounds[axis] != [knots[degree], knots[count]]
        || nurbs_core::periodic_trim::verify_surface_seam_identity(surface, axis)?.is_none() {
        return Ok(None);
    }
    let exact = |v| BigRational::from_float(v).unwrap();
    let period = exact(bounds[axis][1]) - exact(bounds[axis][0]);
    let mut bands = Vec::new();
    for hole in &chart[1..] {
        let mut hull = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for point in hole.iter().flat_map(|curve| &curve.control_points) {
            for k in 0..2 {
                hull[k][0] = hull[k][0].min(point[k]);
                hull[k][1] = hull[k][1].max(point[k]);
            }
        }
        if !hull.iter().flatten().all(|v| v.is_finite())
            || exact(hull[axis][1]) - exact(hull[axis][0]) >= period
            || hull[axial][0] <= bounds[axial][0] || hull[axial][1] >= bounds[axial][1] {
            return Ok(None);
        }
        bands.push(hull[axial]);
        bounds[axis][0] = bounds[axis][0].min(hull[axis][0] - (knots[count] - knots[degree]));
        bounds[axis][1] = bounds[axis][1].max(hull[axis][1] + (knots[count] - knots[degree]));
    }
    bands.sort_by(|a,b| a[0].total_cmp(&b[0]));
    if bands.windows(2).any(|w| w[0][1] >= w[1][0]) || !bounds[axis].iter().all(|v| v.is_finite()) {
        return Ok(None);
    }
    // Keep authored winding and subdivision of the outer rectangle.
    for point in chart[0].iter_mut().flat_map(|curve| &mut curve.control_points) {
        if point[axis] == knots[degree] { point[axis] = bounds[axis][0]; }
        else if point[axis] == knots[count] { point[axis] = bounds[axis][1]; }
    }
    Ok(Some(chart))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotient_audit_keeps_axially_separated_holes_without_a_free_seam() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let profile = Curve {
            degree: 1,
            knots: vec![-0.25, 0., 0.25, 0.5, 0.75, 1., 1.25],
            control_points: vec![
                vec![0., 0., 0.], vec![1., 0., 0.], vec![1., 1., 0.],
                vec![0., 1., 0.], vec![0., 0., 0.],
            ],
            weights: vec![1.; 5],
            periodic: true,
        };
        model.faces[0].surface = nurbs_core::surface::extrude(&profile, [0., 0., 1.]).unwrap();
        let [outer, first, second] = [0, 1, 2].map(|i| model.faces[i].outer);
        let mut set_loop = |index: usize, points: [[f64; 2]; 4]| {
            for (i, edge) in model.loops[index].coedges.iter_mut().enumerate() {
                edge.pcurve = crate::line(points[i].to_vec(), points[(i + 1) % 4].to_vec());
            }
        };
        set_loop(outer, [[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
        set_loop(first, [[-0.125, 0.125], [-0.125, 0.375], [0.625, 0.375], [0.625, 0.125]]);
        set_loop(second, [[0.5, 0.625], [0.5, 0.875], [1., 0.875], [1., 0.625]]);
        model.faces[0].holes = vec![first, second];
        let face = &model.faces[0];
        assert!(relocate_audit_chart(&model, face).unwrap().is_none());
        let chart = quotient_audit_chart(&model, face).unwrap().unwrap();
        for (hole, authored) in chart[1..].iter().zip([first, second]) {
            assert_eq!(hole, &wire_pcurves(&face.surface, &model.loops[authored]).unwrap());
        }
        let audit = nurbs_core::trim_region_audit::inspect(&chart, 1e-8, 4096, 100_000, 100_000)
            .unwrap();
        assert_eq!(audit.valid, Some(true));

        for point in model.loops[second].coedges.iter_mut().flat_map(|edge| &mut edge.pcurve.control_points) {
            point[1] -= 0.5;
        }
        assert!(quotient_audit_chart(&model, &model.faces[0]).unwrap().is_none());
    }

    #[test]
    fn rational_holes_exclude_their_periodic_images_without_a_seam_boundary() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let profile = Curve {
            degree: 1,
            knots: vec![-0.25, 0., 0.25, 0.5, 0.75, 1., 1.25],
            control_points: vec![
                vec![0., 0., 0.],
                vec![1., 0., 0.],
                vec![1., 1., 0.],
                vec![0., 1., 0.],
                vec![0., 0., 0.],
            ],
            weights: vec![1.; 5],
            periodic: true,
        };
        model.faces[0].surface = nurbs_core::surface::extrude(&profile, [0., 0., 1.]).unwrap();
        let outer = model.faces[0].outer;
        let hole = model.faces[1].outer;
        let mut set_loop = |index, points: [[f64; 2]; 4]| {
            let wire: &mut Loop = &mut model.loops[index];
            for (i, edge) in wire.coedges.iter_mut().enumerate() {
                edge.pcurve =
                    Curve::from_polyline(vec![points[i].to_vec(), points[(i + 1) % 4].to_vec()])
                        .unwrap();
            }
        };
        set_loop(outer, [[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
        set_loop(
            hole,
            [[0.875, 0.25], [0.875, 0.75], [1.125, 0.75], [1.125, 0.25]],
        );
        model.faces[0].holes.push(hole);
        let chart = PeriodicRectangleDomain::new(&model, 0, 1e-8)
            .unwrap()
            .unwrap();

        for (query, expected) in [
            ([[0.97, 1.03], [0.4, 0.6]], Location::Outside),
            ([[-0.03, 0.03], [0.4, 0.6]], Location::Outside),
            ([[0.97, 1.03], [0.8, 0.9]], Location::Inside),
            ([[0.45, 0.55], [0.4, 0.6]], Location::Inside),
            ([[0.86, 0.89], [0.4, 0.6]], Location::Unresolved),
        ] {
            assert_eq!(chart.classify(query, 256).unwrap().unwrap().0, expected);
        }
        assert_eq!(
            chart
                .classify([[0.97, 1.03], [0.4, 0.6]], 1)
                .unwrap()
                .unwrap()
                .0,
            Location::Unresolved
        );
    }
}
