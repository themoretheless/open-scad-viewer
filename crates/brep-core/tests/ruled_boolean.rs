use brep_core::{
    Model,
    analysis::mass_properties,
    boolean,
    ruled::{boolean as combine, make_solid},
};
use nurbs_core::{patches::bezier, surface::Surface};

fn roof(z: f64) -> Surface {
    bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        vec![
                            4. * i as f64,
                            4. * j as f64,
                            z + ((i * j) as f64 - 2.).powi(2) / 32.,
                        ]
                    })
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn slab(a: f64, b: f64) -> Model {
    make_solid(&roof(a), &roof(b), 1e-6, 10000).unwrap().model
}
fn volume(s: &Model, expected: f64) {
    s.validate().unwrap();
    if expected == 0. {
        assert!(s.is_empty());
        return;
    }
    s.validate_continuous(200000).unwrap();
    let m = mass_properties(s, 1e-8, 200000).unwrap();
    assert!((m.signed_volume_mm3 - expected).abs() < 1e-7, "{m:?}");
}

#[test]
fn retains_both_freeform_caps_and_uses_the_actual_material_orientation() {
    for [l, h] in [[-2., 3.], [3., -2.]] {
        let s = slab(l, h);
        assert_eq!((s.vertices.len(), s.edges.len(), s.faces.len()), (8, 12, 6));
        assert_eq!(s.faces[0].surface, roof(l));
        assert_eq!(s.faces[1].surface, roof(h));
        assert_eq!(s.shells[0].faces[0].reversed, l < h);
        volume(&s, 320.);
    }
}
#[test]
fn regularized_interval_boolean_preserves_caps_and_removes_internal_walls() {
    let (a, b) = (slab(0., 4.), slab(6., 2.));
    for (op, v, spans) in [
        ("union", 384., vec![[0, 3]]),
        ("intersection", 128., vec![[1, 2]]),
        ("difference", 128., vec![[0, 1]]),
        ("xor", 256., vec![[0, 1], [2, 3]]),
    ] {
        let r = combine(&[&a, &b], op, 4096).unwrap();
        assert_eq!(r.intervals, spans);
        assert_eq!(r.model.faces.len(), 6 * spans.len());
        volume(&r.model, v);
        volume(&boolean(&a, &b, op).unwrap(), v);
    }
    let common = combine(&[&a, &b], "intersection", 4096).unwrap().model;
    assert_eq!(common.faces[0].surface, b.faces[1].surface);
    assert_eq!(common.faces[1].surface, a.faces[1].surface);
}

#[test]
fn arbitrary_many_cuts_can_be_composed_and_reassembled() {
    let (a, b, c, d) = (slab(0., 7.), slab(1., 2.), slab(4., 3.), slab(5., 6.));
    let operands = [&a, &d, &b, &c];
    let cut = combine(&operands, "difference", 8192).unwrap();
    assert_eq!(cut.intervals, [[0, 1], [2, 3], [4, 5], [6, 7]]);
    assert_eq!(cut.model.bodies.len(), 4);
    volume(&cut.model, 256.);
    let same = combine(&operands, "xor", 8192).unwrap();
    assert_eq!(same.model, cut.model);
    let restored = combine(&[&cut.model, &c, &d, &b], "union", 8192).unwrap();
    assert_eq!(restored.model.0, a.0);
    volume(&restored.model, 448.);
    volume(
        &combine(&[&a, &d, &b], "intersection", 8192).unwrap().model,
        0.,
    );
}

#[test]
fn coincident_contact_and_gap_have_distinct_topology() {
    let (a, b, c) = (slab(0., 2.), slab(2., 4.), slab(2.125, 4.));
    for op in ["xor", "union"] {
        let shared = combine(&[&a, &b], op, 10000).unwrap();
        assert_eq!(shared.stack.levels, [vec![0], vec![1, 2], vec![3]]);
        assert_eq!(shared.model.bodies.len(), 1);
        volume(&shared.model, 256.);
        let gap = combine(&[&a, &c], op, 10000).unwrap();
        assert_eq!(gap.model.bodies.len(), 2);
        volume(&gap.model, 248.);
    }
    volume(
        &combine(&[&b, &a], "intersection", 10000).unwrap().model,
        0.,
    );
    assert_eq!(combine(&[&a, &a], "union", 10000).unwrap().model, a);
    assert!(combine(&[&a, &a], "xor", 10000).unwrap().model.is_empty());
}

#[test]
fn altered_walls_edges_parameter_lifts_and_shell_sense_are_never_skipped() {
    let a = slab(0., 2.);
    let b = slab(1., 3.);
    for i in 0..5 {
        let mut bad = a.clone();
        match i {
            0 => bad.faces[3].surface.control_points[1][1][2] += 1e-9,
            1 => bad.edges[4].curve.control_points[1][1] += 1e-9,
            2 => bad.loops[0].coedges[1].pcurve.control_points[0][0] += 1e-9,
            3 => bad.shells[0]
                .faces
                .iter_mut()
                .for_each(|f| f.reversed = !f.reversed),
            _ => bad.vertices[1].point[1] += 1e-9,
        }
        let before = bad.clone();
        assert!(combine(&[&bad, &b], "union", 1000).is_err());
        assert_eq!(bad, before);
    }
    assert!(combine(&[&a, &b], "subtract", 1000).is_err());
    assert!(combine(&[&a, &b], "union", 0).is_err());
}

#[test]
fn rational_asymmetric_multispan_keeps_the_top_and_left_clocks() {
    let map = |z: f64| Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![-2., -2., -2., -1., 2., 2., 2.],
        knots_v: vec![3., 3., 3., 4., 5., 7., 7., 7.],
        periodic_u: false,
        periodic_v: false,
        control_points: [0., 1., 5., 8.]
            .into_iter()
            .map(|x| {
                [0., 1., 3., 6., 8.]
                    .into_iter()
                    .map(|y| vec![x + z * 0.125, y - z * 0.0625, z + x * y / 128.])
                    .collect()
            })
            .collect(),
        weights: (0..4)
            .map(|i| (0..5).map(|j| 1. + ((i + j) % 3) as f64 / 64.).collect())
            .collect(),
    };
    let a = make_solid(&map(0.), &map(2.), 1e-6, 10000).unwrap().model;
    let b = make_solid(&map(1.), &map(3.), 1e-6, 10000).unwrap().model;
    let m = combine(&[&a, &b], "intersection", 10000).unwrap().model;
    assert_eq!(m.edges[2].curve.knots, map(0.).knots_u);
    assert_eq!(m.edges[3].curve.knots, map(0.).knots_v);
    assert!(m.loops[0].coedges[3].reversed);
    assert_eq!(m.faces[1].surface, map(2.));
    m.validate_continuous(200000).unwrap();
    let v = mass_properties(&m, 1e-7, 200000).unwrap().signed_volume_mm3;
    assert!(v > 60. && v < 66., "{v}");
}
