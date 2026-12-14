use nurbs_core::{
    curve::Curve,
    curve_surface_agreement::{self, Status},
    surface::{Axis, Surface},
};
#[test]
fn original_degree_six_surface_and_degree_six_pcurve_fit_existing_polynomial_bound() {
    let surface = Surface {
        degree_u: 6,
        degree_v: 6,
        knots_u: [vec![0.; 7], vec![1.; 7]].concat(),
        knots_v: [vec![0.; 7], vec![1.; 7]].concat(),
        control_points: (0..7)
            .map(|i| {
                (0..7)
                    .map(|j| {
                        vec![
                            i as f64 / 6.,
                            j as f64 / 6.,
                            if i == 3 && j == 3 { 0.125 } else { 0. },
                        ]
                    })
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 7]; 7],
        periodic_u: false,
        periodic_v: false,
    };
    let pc = Curve::from_polyline(vec![vec![0.5, 0.], vec![0.5, 1.]]).unwrap();
    let c = surface.iso(Axis::U, 0.5).unwrap();
    let r = curve_surface_agreement::verify(&c, &pc, &surface, false, 1e-7, 8).unwrap();
    assert_eq!(r.status, Status::WithinTolerance, "{r:?}");
    assert!(r.cells <= 8);
    let plane = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let pc = Curve {
        degree: 6,
        knots: [vec![0.; 7], vec![1.; 7]].concat(),
        control_points: (0..7).map(|i| vec![i as f64 / 6., 0.5]).collect(),
        weights: vec![1., 0.5, 1., 0.5, 1., 0.5, 1.],
        periodic: false,
    };
    let c = Curve {
        control_points: pc
            .control_points
            .iter()
            .map(|p| vec![p[0], p[1], 0.])
            .collect(),
        ..pc.clone()
    };
    let r = curve_surface_agreement::verify(&c, &pc, &plane, false, 1e-7, 8).unwrap();
    assert_eq!(r.status, Status::WithinTolerance, "{r:?}");
    let mut broken = c;
    for p in &mut broken.control_points {
        p[2] = 0.001;
    }
    assert_eq!(
        curve_surface_agreement::verify(&broken, &pc, &plane, false, 1e-7, 8)
            .unwrap()
            .status,
        Status::Mismatch
    );
}

#[test]
fn rational_pcurve_can_graze_a_collapsed_side_but_never_use_its_extrapolation() {
    // v(t) = (3t - 1)^2 / (1 + 2t(1-t)). Its zero is not a binary64.
    let s = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 4., 4.],
        control_points: vec![
            vec![vec![0.; 3], vec![0., 4., 0.]],
            vec![vec![0.; 3], vec![4., 4., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let check = |middle: f64, reversed: bool, reverse_controls: bool| {
        let p = Curve {
            degree: 2,
            knots: vec![3., 3., 3., 8., 8., 8.],
            control_points: [1., middle, 4.].map(|y| vec![0.375, y]).to_vec(),
            weights: vec![1., 2., 1.],
            periodic: false,
        };
        let mut c = Curve {
            control_points: p
                .control_points
                .iter()
                .map(|v| vec![v[0] * v[1], v[1], 0.])
                .collect(),
            knots: vec![-2., -2., -2., 1., 1., 1.],
            ..p.clone()
        };
        if reverse_controls {
            c.control_points.reverse();
        }
        curve_surface_agreement::verify(&c, &p, &s, reversed, 1e-9, 8).unwrap()
    };
    for reversed in [true, false] {
        let contact = check(-1., reversed, reversed);
        assert_eq!(contact.status, Status::WithinTolerance, "{contact:?}");
        assert_eq!(contact.cells, 1);
        // Even an algebraically exact extrapolation lies outside the surface.
        assert_ne!(
            check(-1.125, reversed, reversed).status,
            Status::WithinTolerance
        );
        assert_ne!(
            check(-1., reversed, !reversed).status,
            Status::WithinTolerance
        );
    }
}
