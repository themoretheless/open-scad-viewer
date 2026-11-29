use super::*;
use crate::field;
use nurbs_core::{
    analysis::surface_measure::{
        InstalledCounterweightBounds, TrimmedPatchSetDensityReport,
        bound_distance_to_principal_axis, bound_principal_axis_angle_sine,
        bound_radius_of_gyration, bound_two_plane_counterweight_capacity,
        bound_two_plane_counterweights, bound_two_plane_residual_unbalance,
        classify_two_plane_unbalance, periodic_trim_patch_set_mass_with_density,
    },
    editing::exact_periodic_surface::build_exact_periodic_surface_trim_patches,
};
use std::collections::BTreeMap;
use value_codec::{Value, json};

/// Measure all retained components at distinct areal densities indexed by
/// the supplied outer contours.
pub fn exact_periodic_trim_patch_set_density_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let tolerance: f64 = field(request, "toleranceMm2")?;
    let tolerance_uv: f64 = field(request, "toleranceUv")?;
    let max_work: u64 = field(request, "maxWork")?;
    let max_surface: usize = field(request, "maxSurfaceCells")?;
    let max_trim: usize = field(request, "maxTrimCells")?;
    validate_trimmed_patch_set_limits(tolerance, tolerance_uv, max_surface, max_trim)?;
    let principal = PrincipalOptions::parse(request)?;
    let balance = BalanceOptions::parse(request)?;
    let entries = request
        .get("componentDensities")
        .and_then(Value::as_array)
        .filter(|entries| (1..=256).contains(&entries.len()))
        .ok_or_else(|| input("Expected 1..256 component densities"))?;
    let mut densities = BTreeMap::new();
    for entry in entries {
        let contour: usize = field(entry, "outerContour")?;
        let density: [f64; 2] = field(entry, "densityBoundsKgPerMm2")?;
        if contour >= contours.len()
            || !(density[0] > 0. && density[0] <= density[1] && density[1].is_finite())
            || densities.insert(contour, density).is_some()
        {
            return Err(input(
                "Expected unique contour indices and positive finite density bounds",
            ));
        }
    }
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let build = build_exact_periodic_surface_trim_patches(&source, &contours, max_work)?;
    let mut response = json!({
        "boundsMm2": null, "withinTolerance": false, "surfaceCells": 0,
        "minimumSurfaceCells": null, "trimCells": 0, "workUsed": build.work_used,
        "status": "buildRefused", "componentAreas": [], "componentMasses": [],
        "massBoundsKg": null, "centerOfMassBoundsMm": null, "centralInertiaBoundsKgMm2": null,
    });
    initialize_density_fields(&mut response, &principal, &balance);
    let Some(patches) = build.patches else {
        return Ok(response);
    };
    if patches.len() != densities.len() {
        return Err(input(
            "Expected exactly one density for each retained outer contour",
        ));
    }
    let ordered_densities = patches
        .iter()
        .map(|patch| {
            densities
                .get(&patch.trim.contours[0])
                .copied()
                .ok_or_else(|| input("Missing density for a retained outer contour"))
        })
        .collect::<Result<Vec<_>>>()?;
    let report = periodic_trim_patch_set_mass_with_density(
        &patches,
        &ordered_densities,
        tolerance,
        tolerance_uv,
        max_surface,
        max_trim,
    )?;
    write_balance_fields(&mut response, &balance, &report)?;
    write_principal_fields(&mut response, &principal, &report)?;
    response["massBoundsKg"] = json!(report.total_mass_bounds);
    let fractions = report.component_mass_fractions()?;
    let component_masses = patches
        .iter()
        .zip(report.component_mass_bounds)
        .enumerate()
        .map(|(index, (patch, bounds))| {
            json!({
                "outerContour": patch.trim.contours[0],
                "boundsKg": bounds,
                "massFractionBounds": fractions.as_ref().map(|bounds| bounds[index]),
            })
        })
        .collect::<Vec<_>>();
    response["componentMasses"] = json!(component_masses);
    if let Some(properties) = report.mass_properties {
        response["centerOfMassBoundsMm"] = json!(properties.centroid_bounds);
        response["centralInertiaBoundsKgMm2"] = json!(properties.central_inertia_bounds);
    }
    write_trimmed_patch_set_area(&mut response, &patches, report.measure);
    Ok(response)
}

fn balance_status_name(
    status: nurbs_core::analysis::surface_measure::BalanceTolerance,
) -> &'static str {
    use nurbs_core::analysis::surface_measure::BalanceTolerance;
    match status {
        BalanceTolerance::Within => "within",
        BalanceTolerance::Outside => "outside",
        BalanceTolerance::Undetermined => "undetermined",
    }
}

struct PrincipalOptions {
    reference_point: Option<[f64; 3]>,
    moment_tolerance: Option<f64>,
    include_principal_axes: bool,
    axis_probe: Option<[f64; 3]>,
    axis_probe_direction: Option<[f64; 3]>,
}

impl PrincipalOptions {
    fn parse(request: &Value) -> Result<Self> {
        let reference_point = optional_inertia_reference_point(request)?;
        let moment_tolerance = request
            .get("momentToleranceKgMm2")
            .map(|_| -> Result<f64> {
                let tolerance: f64 = field(request, "momentToleranceKgMm2")?;
                if !tolerance.is_finite() || tolerance <= 0. {
                    return Err(input("Moment tolerance must be positive and finite"));
                }
                Ok(tolerance)
            })
            .transpose()?;
        let include_principal_axes = request
            .get("includePrincipalAxes")
            .map(|_| field::<bool>(request, "includePrincipalAxes"))
            .transpose()?
            .unwrap_or(false);
        if include_principal_axes && moment_tolerance.is_none() {
            return Err(input("Principal axes require a moment tolerance"));
        }
        let axis_probe = request
            .get("principalAxisProbePointMm")
            .map(|_| -> Result<[f64; 3]> {
                let point: [f64; 3] = field(request, "principalAxisProbePointMm")?;
                if !point.iter().all(|value| value.is_finite()) || !include_principal_axes {
                    return Err(input(
                        "Principal axis probe requires a finite point and requested axes",
                    ));
                }
                Ok(point)
            })
            .transpose()?;
        let axis_probe_direction = request
        .get("principalAxisProbeDirection")
        .map(|_| -> Result<[f64; 3]> {
            let direction: [f64; 3] = field(request, "principalAxisProbeDirection")?;
            if !include_principal_axes
                || direction == [0.; 3]
                || !direction.iter().all(|value| value.is_finite())
            {
                return Err(input(
                    "Principal axis alignment requires a finite nonzero direction and requested axes",
                ));
            }
            Ok(direction)
        })
        .transpose()?;
        Ok(Self {
            reference_point,
            moment_tolerance,
            include_principal_axes,
            axis_probe,
            axis_probe_direction,
        })
    }
}

struct BalanceOptions {
    inertia_axis: Option<([f64; 3], [f64; 3])>,
    include_static_unbalance: bool,
    include_couple_unbalance: bool,
    balance_planes: Option<[f64; 2]>,
    counterweight_radii: Option<[f64; 2]>,
    counterweight_mass_limits: Option<[f64; 2]>,
    plane_tolerances: Option<[f64; 2]>,
    installed_counterweights: Option<([InstalledCounterweightBounds; 2], [f64; 2])>,
    axis_balance_tolerance: Option<f64>,
    include_axis_radius: bool,
    center_plane: Option<([f64; 3], [f64; 3])>,
}

impl BalanceOptions {
    fn parse(request: &Value) -> Result<Self> {
        let inertia_axis = optional_inertia_axis(request)?;
        let include_static_unbalance = request
            .get("includeStaticUnbalance")
            .map(|_| field::<bool>(request, "includeStaticUnbalance"))
            .transpose()?
            .unwrap_or(false);
        if include_static_unbalance && inertia_axis.is_none() {
            return Err(input("Static unbalance requires an inertia axis"));
        }
        let include_couple_unbalance = request
            .get("includeCoupleUnbalance")
            .map(|_| field::<bool>(request, "includeCoupleUnbalance"))
            .transpose()?
            .unwrap_or(false);
        if include_couple_unbalance && inertia_axis.is_none() {
            return Err(input("Couple unbalance requires an inertia axis"));
        }
        let balance_planes = request
            .get("balancePlaneOffsetsMm")
            .map(|_| -> Result<[f64; 2]> {
                let [first, second]: [f64; 2] = field(request, "balancePlaneOffsetsMm")?;
                if inertia_axis.is_none()
                    || !first.is_finite()
                    || !second.is_finite()
                    || first >= second
                {
                    return Err(input(
                        "Balance planes require an inertia axis and finite increasing offsets",
                    ));
                }
                Ok([first, second])
            })
            .transpose()?;
        let counterweight_radii = request
            .get("counterweightRadiiMm")
            .map(|_| -> Result<[f64; 2]> {
                let radii: [f64; 2] = field(request, "counterweightRadiiMm")?;
                if balance_planes.is_none() || radii.iter().any(|r| !r.is_finite() || *r <= 0.) {
                    return Err(input(
                        "Counterweights require balance planes and positive finite radii",
                    ));
                }
                Ok(radii)
            })
            .transpose()?;
        let counterweight_mass_limits = request
        .get("counterweightMassLimitsKg")
        .map(|_| -> Result<[f64; 2]> {
            let limits: [f64; 2] = field(request, "counterweightMassLimitsKg")?;
            if counterweight_radii.is_none()
                || limits.iter().any(|limit| !limit.is_finite() || *limit <= 0.)
            {
                return Err(input(
                    "Counterweight capacity requires mounting radii and positive finite mass limits",
                ));
            }
            Ok(limits)
        })
        .transpose()?;
        let plane_tolerances = request
            .get("balancePlaneTolerancesKgMm")
            .map(|_| -> Result<[f64; 2]> {
                let tolerances: [f64; 2] = field(request, "balancePlaneTolerancesKgMm")?;
                if balance_planes.is_none()
                    || tolerances
                        .iter()
                        .any(|value| !value.is_finite() || *value < 0.)
                {
                    return Err(input(
                        "Plane balance requires offsets and finite nonnegative tolerances",
                    ));
                }
                Ok(tolerances)
            })
            .transpose()?;
        let installed_counterweights = request
            .get("installedCounterweights")
            .map(|entries| -> Result<_> {
                let Some(tolerances) = plane_tolerances else {
                    return Err(input("Installed counterweights require plane tolerances"));
                };
                let Some([first, second]) = entries.as_array().map(Vec::as_slice) else {
                    return Err(input("Expected one installed counterweight per plane"));
                };
                let parse = |entry: &Value| -> Result<InstalledCounterweightBounds> {
                    let mass_bounds: [f64; 2] = field(entry, "massBoundsKg")?;
                    let radial_offset_bounds: [[f64; 2]; 3] = field(entry, "radialOffsetBoundsMm")?;
                    if mass_bounds[0] < 0.
                        || !std::iter::once(mass_bounds)
                            .chain(radial_offset_bounds)
                            .all(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo <= hi)
                    {
                        return Err(input(
                            "Invalid installed counterweight mass or offset bounds",
                        ));
                    }
                    Ok(InstalledCounterweightBounds {
                        mass_bounds,
                        radial_offset_bounds,
                    })
                };
                Ok(([parse(first)?, parse(second)?], tolerances))
            })
            .transpose()?;
        let axis_balance_tolerance = request
            .get("axisBalanceToleranceMm")
            .map(|_| -> Result<f64> {
                let tolerance: f64 = field(request, "axisBalanceToleranceMm")?;
                if !tolerance.is_finite() || tolerance < 0. || inertia_axis.is_none() {
                    return Err(input(
                        "Axis balance requires an inertia axis and a finite nonnegative tolerance",
                    ));
                }
                Ok(tolerance)
            })
            .transpose()?;
        let include_axis_radius = include_axis_radius(request, inertia_axis.is_some())?;
        let center_plane = request
            .get("centerOfMassPlane")
            .map(|plane| -> Result<_> {
                let point: [f64; 3] = field(plane, "pointMm")?;
                let normal: [f64; 3] = field(plane, "normal")?;
                if !point.iter().chain(&normal).all(|x| x.is_finite()) || normal == [0.; 3] {
                    return Err(input(
                        "Center of mass plane needs a finite point and nonzero finite normal",
                    ));
                }
                Ok((point, normal))
            })
            .transpose()?;
        Ok(Self {
            inertia_axis,
            include_static_unbalance,
            include_couple_unbalance,
            balance_planes,
            counterweight_radii,
            counterweight_mass_limits,
            plane_tolerances,
            installed_counterweights,
            axis_balance_tolerance,
            include_axis_radius,
            center_plane,
        })
    }
}

fn initialize_density_fields(
    response: &mut Value,
    principal: &PrincipalOptions,
    balance: &BalanceOptions,
) {
    if balance.center_plane.is_some() {
        response["centerOfMassPlaneDistanceBoundsMm"] = Value::Null;
        response["firstMassMomentAboutPlaneBoundsKgMm"] = Value::Null;
    }
    if balance.inertia_axis.is_some() {
        response["axisMomentBoundsKgMm2"] = Value::Null;
    }
    if principal.reference_point.is_some() {
        response["referenceInertiaBoundsKgMm2"] = Value::Null;
    }
    if principal.moment_tolerance.is_some() {
        response["principalMomentBoundsKgMm2"] = Value::Null;
        response["withinMomentTolerance"] = json!(false);
    }
    if balance.include_axis_radius {
        response["axisRadiusOfGyrationBoundsMm"] = Value::Null;
    }
    if principal.include_principal_axes {
        response["principalAxes"] = Value::Null;
    }
    if balance.axis_balance_tolerance.is_some() {
        response["axisBalance"] = Value::Null;
    }
    if balance.include_static_unbalance {
        response["staticUnbalance"] = Value::Null;
    }
    if balance.include_couple_unbalance {
        response["coupleUnbalance"] = Value::Null;
    }
    if balance.balance_planes.is_some() {
        response["twoPlaneUnbalance"] = Value::Null;
    }
    if balance.plane_tolerances.is_some() {
        response["twoPlaneBalance"] = Value::Null;
    }
    if balance.counterweight_radii.is_some() {
        response["twoPlaneCounterweights"] = Value::Null;
    }
    if balance.installed_counterweights.is_some() {
        response["twoPlaneResidualBalance"] = Value::Null;
    }
    if balance.counterweight_mass_limits.is_some() {
        response["twoPlaneCounterweightCapacity"] = Value::Null;
    }
}

fn write_balance_fields(
    response: &mut Value,
    balance: &BalanceOptions,
    report: &TrimmedPatchSetDensityReport,
) -> Result<()> {
    if let Some((point, normal)) = balance.center_plane {
        response["centerOfMassPlaneDistanceBoundsMm"] =
            json!(report.center_of_mass_plane_distance(point, normal)?);
        response["firstMassMomentAboutPlaneBoundsKgMm"] =
            json!(report.first_mass_moment_about_plane(point, normal)?);
    }
    if let Some((point, direction)) = balance.inertia_axis {
        if let Some(offsets) = balance.balance_planes
            && let Some(vectors) = report.bound_two_plane_unbalance(point, direction, offsets)?
        {
            response["twoPlaneUnbalance"] = json!([0, 1].map(|index| {
                json!({"offsetMm": offsets[index], "vectorBoundsKgMm": vectors[index]})
            }));
            if let Some(radii) = balance.counterweight_radii {
                let counterweights = bound_two_plane_counterweights(vectors, radii)?;
                response["twoPlaneCounterweights"] = json!([0, 1].map(|index| {
                    json!({
                        "offsetMm": offsets[index],
                        "radiusMm": radii[index],
                        "massBoundsKg": counterweights[index].mass_bounds,
                        "radialOffsetBoundsMm": counterweights[index].radial_offset_bounds,
                    })
                }));
                if let Some(limits) = balance.counterweight_mass_limits {
                    let capacity = bound_two_plane_counterweight_capacity(vectors, radii, limits)?;
                    response["twoPlaneCounterweightCapacity"] = json!({
                        "status": balance_status_name(capacity.overall_status),
                        "planes": [0, 1].map(|index| json!({
                            "offsetMm": offsets[index],
                            "minimumRadiusBoundsMm": capacity.minimum_radius_bounds[index],
                            "status": balance_status_name(capacity.plane_status[index]),
                        })),
                    });
                }
            }
            if let Some((counterweights, tolerances)) = balance.installed_counterweights {
                let (residual, balance) =
                    bound_two_plane_residual_unbalance(vectors, counterweights, tolerances)?;
                response["twoPlaneResidualBalance"] = json!({
                    "status": balance_status_name(balance.overall_status),
                    "planes": [0, 1].map(|index| json!({
                        "offsetMm": offsets[index],
                        "vectorBoundsKgMm": residual[index],
                        "magnitudeBoundsKgMm": balance.magnitude_bounds[index],
                        "status": balance_status_name(balance.plane_status[index]),
                    })),
                });
            }
            if let Some(tolerances) = balance.plane_tolerances {
                let balance = classify_two_plane_unbalance(vectors, tolerances)?;
                response["twoPlaneBalance"] = json!({
                    "status": balance_status_name(balance.overall_status),
                    "planes": [0, 1].map(|index| json!({
                        "offsetMm": offsets[index],
                        "magnitudeBoundsKgMm": balance.magnitude_bounds[index],
                        "status": balance_status_name(balance.plane_status[index]),
                    })),
                });
            }
        }
        if balance.include_couple_unbalance
            && let Some(unbalance) = report.bound_couple_unbalance(point, direction)?
        {
            response["coupleUnbalance"] = json!({
                "vectorBoundsKgMm2": unbalance.vector_bounds,
                "magnitudeBoundsKgMm2": unbalance.magnitude_bounds,
            });
        }
        if balance.include_static_unbalance
            && let Some(unbalance) = report.bound_static_unbalance(point, direction)?
        {
            response["staticUnbalance"] = json!({
                "vectorBoundsKgMm": unbalance.vector_bounds,
                "magnitudeBoundsKgMm": unbalance.magnitude_bounds,
            });
        }
        if let Some(tolerance) = balance.axis_balance_tolerance
            && let Some((bounds, status)) =
                report.bound_balance_about_line(point, direction, tolerance)?
        {
            let status = balance_status_name(status);
            response["axisBalance"] = json!({"eccentricityBoundsMm": bounds, "status": status});
        }
        let moment = report.bound_inertia_about_line(point, direction)?;
        response["axisMomentBoundsKgMm2"] = json!(moment);
        if balance.include_axis_radius
            && let Some(moment) = moment
            && let Some(mass) = report.total_mass_bounds
            && mass[0] > 0.
        {
            response["axisRadiusOfGyrationBoundsMm"] =
                json!(bound_radius_of_gyration(moment, mass)?);
        }
    }
    Ok(())
}

fn write_principal_fields(
    response: &mut Value,
    principal: &PrincipalOptions,
    report: &TrimmedPatchSetDensityReport,
) -> Result<()> {
    if let Some(point) = principal.reference_point {
        response["referenceInertiaBoundsKgMm2"] = json!(report.bound_inertia_about_point(point)?);
    }
    if let Some(tolerance) = principal.moment_tolerance {
        let (bounds, within_tolerance) = report.bound_principal_moments(tolerance)?;
        response["principalMomentBoundsKgMm2"] = json!(bounds);
        response["withinMomentTolerance"] = json!(within_tolerance);
        if principal.include_principal_axes
            && let Some(axes) = report.bound_principal_axes(tolerance)?
            && let Some(properties) = &report.mass_properties
        {
            let mut values = [Value::Null, Value::Null, Value::Null];
            for (value, axis) in values.iter_mut().zip(axes) {
                if let Some(axis) = axis {
                    *value = json!({
                        "direction": axis.direction,
                        "sinAngleUpper": axis.sin_angle_upper,
                    });
                    if let Some(direction) = principal.axis_probe_direction {
                        value["angleSineBounds"] =
                            json!(bound_principal_axis_angle_sine(axis, direction)?);
                    }
                    if let Some(point) = principal.axis_probe {
                        value["distanceBoundsMm"] = json!(bound_distance_to_principal_axis(
                            axis,
                            properties.centroid_bounds,
                            point,
                        )?);
                    }
                }
            }
            response["principalAxes"] = json!(values);
        }
    }
    Ok(())
}
