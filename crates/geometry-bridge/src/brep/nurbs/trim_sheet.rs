use super::*;

pub struct PeriodicTrimSheetDisplay {
    pub sheet: brep_core::feature_ops::periodic_trim_sheet::PeriodicTrimSheetReport,
    pub tessellation: Option<Tessellation>,
}

/// Build exact trimmed NURBS sheets and sample them with the existing
/// B-rep tessellator. Each face keeps its identity in the display mesh.
pub fn tessellate_exact_periodic_trim_sheet(
    source: &nurbs_core::surface::Surface,
    contours: &[&[[f64; 2]]],
    tolerance_mm: f64,
    max_work: u64,
    segments: usize,
) -> Result<PeriodicTrimSheetDisplay> {
    if !(1..=32).contains(&segments) {
        return Err(input("B-rep tessellation segments must be 1..32"));
    }
    let sheet = brep_core::feature_ops::periodic_trim_sheet::build_exact_periodic_trim_sheet(
        source,
        contours,
        tolerance_mm,
        max_work,
    )?;
    let tessellation = sheet
        .model
        .as_ref()
        .map(|model| nurbs(model, segments))
        .transpose()?;
    Ok(PeriodicTrimSheetDisplay {
        sheet,
        tessellation,
    })
}

/// Decode a periodic trim sheet request and serialize the exact B-rep or its
/// refusal stage for the shared native and WASM JSON interface.
pub fn exact_periodic_trim_sheet_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_sheet_response(request, PeriodicTrimBindings::None)
}

/// Build an exact sheet with the original contour, segment and interval of each edge.
pub fn exact_periodic_trim_sheet_bindings_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_sheet_response(request, PeriodicTrimBindings::Oriented)
}

/// Serialize directed parameters in caller sample order as exact rational strings.
pub fn exact_periodic_trim_sheet_input_bindings_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_sheet_response(request, PeriodicTrimBindings::Input)
}

enum PeriodicTrimBindings {
    None,
    Oriented,
    Input,
}

fn periodic_trim_sheet_response(
    request: &value_codec::Value,
    bindings: PeriodicTrimBindings,
) -> Result<value_codec::Value> {
    use crate::field;
    use brep_core::feature_ops::periodic_trim_sheet::{
        build_exact_periodic_trim_sheet, build_exact_periodic_trim_sheet_with_edge_bindings,
        build_exact_periodic_trim_sheet_with_input_bindings,
    };
    use nurbs_core::editing::exact_periodic_surface::PeriodicTrimEdgeRefusal;
    use value_codec::json;

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let tolerance_mm: f64 = field(request, "toleranceMm")?;
    let max_work: u64 = field(request, "maxWork")?;
    if !(1..=1_000_000).contains(&max_work) {
        return Err(input("Periodic trim sheet maxWork must be 1..=1000000"));
    }

    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let (report, bindings) = match bindings {
        PeriodicTrimBindings::Oriented => {
            let result = build_exact_periodic_trim_sheet_with_edge_bindings(
                &source,
                &contours,
                tolerance_mm,
                max_work,
            )?;
            let bindings = result
                .edge_bindings
                .into_iter()
                .map(|binding| {
                    json!({
                        "edgeId": binding.edge_id,
                        "contour": binding.source.contour,
                        "segment": binding.source.segment,
                        "interval": binding.source.interval,
                    })
                })
                .collect::<Vec<_>>();
            (result.bound_sheet.sheet, Some(bindings))
        }
        PeriodicTrimBindings::Input => {
            let result = build_exact_periodic_trim_sheet_with_input_bindings(
                &source,
                &contours,
                tolerance_mm,
                max_work,
            )?;
            let bindings = result
                .edge_bindings
                .into_iter()
                .map(|binding| {
                    json!({
                        "edgeId": binding.edge_id,
                        "contour": binding.source.contour,
                        "segment": binding.source.segment,
                        "parameters": binding.source.parameters.map(|t| json!({
                            "numerator": t.numer().to_string(),
                            "denominator": t.denom().to_string(),
                        })),
                    })
                })
                .collect::<Vec<_>>();
            (result.bound_sheet.sheet, Some(bindings))
        }
        PeriodicTrimBindings::None => (
            build_exact_periodic_trim_sheet(&source, &contours, tolerance_mm, max_work)?,
            None,
        ),
    };
    let refusal = report.refusal.map(|reason| match reason {
        PeriodicTrimEdgeRefusal::Patch(_) => "patch",
        PeriodicTrimEdgeRefusal::Lift(_) => "lift",
        PeriodicTrimEdgeRefusal::Restrict(_) => "restrict",
    });
    let mut response = json!({
        "model": report.model,
        "workUsed": report.work_used,
        "refusalStage": refusal,
    });
    if let Some(bindings) = bindings {
        response["edgeBindings"] = json!(bindings);
    }
    Ok(response)
}

/// Audit the joins of one original contour using a shared build and audit budget.
pub fn exact_periodic_trim_contour_audit_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    use crate::field;
    use nurbs_core::editing::exact_periodic_surface::{
        PeriodicTrimTangentJoin, build_exact_periodic_surface_trim_input_edges,
    };
    use value_codec::json;

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let contour: usize = field(request, "contour")?;
    let max_work: u64 = field(request, "maxWork")?;
    if contour >= contours.len() {
        return Err(input("Periodic trim audit contour index is out of range"));
    }
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let edges = build_exact_periodic_surface_trim_input_edges(&source, &contours, max_work)?;
    let build_work = edges.geometry.work_used;
    if edges.geometry.patches.is_none() {
        return Ok(json!({"joins": null, "workUsed": build_work, "refusalStage": "build"}));
    }
    if build_work == max_work {
        return Ok(json!({"joins": null, "workUsed": build_work, "refusalStage": "audit"}));
    }
    let audit = edges.audit_input_contour_joins(contour, max_work - build_work)?;
    let joins = audit.joins.map(|joins| {
        joins
            .into_iter()
            .map(|join| {
                let kind = match join.join {
                    PeriodicTrimTangentJoin::OneSided => "oneSided",
                    PeriodicTrimTangentJoin::Stationary => "stationary",
                    PeriodicTrimTangentJoin::C1 => "c1",
                    PeriodicTrimTangentJoin::G1 => "g1",
                    PeriodicTrimTangentJoin::Reversal => "reversal",
                    PeriodicTrimTangentJoin::Corner => "corner",
                };
                json!({
                    "segment": join.segment,
                    "parameter": {
                        "numerator": join.parameter.numer().to_string(),
                        "denominator": join.parameter.denom().to_string(),
                    },
                    "kind": kind,
                })
            })
            .collect::<Vec<_>>()
    });
    let refusal_stage = joins.is_none().then_some("audit");
    Ok(json!({
        "joins": joins,
        "workUsed": build_work + audit.work_used,
        "refusalStage": refusal_stage,
    }))
}

/// Enclose a periodic trim segment range specified by decimal rational pairs.
pub fn exact_periodic_trim_range_length_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    use crate::field;
    use nurbs_core::{
        analysis::curve_measure::StopReason,
        editing::exact_periodic_surface::build_exact_periodic_surface_trim_input_edges,
    };
    use value_codec::{Value, json};

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let contour: usize = field(request, "contour")?;
    let segment: usize = field(request, "segment")?;
    let tolerance: f64 = field(request, "toleranceMm")?;
    let max_work: u64 = field(request, "maxWork")?;
    let max_cells: usize = field(request, "maxCells")?;
    let range: [Value; 2] = field(request, "range")?;
    if !contours
        .get(contour)
        .is_some_and(|path| segment < path.len().saturating_sub(1))
    {
        return Err(input(
            "Periodic trim length contour or segment index is out of range",
        ));
    }
    if !tolerance.is_finite() || tolerance <= 0. || !(1..=100_000).contains(&max_cells) {
        return Err(input(
            "Periodic trim length needs positive tolerance and 1..100000 cells",
        ));
    }
    let parse = |value: &Value| -> Result<_> {
        let numerator: String = field(value, "numerator")?;
        let denominator: String = field(value, "denominator")?;
        let digits = |s: &str| {
            !s.is_empty() && s.len() <= 1234 && s.bytes().all(|byte| byte.is_ascii_digit())
        };
        if !digits(&numerator)
            || !digits(&denominator)
            || !denominator.bytes().any(|byte| byte != b'0')
        {
            return Err(input(
                "Periodic trim length parameters need nonnegative rational pairs",
            ));
        }
        format!("{numerator}/{denominator}")
            .parse()
            .map_err(|_| input("Invalid periodic trim length parameter"))
    };
    let start = parse(&range[0])?;
    let end = parse(&range[1])?;
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let edges = build_exact_periodic_surface_trim_input_edges(&source, &contours, max_work)?;
    let work_used = edges.geometry.work_used;
    if edges.geometry.patches.is_none() {
        return Ok(json!({
            "length": null, "minimumCells": null, "workUsed": work_used, "refusalStage": "build",
        }));
    }
    let report = edges.measure_rational_input_segment_range_length(
        contour,
        segment,
        [&start, &end],
        tolerance,
        max_cells,
    )?;
    let length = report.length.map(|length| {
        let stop_reason = match length.stop_reason {
            StopReason::Tolerance => "tolerance",
            StopReason::WorkLimit => "workLimit",
            StopReason::PrecisionLimit => "precisionLimit",
            StopReason::IterationLimit => "iterationLimit",
            StopReason::TargetUncertainty => "targetUncertainty",
        };
        json!({
            "valueMm": length.value,
            "boundsMm": length.bounds,
            "errorUpperMm": length.error_upper,
            "withinTolerance": length.within_tolerance,
            "cells": length.cells,
            "stopReason": stop_reason,
        })
    });
    let refusal_stage = length.is_none().then_some("measure");
    Ok(json!({
        "length": length,
        "minimumCells": report.minimum_cells,
        "workUsed": work_used,
        "refusalStage": refusal_stage,
    }))
}

/// Locate an arc-length station on an original closed periodic trim contour.
pub fn exact_periodic_trim_contour_station_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_contour_station_response(request, false)
}

/// Locate a station and enclose its possible world coordinates.
pub fn exact_periodic_trim_contour_station_bounds_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    periodic_trim_contour_station_response(request, true)
}

fn periodic_trim_contour_station_response(
    request: &value_codec::Value,
    include_bounds: bool,
) -> Result<value_codec::Value> {
    use crate::field;
    use nurbs_core::editing::exact_periodic_surface::build_exact_periodic_surface_trim_input_edges;
    use value_codec::json;

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let contour: usize = field(request, "contour")?;
    let distance: f64 = field(request, "distanceMm")?;
    let length_tolerance: f64 = field(request, "toleranceMm")?;
    let parameter_tolerance: f64 = field(request, "parameterTolerance")?;
    let max_work: u64 = field(request, "maxWork")?;
    let max_cells: usize = field(request, "maxCells")?;

    if contour >= contours.len()
        || !distance.is_finite()
        || distance < 0.
        || [length_tolerance, parameter_tolerance]
            .iter()
            .any(|t| !t.is_finite() || *t <= 0.)
        || !(1..=100_000).contains(&max_cells)
    {
        return Err(input(
            "Invalid contour, distance, tolerance or cell limit for periodic trim station",
        ));
    }
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let edges = build_exact_periodic_surface_trim_input_edges(&source, &contours, max_work)?;
    let work_used = edges.geometry.work_used;
    if edges.geometry.patches.is_none() {
        let mut response = json!({
            "parameterBounds": null, "cells": 0, "workUsed": work_used, "status": "buildRefused",
        });
        if include_bounds {
            response["pointBoundsMm"] = value_codec::Value::Null;
        }
        return Ok(response);
    }
    let (report, point_bounds) = if include_bounds {
        let result = edges.enclose_input_contour_station(
            contour,
            distance,
            length_tolerance,
            parameter_tolerance,
            max_cells,
        )?;
        (result.location, result.point_bounds)
    } else {
        (
            edges.locate_input_contour_at_length(
                contour,
                distance,
                length_tolerance,
                parameter_tolerance,
                max_cells,
            )?,
            None,
        )
    };
    let status = periodic_trim_station_status(report.status);
    let mut response = json!({
        "parameterBounds": report.parameter_bounds,
        "cells": report.cells,
        "workUsed": work_used,
        "status": status,
    });
    if include_bounds {
        response["pointBoundsMm"] = json!(point_bounds);
    }
    Ok(response)
}

fn periodic_trim_station_status(
    status: nurbs_core::editing::exact_periodic_surface::PeriodicTrimLengthLocationStatus,
) -> &'static str {
    use nurbs_core::editing::exact_periodic_surface::PeriodicTrimLengthLocationStatus as Status;
    match status {
        Status::Tolerance => "tolerance",
        Status::WorkLimit => "workLimit",
        Status::PrecisionLimit => "precisionLimit",
        Status::LengthUncertainty => "lengthUncertainty",
        Status::Outside => "outside",
        Status::Unavailable => "unavailable",
    }
}

/// Divide a periodic contour by equal arc length and enclose the station positions.
pub fn exact_periodic_trim_contour_division_request(
    request: &value_codec::Value,
) -> Result<value_codec::Value> {
    use crate::field;
    use nurbs_core::editing::exact_periodic_surface::build_exact_periodic_surface_trim_input_edges;
    use value_codec::json;

    let source: nurbs_core::surface::Surface = field(request, "surface")?;
    let contours: Vec<Vec<[f64; 2]>> = field(request, "contours")?;
    let contour: usize = field(request, "contour")?;
    let divisions: usize = field(request, "divisions")?;
    let length_tolerance: f64 = field(request, "toleranceMm")?;
    let parameter_tolerance: f64 = field(request, "parameterTolerance")?;
    let max_work: u64 = field(request, "maxWork")?;
    let max_cells: usize = field(request, "maxCells")?;

    if contour >= contours.len()
        || !(1..=4096).contains(&divisions)
        || [length_tolerance, parameter_tolerance]
            .iter()
            .any(|t| !t.is_finite() || *t <= 0.)
        || !(1..=100_000).contains(&max_cells)
    {
        return Err(input(
            "Invalid contour, division count, tolerance or cell limit for periodic trim division",
        ));
    }
    let contours = contours.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let edges = build_exact_periodic_surface_trim_input_edges(&source, &contours, max_work)?;
    let work_used = edges.geometry.work_used;
    if edges.geometry.patches.is_none() {
        return Ok(json!({
            "stations": null, "tableCells": 0, "cells": 0, "workUsed": work_used,
            "refusalStage": "build",
        }));
    }
    let report = edges.enclose_input_contour_divisions(
        contour,
        divisions,
        length_tolerance,
        parameter_tolerance,
        max_cells,
    )?;
    let stations = report
        .stations
        .into_iter()
        .map(|station| {
            json!({
                "parameterBounds": station.location.parameter_bounds,
                "pointBoundsMm": station.point_bounds,
                "cells": station.location.cells,
                "status": periodic_trim_station_status(station.location.status),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "stations": stations,
        "tableCells": report.table_cells,
        "cells": report.cells,
        "workUsed": work_used,
        "refusalStage": null,
    }))
}
