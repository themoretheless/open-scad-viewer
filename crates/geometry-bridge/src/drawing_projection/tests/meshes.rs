use crate::drawing_projection::drawing;
use value_codec::{Value, json};

/// A box of twelve triangles, whose faces are cut along their diagonals.
fn block(low: [f64; 3], high: [f64; 3]) -> Value {
    let corners = (0..8).flat_map(|i| (0..3).map(move |k| if i >> k & 1 == 0 { low[k] } else { high[k] }));
    let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let indices: Vec<usize> = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
    json!({"id": "block", "mesh": {"positions": corners.collect::<Vec<f64>>(), "indices": indices}})
}
fn draw(bodies: &[Value], view: &str, occlusion: &str) -> (Vec<(String, bool)>, Value) {
    let result = drawing(&json!({"bodies": bodies, "view": view, "hidden": "dash", "occlusion": occlusion})).unwrap();
    let paths = result["paths"].as_array().unwrap().iter();
    (paths.map(|p| (p["d"].as_str().unwrap().to_owned(), p["hidden"] == true)).collect(), result)
}

#[test]
fn a_box_is_its_outline() {
    let (paths, result) = draw(&[block([0., 0., 0.], [4., 3., 2.])], "top", "brep");
    // Its lower edges lie under the upper ones, and its diagonals are no edges.
    assert_eq!(paths.len(), 1, "{paths:?}");
    assert!(!paths[0].1 && paths[0].0.matches('L').count() == 4, "{paths:?}");
    assert_eq!(result["occlusionGeometry"], "mesh");
    let bounds: Vec<f64> = (0..4).map(|k| result["bounds"][k].as_f64().unwrap()).collect();
    assert_eq!(bounds, [0., -3., 4., 0.]);
}
#[test]
fn a_ball_of_many_triangles_is_a_circle() {
    let mesh = crate::brep::nurbs(&brep_core::sphere(5.).unwrap(), 12).unwrap().built.mesh;
    let ball = json!({"id": "ball", "mesh": mesh});
    for view in ["top", "front", "right"] {
        let (paths, _) = draw(std::slice::from_ref(&ball), view, "mesh");
        assert_eq!(paths.len(), 1, "{view}: {paths:?}");
        let numbers: Vec<f64> = paths[0].0.split(|c: char| c.is_ascii_uppercase() || c == ' ').filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect();
        assert!(!paths[0].1 && numbers.chunks(2).all(|p| (p[0].hypot(p[1]) - 5.).abs() < 0.2), "{view}: {paths:?}");
    }
}
#[test]
fn a_line_behind_the_seam_of_two_triangles_is_hidden() {
    // The lower box ends exactly below the diagonal of the upper one.
    let above = block([0., 0., 5.], [4., 4., 6.]);
    let below = json!({"id": "below", "mesh": {
        "positions": [1., 1., 0., 3., 3., 0., 1., 3., 0., 1., 1., 1., 3., 3., 1., 1., 3., 1.],
        "indices": [0, 2, 1, 3, 4, 5, 0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4, 2, 0, 3, 2, 3, 5]
    }});
    let (paths, _) = draw(&[above.clone(), below.clone()], "top", "brep");
    // The three sides of the lower one, each with dashes of its own.
    assert_eq!(paths.iter().map(|p| p.1).collect::<Vec<_>>(), [false, true, true, true], "{paths:?}");
    // Beside it a part of the outline stays visible, and the lower rim is not drawn under it.
    let aside = block([3.5, 1., 0.], [6., 2., 1.]);
    let (paths, _) = draw(&[above, aside], "top", "brep");
    assert_eq!(paths.iter().filter(|p| p.1).count(), 3, "{paths:?}");
    assert!(paths.iter().any(|(d, hidden)| !hidden && d.matches('L').count() == 3), "{paths:?}");
}
#[test]
fn meshes_and_exact_bodies_hide_each_other() {
    let exact = |low, high| {
        let model = brep_core::cuboid(low, high).unwrap();
        json!({"id": "exact", "brep": model, "mesh": crate::brep::nurbs(&model, 1).unwrap().built.mesh})
    };
    for bodies in [
        [exact([0., 0., 5.], [4., 4., 6.]), block([1., 1., 0.], [2., 2., 1.])],
        [block([0., 0., 5.], [4., 4., 6.]), exact([1., 1., 0.], [2., 2., 1.])],
    ] {
        let (paths, result) = draw(&bodies, "top", "brep");
        assert_eq!(result["occlusionGeometry"], "mixed");
        assert_eq!(result["occlusionToleranceMm"], 1e-3);
        // Both rims of the lower body lie on each other.
        assert_eq!(paths.iter().filter(|p| p.1).count(), 4, "{paths:?}");
        assert!(paths.iter().any(|p| !p.1));
    }
}
#[test]
fn a_mesh_that_stands_for_surfaces_keeps_their_rims_visible() {
    // The chords of a countersink pass over its lower rim, more so the coarser the mesh.
    let plate = brep_core::cuboid([-20., -20., 0.], [20., 20., 10.]).unwrap();
    let top = (0..6).find(|f| plate.faces[*f].surface.control_points.iter().flatten().all(|p| p[2] == 10.)).unwrap();
    let head = brep_core::drilled_hole::HoleHead::Countersink { diameter: 20., depth: 3. };
    let size = brep_core::drilled_hole::DrilledHole { diameter: 14., depth: 10., head: Some(head), point: 0. };
    let model = brep_core::drilled_hole::drill_face(&plate, top, [0., 0., 10.], size, true).unwrap();
    for segments in [3, 6, 12] {
        let sunk = json!({"id": "sunk", "brep": model, "mesh": crate::brep::nurbs(&model, segments).unwrap().built.mesh});
        let below = block([-10., -10., -5.], [10., 10., -4.]);
        for occlusion in ["brep", "mesh"] {
            let (paths, result) = draw(&[sunk.clone(), below.clone()], "top", occlusion);
            let round: Vec<_> = paths.iter().filter(|p| p.0.contains('A')).collect();
            assert!(round.len() >= 2 && round.iter().all(|p| !p.1), "{occlusion} {segments}: {round:?}");
            // The block below is seen through the hole alone.
            assert!(paths.iter().any(|p| p.1), "{occlusion} {segments}: {paths:?}");
            let slack = result["occlusionToleranceMm"].as_f64().unwrap();
            assert!(slack < if occlusion == "brep" { 2e-3 } else { 8. / (segments * segments) as f64 }, "{occlusion} {segments}: {slack}");
        }
    }
}
