use brep_core::{Model, body_analysis::edge_chords::plan_edge_chords, cylinder, tube};
use nurbs_core::curve::CurveSampler;

fn test(m: &Model, tol: f64) {
    let edges = m.edges.len();
    let p = plan_edge_chords(m, &vec![1; edges], &[], tol, 100_000).unwrap();
    assert_eq!(p.edges.len(), edges);
    assert!(p.upper_mm <= tol && p.cells <= 100_000);
    for (edge, line) in m.edges.iter().zip(p.edges) {
        assert_eq!(line.points.len(), line.parameters.len());
        assert_eq!(line.points[0], m.vertices[edge.vertices[0]].point);
        assert_eq!(
            *line.points.last().unwrap(),
            m.vertices[edge.vertices[1]].point
        );
        let curve = CurveSampler::new(&edge.curve).unwrap();
        for (d, ab) in line.parameters.windows(2).zip(line.points.windows(2)) {
            for r in [0.05, 0.2, 0.5, 0.8, 0.95] {
                let point = curve.point3(d[0] + r * (d[1] - d[0])).unwrap();
                let err = (0..3)
                    .map(|k| (point[k] - ab[0][k] - r * (ab[1][k] - ab[0][k])).powi(2))
                    .sum::<f64>()
                    .sqrt();
                assert!(err <= line.upper_mm + 1e-12, "{err} vs {}", line.upper_mm);
            }
        }
    }
}
#[test]
fn both_directions_include_endpoints_and_certify_every_stored_chord() {
    test(&tube(22.25, 22.15, 9.2).unwrap(), 0.00625);
    test(&cylinder(1., 5.).unwrap(), 0.01);
}
#[test]
fn rechecks_propagated_counts_and_refuses_changes_beyond_budget() {
    let m = cylinder(22., 10.).unwrap();
    let mut base = vec![1; m.edges.len()];
    let pairs: Vec<_> = (1..base.len()).map(|i| [i - 1, i]).collect();
    let p = plan_edge_chords(&m, &base, &pairs, 0.01, 100000).unwrap();
    assert!(p.edges[0].points.len() > 20);
    assert!(
        p.edges
            .iter()
            .all(|e| e.points.len() == p.edges[0].points.len())
    );
    for (tol, cells) in [(0., 1000), (f64::NAN, 1000), (0.01, 1), (1e-12, 100000)] {
        assert!(plan_edge_chords(&m, &base, &[], tol, cells).is_err());
    }
    assert!(plan_edge_chords(&m, &base, &[[0, base.len()]], 0.1, 10000).is_err());
    base[0] = 513;
    assert!(plan_edge_chords(&m, &base, &[], 0.01, 100000).is_err());
}
