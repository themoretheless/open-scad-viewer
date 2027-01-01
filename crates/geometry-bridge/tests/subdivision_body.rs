//! A smooth body from a control cage works like any other exact body.
use brep_core::{
    Model, analysis::mass_properties, boolean, cuboid, cylinder, through::faces_through_each_other,
};
use value_codec::{Value, json};

fn call(request: Value) -> Result<Value, String> {
    geometry_bridge::dispatch(request).map_err(|e| e.message)
}

fn cube(size: f64) -> Value {
    let h = size / 2.;
    let vertices: Vec<[f64; 3]> = (0..8)
        .map(|i| [i & 1, i >> 1 & 1, i >> 2 & 1].map(|b| if b == 1 { h } else { -h }))
        .collect();
    json!({"vertices": vertices, "faces": [[0,2,3,1],[4,5,7,6],[0,1,5,4],[2,6,7,3],[0,4,6,2],[1,3,7,5]]})
}

fn smooth(cage: Value, sharp: Value) -> Result<(Model, Value), String> {
    let out = call(
        json!({"op": "subdivision_to_brep", "cage": cage, "sharpEdges": sharp,
        "sharpCorners": [], "maxDeviationMm": 0.01}),
    )?;
    let model = value_codec::Deserialize::from_value(out["model"].clone()).map_err(|_| "model")?;
    Ok((model, out))
}

fn volume(model: &Model) -> f64 {
    mass_properties(model, 1e-6, 20_000_000)
        .unwrap()
        .signed_volume_mm3
}

#[test]
fn smooth_cube_is_a_solid_for_the_whole_kernel() {
    let t = std::time::Instant::now();
    let (body, out) = smooth(cube(20.), json!([])).unwrap();
    eprintln!("{} {:?}", out["accuracy"], t.elapsed());
    assert_eq!(
        (body.faces.len(), body.edges.len(), body.bodies.len()),
        (6, 12, 1)
    );
    let whole = volume(&body);
    eprintln!("volume {whole} {:?}", t.elapsed());
    let report = faces_through_each_other(&body, 1_000_000).unwrap();
    eprintln!(
        "found {} undecided {:?} {:?}",
        report.found.len(),
        report.undecided,
        t.elapsed()
    );
    assert!(report.found.is_empty() && report.undecided.is_empty());
    let half = cuboid([-30., -30., 0.], [30., 30., 30.]).unwrap();
    let lower = boolean(&body, &half, "difference");
    eprintln!("half {:?} {:?}", lower.as_ref().map(volume), t.elapsed());
    let upper = boolean(&body, &half, "intersection");
    eprintln!("half {:?} {:?}", upper.as_ref().map(volume), t.elapsed());
    let bore = cylinder(3., 40.).unwrap();
    let drilled = boolean(&body, &bore, "difference");
    eprintln!("bore {:?} {:?}", drilled.as_ref().map(volume), t.elapsed());
}

#[test]
fn a_sharp_ring_and_an_open_sheet() {
    let t = std::time::Instant::now();
    let (body, out) = smooth(cube(20.), json!([[4, 5], [5, 7], [6, 7], [4, 6]])).unwrap();
    eprintln!("{} {} {:?}", out["accuracy"], volume(&body), t.elapsed());
    let open = json!({"vertices": cube(20.)["vertices"].clone(), "faces": [[4,5,7,6],[0,1,5,4],[2,6,7,3],[0,4,6,2],[1,3,7,5]]});
    let (sheet, _) = smooth(open, json!([])).unwrap();
    assert!(sheet.bodies.is_empty() && !sheet.shells[0].closed);
}

#[test]
fn a_triangle_mesh_gives_flat_faces_back() {
    let c = cube(20.);
    let faces: Vec<Vec<usize>> = value_codec::Deserialize::from_value(c["faces"].clone()).unwrap();
    let indices: Vec<usize> = faces
        .iter()
        .flat_map(|f| [f[0], f[1], f[2], f[0], f[2], f[3]])
        .collect();
    let vertices: Vec<[f64; 3]> =
        value_codec::Deserialize::from_value(c["vertices"].clone()).unwrap();
    let mesh = json!({"positions": vertices.concat(), "indices": indices});
    for (angle, sharp) in [(30., 12), (100., 0)] {
        let out = call(json!({"op": "mesh_to_cage", "mesh": mesh.clone(), "sharpDegrees": angle}))
            .unwrap();
        assert_eq!(out["cage"]["faces"].as_array().unwrap().len(), 6);
        assert_eq!(out["sharpEdges"].as_array().unwrap().len(), sharp);
        let (body, _) = smooth(out["cage"].clone(), out["sharpEdges"].clone()).unwrap();
        if sharp == 12 {
            assert!((volume(&body) - 8000.).abs() < 1e-6);
        }
    }
}

#[test]
fn a_part_that_faces_inwards_is_refused() {
    let mut inside_out = cube(20.);
    inside_out["faces"] = json!([
        [1, 3, 2, 0],
        [6, 7, 5, 4],
        [4, 5, 1, 0],
        [3, 7, 6, 2],
        [2, 6, 4, 0],
        [5, 7, 3, 1]
    ]);
    let error = smooth(inside_out, json!([])).unwrap_err();
    assert!(error.contains("faces inwards"), "{error}");
}

fn mesh(vertices: &[[f64; 3]], triangles: &[[usize; 3]]) -> Value {
    let positions: Vec<f64> = vertices.iter().flatten().copied().collect();
    let indices: Vec<usize> = triangles.iter().flatten().copied().collect();
    json!({"positions": positions, "indices": indices})
}

fn boxes(places: &[[f64; 3]]) -> Value {
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for at in places {
        let first = points.len();
        points.extend(
            (0..8).map(|i| [0, 1, 2].map(|k| at[k] + if i >> k & 1 == 1 { 10. } else { -10. })),
        );
        for f in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            let f = f.map(|v| v + first);
            triangles.extend([[f[0], f[1], f[2]], [f[0], f[2], f[3]]]);
        }
    }
    mesh(&points, &triangles)
}

#[test]
fn parts_that_touch_stay_two_bodies() {
    for other in [[20., 20., 20.], [20., 20., 0.], [21., 20., 20.]] {
        let request =
            json!({"op": "mesh_to_cage", "mesh": boxes(&[[0.; 3], other]), "sharpDegrees": 180.});
        let cage = call(request).unwrap()["cage"].clone();
        assert_eq!(smooth(cage, json!([])).unwrap().0.bodies.len(), 2);
    }
}

#[test]
fn wrong_cages_are_refused_with_a_reason() {
    let mut cage = cube(20.);
    cage["faces"] = json!([[0, 2, 3, 9]]);
    for sharp in [json!(null), json!(180.)] {
        let request = json!({"op": "subdivision_to_brep", "cage": cage.clone(), "sharpEdges": [],
            "sharpCorners": [], "sharpDegrees": sharp, "maxDeviationMm": 0.01});
        assert!(call(request).unwrap_err().contains("Invalid control face"));
    }
    // A flat face that crosses itself, with sharp edges all around.
    let points: Vec<[f64; 3]> = [0., 10.]
        .iter()
        .flat_map(|&z| [[0., 0., z], [20., 0., z], [0., 9., z], [20., 10., z]])
        .collect();
    let mut faces = vec![vec![4, 5, 6, 7], vec![3, 2, 1, 0]];
    faces.extend((0..4).map(|i| vec![i, (i + 1) % 4, (i + 1) % 4 + 4, i + 4]));
    let request = json!({"op": "subdivision_to_brep", "cage": {"vertices": points, "faces": faces},
        "sharpEdges": [], "sharpCorners": [], "sharpDegrees": 10., "maxDeviationMm": 0.01});
    let answer = call(request);
    eprintln!("crossed {:?}", answer.as_ref().map(|_| ()));
    assert!(answer.is_err());
}

/// A plate with rectangular holes `[x from, x to, y from, y to]`, two triangles in a cell.
fn plate(size: [f64; 3], holes: &[[f64; 4]]) -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
    let lines = |k: usize| {
        let mut at: Vec<f64> = vec![0., size[k]];
        at.extend(holes.iter().flat_map(|h| [h[2 * k], h[2 * k + 1]]));
        at.sort_by(f64::total_cmp);
        at.dedup();
        at
    };
    let (xs, ys) = (lines(0), lines(1));
    let (nx, ny) = (xs.len(), ys.len());
    let mut points = Vec::new();
    for z in [0., size[2]] {
        points.extend(ys.iter().flat_map(|&y| xs.iter().map(move |&x| [x, y, z])));
    }
    let solid = |i: usize, j: usize| {
        let inside = |h: &[f64; 4]| xs[i] >= h[0] && xs[i] < h[1] && ys[j] >= h[2] && ys[j] < h[3];
        i + 1 < nx && j + 1 < ny && !holes.iter().any(inside)
    };
    let mut triangles = Vec::new();
    let mut quad = |q: [usize; 4]| triangles.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
    let v = |i: usize, j: usize, k: usize| i + nx * (j + ny * k);
    for j in 0..ny - 1 {
        for i in (0..nx - 1).filter(|&i| solid(i, j)) {
            quad([
                v(i, j, 1),
                v(i + 1, j, 1),
                v(i + 1, j + 1, 1),
                v(i, j + 1, 1),
            ]);
            quad([
                v(i, j, 0),
                v(i, j + 1, 0),
                v(i + 1, j + 1, 0),
                v(i + 1, j, 0),
            ]);
            let around = [
                (j > 0 && solid(i, j - 1), [i, j], [i + 1, j]),
                (solid(i + 1, j), [i + 1, j], [i + 1, j + 1]),
                (solid(i, j + 1), [i + 1, j + 1], [i, j + 1]),
                (i > 0 && solid(i - 1, j), [i, j + 1], [i, j]),
            ];
            for (_, a, b) in around.iter().filter(|side| !side.0) {
                quad([
                    v(a[0], a[1], 0),
                    v(b[0], b[1], 0),
                    v(b[0], b[1], 1),
                    v(a[0], a[1], 1),
                ]);
            }
        }
    }
    (points, triangles)
}

/// A plate with a round hole of `n` sides, `n` a multiple of four.
fn bored(size: [f64; 3], at: [f64; 2], r: f64, n: usize) -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
    let mut points = Vec::new();
    for z in [0., size[2]] {
        points.extend(
            [[1., 1.], [0., 1.], [0., 0.], [1., 0.]].map(|c| [c[0] * size[0], c[1] * size[1], z]),
        );
        points.extend((0..n).map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            [at[0] + r * t.cos(), at[1] + r * t.sin(), z]
        }));
    }
    let up = 4 + n;
    let mut triangles = Vec::new();
    let mut both = |t: [usize; 3]| triangles.extend([t.map(|v| v + up), [t[0], t[2], t[1]]]);
    for i in 0..n {
        both([4 * i / n, 4 + (i + 1) % n, 4 + i]);
    }
    for q in 0..4 {
        both([q, (q + 1) % 4, 4 + ((q + 1) * n / 4) % n]);
    }
    for (first, count) in [(0, 4), (4, n)] {
        for i in 0..count {
            let (mut a, mut b) = (first + i, first + (i + 1) % count);
            if first > 0 {
                (a, b) = (b, a);
            }
            triangles.extend([[a, b, b + up], [a, b + up, a + up]]);
        }
    }
    (points, triangles)
}

fn from_plate(
    (points, triangles): &(Vec<[f64; 3]>, Vec<[usize; 3]>),
    degrees: f64,
) -> Result<(Model, Value), String> {
    let out = call(
        json!({"op": "mesh_to_cage", "mesh": mesh(points, triangles), "sharpDegrees": degrees}),
    )?;
    smooth(out["cage"].clone(), out["sharpEdges"].clone())
}

#[test]
fn plates_with_windows_keep_their_faces_and_volume() {
    for (size, hole, whole) in [
        ([50., 50., 5.], [20., 30., 20., 30.], 12_000.),
        ([40., 58., 5.], [6., 15., 8., 20.], 11_060.),
        ([36., 26., 5.], [12., 20., 3., 7.], 4_520.),
    ] {
        let source = plate(size, &[hole]);
        let (body, out) = from_plate(&source, 30.).unwrap();
        assert_eq!((body.faces.len(), body.bodies.len()), (10, 1));
        assert!((volume(&body) - whole).abs() < 1e-6 * whole, "{whole}");
        assert!(out["accuracy"]["seamDegrees"].as_f64().unwrap() < 1e-6);
        let report = faces_through_each_other(&body, 1_000_000).unwrap();
        assert!(report.found.is_empty() && report.undecided.is_empty());
    }
    let (smooth, _) = from_plate(&plate([50., 50., 5.], &[[20., 30., 20., 30.]]), 180.).unwrap();
    assert!((0.5..1.).contains(&(volume(&smooth) / 12_000.)));
}

/// Files keep a turned plate in single precision or with three decimals.
#[test]
fn a_turned_plate_with_rounded_coordinates_is_flat_again() {
    let (points, triangles) = plate([40., 58., 5.], &[[6., 15., 8., 20.]]);
    let (s, c) = 0.7_f64.sin_cos();
    let turn = |[x, y, z]: [f64; 3]| {
        let (x, y) = (c * x - s * y, s * x + c * y);
        [x, c * y - s * z, s * y + c * z]
    };
    let single = |x: f64| f64::from(x as f32);
    let short = |x: f64| (x * 1e3).round() / 1e3;
    for rounded in [single as fn(f64) -> f64, short] {
        let source = (
            points.iter().map(|&p| turn(p).map(rounded)).collect(),
            triangles.clone(),
        );
        let (body, _) = from_plate(&source, 30.).unwrap();
        assert_eq!(body.faces.len(), 10);
        assert!((volume(&body) / 11_060. - 1.).abs() < 1e-3);
    }
}

/// The smooth outline of the plate runs through a hole beside its corner.
#[test]
fn a_hole_past_the_rounded_corner_is_refused() {
    let source = bored([60., 40., 5.], [8., 7.], 4., 24);
    let error = from_plate(&source, 180.).unwrap_err();
    assert!(
        error.contains("fold over") || error.contains("runs across"),
        "{error}"
    );
    let (body, _) = from_plate(&source, 80.).unwrap();
    assert_eq!((body.faces.len() > 6, body.bodies.len()), (true, 1));
}

/// Eighty-one holes: more trim curves in one face than the kernel took before.
#[test]
fn a_plate_with_many_holes_can_be_cut() {
    let holes: Vec<[f64; 4]> = (0..81)
        .map(|i| [i % 9, i / 9].map(|k| 5. + 10. * k as f64))
        .map(|[x, y]| [x, x + 4., y, y + 4.])
        .collect();
    let (body, _) = from_plate(&plate([100., 100., 5.], &holes), 30.).unwrap();
    assert_eq!(body.faces.len(), 6 + 4 * 81);
    let whole = 5. * (1e4 - 81. * 16.);
    assert!((volume(&body) - whole).abs() < 1e-6 * whole);
    let half = cuboid([-1., -1., 2.5], [101., 101., 9.]).unwrap();
    let lower = boolean(&body, &half, "difference").unwrap();
    assert!((volume(&lower) - whole / 2.).abs() < 1e-6 * whole);
}

/// A turn of exactly the given angle stays smooth on every edge, whatever the rounding.
#[test]
fn equal_corners_are_all_smooth_or_all_sharp() {
    for n in [6_usize, 12] {
        let angle = 360. / n as f64;
        let mut points = Vec::new();
        for z in [0., 10.] {
            points.extend((0..n).map(|i| {
                let t = 0.3 + std::f64::consts::TAU * i as f64 / n as f64;
                [10. * t.cos(), 10. * t.sin(), z].map(|x| f64::from(x as f32))
            }));
        }
        let mut triangles = Vec::new();
        for i in 0..n {
            let j = (i + 1) % n;
            triangles.extend([[i, j, n + j], [i, n + j, n + i]]);
            if (1..n - 1).contains(&i) {
                triangles.extend([[0, j, i], [n, n + i, n + j]]);
            }
        }
        for (degrees, sharp) in [(angle, 2 * n), (angle - 0.1, 3 * n)] {
            let out = call(
                json!({"op": "mesh_to_cage", "mesh": mesh(&points, &triangles),
                "sharpDegrees": degrees}),
            )
            .unwrap();
            assert_eq!(out["sharpEdges"].as_array().unwrap().len(), sharp);
        }
    }
}
