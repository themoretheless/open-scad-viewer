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
