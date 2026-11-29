//! Qualify the two transverse seams of a candidate right exterior turn.
use nurbs_core::{
    curve::Curve,
    surface::{Axis, Surface},
    surface_g2_pcurves::{G2PcurveTolerance, PcurveSeam, inspect},
    surface_join::Decision,
};
fn main() {
    let data: value_codec::Value = value_codec::from_str(include_str!(
        "../../../docs/qualification/spatial-cubic-rim-2026-11-26/double-cut-central-strip.json"
    ))
    .unwrap();
    let old: Surface =
        value_codec::from_str(&value_codec::to_string(&data["endPanels"][0]["surface"]).unwrap())
            .unwrap();
    let panel: Surface = value_codec::from_str(include_str!(
        "../../../docs/qualification/spatial-cubic-rim-2026-11-26/right-g2-turn.surface.json"
    ))
    .unwrap();
    let source: value_codec::Value = value_codec::from_str(include_str!(
        "../../../tests/fixtures/cad-step/double-cut-tetrahedron.definition.json"
    ))
    .unwrap();
    let pair = &source["shell"]["pairs"][0];
    let side = (0..2)
        .find(|&i| pair["uses"][i][0].as_u64() == Some(2))
        .unwrap();
    let opposite: Surface = value_codec::from_str(
        &value_codec::to_string(&pair["edge"]["uses"][side]["surface"]).unwrap(),
    )
    .unwrap();
    let boundary = |v| Curve::from_polyline(vec![vec![0., v], vec![1., v]]).unwrap();
    let end = panel.iso(Axis::V, 1.).unwrap();
    let trace = Curve {
        control_points: end
            .control_points
            .iter()
            .map(|p| vec![p[1], 1. - p[0] - p[1]])
            .collect(),
        ..end
    };
    for (v, support, contact) in [(0., &old, boundary(0.)), (1., &opposite, trace)] {
        let segments = if v == 1. { 8 } else { 1 };
        for i in 0..segments {
            let (a, b) = (i as f64 / segments as f64, (i + 1) as f64 / segments as f64);
            let seam = inspect(
                PcurveSeam {
                    curve: &panel.iso(Axis::V, v).unwrap().trim(a, b).unwrap(),
                    surfaces: [&panel, support],
                    pcurves: [
                        &boundary(v).trim(a, b).unwrap(),
                        &contact.trim(a, b).unwrap(),
                    ],
                    reversed: [false; 2],
                },
                G2PcurveTolerance {
                    position: 1e-7,
                    normal: 1e-5,
                    curvature: 1e-4,
                },
                100_000,
                1_000_000,
            )
            .unwrap();
            println!(
                "v={v} position={} regular={} decision={:?} cells={}",
                seam.positions.proven,
                seam.geometric.regularity_proven,
                seam.geometric.decision,
                seam.geometric.cells
            );
            assert!(
                seam.positions.proven
                    && seam.geometric.regularity_proven
                    && seam.geometric.decision == Decision::WithinTolerance
            );
        }
    }
    println!("Both right-turn transverse seams qualified.");
}
