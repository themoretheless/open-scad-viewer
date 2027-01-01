//! The comparison and the scale through the raw buffers, as a host calls them.
use super::*;

const BODY: [[f64; 3]; 4] = [[0., 0., 0.], [3., 0., 0.], [0., 2., 0.], [0., 0., 1.]];
const FACES: [[u32; 3]; 4] = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];

/// Twice as large, a quarter turn about z and moved.
fn moved(p: [f64; 3]) -> [f64; 3] {
    [-2. * p[1] + 5., 2. * p[0] - 1., 2. * p[2] + 0.5]
}
fn buffer(bytes: &[u8], alloc: fn(usize) -> usize) -> (usize, usize) {
    let ptr = alloc(bytes.len());
    assert_ne!(ptr, 0);
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len()) };
    (ptr, bytes.len())
}
fn mesh(positions: &[[f64; 3]]) -> (usize, usize) {
    let mut bytes: Vec<u8> = positions
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    bytes.extend(FACES.iter().flatten().flat_map(|v| v.to_le_bytes()));
    buffer(&bytes, photo_mesh_alloc)
}
fn packet(value: &Value) -> (usize, usize) {
    buffer(&value_codec::encode_binary(value).unwrap(), photo_alloc)
}
/// The value, or the message of an error.
fn answer() -> std::result::Result<Value, String> {
    let bytes = unsafe { take(photo_response_ptr(), photo_response_len()) };
    let decoded = value_codec::decode_binary(&bytes).unwrap();
    if decoded["ok"] == Value::Bool(true) {
        Ok(decoded["value"].clone())
    } else {
        Err(decoded["message"].as_str().unwrap().into())
    }
}
fn compare(options: &Value) -> std::result::Result<Value, String> {
    let (a, b, c) = (mesh(&BODY), mesh(&BODY.map(moved)), packet(options));
    unsafe { photo_compare(a.0, a.1, b.0, b.1, c.0, c.1) };
    answer()
}

#[test]
fn a_moved_and_resized_body_is_found_again() {
    let start = json!({"scale": 2, "rotation": [[0, -1, 0], [1, 0, 0], [0, 0, 1]], "translation": [5, -1, 0.5]});
    let options = |fit: &str| json!({"surfaceVertices": 4, "referenceVertices": 4, "fit": fit, "tolerance": 0.01});
    let free = compare(&options("similarity")).unwrap();
    assert_eq!(free["fit"]["status"], json!("reliable"), "{free:?}");
    let scale = free["fit"]["transform"]["scale"].as_f64().unwrap();
    assert!((scale - 2.).abs() < 1e-3, "{scale}");
    for side in ["surfaceToReference", "referenceToSurface"] {
        assert!(free[side]["p95"].as_f64().unwrap() < 1e-3);
        assert_eq!(free[side]["withinTolerance"], free[side]["samples"]);
    }
    let mut given = options("none");
    given["start"] = start.clone();
    let given = compare(&given).unwrap();
    assert_eq!(given["fit"]["status"], json!("not-fitted"));
    assert_eq!(given["fit"]["inlierRms"], Value::Null);
    assert!(given["surfaceToReference"]["maximum"].as_f64().unwrap() < 1e-9);
    // Three pairs of points say the same as the pose.
    let mut marked = options("similarity");
    let target = BODY.map(moved);
    marked["startPoints"] = json!({"surface": &BODY[..3], "reference": &target[..3]});
    let marked = compare(&marked).unwrap();
    assert_eq!(marked["fit"]["status"], json!("reliable"));
    assert_eq!(marked["fit"]["keptStart"], json!(true));
    // A rigid fit cannot hide the wrong size.
    let rigid = compare(&options("rigid")).unwrap();
    assert_ne!(rigid["fit"]["status"], json!("reliable"));
    assert!(rigid["referenceToSurface"]["mean"].as_f64().unwrap() > 0.05);
}

#[test]
fn wrong_comparison_buffers_are_named() {
    let options = json!({"surfaceVertices": 7, "referenceVertices": 4, "fit": "rigid"});
    assert!(compare(&options).unwrap_err().contains("mesh buffer"));
    let options = json!({"surfaceVertices": 3, "referenceVertices": 4, "fit": "rigid"});
    assert!(compare(&options).is_err());
    let options = json!({"surfaceVertices": 4, "referenceVertices": 4, "fit": "bent"});
    assert!(compare(&options).unwrap_err().contains("fit"));
    unsafe { photo_compare(0, 0, 0, 0, 0, 0) };
    assert!(answer().is_err());
    assert_eq!(photo_alloc(LIMIT + 1), 0);
    assert_eq!(photo_mesh_alloc(MESH_LIMIT + 1), 0);
}

#[test]
fn known_distances_give_the_scale() {
    let entry =
        |to: [f64; 3], distance: f64| json!({"from": [0, 0, 0], "to": to, "distance": distance});
    let ask = |value: &Value| {
        let (ptr, len) = packet(value);
        unsafe { photo_scale(ptr, len) };
        answer()
    };
    let one = ask(&json!([entry([2., 0., 0.], 50.)])).unwrap();
    assert_eq!(one["scale"], json!(25.));
    assert_eq!(one["standardError"], Value::Null);
    let wrong = ask(&json!([
        entry([2., 0., 0.], 50.01),
        entry([0., 3., 0.], 74.99),
        entry([0., 0., 4.], 100.),
        entry([1., 0., 0.], 25.01),
        entry([5., 0., 0.], 215.),
    ]))
    .unwrap();
    assert_eq!(wrong["suspect"], json!(4));
    assert!(ask(&json!([])).unwrap_err().contains("known distances"));
    assert!(ask(&json!({"from": 1})).unwrap_err().contains("list"));
}
