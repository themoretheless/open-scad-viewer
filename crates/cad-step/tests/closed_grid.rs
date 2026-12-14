//! A STEP consumer may replace a closed B-spline by a periodic one.
//! Preserve both its geometry and the clocks of the two incident trims.
use brep_core::{
    Model,
    analytic::{frustum, sphere_pole_charts, torus},
    retained_uv_boolean::merge_surface_grid_faces,
    solid_audit::audit_solid,
};
use cad_step::{StepLengthUnit as Unit, export_step_v9_in_units, import_step_v9};

fn grid(s: Model, n: usize) -> Model {
    merge_surface_grid_faces(&s, &(0..n).collect::<Vec<_>>(), 1_000_000)
        .unwrap()
        .model
}
#[test]
fn asymmetric_rational_closure_preserves_the_law_at_every_knot_and_inside_each_span() {
    let s = grid(sphere_pole_charts(2.).unwrap(), 8);
    let before = &s.faces[0].surface;
    assert_eq!(before.weights[0][8] / before.weights[0][0], 16.);
    for (unit, shared) in [(Unit::Millimetre, true), (Unit::Inch, false)] {
        let (text, _, _) = export_step_v9_in_units(&s, unit, shared).unwrap();
        let (restored, _, report) = import_step_v9(&text).unwrap();
        assert!(report.identity.preserved);
        assert_eq!(s.1.faces, restored.1.faces);
        assert_eq!(s.1.lineage, restored.1.lineage);
        assert!(audit_solid(&restored).unwrap().ok);
        let after = &restored.faces[0].surface;
        assert!(after.weights.iter().all(|row| row.first() == row.last()));
        assert_eq!(after.degree_v, 5);
        for i in 0..=16 {
            for j in 0..=32 {
                let (u, v) = (i as f64 / 8., j as f64 / 8.);
                let a = before.evaluate(u, v).unwrap().point;
                let b = after
                    .evaluate(
                        if s.shells[0].faces[0].reversed {
                            2. - u
                        } else {
                            u
                        },
                        v,
                    )
                    .unwrap()
                    .point;
                assert!(
                    a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 2e-12),
                    "{a:?} != {b:?}"
                );
            }
        }
        let (again, _, _) = export_step_v9_in_units(&restored, unit, shared).unwrap();
        let round = import_step_v9(&again).unwrap().0;
        assert_eq!(round.faces[0].surface.degree_v, 5);
        assert_eq!(round.faces[0].surface.weights, after.weights);
    }
}
fn rotate_loop(text: &str, n: usize) -> String {
    let line = text.lines().find(|s| s.contains("=EDGE_LOOP(")).unwrap();
    let (prefix, tail) = line.rsplit_once('(').unwrap();
    let mut ids = tail
        .split(')')
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    let count = ids.len();
    ids.rotate_left(n % count);
    text.replace(line, &format!("{prefix}({}));", ids.join(",")))
}
#[test]
fn foreign_loop_origins_do_not_determine_seam_assignment() {
    for (s, n) in [
        (grid(sphere_pole_charts(2.).unwrap(), 8), 6),
        (grid(frustum(4., 0., 6.).unwrap(), 4), 7),
        (grid(frustum(0., 4., 6.).unwrap(), 4), 7),
        (grid(torus(3., 1.).unwrap(), 16), 16),
    ] {
        let (text, _, _) = export_step_v9_in_units(&s, Unit::Millimetre, true).unwrap();
        assert!(text.contains("SEAM_CURVE"));
        let foreign = text
            .replace("OSCAD_TOPO/4|", "other|")
            .replace("OSCAD_HISTORY/1", "opaque");
        for k in 0..n {
            let (restored, _, report) = import_step_v9(&rotate_loop(&foreign, k))
                .unwrap_or_else(|e| panic!("shift {k}/{n}: {e:?}"));
            assert_eq!(s.edges.len(), restored.edges.len());
            assert!(!report.identity.preserved);
            restored.validate_continuous(1_000_000).unwrap();
            assert!(audit_solid(&restored).unwrap().ok);
        }
    }
}
