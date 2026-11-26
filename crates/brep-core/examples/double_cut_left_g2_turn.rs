//! Qualify the two transverse seams of a candidate left exterior turn.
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
        "../../../docs/qualification/spatial-cubic-rim-2026-11-26/left-g2-turn.surface.json"
    ))
    .unwrap();
    let plane = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 2],
        control_points: [0., 1.]
            .map(|y| [0., 1.].map(|z| vec![0., y, z]).to_vec())
            .to_vec(),
        periodic_u: false,
        periodic_v: false,
    };
    let boundary = |v| Curve::from_polyline(vec![vec![0., v], vec![1., v]]).unwrap();
    let end = panel.iso(Axis::V, 1.).unwrap();
    let trace = Curve {
        control_points: end.control_points.iter().map(|p| p[1..].to_vec()).collect(),
        ..end
    };
    for (v, support, contact) in [(0., &old, boundary(1.)), (1., &plane, trace)] {
        let seam = inspect(
            PcurveSeam {
                curve: &panel.iso(Axis::V, v).unwrap(),
                surfaces: [&panel, support],
                pcurves: [&boundary(v), &contact],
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
        assert!(
            seam.positions.proven
                && seam.geometric.regularity_proven
                && seam.geometric.decision == Decision::WithinTolerance
        );
    }
    // Extend the boundary in the original support's transverse direction.
    // Overbuild the opposite face; its intersection supplies the final trim.
    for (side, axis) in [(0usize, 1usize), (1, 2)] {
        let edge = panel.iso(Axis::U, side as f64).unwrap();
        let mut support = panel.clone();
        for (i, row) in support.control_points.iter_mut().enumerate() {
            for (pole, source) in row.iter_mut().zip(&edge.control_points) {
                pole.clone_from(source);
                pole[axis] += i as f64 / 5.;
            }
        }
        // Both two-jets lie on the same generalized cylinder. Projecting away
        // the extrusion axis makes the first three Bernstein rows identical.
        // Transverse speed has opposite signs on the two inward charts.
        for surface in [&panel, &support] {
            assert!(surface.weights.iter().flatten().all(|w| *w == 1.));
        }
        let first = if side == 0 { 0 } else { 5 };
        assert_eq!(support.control_points[0], panel.control_points[first]);
        let transverse = 3 - axis;
        use nurbs_core::interval_eval::Interval as I;
        for pair in support.control_points[0].windows(2) {
            let projected = |p: &Vec<f64>| I::point(p[transverse]).sub(I::point(p[0])).unwrap();
            assert!(projected(&pair[1]).lo > projected(&pair[0]).hi);
        }
        for j in 0..6 {
            for i in 1..=2 {
                let inner = if side == 0 { i } else { 5 - i };
                for coord in [0, transverse] {
                    assert_eq!(
                        panel.control_points[inner][j][coord],
                        support.control_points[0][j][coord]
                    );
                    assert_eq!(
                        support.control_points[i][j][coord],
                        support.control_points[0][j][coord]
                    );
                }
            }
            assert!(
                panel.control_points[if side == 0 { 1 } else { 4 }][j][axis]
                    < panel.control_points[first][j][axis]
            );
            assert!(support.control_points[1][j][axis] > support.control_points[0][j][axis]);
        }
        if let Some(dir) = std::env::args_os().nth(1) {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("left-g2-side-{side}.surface.json")),
                value_codec::to_string(&support).unwrap(),
            )
            .unwrap();
        }
    }
    println!("Both transverse and both lateral G2 seams qualified.");
}
