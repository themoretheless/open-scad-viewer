use bridge_codec::{Result, Value, field, input, json, op};
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;
use nurbs_core::curve_extension::{Continuity, End, extend_curve, extend_curve_to_parameter};
use nurbs_core::editing::surface_extension::{extend_surface, extend_surface_to_parameter};
use nurbs_core::surface::{Axis, Surface};
use nurbs_core::surface_injectivity::ExactAffineChart;

pub(super) fn extend(v: &Value) -> Result<Value> {
    let end = match v["end"].as_str() {
        Some("start") => End::Start,
        Some("stop") => End::Stop,
        _ => return Err(input("end must be start or stop")),
    };
    let continuity = match v["continuity"].as_str() {
        Some("g1") => Continuity::G1,
        Some("g2") => Continuity::G2,
        Some("c2") => Continuity::C2,
        _ => return Err(input("continuity must be g1, g2 or c2")),
    };
    let by_parameter = match (v.get("targetParameter"), v.get("lengthMm")) {
        (Some(_), None) => true,
        (None, Some(_)) => false,
        _ => return Err(input("Provide exactly one of targetParameter and lengthMm")),
    };
    let target = field(
        v,
        if by_parameter {
            "targetParameter"
        } else {
            "lengthMm"
        },
    )?;
    if op(v) == "nurbs_extend_curve" {
        let curve = field(v, "curve")?;
        let r = if by_parameter {
            extend_curve_to_parameter(&curve, end, target, continuity)
        } else {
            extend_curve(&curve, end, target, continuity)
        }?;
        Ok(
            json!({"curve":r.curve, "domain":r.curve.domain(), "stable":r.stable,
            "extrapolationGrowth":r.extrapolation_growth, "requestedContinuity":v["continuity"]}),
        )
    } else {
        let axis = match v["axis"].as_str() {
            Some("u") => Axis::U,
            Some("v") => Axis::V,
            _ => return Err(input("axis must be u or v")),
        };
        let surface = field(v, "surface")?;
        let r = if by_parameter {
            extend_surface_to_parameter(&surface, axis, end, target, continuity)
        } else {
            extend_surface(&surface, axis, end, target, continuity)
        }?;
        Ok(
            json!({"surface":r.surface, "domain":nurbs_intersect::surface_domain(&r.surface),
            "stable":r.stable,"extrapolationGrowth":r.max_extrapolation_growth,"requestedContinuity":v["continuity"]}),
        )
    }
}

fn narrow(q: &Q) -> Result<f64> {
    q.to_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| input("Affine coordinate exceeds binary64 range"))
}

/// Orthogonal projection is not clamped to the finite parameter rectangle.
pub(super) fn chart(v: &Value) -> Result<Value> {
    let surface: Surface = field(v, "surface")?;
    surface.validate()?;
    let chart = ExactAffineChart::new(&surface)
        .ok_or_else(|| input("No injective affine UV chart proved"))?;
    let (normal, offset) = chart
        .scaled_equation()
        .ok_or_else(|| input("Unrepresentable plane equation"))?;
    let points: Vec<[f64; 3]> = field(v, "points")?;
    if points.len() > 1024 {
        return Err(input("Expected at most 1024 projection points"));
    }
    let mut projections = Vec::with_capacity(points.len());
    for point in points {
        let [x, y, z] =
            point.map(|t| Q::from_float(t).ok_or_else(|| input("Nonfinite projection point")));
        let p = [x?, y?, z?];
        let uv = chart.project(&p);
        let inside = uv
            .iter()
            .zip(chart.domain())
            .all(|(q, [a, b])| q >= a && q <= b);
        let [a, b, c] = chart.lift(&uv);
        projections.push(json!({"uv":[narrow(&uv[0])?,narrow(&uv[1])?],
            "point":[narrow(&a)?,narrow(&b)?,narrow(&c)?],"inside":inside,
            "onPlane":chart.height(&p)==Q::default()}));
    }
    Ok(
        json!({"plane":{"normal":normal,"offset":offset},"domain":nurbs_intersect::surface_domain(&surface),"projections":projections}),
    )
}

/// Inspect the same original coefficient proof used by retained sheet splits.
pub(super) fn partition(v: &Value) -> Result<Value> {
    use nurbs_core::curve_plane::tensor::{self, Limits};
    let surface: Surface = field(v, "surface")?;
    let plane: nurbs_intersect::Plane = field(v, "plane")?;
    let limits = Limits {
        distance_tolerance: field(v, "distanceTolerance")?,
        parameter_tolerance: field(v, "parameterTolerance")?,
        max_cells: field(v, "maxCells")?,
        max_exact_work: field(v, "maxExactWork")?,
    };
    let proof =
        tensor::partition(&surface, plane.normal, plane.offset, limits)?.ok_or_else(|| {
            nurbs_core::Error::new(
                "NURBS_PARTITION_UNPROVEN",
                "No complete separable plane partition at the requested tolerances",
            )
        })?;
    let axes = proof.axes.map(|axis| {
        let bands = axis
            .bands
            .iter()
            .map(|b| json!({"range":b.range,"sign":b.sign}))
            .collect::<Vec<_>>();
        let roots = axis
            .roots
            .iter()
            .map(|r| {
                json!({"parameter":r.parameter,"bounds":r.bounds,
            "orders":r.orders,"displacementBoundMm":r.displacement_bound})
            })
            .collect::<Vec<_>>();
        json!({"bands":bands,"roots":roots})
    });
    Ok(json!({"pivotSign":proof.pivot_sign,"u":axes[0],"v":axes[1],
        "cells":proof.cells,"exactWork":proof.exact_work,"permitsTopologyChange":false}))
}

/// Require the complete original tensor identity before transferring UV data.
/// Absence of this particular certificate does not establish noncoincidence.
pub(super) fn compare(v: &Value) -> Result<Value> {
    let first: Surface = field(v, "first")?;
    let second: Surface = field(v, "second")?;
    let proof = nurbs_core::surface_injectivity::compare_parameterizations(
        &first,
        &second,
        field(v, "maxCells")?,
        field(v, "maxExactWork")?,
    )?;
    let a: Vec<[f64; 2]> = field(v, "firstPoints")?;
    let b: Vec<[f64; 2]> = field(v, "secondPoints")?;
    if a.len() > 1024 || b.len() > 1024 {
        return Err(input("Expected at most 1024 UV points on each surface"));
    }
    let mut on_first = Vec::new();
    let mut on_second = Vec::new();
    let mapping = if let Some(m) = proof.mapping {
        on_first.extend(
            b.into_iter()
                .map(|uv| m.second_to_first(&second, &first, uv)),
        );
        on_second.extend(
            a.into_iter()
                .map(|uv| m.first_to_second(&first, &second, uv)),
        );
        if on_first
            .iter()
            .chain(&on_second)
            .flatten()
            .any(|t| !t.is_finite())
        {
            return Err(input("UV coordinate exceeds binary64 range"));
        }
        json!({"transpose":m.transpose,"reverseU":m.reverse_u,"reverseV":m.reverse_v,
            "oppositeNormals":m.opposite_normals})
    } else {
        Value::Null
    };
    Ok(
        json!({"status":if proof.mapping.is_some() {"certified"} else {"unproven"},
        "mapping":mapping, "firstToSecond":on_second, "secondToFirst":on_first,
        "cells":proof.cells,"exactWork":proof.exact_work}),
    )
}

pub(super) fn restrict(v: &Value) -> Result<Value> {
    let report = nurbs_core::editing::surface_restriction::restrict(
        &field(v, "surface")?,
        field(v, "domain")?,
        field(v, "toleranceMm")?,
        field(v, "maxExactWork")?,
    )?;
    Ok(
        json!({"surface":report.surface,"domain":nurbs_intersect::surface_domain(&report.surface),
        "deviationUpperMm":report.deviation_upper,"exactWork":report.work_used,"exact":report.deviation_upper==0.}),
    )
}
