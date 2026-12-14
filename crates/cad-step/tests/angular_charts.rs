use cad_step::{export_step_v9, import_step_v9};
const REF: &str = include_str!("fixtures/bounded-surface-ap242.step");

fn analytic(basis: &str, ring: [[f64; 2]; 4], degrees: bool) -> String {
    let header = REF.split("#1=").next().unwrap();
    let tail = REF
        .split_once("#33=")
        .unwrap()
        .1
        .replace(".MILLI.", ".CENTI.")
        .replace(
            "((#34))",
            if degrees {
                "((#34,#50))"
            } else {
                "((#34,#52))"
            },
        );
    let mut out=format!("{header}#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=DIRECTION('',(0.,0.,1.));
#3=DIRECTION('',(1.,0.,0.));
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);
#5={basis};
#14=(GEOMETRIC_REPRESENTATION_CONTEXT(2)PARAMETRIC_REPRESENTATION_CONTEXT()REPRESENTATION_CONTEXT('','2D'));
#52=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n");
    if degrees {
        out.push_str(
            "#50=(CONVERSION_BASED_UNIT('degree',#51)NAMED_UNIT(#53)PLANE_ANGLE_UNIT());
#51=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.017453292519943295),#52);
#53=DIMENSIONAL_EXPONENTS(0.,0.,0.,0.,0.,0.,0.);\n",
        )
    }
    for (i, [x, y]) in ring.into_iter().enumerate() {
        let (p, q, c, r, pc, seg) = (6 + i, 6 + (i + 1) % 4, 10 + i, 15 + i, 19 + i, 27 + i);
        out += &format!(
            "#{p}=CARTESIAN_POINT('',({x:?},{y:?}));
#{c}=POLYLINE('',(#{p},#{q}));
#{r}=DEFINITIONAL_REPRESENTATION('',(#{c}),#14);
#{pc}=BOUNDED_PCURVE('',#5,#{r});
#{seg}=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.T.,#{pc});\n"
        );
    }
    out + &format!(
        "#31=OUTER_BOUNDARY_CURVE('',(#27,#28,#29,#30),.F.);
#32=CURVE_BOUNDED_SURFACE('patch',#5,(#31),.F.);
#33={tail}"
    )
}

fn check(text: &str, expected: [[f64; 3]; 4]) -> brep_core::Model {
    let m = import_step_v9(text).unwrap().0;
    m.validate_continuous(100_000).unwrap();
    assert_eq!(m.vertices.len(), 4);
    for target in expected {
        assert!(
            m.vertices.iter().any(|v| v
                .point
                .iter()
                .zip(target)
                .all(|(a, b)| (a - b).abs() < 1e-7)),
            "missing {target:?} in {:?}",
            m.vertices
        );
    }
    let again = import_step_v9(&export_step_v9(&m).unwrap().0).unwrap().0;
    assert_eq!(m.1, again.1);
    m
}

#[test]
fn centimetre_plane_and_oppositely_oriented_extended_line() {
    let text = analytic(
        "PLANE('',#4)",
        [[0., 1.], [3., 1.], [3., 4.], [0., 4.]],
        false,
    );
    let expected = [[0., 10., 0.], [30., 10., 0.], [30., 40., 0.], [0., 40., 0.]];
    check(&text, expected);
    let line = text.replace(
        "#10=POLYLINE('',(#6,#7));",
        "#61=DIRECTION('',(-1.,0.));
#62=VECTOR('',#61,1.);
#63=LINE('',#6,#62);
#10=TRIMMED_CURVE('',#63,(#6,PARAMETER_VALUE(0.)),(PARAMETER_VALUE(-3.),#7),.F.,.PARAMETER.);",
    );
    check(&line, expected);
    for (a, b) in [
        ("(-3.)", "(3.)"),
        ("(-3.)", "(-2.99)"),
        (".F.,.PARAMETER.", ".T.,.PARAMETER."),
        ("CONTEXT(2)", "CONTEXT(3)"),
        (
            "#15=DEFINITIONAL_REPRESENTATION('',(#10),#14)",
            "#15=DEFINITIONAL_REPRESENTATION('',(#10),#36)",
        ),
    ] {
        assert!(line.contains(a));
        assert!(
            import_step_v9(&line.replace(a, b)).is_err(),
            "accepted {a} -> {b}"
        );
    }
}

#[test]
fn cylinder_degree_and_radian_charts_agree_at_non_quadrant_angles() {
    let ring = [[15., 1.], [60., 1.], [60., 3.], [15., 3.]];
    let radians = ring.map(|[u, v]: [f64; 2]| [u.to_radians(), v]);
    let expected = radians.map(|[u, v]| [20. * u.cos(), 20. * u.sin(), v * 10.]);
    let basis = "CYLINDRICAL_SURFACE('',#4,2.)";
    let degree = analytic(basis, ring, true);
    let a = check(&degree, expected);
    let b = check(&analytic(basis, radians, false), expected);
    assert_eq!(a.1, b.1);
    assert!(import_step_v9(&degree.replace("(15.0,1.0)", "(16.0,1.0)")).is_err());
    assert!(import_step_v9(&degree.replace("((#34,#50))", "((#34,#50,#52))")).is_err());
}

#[test]
fn branches_on_sphere_torus_and_cone_use_independent_angle_and_length_units() {
    let ring = [[15., 15.], [60., 15.], [60., 30.], [15., 30.]];
    for (name, offset, r) in [
        ("SPHERICAL_SURFACE('',#4,2.)", 0., 20.),
        ("TOROIDAL_SURFACE('',#4,5.,2.)", 50., 20.),
    ] {
        let expected = ring.map(|[x, y]: [f64; 2]| {
            let (u, v) = (x.to_radians(), y.to_radians());
            let radius = offset + r * v.cos();
            [radius * u.cos(), radius * u.sin(), r * v.sin()]
        });
        check(&analytic(name, ring, true), expected);
    }
    let cone = [[15., 1.], [60., 1.], [60., 3.], [15., 3.]];
    let expected = cone.map(|[u, v]: [f64; 2]| {
        let radius = 20. + 10. * v * 30_f64.to_radians().tan();
        [
            radius * u.to_radians().cos(),
            radius * u.to_radians().sin(),
            v * 10.,
        ]
    });
    check(
        &analytic("CONICAL_SURFACE('',#4,2.,30.)", cone, true),
        expected,
    );
}

#[test]
fn spherical_sectors_retain_exact_collapsed_intervals_and_shared_vertices() {
    for (lo, hi) in [(-90., -30.), (10., 90.), (-90., 90.)] {
        let ring = [[15., lo], [60., lo], [60., hi], [15., hi]];
        let text = analytic("SPHERICAL_SURFACE('',#4,2.)", ring, true);
        let (m, cert, _) = import_step_v9(&text).unwrap();
        m.validate_continuous(100_000).unwrap();
        let n = usize::from(lo == -90.) + usize::from(hi == 90.);
        assert_eq!(m.edges.iter().filter(|e| e.degenerate).count(), n);
        for e in m.edges.iter().filter(|e| e.degenerate) {
            assert_eq!(e.vertices[0], e.vertices[1]);
            let xyz = m.vertices[e.vertices[0]].point;
            assert_eq!([xyz[0], xyz[1], xyz[2].abs()], [0., 0., 20.]);
        }
        assert_eq!(m.vertices.len() + n, m.edges.len());
        assert_eq!(cert.regularity[0].collapsed_boundaries.len(), 2);
        let (back, _, _) = import_step_v9(&export_step_v9(&m).unwrap().0).unwrap();
        assert_eq!(m.1, back.1);
        assert_eq!(m.edges, back.edges);
    }
}
