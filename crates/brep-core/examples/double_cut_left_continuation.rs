//! Continue a runout toward the exterior of the sheared tetrahedron.
use brep_core::region_replacement::{
    ContactQualificationLimits, inspect_runout_panels, propose_nurbs_edge_transition,
};
use nurbs_core::{
    curve::Curve,
    surface::{Axis, Surface},
    surface_g2_pcurves::{G2PcurveTolerance, PcurveSeam, inspect},
    surface_join::Decision,
};

fn main() {
    let fixture: value_codec::Value = value_codec::from_str(include_str!(
        "../../../docs/qualification/spatial-cubic-rim-2026-11-26/double-cut-central-strip.json"
    ))
    .unwrap();
    let right = std::env::args().nth(1).as_deref() == Some("--right");
    let end = &fixture["endPanels"][usize::from(right)];
    let old: Surface =
        value_codec::from_str(&value_codec::to_string(&end["surface"]).unwrap()).unwrap();
    let x = end["endXmm"].as_f64().unwrap();
    let width = end["endWidthMm"].as_f64().unwrap();
    let join = end["joinXmm"].as_f64().unwrap();
    let delta = width - fixture["setbackMm"].as_f64().unwrap();
    let finish = if right { 0.96 } else { 0. };
    let span = finish - x;
    let ratio = span / (x - join);
    // Match the terminal cubic width jet at the start of the quintic, and
    // arrive with constant width at the exterior face.
    let w1 = width + 3. * delta * ratio / 5.;
    let w2 = 2. * w1 - width + 6. * delta * ratio * ratio / 20.;
    let widths = [width, w1, w2, width, width, width];
    let spine = Curve {
        degree: 5,
        periodic: false,
        weights: vec![1.; 6],
        knots: [vec![0.; 6], vec![1.; 6]].concat(),
        control_points: (0..6)
            .map(|j| {
                let k = j as f64;
                vec![
                    x + span * k / 5.,
                    0.,
                    (x * x + 2. * x * span * k / 5. + span * span * k * (k - 1.) / 20.) / 4.,
                ]
            })
            .collect(),
    };
    let patch = propose_nurbs_edge_transition(&spine, &widths, [[0., 1., 0.], [0., 0., 1.]], 0.214)
        .unwrap()
        .blend;
    let boundary = |v| Curve::from_polyline(vec![vec![0., v], vec![1., v]]).unwrap();
    let proof = inspect(
        PcurveSeam {
            curve: &old.iso(Axis::V, 1.).unwrap(),
            pcurves: [&boundary(1.), &boundary(0.)],
            surfaces: [&old, &patch],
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
        proof.positions.proven
            && proof.geometric.regularity_proven
            && proof.geometric.decision == Decision::WithinTolerance
    );
    let definition: value_codec::Value = value_codec::from_str(include_str!(
        "../../../tests/fixtures/cad-step/double-cut-tetrahedron.definition.json"
    ))
    .unwrap();
    let pair = &definition["shell"]["pairs"][6];
    let mut contacts = Vec::new();
    for side in 0..2 {
        let support: Surface = value_codec::from_str(
            &value_codec::to_string(&pair["edge"]["uses"][side]["surface"]).unwrap(),
        )
        .unwrap();
        let trace = Curve {
            control_points: spine
                .control_points
                .iter()
                .zip(widths)
                .map(|(p, w)| {
                    if side == 0 {
                        vec![w, p[0]]
                    } else {
                        vec![p[0], w]
                    }
                })
                .collect(),
            ..spine.clone()
        };
        assert!(trace.control_points.iter().all(|p| p[0] >= 0.
            && p[1] >= 0.
            && p[0] <= 1.
            && p[1] <= 1.
            && (right || p[0] + p[1] < 1.)));
        let u = side as f64;
        let rail = patch.iso(Axis::U, u).unwrap();
        let panel_trace = Curve::from_polyline(vec![vec![u, 0.], vec![u, 1.]]).unwrap();
        let contact = inspect(
            PcurveSeam {
                curve: &rail,
                pcurves: [&panel_trace, &trace],
                surfaces: [&patch, &support],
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
            contact.positions.proven
                && contact.geometric.regularity_proven
                && contact.geometric.decision == Decision::WithinTolerance
        );
        contacts.push(value_codec::json!({"sourceUse":pair["uses"][side].clone(),"trace":trace,
            "positionUpperMm":contact.positions.upper,"normalTolerance":1e-5,"curvatureTolerancePerMm":1e-4,
            "g2WithinTolerance":true}));
    }
    let field = inspect_runout_panels(
        std::slice::from_ref(&patch),
        1e-7,
        1e-8,
        ContactQualificationLimits::default(),
    )
    .unwrap();
    let upper = field.panels[0]
        .curvature
        .as_ref()
        .and_then(|c| c.absolute_curvature_upper);
    assert!(
        field.complete && field.within_tolerance && upper.is_some_and(|k| k <= 10.),
        "{upper:?}"
    );
    println!("{}",value_codec::to_string(&value_codec::json!({"surface":patch,"sourceContacts":contacts,"widthControlsMm":widths,
        "fieldUpperPerMm":upper,"joinPositionUpperMm":proof.positions.upper,"joinG2WithinTolerance":true,"constructionEndXmm":finish})).unwrap());
}
