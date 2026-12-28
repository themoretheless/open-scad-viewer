use brep_core::{
    ChangeKind, Model,
    analysis::mass_properties,
    retained_uv_boolean::{
        build_uv_region_sheet, join_faces_at_edge as join, split_face_at_vertices as split,
    },
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
};
use nurbs_core::{
    curve::Curve,
    surface::{Axis, Surface},
    surface_edit,
};
fn circle(x: f64, r: f64) -> Vec<Curve> {
    let xy = [[1., 0.], [0., -1.], [-1., 0.], [0., 1.]];
    (0..4)
        .map(|i| {
            let a = xy[i];
            let b = xy[(i + 1) % 4];
            Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
                periodic: false,
                control_points: [a, [a[0] + b[0], a[1] + b[1]], b]
                    .into_iter()
                    .map(|p| vec![x + p[0] * r, 5. + p[1] * r])
                    .collect(),
            }
        })
        .collect()
}
fn stock(x: f64) -> Model {
    let p = [[0., 0.], [20., 0.], [20., 10.], [0., 10.]];
    let outline = (0..4)
        .map(|i| Curve::from_polyline(vec![p[i].to_vec(), p[(i + 1) % 4].to_vec()]).unwrap())
        .collect();
    brep_core::prism::extrude(&[outline, circle(4., 1.), circle(x, 2.)], 0., 3.).unwrap()
}
fn corners(m: &Model, face: usize) -> Vec<usize> {
    m.loops[m.faces[face].outer]
        .coedges
        .iter()
        .map(|c| m.edges[c.edge].vertices[usize::from(c.reversed)])
        .collect()
}
#[test]
fn split_and_rejoin_both_caps_preserve_original_holes_names_and_material() {
    let m = stock(16.);
    let volume = |m: &Model| mass_properties(m, 1e-7, 500_000).unwrap().signed_volume_mm3;
    let expected = 600. - 15. * std::f64::consts::PI;
    let mut count = 0;
    for (face, cap) in m
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| f.holes.len() == 2)
    {
        let v = corners(&m, face);
        for i in 0..4 {
            let vertices = [v[i], v[(i + 2) % 4]];
            let s = split(&m, face, vertices).unwrap();
            assert_eq!(s.faces.len(), m.faces.len() + 1);
            assert_eq!(s.faces[face].holes.len(), 1);
            assert_eq!(s.faces.last().unwrap().holes.len(), 1);
            for &hole in &cap.holes {
                assert_eq!(s.loops[hole], m.loops[hole]);
                assert_eq!(s.1.loops[hole], m.1.loops[hole]);
            }
            assert_eq!(&s.1.edges[..m.edges.len()], m.1.edges);
            assert_eq!(s.1.bodies, m.1.bodies);
            assert!(
                s.1.change_set
                    .changes
                    .iter()
                    .any(|c| c.kind == ChangeKind::Split && c.parents == [m.1.faces[face]])
            );
            assert!((volume(&s) - expected).abs() < 1e-7);
            let merged = join(&s, m.edges.len()).unwrap();
            assert_eq!(merged.faces.len(), m.faces.len());
            assert_eq!(merged.faces[face], *cap);
            assert_eq!(merged.1.edges, m.1.edges);
            assert_ne!(merged.1.faces[face], m.1.faces[face]);
            assert!(
                merged
                    .1
                    .change_set
                    .changes
                    .iter()
                    .any(|c| c.kind == ChangeKind::Merge && c.children == [merged.1.faces[face]])
            );
            assert!(merged.persistent_naming_complete());
            assert!((volume(&merged) - expected).abs() < 1e-7);
            let again = split(&merged, face, vertices).unwrap();
            assert_ne!(again.1.faces[face], s.1.faces[face]);
            assert_ne!(again.1.edges.last(), s.1.edges.last());
            assert!(again.persistent_naming_complete());
            count += 1;
        }
    }
    assert_eq!(count, 8);
}

#[test]
fn hole_crossing_away_from_the_probe_and_rim_overlap_are_atomic_refusals() {
    let m = stock(13.);
    let face = m.faces.iter().position(|f| f.holes.len() == 2).unwrap();
    let v = corners(&m, face);
    let saved = m.clone();
    for bad in [
        [v[0], v[2]],
        [v[1], v[3]],
        [v[0], v[1]],
        [v[1], v[1]],
        [v[0], usize::MAX],
    ] {
        assert!(split(&m, face, bad).is_err());
    }
    assert!(join(&m, 0).is_err());
    assert_eq!(m, saved);
}
fn carrier() -> Surface {
    Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: (0..3)
            .map(|i| {
                (0..2)
                    .map(|j| vec![i as f64, j as f64, if i == 1 { 0.5 } else { 0. }])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 2]; 3],
        periodic_u: false,
        periodic_v: false,
    }
}
#[test]
fn curved_internal_cut_across_unequal_spans_keeps_both_clocks() {
    let s = surface_edit::insert(&carrier(), Axis::U, 0.25, 1).unwrap();
    let region = UvRegion {
        outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        holes: vec![],
    };
    let m =
        build_uv_region_sheet(&s, &[region], false, 1e-7, SameSurfaceUvLimits::default()).unwrap();
    let corner = |p| m.vertices.iter().position(|v| v.point == p).unwrap();
    let out = split(&m, 0, [corner([0.; 3]), corner([2., 1., 0.])]).unwrap();
    let e = out.edges.last().unwrap();
    assert_eq!(e.curve.domain(), [0., 2.]);
    for i in 0..=40 {
        let t = i as f64 / 20.;
        let uv = if t <= 1. {
            t / 4.
        } else {
            0.25 + (t - 1.) * 0.75
        };
        let p = e.curve.evaluate(t).unwrap().point;
        let q = s.evaluate(uv, uv).unwrap().point;
        assert!(p.iter().zip(q).all(|(a, b)| (a - b).abs() < 1e-10));
    }
    assert_eq!(out.shells.len(), 1);
    assert!(!out.shells[0].closed);
    let back = join(&out, m.edges.len()).unwrap();
    assert_eq!(back.edges, m.edges);
    assert_eq!(back.faces, m.faces);
}

#[cfg(feature = "codec")]
#[test]
fn split_and_join_either_child_reclock_both_faces_and_keep_local_tolerance() {
    use brep_core::healing::{insert_edge_vertex, remove_edge_vertex};
    let mut m = brep_core::cuboid([0.; 3], [3., 4., 5.]).unwrap();
    let eid = m.1.edges[0];
    let tol = m.tolerance_mm / 2.;
    m.1.local_tolerances_mm.insert(eid, tol);
    m.1.sewed_edges.insert(eid);
    let vertex = m.vertices.len();
    let end = m.edges.len();
    let s = insert_edge_vertex(&m, 0, 0.25).unwrap();
    assert_eq!(s.1.faces, m.1.faces);
    assert_eq!(s.1.bodies, m.1.bodies);
    assert_eq!(s.1.loops, m.1.loops);
    assert_eq!(s.1.local_tolerances_mm[&s.1.vertices[vertex]], tol);
    for (kill, survivor) in [(0, end - 1), (end, 0)] {
        let back = remove_edge_vertex(&s, kill, vertex).unwrap();
        assert_eq!(back.1.vertices, m.1.vertices);
        assert_eq!(back.1.faces, m.1.faces);
        assert_eq!(back.edges.len(), m.edges.len());
        assert!(back.1.sewed_edges.contains(&back.1.edges[survivor]));
        assert_eq!(back.1.local_tolerances_mm[&back.1.edges[survivor]], tol);
        assert_eq!(back.1.local_tolerances_mm.len(), 1);
        assert_eq!(back.1.sewed_edges.len(), 1);
        let c = &back.edges[survivor].curve;
        for (i, t) in [0., 0.125, 0.25, 0.625, 1.].into_iter().enumerate() {
            let got = c.evaluate(i as f64 / 2.).unwrap().point;
            let want = m.edges[0].curve.evaluate(t).unwrap().point;
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-12));
        }
        assert!(back.persistent_naming_complete());
        assert!(
            (mass_properties(&back, 1e-7, 100000)
                .unwrap()
                .signed_volume_mm3
                - 60.)
                .abs()
                < 1e-7
        );
    }
    assert!(remove_edge_vertex(&m, 0, m.edges[0].vertices[0]).is_err());
}

#[cfg(feature = "codec")]
#[test]
fn rational_hole_edge_keeps_the_original_conic_after_two_clock_changes() {
    use brep_core::healing::{insert_edge_vertex, remove_edge_vertex};
    let m = stock(16.);
    let edge = m
        .edges
        .iter()
        .position(|e| e.curve.degree == 2 && e.curve.weights[1] != 1.)
        .unwrap();
    let [lo, hi] = m.edges[edge].curve.domain();
    let s = insert_edge_vertex(&m, edge, (lo + hi) * 0.5).unwrap();
    let back = remove_edge_vertex(&s, m.edges.len(), m.vertices.len()).unwrap();
    assert_eq!(back.1.faces, m.1.faces);
    for i in 0..=80 {
        let f = i as f64 / 80.;
        let expected = m.edges[edge]
            .curve
            .evaluate(lo + (hi - lo) * f)
            .unwrap()
            .point;
        let got = back.edges[edge].curve.evaluate(f * 2.).unwrap().point;
        assert!(got.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-12));
    }
}

#[test]
fn exact_internal_tangent_is_not_a_crossing_or_a_safe_cut() {
    fn input(control: f64) -> Model {
        let p = [
            [0., 0.],
            [10., 0.],
            [20., 0.],
            [20., 10.],
            [10., 10.],
            [0., 10.],
        ];
        let line =
            |a: [f64; 2], b: [f64; 2]| Curve::from_polyline(vec![a.to_vec(), b.to_vec()]).unwrap();
        let outline = (0..6).map(|i| line(p[i], p[(i + 1) % 6])).collect();
        let hole = vec![
            Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                periodic: false,
                weights: vec![1.; 3],
                control_points: vec![vec![12., 3.], vec![control, 5.], vec![12., 7.]],
            },
            line([12., 7.], [16., 7.]),
            line([16., 7.], [16., 3.]),
            line([16., 3.], [12., 3.]),
        ];
        brep_core::prism::extrude(&[outline, hole], 0., 4.).unwrap()
    }
    for (control, accepted) in [(8., false), (7.875, false), (8.125, true)] {
        let m = input(control);
        let face = m.faces.iter().position(|f| !f.holes.is_empty()).unwrap();
        let endpoints = corners(&m, face)
            .into_iter()
            .filter(|&v| m.vertices[v].point[0] == 10.)
            .collect::<Vec<_>>();
        let result = split(&m, face, endpoints.try_into().unwrap());
        if accepted {
            assert!(result.is_ok(), "{:?}", result.err());
        } else {
            let err = result.unwrap_err();
            assert!(err.message.contains("touches or crosses"), "{err:?}");
        }
    }
}

/// The rim vertex of a round hole nearest to a point of the cap.
fn rim(m: &Model, face: usize, p: [f64; 2]) -> usize {
    (m.faces[face].holes.iter())
        .flat_map(|&w| &m.loops[w].coedges)
        .map(|c| m.edges[c.edge].vertices[usize::from(c.reversed)])
        .find(|&v| (0..2).all(|k| (m.vertices[v].point[k] - p[k]).abs() < 1e-9))
        .unwrap()
}

#[test]
fn cuts_through_holes_divide_a_cap_and_join_restores_it() {
    use brep_core::retained_uv_boolean::split_face_along_cuts;
    let m = stock(16.);
    let volume = |m: &Model| mass_properties(m, 1e-7, 500_000).unwrap().signed_volume_mm3;
    let expected = 600. - 15. * std::f64::consts::PI;
    for (face, _) in (m.faces.iter().enumerate()).filter(|(_, f)| f.holes.len() == 2) {
        let v = corners(&m, face);
        let corner = |x: f64, y: f64| {
            *(v.iter())
                .find(|&&v| m.vertices[v].point[0] == x && m.vertices[v].point[1] == y)
                .unwrap()
        };
        let [left, right] = [rim(&m, face, [3., 5.]), rim(&m, face, [5., 5.])];
        let [near, far] = [rim(&m, face, [14., 5.]), rim(&m, face, [18., 5.])];
        // Through both holes from one side of the cap to the other.
        let through = [
            [corner(0., 0.), left],
            [right, near],
            [far, corner(20., 10.)],
        ];
        let s = split_face_along_cuts(&m, face, &through).unwrap();
        assert_eq!(s.faces.len(), m.faces.len() + 1);
        assert_eq!(s.edges.len(), m.edges.len() + 3);
        assert!(s.faces[face].holes.is_empty() && s.faces.last().unwrap().holes.is_empty());
        assert_eq!(&s.1.edges[..m.edges.len()], m.1.edges);
        assert!(s.persistent_naming_complete());
        assert!((volume(&s) - expected).abs() < 1e-7);
        let back = join(&s, m.edges.len()).unwrap();
        assert_eq!(back.faces.len(), m.faces.len());
        assert_eq!(back.edges.len(), m.edges.len());
        assert_eq!(back.faces[face].holes.len(), 2);
        assert!((volume(&back) - expected).abs() < 1e-7);

        // A chord beside one hole leaves the other hole and a smaller one.
        let top = rim(&m, face, [16., 7.]);
        let chord = split_face_along_cuts(&m, face, &[[near, top]]);
        // The chord of a circle runs inside the hole, not through material.
        assert!(chord.is_err());

        // One end free of a second cut: the face stays in one piece.
        for open in [
            vec![[corner(0., 0.), left]],
            vec![[corner(0., 0.), left], [right, near]],
            vec![[corner(0., 0.), left], [left, corner(0., 10.)]],
            vec![[corner(0., 0.), left], [near, corner(0., 10.)]],
        ] {
            assert!(split_face_along_cuts(&m, face, &open).is_err(), "{open:?}");
        }
        assert!(split_face_along_cuts(&m, face, &[]).is_err());
    }
}

#[test]
fn a_chord_between_two_places_of_one_hole_cuts_off_its_bay() {
    use brep_core::retained_uv_boolean::split_face_along_cuts;
    let ring = |p: &[[f64; 2]]| -> Vec<Curve> {
        (0..p.len())
            .map(|i| Curve::from_polyline(vec![p[i].to_vec(), p[(i + 1) % p.len()].to_vec()]))
            .collect::<Result<_, _>>()
            .unwrap()
    };
    // The hole is a U; the chord closes the material tongue between its arms.
    let hole = [
        [2., 2.],
        [2., 8.],
        [4., 8.],
        [4., 4.],
        [6., 4.],
        [6., 8.],
        [8., 8.],
        [8., 2.],
    ];
    let m = brep_core::prism::extrude(
        &[
            ring(&[[0., 0.], [10., 0.], [10., 10.], [0., 10.]]),
            ring(&hole),
        ],
        0.,
        3.,
    )
    .unwrap();
    let volume = |m: &Model| mass_properties(m, 1e-7, 500_000).unwrap().signed_volume_mm3;
    for (face, _) in (m.faces.iter().enumerate()).filter(|(_, f)| f.holes.len() == 1) {
        let ends = [rim(&m, face, [4., 8.]), rim(&m, face, [6., 8.])];
        let s = split_face_along_cuts(&m, face, &[ends]).unwrap();
        assert_eq!(s.faces.len(), m.faces.len() + 1);
        assert_eq!(s.faces[face].holes.len(), 1);
        assert_eq!(s.loops[s.faces[face].holes[0]].coedges.len(), 6);
        assert_eq!(s.loops[s.faces.last().unwrap().outer].coedges.len(), 4);
        assert!((volume(&s) - volume(&m)).abs() < 1e-7);
        // The tongue lies in the hole of its neighbour.
        let back = join(&s, m.edges.len()).unwrap();
        assert_eq!(back.faces.len(), m.faces.len());
        assert_eq!(back.faces[face].holes.len(), 1);
        assert_eq!(back.edges.len(), m.edges.len());
    }
}
