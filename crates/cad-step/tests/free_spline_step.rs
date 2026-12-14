use cad_step::{
    StepLengthUnit as Unit, StepSplineSet as Set, export_step_splines as save,
    import_step_splines as open,
};
use nurbs_core::{curve::Curve, patches::plane, primitives::*, surface::extrude};

fn cases() -> [Set; 2] {
    let mut tiny = line([0., 0., -1.], [3., 1., 2.]).unwrap();
    tiny.knots = vec![2., 2., 7., 7.];
    tiny.weights[1] = 1.0f64.next_up();
    let ring = circle([0., 4., 0.], [0., 0., 1.], 8.).unwrap();
    let mut wave = plane([0., 0., 0.], [3., 1., 0.], [0., 5., 3.]).unwrap();
    wave.knots_u = vec![-5., -5., 3., 3.];
    wave.knots_v = vec![2., 2., 7., 7.];
    [
        Set::Curves(vec![
            tiny,
            ring,
            polyline(&[[0., 1., 0.], [1., 1., 0.], [1., 3., 0.]], true).unwrap(),
        ]),
        Set::Surfaces(vec![
            wave,
            cylinder([0., 0., 2.], 3., 7.).unwrap(),
            sphere([0., 0., 2.], 4.).unwrap(),
            torus([0., 0., 0.], 10., 3., 2.).unwrap(),
        ]),
    ]
}
#[test]
fn native_knots_exact_weights_and_clamped_closed_carriers_survive() {
    for set in cases() {
        let text = save(&set, Unit::Millimetre, 1e-7).unwrap();
        assert!(!text.contains("MANIFOLD_SOLID_BREP"));
        assert!(!text.contains("TESSELLATED"));
        assert!(text.contains(".U."));
        let read = open(&text).unwrap();
        assert_eq!(read.geometry, set);
        assert_eq!(read.millimetres_per_unit, 1.);
        assert_eq!(read.uncertainty_mm, Some(1e-7));
        assert_eq!(text, save(&read.geometry, Unit::Millimetre, 1e-7).unwrap());
    }
}
#[test]
fn signed_binary_boundaries_round_trip_when_an_adjacent_inch_value_recovers_them() {
    let c = line([-2., 4., -8.], [2., -4., 8.]).unwrap();
    let surface = extrude(&c, [0., 0., 4.]).unwrap();
    for set in [Set::Curves(vec![c]), Set::Surfaces(vec![surface])] {
        let text = save(&set, Unit::Inch, 1e-7).unwrap();
        let restored = open(&text).unwrap();
        assert_eq!(restored.geometry, set);
        assert_eq!(text, save(&restored.geometry, Unit::Inch, 1e-7).unwrap());
    }
    let c = line([f64::from_bits(1), 0., 0.], [1., 1., 0.]).unwrap();
    assert!(save(&Set::Curves(vec![c]), Unit::Inch, 1e-7).is_err());
    let c = line([2_f64.powi(28), 0., 0.], [1., 1., 0.]).unwrap();
    assert!(save(&Set::Curves(vec![c]), Unit::Inch, 1e-12).is_err());
}

#[test]
fn only_lengths_change_unit() {
    let mut sample = line([0.1, 7.1, 8.], [0.23, 2.9, 9.]).unwrap();
    sample.knots = vec![-3., -3., 5., 5.];
    for (unit, scale) in [
        (Unit::Millimetre, 1.),
        (Unit::Inch, 25.4),
        (Unit::Centimetre, 10.),
        (Unit::Metre, 1000.),
    ] {
        let text = save(&Set::Curves(vec![sample.clone()]), unit, 2e-6).unwrap();
        let read = open(&text).unwrap();
        assert_eq!(read.millimetres_per_unit, scale);
        assert!((read.uncertainty_mm.unwrap() - 2e-6).abs() < 1e-19);
        let Set::Curves(v) = read.geometry else {
            panic!()
        };
        assert_eq!(v[0].knots, sample.knots);
        for (a, b) in sample
            .control_points
            .iter()
            .flatten()
            .zip(v[0].control_points.iter().flatten())
        {
            assert!((a - b).abs() < 1e-13)
        }
    }
}

#[test]
fn periodic_storage_is_not_inferred_from_closed_endpoints() {
    let curve = Curve {
        periodic: true,
        degree: 2,
        knots: (-2..=6).map(f64::from).collect(),
        weights: vec![1.; 6],
        control_points: [[0., 0.], [3., 0.], [3., 2.], [0., 2.], [0., 0.], [3., 0.]]
            .map(|[x, y]| vec![x, y, 0.])
            .to_vec(),
    };
    let wall = extrude(&curve, [0., 0., 4.]).unwrap();
    for set in [Set::Curves(vec![curve]), Set::Surfaces(vec![wall])] {
        let text = save(&set, Unit::Millimetre, 1e-6).unwrap();
        assert_eq!(open(&text).unwrap().geometry, set);
    }
}

#[test]
fn unsupported_surfaces_are_never_silently_untrimmed() {
    let [curves, sheets] = cases();
    let text = save(&sheets, Unit::Millimetre, 1e-6).unwrap();
    for replacement in [",.F.,.T.)", ",.T.,.F.)"] {
        assert!(open(&text.replacen(",.T.,.T.)", replacement, 1)).is_err());
    }
    let trim = text
        .lines()
        .find(|l| l.contains("RECTANGULAR_TRIMMED_SURFACE"))
        .unwrap();
    let mut parts = trim.split(',').collect::<Vec<_>>();
    parts[2] = "-5.1";
    assert!(open(&text.replace(trim, &parts.join(","))).is_err());
    assert!(open(&text.replace("RECTANGULAR_TRIMMED_SURFACE", "SURFACE_REPLICA")).is_err());
    assert!(open(&text.replace("GEOMETRIC_SET(", "UNKNOWN_SET(")).is_err());
    let text = save(&curves, Unit::Millimetre, 1e-6).unwrap();
    assert!(open(&text.replacen("CARTESIAN_POINT(", "DIRECTION(", 1)).is_err());
    assert!(open(&text.replacen("GEOMETRIC_CURVE_SET(", "GEOMETRIC_SET(", 1)).is_err());
    assert!(save(&Set::Curves(vec![]), Unit::Millimetre, 1e-7).is_err());
    assert!(
        save(
            &Set::Surfaces(vec![sphere([0.; 3], 1.).unwrap(); 257]),
            Unit::Millimetre,
            1e-7
        )
        .is_err()
    );
    let mut c = line([0., 0., 0.], [1., 1., 1.]).unwrap();
    for p in &mut c.control_points {
        p.pop();
    }
    assert!(save(&Set::Curves(vec![c]), Unit::Millimetre, 1e-7).is_err());
}

#[test]
fn directed_rectangular_bounds_preserve_the_rational_patch_and_normal() {
    let mut s = extrude(
        &circle_arc([0.; 3], [0., 0., 1.], 5., 0., 90.).unwrap(),
        [1., -0.5, 6.],
    )
    .unwrap();
    s.knots_u.iter_mut().for_each(|x| *x = 8. * *x - 3.);
    s.knots_v.iter_mut().for_each(|x| *x = 4. * *x + 2.);
    let text = save(&Set::Surfaces(vec![s.clone()]), Unit::Millimetre, 1e-7).unwrap();
    let record = text
        .lines()
        .find(|l| l.contains("RECTANGULAR_TRIMMED_SURFACE"))
        .unwrap();
    for rev_u in [false, true] {
        for rev_v in [false, true] {
            let (a, b, us) = if rev_u {
                (4., -1., ".F.")
            } else {
                (-1., 4., ".T.")
            };
            let (c, d, vs) = if rev_v {
                (5., 3., ".F.")
            } else {
                (3., 5., ".T.")
            };
            let mut fields = record.split(',').take(2).collect::<Vec<_>>().join(",");
            fields.push_str(&format!(",{a}.,{b}.,{c}.,{d}.,{us},{vs});"));
            let read = open(&text.replace(record, &fields)).unwrap();
            assert_eq!(read.basis_windows, vec![[a, b, c, d]]);
            let Set::Surfaces(out) = read.geometry else {
                panic!()
            };
            let t = &out[0];
            for i in 0..=8 {
                for j in 0..=4 {
                    let (x, y) = (f64::from(i) / 8., f64::from(j) / 4.);
                    let original = s.evaluate(a + x * (b - a), c + y * (d - c)).unwrap();
                    let actual = t.evaluate(-1. + x * 5., 3. + y * 2.).unwrap();
                    let sign = if rev_u == rev_v { 1. } else { -1. };
                    for k in 0..3 {
                        assert!((original.point[k] - actual.point[k]).abs() < 2e-13);
                        assert!(
                            (original.unit_normal().unwrap()[k] * sign
                                - actual.unit_normal().unwrap()[k])
                                .abs()
                                < 2e-13
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn mixed_shapes_duplicate_components_and_invalid_records_are_refused() {
    let [curves, _] = cases();
    let text = save(&curves, Unit::Millimetre, 1e-7).unwrap();
    for (a, b) in [
        (
            "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF",
            "AUTOMOTIVE_DESIGN",
        ),
        ("END-ISO-10303-21;", ""),
        ("DATA;", "DATA; #99999=SHAPE_REPRESENTATION('',(),#1);"),
        ("DATA;", "DATA; #99999=MANIFOLD_SOLID_BREP('',#1);"),
        ("DATA;", "DATA; GARBAGE(3);"),
        ("DATA;", "DATA; #99999=MAPPED_ITEM('',#3,#4);"),
        (
            "GEOMETRIC_REPRESENTATION_CONTEXT(3)",
            "GEOMETRIC_REPRESENTATION_CONTEXT(2)",
        ),
        (
            "BOUNDED_CURVE()",
            "BOUNDED_CURVE()B_SPLINE_CURVE_WITH_KNOTS()",
        ),
        ("RATIONAL_B_SPLINE_CURVE(", "OTHER_TYPE("),
        (".U.,.U.", ".U.,.YES."),
        ("B_SPLINE_CURVE(1,", "B_SPLINE_CURVE(4294967297,"),
        ("(2,2),", "(0,4),"),
    ] {
        assert!(text.contains(a), "missing {a}");
        assert!(open(&text.replacen(a, b, 1)).is_err(), "accepted {b}");
    }
    // Sparsely numbered files may start far above the number of records.
    let shifted = text
        .replace("#1=", "#4294967295=")
        .replace("#1,", "#4294967295,")
        .replace("#1)", "#4294967295)");
    assert_eq!(open(&shifted).unwrap().geometry, curves);
}

#[test]
fn closed_is_a_geometric_assertion_and_not_a_periodic_storage_hint() {
    let ring = circle([0.; 3], [0., 0., 1.], 5.).unwrap();
    let closed = Set::Curves(vec![ring]);
    let text = save(&closed, Unit::Millimetre, 1e-7).unwrap();
    assert_eq!(
        open(&text.replace(".U.,.U.", ".T.,.U.")).unwrap().geometry,
        closed
    );
    let [curves, sheets] = cases();
    assert!(
        open(
            &save(&curves, Unit::Millimetre, 1e-7)
                .unwrap()
                .replacen(".U.,.U.", ".T.,.U.", 1)
        )
        .is_err()
    );
    assert!(
        open(&save(&sheets, Unit::Millimetre, 1e-7).unwrap().replacen(
            ".U.,.U.,.U.",
            ".U.,.T.,.U.",
            1
        ))
        .is_err()
    );
}
