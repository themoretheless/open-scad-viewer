use brep_core::{
    GearSpec,
    body_analysis::through_wall_cylinder::{AnnularChannel, BoreEnd, BoreFinish, finish_bore},
    boolean, cylinder, gear, tube,
};
use geometry_bridge::brep::{nurbs, nurbs_bounded_edges};
use value_codec::json;

#[test]
fn dispatch_reuses_every_stored_edge_sample_and_preserves_the_legacy_route() {
    let stock = tube(22.25, 22.15, 9.2).unwrap();
    let regular = nurbs(&stock, 4).unwrap();
    let (t, plan) = nurbs_bounded_edges(&stock, 4, 0.008, 100_000).unwrap();
    assert!(t.built.report.closed);
    assert_eq!(t.built.report.non_manifold_edges, 0);
    assert_eq!(t.built.report.orientation_conflicts, 0);
    assert_eq!(t.built.report.degenerate_triangles, 0);
    assert!(plan.upper_mm <= 0.008);
    assert!(t.built.mesh.positions.len() > regular.built.mesh.positions.len());
    let mut idx = stock.vertices.len();
    for edge in &plan.edges {
        for p in &edge.points[1..edge.points.len() - 1] {
            assert_eq!(&t.built.mesh.positions[3 * idx..3 * idx + 3], p);
            idx += 1;
        }
    }
    let v = json!({"op":"brep_nurbs_tessellate","model":stock,"segments":4,"edgeToleranceMm":0.008,"maxCells":100000});
    let mesh = geometry_bridge::dispatch(v.clone()).unwrap();
    assert_eq!(mesh["edgeSampling"]["maximumErrorMm"], json!(plan.upper_mm));
    assert_eq!(mesh["edgeSampling"]["interiorCertified"], json!(false));
    assert_eq!(
        mesh["edgeSampling"]["edgeIds"].as_array().unwrap().len(),
        stock.edges.len()
    );
    let mut bad = v;
    for (key, value) in [
        ("maxCells", json!(0)),
        ("edgeToleranceMm", json!(0.)),
        ("segments", json!(33)),
    ] {
        let before = bad[key].clone();
        bad[key] = value;
        assert!(geometry_bridge::dispatch(bad.clone()).is_err());
        bad[key] = before;
    }
    assert!(nurbs_bounded_edges(&stock, 4, 0.008, 1).is_err());
    let plain =
        geometry_bridge::dispatch(json!({"op":"brep_nurbs_tessellate","model":stock,"segments":4}))
            .unwrap();
    assert!(plain.get("edgeSampling").is_none());
    assert_eq!(plain["positions"], json!(regular.built.mesh.positions));
}
#[test]
fn chord_query_returns_ordered_3d_endpoints_and_enforces_the_budget() {
    let mut q = json!({"op":"brep_edge_chords","model":cylinder(5.,4.).unwrap(),"edgeToleranceMm":0.001,"parallelPairs":[[0,1]],"includePoints":true});
    let out = geometry_bridge::dispatch(q.clone()).unwrap();
    let lines = out["polylines"].as_array().unwrap();
    assert_eq!(out["divisions"][0], out["divisions"][1]);
    assert!(out["maximumErrorMm"].as_f64().unwrap() <= 0.001);
    for (i, line) in lines.iter().enumerate() {
        let count = line.as_array().unwrap().len();
        assert_eq!(out["parameters"][i].as_array().unwrap().len(), count);
        assert_eq!(out["divisions"][i], json!(count - 1));
        for (side, j) in [0, count - 1].into_iter().enumerate() {
            let v = q["model"]["edges"][i]["vertices"][side].as_u64().unwrap();
            assert_eq!(line[j], q["model"]["vertices"][v as usize]["point"])
        }
    }
    q["maxCells"] = json!(1);
    assert!(geometry_bridge::dispatch(q).is_err());
}
#[test]
fn spinner_clearance_and_volume_are_preserved_after_cutting_and_rounding() {
    let stock = gear(&GearSpec {
        module: 1.5,
        teeth: 32,
        height: 10.,
        helix_angle_deg: -35.,
        herringbone: true,
        clearance: 0.1,
        backlash: 0.05,
        bore: 42.,
        ..Default::default()
    })
    .unwrap();
    let cut = boolean(&stock, &cylinder(22., 10.).unwrap(), "difference").unwrap();
    let result = finish_bore(
        &cut,
        &BoreFinish {
            bore_radius_mm: 22.,
            ends: [
                BoreEnd::Round { radius_mm: 0.08 },
                BoreEnd::Round { radius_mm: 0.1 },
            ],
            channel: Some(AnnularChannel {
                radii_mm: [22.15, 22.25],
                z_mm: [0.4, 9.6],
            }),
        },
    )
    .unwrap();
    let model = &result.model;
    let baseline = nurbs(model, 4).unwrap();
    let (dense, plan) = nurbs_bounded_edges(model, 4, 0.002, 1_000_000).unwrap();
    let n = dense
        .face_ids
        .iter()
        .filter(|&&f| f == result.cap_faces[0])
        .count();
    let report = &dense.built.report;
    eprintln!(
        "dense cap {n} triangles {} volume {} bound {}",
        dense.face_ids.len(),
        report.signed_volume_mm3,
        plan.upper_mm
    );
    assert!(n > 4096 && plan.upper_mm <= 0.002);
    assert!(dense.face_ids.len() < 100_000);
    assert!(plan.edges.iter().any(|row| !row.grid.is_empty()));
    assert!(
        report.closed
            && report.non_manifold_edges == 0
            && report.orientation_conflicts == 0
            && report.degenerate_triangles == 0
    );
    assert!((report.signed_volume_mm3 - 2665.6555425796405).abs() < 1.5);
    let (t, p) = nurbs_bounded_edges(model, 4, 0.008, 1_000_000).unwrap();
    let r = &t.built.report;
    let m = &t.built.mesh;
    eprintln!(
        "edges {} cells {} max {} triangles {} volume {} before {}",
        p.edges.len(),
        p.cells,
        p.upper_mm,
        m.indices.len() / 3,
        r.signed_volume_mm3,
        baseline.built.report.signed_volume_mm3
    );
    assert!(
        r.closed
            && r.non_manifold_edges == 0
            && r.orientation_conflicts == 0
            && r.degenerate_triangles == 0
    );
    assert!(p.upper_mm <= 0.008);
    let exact = 2665.6555425796405;
    assert!((r.signed_volume_mm3 - exact).abs() < 0.01 * exact);
    assert!(t.face_ids.len() < 31024);
    for (edge, row) in model.edges.iter().zip(&plan.edges) {
        if row.grid.is_empty() {
            continue;
        }
        let den = *row.grid.last().unwrap();
        assert_eq!(row.grid[1], 1);
        assert_eq!(row.grid.len(), row.points.len());
        assert!(
            row.grid
                .iter()
                .zip(row.grid.iter().rev())
                .all(|(&a, &b)| a + b == den)
        );
        let curve = nurbs_core::curve::CurveSampler::new(&edge.curve).unwrap();
        for (window, ends) in row.parameters.windows(2).zip(row.points.windows(2)) {
            for alpha in [0.25, 0.5, 0.75] {
                let q = curve
                    .point3(window[0] + alpha * (window[1] - window[0]))
                    .unwrap();
                let err = (0..3)
                    .map(|i| (q[i] - ends[0][i] - alpha * (ends[1][i] - ends[0][i])).powi(2))
                    .sum::<f64>()
                    .sqrt();
                assert!(err <= row.upper_mm + 1e-12);
            }
        }
    }
    let cavity = model.bodies[0].inner_shells[0];
    let inside: Vec<_> = model.shells[cavity].faces.iter().map(|f| f.face).collect();
    for t in [&dense, &t] {
        let m = &t.built.mesh;
        let mut outer_min = f64::INFINITY;
        let mut inner_min = f64::INFINITY;
        for (&id, tri) in t.face_ids.iter().zip(m.indices.chunks_exact(3)) {
            if result.cap_faces.contains(&id) {
                continue;
            }
            let v = |idx: usize| {
                let i = tri[idx] as usize * 3;
                [m.positions[i], m.positions[i + 1]]
            };
            let [x, y] = v(0);
            // A common supporting half-plane proves the lower bound on
            // the entire triangle, including its three interior diagonals.
            let mut min = f64::INFINITY;
            for i in 0..3 {
                let [u, w] = v(i);
                min = min.min((u * x + w * y) / x.hypot(y));
                if result.wall_faces.contains(&id) {
                    assert!(u.hypot(w) <= 22.1 + 1e-9)
                }
                if inside.contains(&id) {
                    assert!(u.hypot(w) <= 22.25 + 1e-9)
                }
            }
            if inside.contains(&id) {
                inner_min = inner_min.min(min)
            } else if !result.wall_faces.contains(&id) {
                outer_min = outer_min.min(min)
            }
        }
        eprintln!(
            "minimum radial projections wall {} channel {}",
            outer_min, inner_min
        );
        assert!(inner_min > 22.1 && outer_min > 22.25);
    }
}
