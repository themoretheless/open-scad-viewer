use super::*;

#[derive(Clone, Debug)]
pub struct PeriodicTrimDirectionalAreaBounds {
    /// Signed projected area in the orientation of the supplied normal.
    pub bounds: Option<[f64; 2]>,
    pub cells: usize,
    pub minimum_cells: usize,
    pub within_tolerance: bool,
}

impl PeriodicTrimInputEdges {
    /// Enclose the signed projection of a trimmed patch onto a plane with
    /// the given normal. The plane position and the normal magnitude do not
    /// enter the result. Holes retain their canonical opposite orientation.
    pub fn bound_input_patch_area_along_normal(
        &self,
        outer_contour: usize,
        normal: [f64; 3],
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimDirectionalAreaBounds> {
        use crate::distance_bounds::{Interval, box_distance};

        let scale = normal.iter().map(|n| n.abs()).fold(0.0_f64, f64::max);
        crate::check(
            normal.iter().all(|n| n.is_finite()) && scale > 0.,
            "Projected area needs a nonzero finite normal",
        )?;
        crate::check(
            tolerance.is_finite() && tolerance > 0.,
            "Projected area needs positive finite tolerance",
        )?;
        let scale = BigRational::from_float(scale).unwrap();
        let mut scaled = [Interval::point(0.); 3];
        for (out, component) in scaled.iter_mut().zip(normal) {
            let component = BigRational::from_float(component).unwrap() / &scale;
            let [lo, hi] = trim_clock_bracket(&component)?;
            *out = Interval::new(lo, hi)?;
        }
        let (lo, hi) = box_distance(&scaled, &[Interval::point(0.); 3])?;
        let magnitude = Interval::new(lo, hi)?;
        let component_tolerance = (tolerance * 0.5).max(f64::from_bits(1));
        let area =
            self.bound_input_patch_projected_area(outer_contour, component_tolerance, max_cells)?;
        let bounds = area
            .bounds
            .map(|bounds| -> Result<[f64; 2]> {
                let mut dot = Interval::point(0.);
                for (component, [lo, hi]) in scaled.into_iter().zip(bounds) {
                    if component.lo != 0. || component.hi != 0. {
                        dot = dot.add(component.mul(Interval::new(lo, hi)?)?)?;
                    }
                }
                let projected = dot.div(magnitude)?;
                Ok([projected.lo, projected.hi])
            })
            .transpose()?;
        Ok(PeriodicTrimDirectionalAreaBounds {
            within_tolerance: bounds.is_some_and(|[lo, hi]| (hi - lo).next_up() <= tolerance),
            bounds,
            cells: area.cells,
            minimum_cells: area.minimum_cells,
        })
    }
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimMaximumProjection {
    /// Bounds on the maximum signed projected area over all unit normals.
    /// The lower endpoint also bounds the surface area from below.
    pub maximum_bounds: Option<[f64; 2]>,
    pub cells: usize,
    pub minimum_cells: usize,
    pub within_tolerance: bool,
}

impl PeriodicTrimInputEdges {
    /// Enclose the largest oriented area projection of a trimmed patch.
    /// The optimum is the norm of its oriented area vector by
    /// Cauchy–Schwarz. The upper bound concerns the projection alone.
    pub fn bound_input_patch_max_projected_area(
        &self,
        outer_contour: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimMaximumProjection> {
        let area = self.maximum_projection_components(outer_contour, tolerance, max_cells)?;
        Ok(maximum_trim_projection(&area, tolerance)?.0)
    }

    fn maximum_projection_components(
        &self,
        outer_contour: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimProjectedAreaBounds> {
        crate::check(
            tolerance.is_finite() && tolerance > 0.,
            "Maximum projected area needs positive finite tolerance",
        )?;
        let component_tolerance = (tolerance * 0.5).max(f64::from_bits(1));
        self.bound_input_patch_projected_area(outer_contour, component_tolerance, max_cells)
    }
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimProjectionDirection {
    pub maximum: PeriodicTrimMaximumProjection,
    /// Component bounds of the maximizing unit normal. Present when the
    /// oriented area vector is proved to be nonzero.
    pub normal_bounds: Option<[[f64; 2]; 3]>,
}

impl PeriodicTrimInputEdges {
    /// Enclose the direction that maximizes the signed projected area.
    /// The tolerance controls the area enclosure; inspect the direction
    /// intervals separately for angular precision.
    pub fn bound_input_patch_max_projection_direction(
        &self,
        outer_contour: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimProjectionDirection> {
        use crate::distance_bounds::Interval;

        let area = self.maximum_projection_components(outer_contour, tolerance, max_cells)?;
        let (maximum, components) = maximum_trim_projection(&area, tolerance)?;
        let mut normal_bounds = None;
        if let (Some([lo, hi]), Some(components)) = (maximum.maximum_bounds, components)
            && lo > 0.
        {
            let magnitude = Interval::new(lo, hi)?;
            let mut normal = [[0.; 2]; 3];
            for (out, component) in normal.iter_mut().zip(components) {
                let normalized = component.div(magnitude)?.intersect(-1., 1.)?;
                *out = [normalized.lo, normalized.hi];
            }
            normal_bounds = Some(normal);
        }
        Ok(PeriodicTrimProjectionDirection {
            maximum,
            normal_bounds,
        })
    }
}

fn maximum_trim_projection(
    area: &PeriodicTrimProjectedAreaBounds,
    tolerance: f64,
) -> Result<(
    PeriodicTrimMaximumProjection,
    Option<[crate::distance_bounds::Interval; 3]>,
)> {
    use crate::distance_bounds::{Interval, box_distance};

    let components = area
        .bounds
        .map(|[[x0, x1], [y0, y1], [z0, z1]]| -> Result<_> {
            Ok([
                Interval::new(x0, x1)?,
                Interval::new(y0, y1)?,
                Interval::new(z0, z1)?,
            ])
        })
        .transpose()?;
    let maximum_bounds = components
        .map(|components| {
            box_distance(&components, &[Interval::point(0.); 3]).map(|(lo, hi)| [lo, hi])
        })
        .transpose()?;
    Ok((
        PeriodicTrimMaximumProjection {
            within_tolerance: maximum_bounds
                .is_some_and(|[lo, hi]| (hi - lo).next_up() <= tolerance),
            maximum_bounds,
            cells: area.cells,
            minimum_cells: area.minimum_cells,
        },
        components,
    ))
}
