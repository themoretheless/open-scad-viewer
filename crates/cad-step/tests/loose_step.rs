//! Files whose vertices miss their edges, or whose curves on faces the kernel cannot follow:
//! the space curves decide, unless a curve on a face contradicts its edge.
//! Shapes written by OpenCascade; most have every vertex moved by up to 5e-3 mm.
use brep_core::analysis::mass_properties;
use cad_step::import_step_geometry;

fn text(name: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/loose/{name}.step",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn loose_files_open_as_whole_bodies() {
    for (name, faces, volume) in [
        ("box", 6, 480.),
        ("cylinder", 3, 785.3981633974),
        // The seam of a sphere runs through its face to the pole and back.
        ("half-ball", 2, 261.7993877991),
        ("cut-ball", 2, 339.2920065889),
        // A bore between slanted planes: its seam ends beside an ellipse.
        ("oblique-bore", 7, 1800.0702677830),
        ("slanted-cylinder", 3, 657.6934282929),
        // The tip is an edge without length.
        ("cone", 5, 209.4395102394),
        // Its seam edge leans beside the seam from the base to the tip.
        ("cone-beside-seam", 2, 209.4395168946),
        // Exact, but its curves on the faces are no lines of the chart.
        ("half-cone", 3, 104.7197551197),
    ] {
        let import =
            import_step_geometry(&text(name)).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        assert!(
            import
                .report
                .metadata_loss
                .iter()
                .any(|note| note == "geometry.surface_curves_rebuilt"),
            "{name}: no note"
        );
        let model = import.model;
        assert_eq!(model.faces.len(), faces, "{name}");
        let own = mass_properties(&model, 1e-6, 2_000_000)
            .unwrap_or_else(|e| panic!("{name}: {}", e.message));
        assert!(
            (own.signed_volume_mm3 - volume).abs() < 3e-4 * volume,
            "{name}: {}",
            own.signed_volume_mm3
        );
    }
}

#[test]
fn a_curve_on_a_face_that_contradicts_its_edge_is_refused_by_name() {
    let good = text("cylinder");
    let line = good
        .lines()
        .find(|line| line.contains("CARTESIAN_POINT('',(0.,10.))"))
        .unwrap();
    let error = import_step_geometry(&good.replace(line, &line.replace("10.", "9.9")))
        .err()
        .unwrap()
        .message;
    assert!(
        error.contains("a curve on a face runs 1.000e-1 mm away from its edge #"),
        "{error}"
    );
}

#[test]
fn a_vertex_far_from_its_edge_is_refused_by_name() {
    let near = text("box");
    let line = near
        .lines()
        .find(|line| line.contains("CARTESIAN_POINT") && line.contains("7.99999919"))
        .unwrap();
    let error = import_step_geometry(&near.replace(line, &line.replacen("7.99", "6.99", 1)))
        .err()
        .unwrap()
        .message;
    assert!(error.contains("; edge #"), "{error}");
}

#[test]
fn bodies_written_as_splines_open_with_their_exact_volume() {
    for (name, faces, volume) in [
        // The tip of a drill inside a block: the loop goes down to it and back.
        ("spline-drill", 8, 2952.0206734),
        ("spline-cone", 2, 209.4395102394),
        // A wall of 0.02 mm: arcs that touch the edge of their plane stay exact.
        ("spline-half-tube", 6, 3.4162360372),
        // Its round edges run across the start of their closed curves.
        ("spline-tube-part", 6, 2.8543828995),
        // Three quarters of a cone: the loop meets the tip on a knot of the spline.
        ("spline-cone-split", 5, 0.1570796327),
        ("extruded-spline", 4, 243.0092991642),
        // Closed profiles, with curves on the faces.
        ("extruded-closed-spline", 3, 485.4599372),
        ("uniform-closed-spline", 3, 546.1270265),
        ("revolved-closed-spline", 1, 4318.3687311),
        // An arc of 0.008 mm across the start of the spline is not the whole of it.
        ("short-arc-at-start", 4, 391.9839440),
        // The same with an arc of 1e-5 mm, ten metres away from the origin.
        ("shortest-arc", 5, 549.7787195),
        // It ends beside the seam and has none there itself.
        ("half-ring", 3, 888.2643961),
        // Its knots repeat only to a dozen digits.
        ("uneven-closed-spline", 3, 416.4452100),
        // The vertex lies elsewhere than the start of the spline.
        ("shifted-closed-spline", 3, 341.3189300),
        // The only face closes both ways and has no edge.
        ("ring-without-edges", 1, 15938.7083800),
        ("revolved-spline", 1, 4318.3687311),
        // The larger part of a ball cut beside its axis holds both poles.
        ("side-cut-ball", 2, 339.2920065869),
    ] {
        let model = import_step_geometry(&text(name))
            .unwrap_or_else(|e| panic!("{name}: {}", e.message))
            .model;
        assert_eq!(model.faces.len(), faces, "{name}");
        let own = mass_properties(&model, 1e-7, 4_000_000)
            .unwrap_or_else(|e| panic!("{name}: {}", e.message));
        assert!(
            (own.signed_volume_mm3 - volume).abs() < 1e-6 * volume,
            "{name}: {}",
            own.signed_volume_mm3
        );
        let written = cad_step::export_step_v9(&model).unwrap().0;
        assert_eq!(
            import_step_geometry(&written).unwrap().model.faces.len(),
            faces,
            "{name} again"
        );
    }
}

#[test]
fn a_curve_on_a_face_a_little_off_its_edge_widens_the_tolerance() {
    let good = text("spline-drill");
    let line = good
        .lines()
        .find(|line| line.starts_with("#404 ="))
        .unwrap();
    let moved = |to: &str| {
        let bent = line.replace("1.25845322178E-15)", &format!("{to})"));
        assert_ne!(bent, line);
        import_step_geometry(&good.replace(line, &bent))
    };
    assert_eq!(
        import_step_geometry(&good).unwrap().model.tolerance_mm,
        1e-7
    );
    // 6e-3 mm in the middle of the curve.
    let import = moved("0.012").unwrap();
    assert!(
        (6e-3..=1e-2).contains(&import.model.tolerance_mm),
        "{}",
        import.model.tolerance_mm
    );
    assert!(
        import
            .report
            .metadata_loss
            .iter()
            .any(|note| note == "geometry.tolerance_widened")
    );
    let error = moved("0.03").err().unwrap().message;
    assert!(
        error.contains("a curve on a face runs 1.500e-2 mm away from its edge #"),
        "{error}"
    );
}

#[test]
fn a_seam_off_its_surface_widens_the_tolerance() {
    for (name, faces, volume) in [
        ("moved-seam", 3, 326.7256),
        ("moved-ring-seam", 1, 1776.5288),
    ] {
        let model = import_step_geometry(&text(name))
            .unwrap_or_else(|e| panic!("{name}: {}", e.message))
            .model;
        assert_eq!(model.faces.len(), faces, "{name}");
        assert!(model.tolerance_mm > 1e-7, "{name}");
        let own = mass_properties(&model, 1e-6, 2_000_000)
            .unwrap_or_else(|e| panic!("{name}: {}", e.message));
        assert!(
            (own.signed_volume_mm3 - volume).abs() < 1e-3,
            "{name}: {}",
            own.signed_volume_mm3
        );
        let written = cad_step::export_step_v9(&model).unwrap().0;
        if let Err(e) = import_step_geometry(&written) {
            panic!("{name} again: {}", e.message);
        }
    }
}

#[test]
fn a_bound_turned_around_is_turned_back_and_reported() {
    let import = import_step_geometry(&text("turned-bound")).unwrap();
    assert_eq!(import.model.faces.len(), 29);
    assert!(
        import
            .report
            .trim_repairs
            .iter()
            .any(|repair| repair.action == "turnBound")
    );
    let own = mass_properties(&import.model, 1e-4, 20_000_000).unwrap();
    assert!(
        (own.signed_volume_mm3 - 1847.0408).abs() < 1e-2,
        "{}",
        own.signed_volume_mm3
    );
}

#[test]
fn a_short_detour_of_a_curve_on_a_face_is_seen() {
    // 0.05 mm off, only between two of the places where a coarse look compares.
    let error = import_step_geometry(&text("wandering-curve"))
        .err()
        .unwrap()
        .message;
    assert!(error.contains("mm away from its edge #219"), "{error}");
}

#[test]
fn a_fine_body_beside_a_coarse_one_keeps_its_accuracy() {
    let model = import_step_geometry(&text("fine-beside-coarse"))
        .unwrap()
        .model;
    let tool = brep_core::cuboid([75., -50., -50.], [200., 200., 200.]).unwrap();
    let volume = |model: &brep_core::Model| {
        mass_properties(model, 1e-9, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let [rest, common] = ["difference", "intersection"]
        .map(|operation| volume(&brep_core::boolean(&model, &tool, operation).unwrap()));
    assert!(
        (rest + common - volume(&model)).abs() < 1e-7,
        "{rest} {common}"
    );
}

#[test]
fn bodies_of_different_accuracy_hold_together() {
    let model = import_step_geometry(&text("two-accuracies")).unwrap().model;
    assert_eq!(model.bodies.len(), 2);
    let copy = cad_step::export_step_v9(&model).unwrap();
    let again = import_step_geometry(&copy.0)
        .unwrap_or_else(|e| panic!("{}", e.message))
        .model;
    let volume = |model| {
        mass_properties(model, 1e-6, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    assert!((volume(&model) - volume(&again)).abs() < 1e-3);
}
