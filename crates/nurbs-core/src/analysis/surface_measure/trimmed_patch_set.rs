use super::*;

#[derive(Clone, Debug)]
pub struct TrimmedPatchSetAreaReport {
    pub total: TrimmedAreaReport,
    /// Area of each patch in input order. Empty if full coverage is unavailable.
    pub components: Vec<AreaReport>,
}

/// Enclose the sum of the areas of a collection of periodic trim patches.
/// Each patch contributes its own retained area, so overlapping world images
/// count with multiplicity. Both cell budgets are shared across all patches.
pub fn periodic_trim_patch_set_area(
    patches: &[crate::trim::periodic_patch::PeriodicTrimPatch],
    tolerance: f64,
    tolerance_uv: f64,
    max_surface_cells: usize,
    max_trim_cells: usize,
) -> Result<TrimmedPatchSetAreaReport> {
    measure_periodic_patch_set(
        patches,
        tolerance,
        tolerance_uv,
        max_surface_cells,
        max_trim_cells,
        |_, _, _| Ok(()),
    )
}

#[derive(Clone, Debug)]
pub struct TrimmedPatchSetCentroidReport {
    pub measure: TrimmedPatchSetAreaReport,
    pub centroid_bounds: Option<[[f64; 2]; 3]>,
}

/// Enclose the common area centroid of all patches under shared work limits.
/// The combined area must be separated from zero.
pub fn periodic_trim_patch_set_centroid(
    patches: &[crate::trim::periodic_patch::PeriodicTrimPatch],
    tolerance: f64,
    tolerance_uv: f64,
    max_surface_cells: usize,
    max_trim_cells: usize,
) -> Result<TrimmedPatchSetCentroidReport> {
    measure_periodic_patch_set_centroid(
        patches,
        tolerance,
        tolerance_uv,
        max_surface_cells,
        max_trim_cells,
        |_| {},
    )
}

#[derive(Clone, Debug)]
pub struct TrimmedPatchSetCentralInertiaReport {
    pub centroid: TrimmedPatchSetCentroidReport,
    /// Inertia of all components about their common area centroid at unit density.
    pub central_inertia_bounds: Option<[[[f64; 2]; 3]; 3]>,
}

#[derive(Clone, Debug)]
pub struct TrimmedPatchSetPrincipalInertiaReport {
    pub central: TrimmedPatchSetCentralInertiaReport,
    /// Enclosures in increasing order for the inertia about the common centroid.
    pub principal_bounds: Option<[[f64; 2]; 3]>,
    pub within_moment_tolerance: bool,
}

impl TrimmedPatchSetCentralInertiaReport {
    /// Extract complete bounds for assembly with other surface pieces.
    pub fn mass_properties_bounds(&self) -> Option<SurfaceMassPropertiesBounds> {
        let area_bounds = self.centroid.measure.total.area.as_ref()?.bounds;
        (area_bounds[0] > 0.).then_some(SurfaceMassPropertiesBounds {
            area_bounds,
            centroid_bounds: self.centroid.centroid_bounds?,
            central_inertia_bounds: self.central_inertia_bounds?,
        })
    }

    /// Enclose the moment about an axis through the common area centroid.
    pub fn bound_axis_moment(&self, direction: [f64; 3]) -> Result<Option<[f64; 2]>> {
        self.central_inertia_bounds
            .map(|bounds| bound_directional_inertia(bounds, direction))
            .transpose()
    }

    /// Translate the common central tensor to a point in model coordinates.
    pub fn bound_inertia_about_point(&self, point: [f64; 3]) -> Result<Option<[[[f64; 2]; 3]; 3]>> {
        let (Some(central), Some(centroid), Some(area)) = (
            self.central_inertia_bounds,
            self.centroid.centroid_bounds,
            self.centroid.measure.total.area.as_ref(),
        ) else {
            return Ok(None);
        };
        bound_inertia_about_point(central, area.bounds, centroid, point).map(Some)
    }

    /// Enclose the inertia of all components around a fixed line.
    pub fn bound_inertia_about_line(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
    ) -> Result<Option<[f64; 2]>> {
        let (Some(central), Some(centroid), Some(area)) = (
            self.central_inertia_bounds,
            self.centroid.centroid_bounds,
            self.centroid.measure.total.area.as_ref(),
        ) else {
            return Ok(None);
        };
        bound_inertia_about_line(central, area.bounds, centroid, point, direction).map(Some)
    }

    /// Enclose the radius of gyration around a fixed line for unit areal density.
    pub fn bound_line_radius_of_gyration(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
    ) -> Result<Option<[f64; 2]>> {
        let Some(area) = self.centroid.measure.total.area.as_ref() else {
            return Ok(None);
        };
        if area.bounds[0] <= 0. {
            return Ok(None);
        }
        self.bound_inertia_about_line(point, direction)?
            .map(|moment| bound_radius_of_gyration(moment, area.bounds))
            .transpose()
    }

    /// Enclose the sorted principal moments of the complete patch set.
    /// Unavailable central inertia remains unavailable in the spectral report.
    pub fn bound_principal_moments(
        self,
        moment_tolerance: f64,
    ) -> Result<TrimmedPatchSetPrincipalInertiaReport> {
        let (principal_bounds, within_moment_tolerance) =
            bound_optional_principal_moments(self.central_inertia_bounds, moment_tolerance)?;
        Ok(TrimmedPatchSetPrincipalInertiaReport {
            central: self,
            principal_bounds,
            within_moment_tolerance,
        })
    }
}

/// Enclose the central inertia of the complete patch set on a shared
/// integration partition. Component offsets from the common centroid are included.
pub fn periodic_trim_patch_set_central_inertia(
    patches: &[crate::trim::periodic_patch::PeriodicTrimPatch],
    tolerance: f64,
    tolerance_uv: f64,
    max_surface_cells: usize,
    max_trim_cells: usize,
) -> Result<TrimmedPatchSetCentralInertiaReport> {
    let mut partitions = Vec::new();
    let centroid = measure_periodic_patch_set_centroid(
        patches,
        tolerance,
        tolerance_uv,
        max_surface_cells,
        max_trim_cells,
        |partition| partitions.push(partition),
    )?;
    let central_inertia_bounds = centroid
        .centroid_bounds
        .map(|bounds| {
            let cells = patches
                .iter()
                .zip(&partitions)
                .flat_map(|(patch, cells)| cells.iter().map(|cell| (&patch.surface, cell)));
            enclose_trimmed_inertia(cells, centroid_intervals(bounds)?)
        })
        .transpose()?;
    Ok(TrimmedPatchSetCentralInertiaReport {
        centroid,
        central_inertia_bounds,
    })
}

#[derive(Clone, Debug)]
pub struct TrimmedPatchSetDensityReport {
    pub measure: TrimmedPatchSetAreaReport,
    /// Component masses in patch order, empty when full area coverage is unavailable.
    pub component_mass_bounds: Vec<[f64; 2]>,
    /// Total mass can be enclosed even when no center of mass is certified.
    pub total_mass_bounds: Option<[f64; 2]>,
    pub mass_properties: Option<SurfaceAssemblyMassBounds>,
    weighted_components: Vec<SurfaceAssemblyMassBounds>,
}

impl TrimmedPatchSetDensityReport {
    /// Enclose the signed distance of the density-weighted center to a plane.
    pub fn center_of_mass_plane_distance(
        &self,
        point: [f64; 3],
        normal: [f64; 3],
    ) -> Result<Option<[f64; 2]>> {
        self.mass_properties
            .map(|_| {
                bound_mass_weighted_centroid_plane_distance(&self.weighted_components, point, normal)
            })
            .transpose()
    }

    /// Enclose the density-weighted tensor about a point in model coordinates.
    pub fn bound_inertia_about_point(&self, point: [f64; 3]) -> Result<Option<[[[f64; 2]; 3]; 3]>> {
        self.mass_properties
            .map(|_| bound_assembly_inertia_about_point(&self.weighted_components, point))
            .transpose()
    }

    /// Enclose inertia about a fixed line using the weighted component tensors.
    pub fn bound_inertia_about_line(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
    ) -> Result<Option<[f64; 2]>> {
        self.mass_properties
            .map(|_| bound_assembly_inertia_about_line(&self.weighted_components, point, direction))
            .transpose()
    }

    /// Return the ordered principal moments and whether all bounds meet tolerance.
    pub fn bound_principal_moments(
        &self,
        tolerance: f64,
    ) -> Result<(Option<PrincipalMomentBounds>, bool)> {
        validate_moment_tolerance(tolerance)?;
        let moments = self
            .mass_properties
            .map(|mass| bound_physical_principal_moments(mass.central_inertia_bounds, tolerance))
            .transpose()?;
        Ok((moments, principal_moments_within_tolerance(moments, tolerance)))
    }

    /// Enclose adjacent spectral gaps of the density-weighted central tensor.
    pub fn bound_principal_moment_gaps(&self, tolerance: f64) -> Result<Option<[[f64; 2]; 2]>> {
        validate_moment_tolerance(tolerance)?;
        self.mass_properties
            .map(|mass| bound_physical_principal_moment_gaps(mass.central_inertia_bounds, tolerance))
            .transpose()
    }

    /// Find every certifiable principal axis, in ascending moment order.
    pub fn bound_principal_axes(
        &self,
        tolerance: f64,
    ) -> Result<Option<[Option<PrincipalAxisCertificate>; 3]>> {
        validate_moment_tolerance(tolerance)?;
        let Some(mass) = self.mass_properties else {
            return Ok(None);
        };
        let tensor = mass.central_inertia_bounds;
        let moments = bound_physical_principal_moments(tensor, tolerance)?;
        let mut axes = [None; 3];
        for (index, axis) in axes.iter_mut().enumerate() {
            *axis = find_principal_axis_from_bounds(tensor, moments, index)?;
        }
        Ok(Some(axes))
    }

    /// Enclose the density-weighted static unbalance about a rotation axis.
    pub fn bound_static_unbalance(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
    ) -> Result<Option<StaticUnbalanceBounds>> {
        self.mass_properties
            .map(|_| bound_assembly_static_unbalance(&self.weighted_components, point, direction))
            .transpose()
    }

    /// Enclose couple unbalance about the supplied axial reference point.
    pub fn bound_couple_unbalance(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
    ) -> Result<Option<CoupleUnbalanceBounds>> {
        self.mass_properties
            .map(|_| bound_assembly_couple_unbalance(&self.weighted_components, point, direction))
            .transpose()
    }

    /// Enclose equivalent unbalance vectors in the two requested planes.
    pub fn bound_two_plane_unbalance(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
        offsets: [f64; 2],
    ) -> Result<Option<[[[f64; 2]; 3]; 2]>> {
        self.mass_properties
            .map(|_| {
                bound_assembly_two_plane_unbalance(
                    &self.weighted_components, point, direction, offsets,
                )
            })
            .transpose()
    }

    /// Check a fixed rotation axis against the density-weighted center of mass.
    pub fn bound_balance_about_line(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
        tolerance: f64,
    ) -> Result<Option<([f64; 2], BalanceTolerance)>> {
        self.mass_properties
            .map(|_| {
                bound_assembly_balance_about_line(
                    &self.weighted_components,
                    point,
                    direction,
                    tolerance,
                )
            })
            .transpose()
    }

    /// Enclose the density-weighted first moment about an oriented plane.
    pub fn first_mass_moment_about_plane(
        &self,
        point: [f64; 3],
        normal: [f64; 3],
    ) -> Result<Option<[f64; 2]>> {
        self.mass_properties
            .map(|_| {
                bound_assembly_first_mass_moment_about_plane(
                    &self.weighted_components,
                    point,
                    normal,
                )
            })
            .transpose()
    }

    /// Enclose the fractional mass of each patch in input order.
    pub fn component_mass_fractions(&self) -> Result<Option<Vec<[f64; 2]>>> {
        bound_component_mass_fractions(&self.component_mass_bounds)
    }
}

/// Enclose each component's mass divided by the sum of all component
/// masses. Return no fractions when the total can be zero.
pub fn bound_component_mass_fractions(
    mass_bounds: &[[f64; 2]],
) -> Result<Option<Vec<[f64; 2]>>> {
    let mut prefix = Vec::with_capacity(mass_bounds.len());
    let mut total = Interval::point(0.);
    for &[lo, hi] in mass_bounds {
        let mass = Interval::new(lo, hi)?;
        check(mass.lo >= 0., "Component mass bounds must be nonnegative")?;
        prefix.push(total);
        total = add_component_masses(total, mass)?;
    }
    if total.lo == 0. {
        return Ok(None);
    }

    let mut fractions = Vec::with_capacity(mass_bounds.len());
    let mut suffix = Interval::point(0.);
    for (&[lo, hi], before) in mass_bounds.iter().zip(prefix).rev() {
        let other = add_component_masses(before, suffix)?;
        // The fraction increases with this mass and decreases with the
        // sum of the other masses.
        let lower = mass_fraction_endpoint(lo, other.hi)?;
        let upper = mass_fraction_endpoint(hi, other.lo)?;
        fractions.push([lower.lo, upper.hi]);
        suffix = add_component_masses(suffix, Interval::new(lo, hi)?)?;
    }
    fractions.reverse();
    Ok(Some(fractions))
}

pub(super) fn add_component_masses(a: Interval, b: Interval) -> Result<Interval> {
    if a.hi == 0. {
        return Ok(b);
    }
    if b.hi == 0. {
        return Ok(a);
    }
    let sum = a.add(b)?;
    sum.intersect(a.lo.max(b.lo), sum.hi)
}

fn mass_fraction_endpoint(mass: f64, other: f64) -> Result<Interval> {
    if mass == 0. {
        return Ok(Interval::point(0.));
    }
    if other == 0. {
        return Ok(Interval::point(1.));
    }
    let scale = mass.max(other);
    let scaled = |value: f64| {
        if value == scale {
            return Ok(Interval::point(1.));
        }
        let quotient = value / scale;
        Interval::new(quotient.next_down().max(0.), quotient.next_up().min(1.))
    };
    let mass = scaled(mass)?;
    let other = scaled(other)?;
    mass.div(mass.add(other)?)?.intersect(0., 1.)
}

/// Measure the mass of periodic trim patches with one areal density interval
/// per patch in input order. The tolerance applies to geometric area, and the
/// two integration limits are shared across the entire set.
pub fn periodic_trim_patch_set_mass_with_density(
    patches: &[crate::trim::periodic_patch::PeriodicTrimPatch],
    densities: &[[f64; 2]],
    tolerance: f64,
    tolerance_uv: f64,
    max_surface_cells: usize,
    max_trim_cells: usize,
) -> Result<TrimmedPatchSetDensityReport> {
    check(
        densities.len() == patches.len()
            && densities
                .iter()
                .all(|&[lo, hi]| lo > 0. && lo <= hi && hi.is_finite()),
        "Each periodic trim patch requires one strictly positive finite density interval",
    )?;
    let mut pieces = Vec::new();
    let mut component_densities = densities.iter().copied();
    let measure = measure_periodic_patch_set(
        patches,
        tolerance,
        tolerance_uv,
        max_surface_cells,
        max_trim_cells,
        |surface, cells, area| {
            let density = component_densities
                .next()
                .ok_or_else(|| crate::numeric_err("Missing trim patch density"))?;
            if area.bounds[0] > 0. {
                let centroid_bounds = enclose_trimmed_centroid(surface, &cells, area)?;
                let central_inertia_bounds = enclose_trimmed_inertia(
                    cells.iter().map(|cell| (surface, cell)),
                    centroid_intervals(centroid_bounds)?,
                )?;
                pieces.push(apply_surface_density(
                    &SurfaceMassPropertiesBounds {
                        area_bounds: area.bounds,
                        centroid_bounds,
                        central_inertia_bounds,
                    },
                    density,
                )?);
            }
            Ok(())
        },
    )?;
    let mut total_mass = Interval::point(0.);
    let component_mass_bounds = measure
        .components
        .iter()
        .zip(densities)
        .map(|(area, density)| {
            let area = Interval::new(area.bounds[0], area.bounds[1])?;
            let mass = area.mul(Interval::new(density[0], density[1])?)?;
            let mass = mass.intersect(0., mass.hi)?;
            total_mass = total_mass.add(mass)?;
            Ok([mass.lo, mass.hi])
        })
        .collect::<Result<Vec<_>>>()?;
    let total_mass_bounds = measure
        .total
        .area
        .as_ref()
        .map(|_| [total_mass.lo.max(0.), total_mass.hi]);
    let mass_properties = (pieces.len() == patches.len())
        .then(|| combine_mass_properties(pieces.iter().copied().map(Ok)))
        .transpose()?;
    Ok(TrimmedPatchSetDensityReport {
        measure,
        component_mass_bounds,
        total_mass_bounds,
        mass_properties,
        weighted_components: pieces,
    })
}

fn measure_periodic_patch_set_centroid(
    patches: &[crate::trim::periodic_patch::PeriodicTrimPatch],
    tolerance: f64,
    tolerance_uv: f64,
    max_surface_cells: usize,
    max_trim_cells: usize,
    mut save_partition: impl FnMut(BinaryHeap<Cell>),
) -> Result<TrimmedPatchSetCentroidReport> {
    let mut moments = None;
    let measure = measure_periodic_patch_set(
        patches,
        tolerance,
        tolerance_uv,
        max_surface_cells,
        max_trim_cells,
        |surface, cells, _| {
            let moments = moments.get_or_insert_with(|| {
                let origin =
                    [0, 1, 2].map(|axis| Interval::point(surface.control_points[0][0][axis]));
                TrimmedFirstMoments::new(origin)
            });
            moments.accumulate(surface, &cells)?;
            save_partition(cells);
            Ok(())
        },
    )?;
    let centroid_bounds = match (measure.total.area.as_ref(), moments) {
        (Some(area), Some(moments)) if area.bounds[0] > 0. => Some(moments.centroid(area)?),
        _ => None,
    };
    Ok(TrimmedPatchSetCentroidReport {
        measure,
        centroid_bounds,
    })
}

fn measure_periodic_patch_set(
    patches: &[crate::trim::periodic_patch::PeriodicTrimPatch],
    tolerance: f64,
    tolerance_uv: f64,
    max_surface_cells: usize,
    max_trim_cells: usize,
    mut consume_partition: impl FnMut(&Surface, BinaryHeap<Cell>, &AreaReport) -> Result<()>,
) -> Result<TrimmedPatchSetAreaReport> {
    check(
        (1..=256).contains(&patches.len())
            && [tolerance, tolerance_uv]
                .iter()
                .all(|t| t.is_finite() && *t > 0.)
            && (1..=100_000).contains(&max_surface_cells)
            && (1..=1_000_000).contains(&max_trim_cells),
        "Trimmed patch set needs 1..256 patches, positive tolerances and valid cell limits",
    )?;
    let mut minima = Vec::with_capacity(patches.len());
    for patch in patches {
        let surface = &patch.surface;
        surface.validate()?;
        let count = |knots: &[f64], degree: usize, controls: usize| {
            knots[degree..=controls]
                .windows(2)
                .filter(|pair| pair[0] < pair[1])
                .count()
        };
        minima.push(
            count(
                &surface.knots_u,
                surface.degree_u,
                surface.control_points.len(),
            ) * count(
                &surface.knots_v,
                surface.degree_v,
                surface.control_points[0].len(),
            ),
        );
    }
    let minimum_surface_cells = minima.iter().sum();
    if minimum_surface_cells > max_surface_cells || max_trim_cells < patches.len() {
        return Ok(TrimmedPatchSetAreaReport {
            total: TrimmedAreaReport {
                area: None,
                minimum_surface_cells,
                trim_cells: 0,
            },
            components: Vec::new(),
        });
    }

    let mut remaining_minimum = minimum_surface_cells;
    let mut surface_cells = 0;
    let mut trim_cells = 0;
    let mut total = Interval::point(0.);
    let mut components = Vec::with_capacity(patches.len());
    let share = (tolerance / patches.len() as f64).max(f64::from_bits(1));
    let mut stop = StopReason::PrecisionLimit;
    for (index, (patch, minimum)) in patches.iter().zip(minima).enumerate() {
        remaining_minimum -= minimum;
        let trim = TrimDomain::new(&patch.trim.loops, tolerance_uv)?;
        let (measure, partition) = trimmed_surface_area_in_domain(
            &patch.surface,
            &trim,
            None,
            share,
            minimum
                + (max_surface_cells - surface_cells - remaining_minimum - minimum)
                    / (patches.len() - index),
            (max_trim_cells - trim_cells) / (patches.len() - index),
        )?;
        let area = measure
            .area
            .ok_or_else(|| crate::numeric_err("Missing prepared trim patch area"))?;
        consume_partition(&patch.surface, partition, &area)?;
        surface_cells += area.cells;
        trim_cells += measure.trim_cells;
        if area.stop_reason == StopReason::WorkLimit {
            stop = StopReason::WorkLimit;
        }
        total = total.add(Interval::new(area.bounds[0], area.bounds[1])?)?;
        components.push(area);
    }
    let area = report(
        Interval::new(total.lo.max(0.), total.hi)?,
        surface_cells,
        tolerance,
        stop,
    )?;
    Ok(TrimmedPatchSetAreaReport {
        total: TrimmedAreaReport {
            area: Some(area),
            minimum_surface_cells,
            trim_cells,
        },
        components,
    })
}
