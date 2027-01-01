use subdivision_core::{
    Cage,
    limit_faces::{LimitFace, LimitFaces, Sharp},
};
type P = [f64; 3];

fn cube() -> Cage {
    let vertices = (0..8)
        .map(|i| [i & 1, i >> 1 & 1, i >> 2 & 1].map(|b| 20. * b as f64 - 10.))
        .collect();
    let faces = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    Cage::from_faces(vertices, faces.map(Vec::from).to_vec()).unwrap()
}

fn grid(n: usize, height: impl Fn(f64, f64) -> f64) -> Cage {
    let at = |i, j| i + j * (n + 1);
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let (x, y) = (10. * i as f64, 10. * j as f64);
            vertices.push([x, y, height(x, y)]);
            if i < n && j < n {
                faces.push(vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
    }
    Cage::from_faces(vertices, faces).unwrap()
}

fn spline(controls: &[P], knots: &[f64], t: f64) -> P {
    let last = controls.len() - 1;
    let s = (3..=last)
        .rev()
        .find(|&s| knots[s] <= t && knots[s] < knots[s + 1])
        .unwrap();
    let mut d: Vec<P> = controls[s - 3..=s].to_vec();
    for r in 1..=3 {
        for i in (r..=3).rev() {
            let (a, b) = (knots[s - 3 + i], knots[s + 1 + i - r]);
            let w = (t - a) / (b - a);
            d[i] = std::array::from_fn(|k| (1. - w) * d[i - 1][k] + w * d[i][k]);
        }
    }
    d[3]
}

fn at(face: &LimitFace, u: f64, v: f64) -> P {
    let column: Vec<P> = face
        .controls
        .iter()
        .map(|row| spline(row, &face.knots[1], v))
        .collect();
    spline(&column, &face.knots[0], u)
}

fn off(a: P, b: P) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// Every smooth or sharp edge is one curve in both faces.
fn meet(found: &LimitFaces) {
    let mut seen = std::collections::HashMap::new();
    for face in &found.faces {
        for side in 0..4 {
            let (a, b) = (face.vertices[side], face.vertices[(side + 1) % 4]);
            let curve: Vec<P> = (0..=16)
                .map(|k| {
                    let t = k as f64 / 16.;
                    let (u, v) = [(t, 0.), (1., t), (1. - t, 1.), (0., 1. - t)][side];
                    at(face, u, v)
                })
                .collect();
            assert!(off(curve[0], found.vertices[a]) < 1e-12);
            if let Some(other) = seen.insert((a, b), curve.clone()) {
                panic!("one edge twice in the same direction {other:?}");
            }
            if let Some(other) = seen.get(&(b, a)) {
                for (p, q) in curve.iter().zip(other.iter().rev()) {
                    assert!(off(*p, *q) < 1e-11, "{p:?} {q:?}");
                }
            }
        }
    }
}

/// The faces against points of a much finer mesh moved to their limit.
fn against_refined(cage: &Cage, found: &LimitFaces) -> f64 {
    let fine = cage.subdivide(4).unwrap();
    let limits = fine.cage.evaluate_limit_points().unwrap();
    let mut worst: f64 = 0.;
    for p in limits.iter().step_by(7) {
        let nearest = found.faces.iter().map(|face| {
            let mut best = (f64::MAX, 0., 0.);
            for c in 0..81 {
                let (u, v) = ((c % 9) as f64 / 8., (c / 9) as f64 / 8.);
                let gap = off(*p, at(face, u, v));
                if gap < best.0 {
                    best = (gap, u, v);
                }
            }
            let mut step = 1. / 16.;
            while step > 1e-6 {
                let (last, u, v) = best;
                for (x, y) in [(step, 0.), (-step, 0.), (0., step), (0., -step)] {
                    let (u, v) = ((u + x).clamp(0., 1.), (v + y).clamp(0., 1.));
                    let gap = off(*p, at(face, u, v));
                    if gap < best.0 {
                        best = (gap, u, v);
                    }
                }
                if best.0 == last {
                    step /= 2.;
                }
            }
            best.0
        });
        worst = worst.max(nearest.fold(f64::MAX, f64::min));
    }
    worst
}

#[test]
fn smooth_cube_is_six_faces_close_to_its_limit() {
    let cage = cube();
    let mut last = f64::MAX;
    for tolerance in [1., 1e-3, 1e-9] {
        let found = cage.limit_faces(&Sharp::default(), tolerance).unwrap();
        eprintln!("{tolerance} {:?}", found.accuracy);
        assert_eq!(found.faces.len(), 6);
        assert_eq!(found.accuracy.replaced, 24);
        assert!(found.accuracy.distance <= last);
        last = found.accuracy.distance;
        meet(&found);
        let seen = against_refined(&cage, &found);
        eprintln!("seen {seen}");
        assert!(seen < 1.1 * found.accuracy.distance + 1e-5);
    }
}

#[test]
fn regular_parts_are_exact() {
    let cage = grid(5, |x, y| (x * 0.1).sin() * 4. + y * y * 0.01);
    let found = cage.limit_faces(&Sharp::default(), 1e-9).unwrap();
    // Single faces at the four corners keep them, so nothing is left to replace.
    assert_eq!(found.accuracy.replaced, 0);
    assert_eq!(found.accuracy.distance, 0.);
    meet(&found);
    let patches = cage.to_nurbs_patches().unwrap();
    assert_eq!(patches.len(), 9);
    for patch in patches {
        let face = &found.faces[patch.face_index];
        for (u, v) in [(0., 0.), (0.3, 0.7), (1., 0.4)] {
            assert!(off(patch.evaluate(u, v), at(face, u, v)) < 1e-12);
        }
    }
    let corner = &found.faces[0];
    assert!(off(at(corner, 0., 0.), cage.vertices[0]) < 1e-12);
}

#[test]
fn sharp_edges_and_corners_make_the_cube_again() {
    let cage = cube();
    let edges: Vec<[usize; 2]> = cage
        .faces
        .iter()
        .flat_map(|f| (0..4).map(|k| [f[k], f[(k + 1) % 4]]))
        .collect();
    let sharp = Sharp {
        edges,
        corners: vec![],
    };
    let found = cage.limit_faces(&sharp, 1e-3).unwrap();
    assert_eq!(found.accuracy.replaced, 0);
    assert_eq!(found.sharp.len(), 12);
    for (p, q) in found.vertices.iter().zip(&cage.vertices) {
        assert!(off(*p, *q) < 1e-12);
    }
    assert!(off(at(&found.faces[0], 0.5, 0.5), [0., 0., -10.]) < 1e-12);
}

#[test]
fn a_sharp_ring_keeps_the_top_flat() {
    let cage = cube();
    let ring = [[4, 5], [5, 7], [7, 6], [6, 4]];
    let sharp = Sharp {
        edges: ring.to_vec(),
        corners: vec![],
    };
    let found = cage.limit_faces(&sharp, 1e-3).unwrap();
    eprintln!("{:?}", found.accuracy);
    assert_eq!(found.sharp.len(), 4);
    meet(&found);
    for (u, v) in [(0.1, 0.1), (0.5, 0.5), (0.9, 0.2)] {
        assert!((at(&found.faces[1], u, v)[2] - 10.).abs() < 1e-9);
    }
}

#[test]
fn five_faces_a_dart_and_an_open_rim() {
    // Five quads around one vertex.
    let turn = |k: f64, r: f64| {
        let a = std::f64::consts::TAU * k / 5.;
        [r * a.cos(), r * a.sin(), 0.03 * r * r]
    };
    let mut vertices = vec![[0., 0., 3.]];
    for k in 0..5 {
        vertices.push(turn(k as f64, 10.));
        vertices.push(turn(k as f64 + 0.5, 14.));
    }
    let faces = (0..5)
        .map(|k| vec![0, 1 + 2 * k, 2 + 2 * k, 1 + (2 * k + 2) % 10])
        .collect();
    let cage = Cage::from_faces(vertices, faces).unwrap();
    for edges in [
        vec![],
        vec![[0, 1]],
        vec![[0, 1], [0, 5]],
        vec![[0, 1], [0, 3], [0, 7]],
    ] {
        let sharp = Sharp {
            edges,
            corners: vec![],
        };
        let mut last = f64::MAX;
        for tolerance in [1., 1e-2, 1e-4] {
            let found = cage.limit_faces(&sharp, tolerance).unwrap();
            eprintln!("{:?} {:?}", sharp.edges, found.accuracy);
            meet(&found);
            assert!(found.accuracy.distance <= last);
            last = found.accuracy.distance;
        }
        assert!(last < 1e-2, "{last}");
    }
}

#[test]
fn a_cage_of_triangles_and_wrong_input() {
    let vertices = vec![[0., 0., 0.], [10., 0., 0.], [0., 10., 0.], [0., 0., 10.]];
    let faces = vec![vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]];
    let cage = Cage::from_faces(vertices, faces).unwrap();
    let found = cage.limit_faces(&Sharp::default(), 1e-3).unwrap();
    eprintln!("{:?}", found.accuracy);
    assert_eq!(found.faces.len(), 12);
    meet(&found);
    assert!(against_refined(&cage, &found) < 2e-3);
    let wrong = |edges, corners| cage.limit_faces(&Sharp { edges, corners }, 1e-3).is_err();
    assert!(wrong(vec![[0, 9]], vec![]) && wrong(vec![], vec![9]));
    assert!(cage.limit_faces(&Sharp::default(), 0.).is_err());
    assert!(
        cube()
            .limit_faces(
                &Sharp {
                    edges: vec![[0, 7]],
                    corners: vec![]
                },
                1.
            )
            .is_err()
    );
}

#[test]
fn a_mesh_with_an_inward_corner_becomes_quads() {
    let outline = [
        [0., 0.],
        [30., 0.],
        [30., 10.],
        [10., 10.],
        [10., 30.],
        [0., 30.],
    ];
    let points: Vec<P> = [0., 10.]
        .iter()
        .flat_map(|&z| outline.map(|[x, y]| [x, y, z]))
        .collect();
    let mut triangles = Vec::new();
    for t in [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]] {
        triangles.push([t[2], t[1], t[0]]);
        triangles.push(t.map(|v| v + 6));
    }
    for i in 0..6 {
        let j = (i + 1) % 6;
        triangles.extend([[i, j, j + 6], [i, j + 6, i + 6]]);
    }
    let found = Cage::from_triangles(&points, &triangles, 30.).unwrap();
    let mut corners: Vec<usize> = found.cage.faces.iter().map(Vec::len).collect();
    corners.sort_unstable();

    assert_eq!(found.steep.len(), 18);
    assert_eq!(corners.iter().sum::<usize>(), 6 * 4 + 2 * 8);
    let sharp = Sharp {
        edges: found.steep,
        corners: vec![],
    };
    let faces = found.cage.limit_faces(&sharp, 1e-3).unwrap();
    assert_eq!(faces.accuracy.folded, 0);
    // The same corner in one face folds, but in a plane only the outline counts.
    let whole = |z: usize| (0..6).map(|i| i + z).collect::<Vec<_>>();
    let mut own = vec![whole(6), whole(0).into_iter().rev().collect()];
    own.extend((0..6).map(|i| vec![i, (i + 1) % 6, (i + 1) % 6 + 6, i + 6]));
    let sharp = Sharp {
        edges: (0..6).map(|i| [i + 6, (i + 1) % 6 + 6]).collect(),
        corners: (6..12).collect(),
    };
    for lift in [0., 1.] {
        let mut points = points.clone();
        points[11][2] += lift;
        let cage = Cage::from_faces(points, own.clone()).unwrap();
        let faces = cage.limit_faces(&sharp, 1e-3).unwrap();
        assert_eq!(faces.accuracy.folded > 0, lift > 0.);
        let top = |p: &[f64; 3]| p[2] == 10.;
        let flat = faces.flats.iter().find(|f| {
            let mut points = f.faces.iter().map(|&i| faces.faces[i].controls[0][0]);
            points.all(|p| top(&p))
        });
        assert_eq!(flat.map(|f| f.outlines.len()), (lift == 0.).then_some(1));
    }
}

/// Discs and holes in flat faces: with bands along the outlines every corner is regular.
#[test]
fn a_ring_from_a_mesh_is_exact() {
    let n = 32;
    let at = |r: f64, z: f64, i: usize| {
        let t = std::f64::consts::TAU * i as f64 / n as f64;
        [r * t.cos(), r * t.sin(), z]
    };
    let mut points = Vec::new();
    for (r, z) in [(10., 0.), (10., 5.), (3., 0.), (3., 5.)] {
        points.extend((0..n).map(|i| at(r, z, i)));
    }
    for inner in [false, true] {
        let mut triangles = Vec::new();
        for i in 0..n {
            let j = (i + 1) % n;
            triangles.extend([[i, j, n + j], [i, n + j, n + i]]);
            if inner {
                let [a, b, c, d] = [2 * n + i, 2 * n + j, 3 * n + i, 3 * n + j];
                triangles.extend([[b, a, c], [b, c, d]]);
                triangles.extend([[n + i, n + j, d], [n + i, d, c]]);
                triangles.extend([[j, i, a], [j, a, b]]);
            } else if (1..n - 1).contains(&i) {
                triangles.extend([[n, n + i, n + j], [0, j, i]]);
            }
        }
        let found = Cage::from_triangles(&points, &triangles, 180.).unwrap();
        assert_eq!(found.kept_groups, 0);
        assert!(found.cage.faces.iter().all(|f| f.len() == 4));
        let faces = found.cage.limit_faces(&Sharp::default(), 0.01).unwrap();
        assert_eq!((faces.accuracy.distance, faces.accuracy.folded), (0., 0));
        let outlines: Vec<usize> = faces.flats.iter().map(|f| f.outlines.len()).collect();
        assert_eq!(outlines, [1 + usize::from(inner); 2]);
    }
}

#[test]
fn a_mesh_with_vertices_of_its_own_for_every_face_is_sewn() {
    let points: Vec<P> = (0..8)
        .map(|i| [i & 1, i >> 1 & 1, i >> 2 & 1].map(|b| b as f64 * 10.))
        .collect();
    let quads = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let own: Vec<P> = quads.iter().flatten().map(|&v: &usize| points[v]).collect();
    let triangles: Vec<[usize; 3]> = (0..6)
        .flat_map(|f| [[0, 1, 2], [0, 2, 3]].map(|t| t.map(|k| 4 * f + k)))
        .collect();
    let found = Cage::from_triangles(&own, &triangles, 30.).unwrap();
    assert_eq!((found.cage.vertices.len(), found.cage.faces.len()), (8, 6));
    assert_eq!(found.steep.len(), 12);
}
