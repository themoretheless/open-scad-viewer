//! Faces of any shape moved by the ordinary commands of direct editing.
use brep_core::{Model, frustum, tube};
use value_codec::{Value, json};

fn edit(model: &Model, edit: Value) -> Value {
    let request = json!({"op":"brep_direct_edit","model":model,"edit":edit});
    bridge_cad::request(request).unwrap()["report"].clone()
}

fn curved(model: &Model) -> Vec<usize> {
    let bent = |f: &brep_core::Face| f.surface.degree_u.max(f.surface.degree_v) > 1;
    (0..model.faces.len())
        .filter(|&f| bent(&model.faces[f]))
        .collect()
}

fn volume(report: &Value) -> f64 {
    assert_eq!(report["closed"], json!(true));
    report["volumeAfterMm3"].as_f64().unwrap()
}

#[test]
fn the_wall_of_a_cone() {
    let cone = frustum(5., 3., 10.).unwrap();
    let face = curved(&cone)[0];
    let report = edit(
        &cone,
        json!({"kind":"offset","scope":"local","face":face,"distanceMm":1.}),
    );
    let slant = 104f64.sqrt() / 10.;
    let (a, b) = (5. + slant, 3. + slant);
    let expected = std::f64::consts::PI * 10. / 3. * (a * a + a * b + b * b);
    assert!((volume(&report) / expected - 1.).abs() < 1e-7, "{report}");

    let tilt =
        json!({"kind":"tweak","face":face,"origin":[0.,0.,0.],"axis":[0.,1.,0.],"angleDeg":2.});
    let report = edit(&cone, tilt);
    let before = report["volumeBeforeMm3"].as_f64().unwrap();
    assert!((volume(&report) / before - 1.).abs() < 0.02, "{report}");
}

#[test]
fn a_bore_moved_aside() {
    let pipe = tube(5., 3., 10.).unwrap();
    let volumes: Vec<f64> = (curved(&pipe).into_iter())
        .map(|face| {
            let by = json!({"kind":"move","scope":"plane","face":face,"vectorMm":[1.,0.5,0.]});
            volume(&edit(&pipe, by))
        })
        .collect();
    let kept = 160. * std::f64::consts::PI;
    assert!(
        volumes.iter().all(|v| (v / kept - 1.).abs() < 1e-7),
        "{volumes:?}"
    );
}

/// Whichever construction serves a round wall, a positive distance makes its radius larger.
#[test]
fn the_distance_of_a_round_wall_is_its_radius() {
    use std::f64::consts::PI;
    let read = |text: &str| cad_step::import_step_geometry(text).unwrap().model;
    let tube = read(include_str!(
        "../../../tests/fixtures/step-occt/M4-elbow.step"
    ));
    let length = 70. + 7.5 * PI;
    let offset = |model: &Model, face: usize, by: f64| {
        let report = edit(
            model,
            json!({"kind":"offset","scope":"local","face":face,"distanceMm":by}),
        );
        volume(&report) - report["volumeBeforeMm3"].as_f64().unwrap()
    };
    // Outer walls of 5 mm come first in the file, then the bore of 4 mm.
    for (face, by, want) in [
        (0, 0.25, 5.25f64.powi(2) - 25.),
        (4, 0.25, 16. - 4.25f64.powi(2)),
        (4, -0.5, 16. - 3.5f64.powi(2)),
    ] {
        let got = offset(&tube, face, by);
        assert!(
            (got - PI * want * length).abs() < 1e-3,
            "{face} {by}: {got}"
        );
    }
    let ring = read(include_str!(
        "../../cad-step/tests/fixtures/nist-ftc-11-ap203.stp"
    ));
    let got = [0.5, -0.5].map(|by| offset(&ring, 0, by));
    assert!(
        (got[0] + 266.941).abs() < 1e-2 && (got[1] - 350.533).abs() < 1e-2,
        "{got:?}"
    );
}
