//! Excessively redundant contracts for the transport section-cap, trimmed
//! planar-section and umbilic request operations.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use nurbs_core::surface::Surface;
use value_codec::{Value, from_str, json, to_string, to_value};

fn run(value: Value) -> Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn expect_reply(value: Value) -> Value {
    let op = value["op"].as_str().unwrap_or("?").to_string();
    let reply = run(value);
    if reply["ok"].as_bool() != Some(true) {
        assert!(reply["error"]["code"].as_str().is_some(), "{op}: {reply:?}");
    }
    reply
}

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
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

fn plate(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 2., z]],
            vec![vec![2., 0., z], vec![2., 2., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn uv_square_loop() -> Value {
    let pieces = [
        line2([0.25, 0.25], [0.75, 0.25]),
        line2([0.75, 0.25], [0.75, 0.75]),
        line2([0.75, 0.75], [0.25, 0.75]),
        line2([0.25, 0.75], [0.25, 0.25]),
    ];
    to_value(&pieces).unwrap()
}

fn world_square_loop(z: f64) -> Value {
    let pieces = [
        line3([0.5, 0.5, z], [1.5, 0.5, z]),
        line3([1.5, 0.5, z], [1.5, 1.5, z]),
        line3([1.5, 1.5, z], [0.5, 1.5, z]),
        line3([0.5, 1.5, z], [0.5, 0.5, z]),
    ];
    to_value(&pieces).unwrap()
}

#[test]
fn section_cap_requests_publish_support() {
    for op in [
        "cap_section_wire",
        "cap_section_holes",
        "arrange_section_caps",
    ] {
        let request = json!({
            "op": op,
            "rings": [world_square_loop(0.0)],
            "plane_normal": [0.0, 0.0, 1.0],
            "plane_offset_mm": 0.0,
            "boundary_tolerance_mm": 1e-6,
            "support_tolerance_mm": 1e-6,
            "max_work": 1_000_000u64,
        });
        let mut request = request;
        if op == "arrange_section_caps" {
            request["region"] = json!(0);
        }
        expect_reply(request);
    }
    // A non-planar ring is refused.
    let tilted = [
        line3([0.5, 0.5, 0.0], [1.5, 0.5, 0.5]),
        line3([1.5, 0.5, 0.5], [1.5, 1.5, 0.0]),
        line3([1.5, 1.5, 0.0], [0.5, 1.5, 0.0]),
        line3([0.5, 1.5, 0.0], [0.5, 0.5, 0.0]),
    ];
    let reply = run(json!({
        "op": "cap_section_wire",
        "rings": [to_value(&tilted).unwrap()],
        "plane_normal": [0.0, 0.0, 1.0],
        "plane_offset_mm": 0.0,
        "boundary_tolerance_mm": 1e-6,
        "support_tolerance_mm": 1e-6,
        "max_work": 1_000_000u64,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn trimmed_plane_section_pipeline_answers() {
    let source = plate(0.);
    let right = plate(1.);
    let loops = json!([uv_square_loop(), uv_square_loop()]);
    for op in [
        "build_material_segments",
        "material_segment_curve",
        "classify_section_gaps",
        "assemble_section_material",
        "measure_section_material",
        "partition_face_events",
        "enclose_face_events",
        "match_quadratic_contacts",
        "shared_boundary_spans",
        "shared_boundary_contacts",
        "refine_boundary_section",
        "resolve_boundary_section",
        "bound_boundary_section",
        "classify_face_section",
        "clip_plane_section",
        "build_plane_section_segments",
        "store_section_edge",
        "optimize_section_edge",
        "store_section_edges",
    ] {
        expect_reply(json!({
            "op": op,
            "source": to_value(&source).unwrap(),
            "right": to_value(&right).unwrap(),
            "loops": loops,
            "left_loop_count": 1,
            "tolerance_uv": 1e-6,
            "tolerance_mm": 1e-6,
            "winding_tolerance": 1e-6,
            "max_winding_cells": 10_000,
            "edge_index": 0,
            "max_work": 1_000_000u64,
        }));
    }
    // A bad loop split is a typed error.
    let reply = run(json!({
        "op": "classify_section_gaps",
        "source": to_value(&source).unwrap(),
        "right": to_value(&right).unwrap(),
        "loops": loops,
        "left_loop_count": 5,
        "tolerance_uv": 1e-6,
        "max_work": 1_000_000u64,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn umbilic_requests_answer_on_a_flat_plane() {
    let surface = plate(0.);
    for op in [
        "surface_umbilic_cells",
        "surface_umbilic_regions",
        "surface_gap_comparison",
        "surface_gap_ranges",
        "surface_gap_regions",
    ] {
        let request = json!({
            "op": op,
            "surface": to_value(&surface).unwrap(),
            "max_work": 1_000_000u64,
            "max_depth": 4,
            "gap_level_per_mm2": 0.5,
        });
        expect_reply(request);
    }
}
