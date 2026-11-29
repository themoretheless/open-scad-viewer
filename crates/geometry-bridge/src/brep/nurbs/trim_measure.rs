use super::*;

/// Enclose the signed YZ, ZX and XY projected areas of one periodic trim face.
pub fn exact_periodic_trim_patch_area_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_patch_area_response(request, None)
}

/// Enclose the signed projected area in the direction of the requested normal.
pub fn exact_periodic_trim_directional_area_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    let normal: [f64; 3] = crate::field(request, "normal")?;
    if normal.iter().any(|n| !n.is_finite()) || normal == [0.; 3] {
        return Err(input("Projected area needs a nonzero finite normal"));
    }
    periodic_trim_patch_area_response(request, Some(normal))
}

fn periodic_trim_patch_area_response(
    request: &value_codec::Value,
    normal: Option<[f64; 3]>,
) -> Result<value_codec::Value> {
    use crate::field;
    use nurbs_core::editing::exact_periodic_surface::build_exact_periodic_surface_trim_input_edges;
    use value_codec::json;

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let outer: usize = field(request, "outerContour")?;
    let tolerance: f64 = field(request, "toleranceMm2")?;
    let max_work: u64 = field(request, "maxWork")?;
    let max_cells: usize = field(request, "maxCells")?;
    if outer >= contours.len()
        || !tolerance.is_finite()
        || tolerance <= 0.
        || !(1..=100_000).contains(&max_cells)
    {
        return Err(input(
            "Invalid outer contour, tolerance, or cell limit for periodic trim area",
        ));
    }
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let edges = build_exact_periodic_surface_trim_input_edges(&source, &contours, max_work)?;
    let work_used = edges.geometry.work_used;
    if edges.geometry.patches.is_none() {
        return Ok(json!({
            "boundsMm2": null, "withinTolerance": false, "cells": 0, "minimumCells": null,
            "workUsed": work_used, "status": "buildRefused",
        }));
    }
    let (bounds, cells, minimum_cells, within_tolerance) = if let Some(normal) = normal {
        let report =
            edges.bound_input_patch_area_along_normal(outer, normal, tolerance, max_cells)?;
        (
            json!(report.bounds),
            report.cells,
            report.minimum_cells,
            report.within_tolerance,
        )
    } else {
        let report = edges.bound_input_patch_projected_area(outer, tolerance, max_cells)?;
        (
            json!(report.bounds),
            report.cells,
            report.minimum_cells,
            report.within_tolerance,
        )
    };
    let status = if minimum_cells == 0 {
        "unavailable"
    } else if bounds.is_null() {
        "workLimit"
    } else if within_tolerance {
        "tolerance"
    } else {
        "bounded"
    };
    Ok(json!({
        "boundsMm2": bounds,
        "withinTolerance": within_tolerance,
        "cells": cells,
        "minimumCells": minimum_cells,
        "workUsed": work_used,
        "status": status,
    }))
}

/// Measure retained surface area on the patch identified by its outer contour.
pub fn exact_periodic_trim_surface_area_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_surface_measure_response(request, None, None)
}

/// Measure area, centroid and central inertia on one certified trim partition.
pub fn exact_periodic_trim_surface_mass_properties_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_surface_mass_response(request, None)
}

/// Measure mass properties inside a window in the unwrapped patch UV chart.
pub fn exact_periodic_trim_surface_window_mass_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    let window: [[f64; 2]; 2] = crate::field(request, "uvWindow")?;
    if !window
        .iter()
        .all(|&[lo, hi]| lo.is_finite() && hi.is_finite() && lo < hi)
    {
        return Err(input(
            "Trimmed area window needs finite increasing UV intervals",
        ));
    }
    periodic_trim_surface_mass_response(request, Some(window))
}

fn periodic_trim_surface_mass_response(
    request: &value_codec::Value,
    window: Option<[[f64; 2]; 2]>,
) -> Result<value_codec::Value> {
    let tolerance = principal_moment_tolerance(request)?;
    periodic_trim_surface_measure_response(request, Some(tolerance), window)
}

fn principal_moment_tolerance(request: &value_codec::Value) -> Result<f64> {
    let tolerance: f64 = crate::field(request, "momentToleranceMm4")?;
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(input(
            "Principal moment tolerance must be positive and finite",
        ));
    }
    Ok(tolerance)
}

fn periodic_trim_surface_measure_response(
    request: &value_codec::Value,
    moment_tolerance: Option<f64>,
    window: Option<[[f64; 2]; 2]>,
) -> Result<value_codec::Value> {
    use crate::field;
    use nurbs_core::{
        analysis::surface_measure::{
            periodic_trim_patch_area, trimmed_surface_central_inertia,
            trimmed_surface_central_inertia_in_window,
        },
        editing::exact_periodic_surface::build_exact_periodic_surface_trim_patches,
        trim_domain::TrimDomain,
    };
    use value_codec::json;

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let outer: usize = field(request, "outerContour")?;
    let tolerance: f64 = field(request, "toleranceMm2")?;
    let tolerance_uv: f64 = field(request, "toleranceUv")?;
    let max_work: u64 = field(request, "maxWork")?;
    let max_surface: usize = field(request, "maxSurfaceCells")?;
    let max_trim: usize = field(request, "maxTrimCells")?;
    if outer >= contours.len()
        || [tolerance, tolerance_uv]
            .iter()
            .any(|t| !t.is_finite() || *t <= 0.)
        || !(1..=100_000).contains(&max_surface)
        || !(1..=1_000_000).contains(&max_trim)
    {
        return Err(input(
            "Invalid contour, tolerance or cell limit for trimmed surface area",
        ));
    }
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let build = build_exact_periodic_surface_trim_patches(&source, &contours, max_work)?;
    let mut response = json!({
        "boundsMm2": null,
        "withinTolerance": false,
        "surfaceCells": 0,
        "minimumSurfaceCells": null,
        "trimCells": 0,
        "workUsed": build.work_used,
        "status": "buildRefused",
    });
    if moment_tolerance.is_some() {
        for key in [
            "centroidBoundsMm",
            "centralInertiaBoundsMm4",
            "principalMomentBoundsMm4",
        ] {
            response[key] = value_codec::Value::Null;
        }
        response["withinMomentTolerance"] = json!(false);
    }
    let Some(patches) = build.patches else {
        return Ok(response);
    };
    let Some(patch) = patches
        .iter()
        .find(|patch| patch.trim.contours.first() == Some(&outer))
    else {
        response["status"] = json!("unavailable");
        return Ok(response);
    };
    let measure = if let Some(moment_tolerance) = moment_tolerance {
        let trim = TrimDomain::new(&patch.trim.loops, tolerance_uv)?;
        let central = if let Some(window) = window {
            trimmed_surface_central_inertia_in_window(
                &patch.surface,
                &trim,
                window,
                tolerance,
                max_surface,
                max_trim,
            )?
        } else {
            trimmed_surface_central_inertia(
                &patch.surface,
                &trim,
                tolerance,
                max_surface,
                max_trim,
            )?
        };
        let report = central.bound_principal_moments(moment_tolerance)?;
        response["centroidBoundsMm"] = json!(report.central.centroid.centroid_bounds);
        response["centralInertiaBoundsMm4"] = json!(report.central.central_inertia_bounds);
        response["principalMomentBoundsMm4"] = json!(report.principal_bounds);
        response["withinMomentTolerance"] = json!(report.within_moment_tolerance);
        report.central.centroid.measure
    } else {
        periodic_trim_patch_area(patch, tolerance, tolerance_uv, max_surface, max_trim)?
    };
    write_trimmed_surface_area(&mut response, measure);
    Ok(response)
}

fn write_trimmed_surface_area(
    response: &mut value_codec::Value,
    measure: nurbs_core::analysis::surface_measure::TrimmedAreaReport,
) {
    use nurbs_core::analysis::surface_measure::StopReason;
    use value_codec::json;
    response["minimumSurfaceCells"] = json!(measure.minimum_surface_cells);
    response["trimCells"] = json!(measure.trim_cells);
    let Some(area) = measure.area else {
        response["status"] = json!("workLimit");
        return;
    };
    response["boundsMm2"] = json!(area.bounds);
    response["surfaceCells"] = json!(area.cells);
    response["withinTolerance"] = json!(area.within_tolerance);
    response["status"] = json!(match area.stop_reason {
        StopReason::Tolerance => "tolerance",
        StopReason::WorkLimit => "workLimit",
        StopReason::PrecisionLimit => "precisionLimit",
    });
}

/// Measure the common mass properties of all retained periodic trim components.
pub fn exact_periodic_trim_patch_set_mass_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    use crate::field;
    use nurbs_core::{
        analysis::surface_measure::{
            bound_radius_of_gyration, periodic_trim_patch_set_central_inertia,
        },
        editing::exact_periodic_surface::build_exact_periodic_surface_trim_patches,
    };
    use value_codec::json;

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let tolerance: f64 = field(request, "toleranceMm2")?;
    let tolerance_uv: f64 = field(request, "toleranceUv")?;
    let max_work: u64 = field(request, "maxWork")?;
    let max_surface: usize = field(request, "maxSurfaceCells")?;
    let max_trim: usize = field(request, "maxTrimCells")?;
    let moment_tolerance = request
        .get("momentToleranceMm4")
        .map(|_| principal_moment_tolerance(request))
        .transpose()?;
    let reference_point = optional_inertia_reference_point(request)?;
    let inertia_axis = optional_inertia_axis(request)?;
    let include_axis_radius = include_axis_radius(request, inertia_axis.is_some())?;
    validate_trimmed_patch_set_limits(tolerance, tolerance_uv, max_surface, max_trim)?;
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let build = build_exact_periodic_surface_trim_patches(&source, &contours, max_work)?;
    let mut response = json!({
        "boundsMm2": null, "withinTolerance": false, "surfaceCells": 0,
        "minimumSurfaceCells": null, "trimCells": 0, "workUsed": build.work_used,
        "status": "buildRefused", "componentAreas": [],
        "centroidBoundsMm": null, "centralInertiaBoundsMm4": null,
    });
    if moment_tolerance.is_some() {
        response["principalMomentBoundsMm4"] = value_codec::Value::Null;
        response["withinMomentTolerance"] = json!(false);
    }
    if inertia_axis.is_some() {
        response["axisMomentBoundsMm4"] = value_codec::Value::Null;
    }
    if reference_point.is_some() {
        response["referenceInertiaBoundsMm4"] = value_codec::Value::Null;
    }
    if include_axis_radius {
        response["axisRadiusOfGyrationBoundsMm"] = value_codec::Value::Null;
    }
    let Some(patches) = build.patches else {
        return Ok(response);
    };
    let mass = periodic_trim_patch_set_central_inertia(
        &patches,
        tolerance,
        tolerance_uv,
        max_surface,
        max_trim,
    )?;
    let mass = if let Some(moment_tolerance) = moment_tolerance {
        let report = mass.bound_principal_moments(moment_tolerance)?;
        response["principalMomentBoundsMm4"] = json!(report.principal_bounds);
        response["withinMomentTolerance"] = json!(report.within_moment_tolerance);
        report.central
    } else {
        mass
    };
    if let Some((point, direction)) = inertia_axis {
        let moment = mass.bound_inertia_about_line(point, direction)?;
        response["axisMomentBoundsMm4"] = json!(moment);
        if include_axis_radius
            && let Some(moment) = moment
            && let Some(area) = &mass.centroid.measure.total.area
            && area.bounds[0] > 0.
        {
            response["axisRadiusOfGyrationBoundsMm"] =
                json!(bound_radius_of_gyration(moment, area.bounds)?);
        }
    }
    if let Some(point) = reference_point {
        response["referenceInertiaBoundsMm4"] = json!(mass.bound_inertia_about_point(point)?);
    }
    let measure = mass.centroid.measure;
    response["centroidBoundsMm"] = json!(mass.centroid.centroid_bounds);
    response["centralInertiaBoundsMm4"] = json!(mass.central_inertia_bounds);
    write_trimmed_patch_set_area(&mut response, &patches, measure);
    Ok(response)
}

pub(super) fn optional_inertia_reference_point(request: &value_codec::Value) -> Result<Option<[f64; 3]>> {
    use crate::field;

    request
        .get("inertiaReferencePointMm")
        .map(|_| -> Result<[f64; 3]> {
            let point: [f64; 3] = field(request, "inertiaReferencePointMm")?;
            if !point.iter().all(|x| x.is_finite()) {
                return Err(input("Inertia reference point must be finite"));
            }
            Ok(point)
        })
        .transpose()
}

pub(super) fn include_axis_radius(request: &value_codec::Value, has_axis: bool) -> Result<bool> {
    let include = request
        .get("includeAxisRadiusOfGyration")
        .map(|_| crate::field::<bool>(request, "includeAxisRadiusOfGyration"))
        .transpose()?
        .unwrap_or(false);
    if include && !has_axis {
        return Err(input("Radius of gyration requires an inertia axis"));
    }
    Ok(include)
}

pub(super) fn optional_inertia_axis(request: &value_codec::Value) -> Result<Option<([f64; 3], [f64; 3])>> {
    use crate::field;
    request
        .get("inertiaAxis")
        .map(|axis| -> Result<_> {
            let point: [f64; 3] = field(axis, "pointMm")?;
            let direction: [f64; 3] = field(axis, "direction")?;
            if !point.iter().chain(&direction).all(|x| x.is_finite()) || direction == [0.; 3] {
                return Err(input(
                    "Inertia axis needs a finite point and nonzero finite direction",
                ));
            }
            Ok((point, direction))
        })
        .transpose()
}

pub(super) fn validate_trimmed_patch_set_limits(
    tolerance: f64,
    tolerance_uv: f64,
    max_surface: usize,
    max_trim: usize,
) -> Result<()> {
    if [tolerance, tolerance_uv]
        .iter()
        .any(|t| !t.is_finite() || *t <= 0.)
        || !(1..=100_000).contains(&max_surface)
        || !(1..=1_000_000).contains(&max_trim)
    {
        return Err(input(
            "Invalid tolerance or cell limit for trimmed patch set",
        ));
    }
    Ok(())
}

pub(super) fn write_trimmed_patch_set_area(
    response: &mut value_codec::Value,
    patches: &[nurbs_core::editing::exact_periodic_surface::PeriodicTrimPatch],
    measure: nurbs_core::analysis::surface_measure::TrimmedPatchSetAreaReport,
) {
    use value_codec::json;

    let components = patches
        .iter()
        .zip(measure.components)
        .map(|(patch, area)| {
            json!({
                "outerContour": patch.trim.contours[0],
                "boundsMm2": area.bounds,
                "surfaceCells": area.cells,
            })
        })
        .collect::<Vec<_>>();
    response["componentAreas"] = json!(components);
    write_trimmed_surface_area(response, measure.total);
}
