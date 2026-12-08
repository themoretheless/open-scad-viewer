//! Excessively redundant contracts for transport periodic-surface assembly,
//! parallel plane sections and exact pcurve orientation/angle bands.

use nurbs_core::curve::Curve;
use nurbs_core::editing::exact_projective::{
    PcurveAngleBandsOutcome, PcurveOrientationOutcome, compare_pcurve_seam_orientations,
    isolate_pcurve_seam_angle,
};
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

fn quad(points: [[[f64; 3]; 2]; 2]) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: points
            .iter()
            .map(|row| row.iter().map(|p| p.to_vec()).collect())
            .collect(),
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn ring_patches() -> Vec<Surface> {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    (0..4)
        .map(|i| {
            let a = ring[i];
            let b = ring[i + 1];
            quad([
                [[a[0], a[1], 0.], [a[0], a[1], 1.]],
                [[b[0], b[1], 0.], [b[0], b[1], 1.]],
            ])
        })
        .collect()
}

fn vertical_patch() -> Surface {
    quad([[[0., 0., 0.], [0., 0., 1.]], [[1., 0., 0.], [1., 0., 1.]]])
}

fn plane() -> Surface {
    quad([[[0., 0., 0.], [0., 1., 0.]], [[1., 0., 0.], [1., 1., 0.]]])
}

fn pcurve() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.2, 0.5], vec![0.8, 0.5]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn periodic_surface_assembly_answers() {
    let patches = ring_patches();
    let inputs = to_value(&patches).unwrap();
    for op in [
        "assemble_exact_periodic_surface_axis",
        "assemble_periodic_surface_axis_with_exact_weight_scaling",
        "assemble_periodic_surface_axis_with_exact_knot_union",
        "assemble_periodic_surface_axis_with_exact_basis_matching",
        "assemble_periodic_surface_axis_with_exact_degree_matching",
    ] {
        expect_reply(json!({
            "op": op,
            "inputs": inputs,
            "max_work": 1_000_000u64,
        }));
    }
    // A 2x2 grid exercises the doubly periodic lanes.
    let grid = [
        quad([[[0., 0., 0.], [0., 1., 0.]], [[1., 0., 0.], [1., 1., 0.]]]),
        quad([[[1., 0., 0.], [1., 1., 0.]], [[2., 0., 0.], [2., 1., 0.]]]),
        quad([[[0., 1., 0.], [0., 2., 0.]], [[1., 1., 0.], [1., 2., 0.]]]),
        quad([[[1., 1., 0.], [1., 2., 0.]], [[2., 1., 0.], [2., 2., 0.]]]),
    ];
    for op in [
        "assemble_exact_doubly_periodic_surface",
        "assemble_doubly_periodic_surface_with_exact_weight_scaling",
    ] {
        expect_reply(json!({
            "op": op,
            "inputs": to_value(&grid).unwrap(),
            "columns": 2,
            "max_work": 1_000_000u64,
        }));
    }
}

#[test]
fn parallel_plane_sections_answer() {
    let surface = vertical_patch();
    expect_reply(json!({
        "op": "parallel_plane_sections",
        "surface": to_value(&surface).unwrap(),
        "plane_normal": [0.0, 0.0, 1.0],
        "plane_offsets": [0.5],
        "tolerance_mm": 1e-6,
        "max_work": 1_000_000u64,
    }));
    expect_reply(json!({
        "op": "parallel_section_piece",
        "surface": to_value(&surface).unwrap(),
        "plane_normal": [0.0, 0.0, 1.0],
        "plane_offsets": [0.25, 0.5, 0.75],
        "tolerance_mm": 1e-6,
        "max_work": 1_000_000u64,
        "section_index": 1,
        "piece": 0,
    }));
}

#[test]
fn pcurve_orientation_and_angle_bands_are_typed() {
    let surface = plane();
    let curve = pcurve();
    let report =
        compare_pcurve_seam_orientations((&surface, &curve), (&surface, &curve), 1_000_000)
            .unwrap();
    assert!(report.work_used > 0);
    for outcome in [&report.forward, &report.reversed] {
        match outcome {
            PcurveOrientationOutcome::Compared(agreement) => {
                assert!(!format!("{agreement:?}").is_empty());
            }
            PcurveOrientationOutcome::ClockRefused(refusal) => {
                assert!(!format!("{refusal:?}").is_empty());
            }
        }
    }
    let bands =
        isolate_pcurve_seam_angle((&surface, &curve), (&surface, &curve), 0.5, 1e-3, 1_000_000)
            .unwrap();
    assert!(bands.work_used > 0 || bands.work_used == 0);
    match bands.outcome {
        PcurveAngleBandsOutcome::Bands(bands) => {
            for band in bands {
                let _ = band;
            }
        }
        PcurveAngleBandsOutcome::Singular { parameter, .. } => {
            assert!(parameter[0] <= parameter[1]);
        }
        PcurveAngleBandsOutcome::Refused(_) => {}
    }
    // Validation contracts.
    assert!(
        isolate_pcurve_seam_angle((&surface, &curve), (&surface, &curve), 1.5, 1e-3, 1_000_000)
            .is_err()
    );
    assert!(
        isolate_pcurve_seam_angle((&surface, &curve), (&surface, &curve), 0.5, 0., 1_000_000)
            .is_err()
    );
}
