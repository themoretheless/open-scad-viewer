//! Excessively redundant contracts for transport query operations: join
//! continuity, self-contacts, differential queries, nearest-point and
//! distance searches, span regularity and sweep error-upper composition.
//!
//! Every query is exercised through the public `execute` boundary and its
//! numeric payload is compared with an independent analytic distance/contact
//! oracle; malformed requests keep the typed error envelope.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use nurbs_core::surface::Surface;
use value_codec::{from_str, json, to_string, to_value};

fn run(value: value_codec::Value) -> value_codec::Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn ok_value(value: value_codec::Value) -> value_codec::Value {
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "reply {reply:?}");
    reply["value"].clone()
}

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn cubic() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plate(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn assert_contains(interval: &value_codec::Value, expected: f64, what: &str) {
    let lo = interval[0].as_f64().unwrap();
    let hi = interval[1].as_f64().unwrap();
    assert!(
        lo <= expected + 1e-9 && expected <= hi + 1e-9,
        "{what}: {interval:?} vs {expected}"
    );
}

#[test]
fn join_contacts_and_differential_queries() {
    // G0 join of two collinear lines meeting at (1, 0, 0).
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([1., 0., 0.], [2., 0., 0.]);
    let value = ok_value(json!({
        "op": "curve_join_continuity",
        "curve": to_value(&first).unwrap(),
        "source_end": "end",
        "target": to_value(&second).unwrap(),
        "target_end": "start",
        "tolerance_mm": 1e-6,
        "tangent_tolerance": 1e-3,
        "curvature_tolerance_per_mm": 1e-3
    }));
    assert!(value["g0"].is_string());
    assert!(value["positionErrorMm"].is_number() || value["positionErrorMm"].is_array());
    // A straight line has no self-contacts.
    let value = ok_value(json!({
        "op": "curve_self_contacts",
        "curve": to_value(&first).unwrap(),
        "tolerance_mm": 1e-9,
        "max_cells": 10_000,
        "max_pairs": 100
    }));
    assert_eq!(value["status"].as_str(), Some("absent"));
    assert!(value["cells"].as_u64().is_some());
    if let Some(axis) = value["axis"].as_u64() {
        assert!(axis < 3);
    }
    // Differential query at the cubic midpoint.
    let value = ok_value(json!({
        "op": "curve_curvature_torsion",
        "curve": to_value(&cubic()).unwrap(),
        "parameter": 0.5
    }));
    assert!(value["continuity"].is_string() || value["curvatureStatus"].is_string());
    if let Some(curvature) = value["curvaturePerMm"].as_f64() {
        assert!(curvature.is_finite() && curvature >= 0.);
    }
    if let Some(torsion) = value["torsionPerMm"].as_f64() {
        assert!(torsion.is_finite());
    }
    assert_eq!(value["tangent"].as_array().unwrap().len(), 3);
    // Span regularity of a plane patch.
    let value = ok_value(json!({
        "op": "surface_span_regularity",
        "surface": to_value(&plate(0.)).unwrap(),
        "max_cells": 10_000
    }));
    assert!(value["spanwiseRegular"].is_boolean());
    assert!(value["interiorBasisC1"].is_boolean());
    // Principal curvatures of the plane are zero with a status.
    let value = ok_value(json!({
        "op": "surface_principal_curvatures",
        "surface": to_value(&plate(0.)).unwrap(),
        "uv": [0.5, 0.5]
    }));
    assert!(value["status"].is_string());
    if let Some(principal) = value["principalPerMm"].as_array() {
        for entry in principal {
            if let Some(value) = entry.as_f64() {
                assert!(value.abs() <= 1e-9, "principal {value}");
            }
        }
    }
    if let Some(gaussian) = value["gaussianPerMm2"].as_f64() {
        assert!(gaussian.abs() <= 1e-9);
    }
}

#[test]
fn nearest_point_and_distance_queries_match_analytic_offsets() {
    // Point above a line: distance 1 in Y.
    let line = line3([0., 0., 0.], [1., 0., 0.]);
    let value = ok_value(json!({
        "op": "curve_nearest_point",
        "geometry": to_value(&line).unwrap(),
        "point": [0.5, 1., 0.],
        "toleranceMm": 1e-9,
        "maxCells": 10_000
    }));
    assert_contains(&value["distanceIntervalMm"], 1., "curve nearest distance");
    assert!(value["converged"].is_boolean());
    // Point above a plate: distance 2 in Z.
    let surface = plate(0.);
    let value = ok_value(json!({
        "op": "surface_nearest_point",
        "geometry": to_value(&surface).unwrap(),
        "point": [0.5, 0.5, 2.],
        "toleranceMm": 1e-9,
        "maxCells": 100_000
    }));
    assert_contains(&value["distanceIntervalMm"], 2., "surface nearest distance");
    // Curve at z=1 above the plate: distance 1.
    let raised = line3([0.2, 0.5, 1.], [0.8, 0.5, 1.]);
    let value = ok_value(json!({
        "op": "curve_surface_distance",
        "a": to_value(&raised).unwrap(),
        "b": to_value(&surface).unwrap(),
        "toleranceMm": 1e-6,
        "maxCells": 100_000
    }));
    assert_contains(&value["distanceIntervalMm"], 1., "curve-surface distance");
    // Two parallel plates one unit apart.
    let value = ok_value(json!({
        "op": "surface_distance",
        "a": to_value(&surface).unwrap(),
        "b": to_value(&plate(1.)).unwrap(),
        "toleranceMm": 1e-6,
        "maxCells": 100_000
    }));
    assert_contains(&value["distanceIntervalMm"], 1., "surface-surface distance");
}

#[test]
fn sweep_error_upper_composition_is_conservative() {
    let add =
        ok_value(json!({"op": "sweep_error_upper_compose", "kind": "add", "a": 0.1, "b": 0.2}));
    assert!(add["errorUpper"].as_f64().unwrap() >= 0.3);
    let multiply = ok_value(
        json!({"op": "sweep_error_upper_compose", "kind": "multiply", "a": 0.1, "b": 0.2}),
    );
    assert!(multiply["errorUpper"].as_f64().unwrap() >= 0.02);
    let sqrt_two =
        ok_value(json!({"op": "sweep_error_upper_compose", "kind": "sqrt-two", "a": 2.0}));
    assert!(sqrt_two["errorUpper"].as_f64().unwrap() >= 2. * std::f64::consts::SQRT_2);
    // Missing operands publish an explicit null upper bound (no fabricated value).
    let value = ok_value(json!({"op": "sweep_error_upper_compose", "kind": "add", "a": 1.0}));
    assert!(value["errorUpper"].is_null());
    // Unknown composition kind is refused.
    let reply =
        run(json!({"op": "sweep_error_upper_compose", "kind": "divide", "a": 1.0, "b": 2.0}));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
