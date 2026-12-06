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

