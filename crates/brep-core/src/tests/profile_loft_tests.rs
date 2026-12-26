use super::*;

fn circle(radius: f64, centre: P2) -> Vec<Curve> {
    let mut wire = crate::sketch::circle_wire(radius).unwrap();
    for p in wire.iter_mut().flat_map(|c| &mut c.control_points) {
        *p = vec![p[0] + centre[0], p[1] + centre[1]];
    }
    wire
}
/// An ellipse turned by an eighth.
fn ellipse(a: f64, b: f64, centre: P2) -> Vec<Curve> {
    let turn = std::f64::consts::FRAC_1_SQRT_2;
    let mut wire = circle(1., [0., 0.]);
    for p in wire.iter_mut().flat_map(|c| &mut c.control_points) {
        let (u, v) = (a * p[0], b * p[1]);
        *p = vec![centre[0] + turn * (u - v), centre[1] + turn * (u + v)];
    }
    wire
}
fn polygon(points: &[P2]) -> Vec<Curve> {
    (0..points.len())
        .map(|i| line(points[i].to_vec(), points[(i + 1) % points.len()].to_vec()))
        .collect()
}
fn square(half: f64) -> Vec<Curve> {
    polygon(&[[-half, -half], [half, -half], [half, half], [-half, half]])
}
fn regular(count: usize, radius: f64) -> Vec<Curve> {
    let points: Vec<P2> = (0..count)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / count as f64;
            [radius * a.cos(), radius * a.sin()]
        })
        .collect();
    polygon(&points)
}
/// A closed smooth-cornered spline of one curve.
fn spline() -> Vec<Curve> {
    vec![Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 0.3, 0.6, 1., 1., 1., 1.],
        control_points: [
            [6., 0.],
            [7., 6.],
            [-6., 9.],
            [-8., -6.],
            [5., -8.],
            [6., 0.],
        ]
        .iter()
        .map(|p: &P2| p.to_vec())
        .collect(),
        weights: vec![1.; 6],
        periodic: false,
    }]
}
fn loft(stations: &[(Vec<Vec<Curve>>, f64)]) -> Result<Model> {
    let stations: Vec<_> = stations
        .iter()
        .map(|(loops, height)| LoftStation {
            loops: loops.clone(),
            plane: LoftPlane::level(*height),
        })
        .collect();
    profile_loft(&stations, 1e-7)
}
/// Volume from the areas at both ends and half way, exact for straight
/// rulings: the area is quadratic in the height.
fn volume_of_rulings(model: &Model) -> f64 {
    const STEPS: usize = 4000;
    let mut volume = 0.;
    for face in &model.shells[0].faces {
        let surface = &model.faces[face.face].surface;
        let at = |u: f64, v: f64| {
            let p = surface.evaluate(u, v).unwrap().point;
            [p[0], p[1], p[2]]
        };
        let height = at(0., 1.)[2] - at(0., 0.)[2];
        if model.faces[face.face].surface.degree_u == 1 && height == 0. {
            continue;
        }
        let mut area = 0.;
        let ends = |i: usize| {
            let u = i as f64 / STEPS as f64;
            let (a, b) = (at(u, 0.), at(u, 1.));
            let half: P2 = std::array::from_fn(|k| (a[k] + b[k]) / 2.);
            ([a[0], a[1]], half, [b[0], b[1]])
        };
        let mut from = ends(0);
        for i in 1..=STEPS {
            let to = ends(i);
            area += side(from.0, to.0) + 4. * side(from.1, to.1) + side(from.2, to.2);
            from = to;
        }
        volume += height * area / 12.;
    }
    volume
}
fn check(name: &str, model: &Model, faces: usize) -> f64 {
    assert_eq!(model.faces.len(), faces, "{name}");
    let mass = crate::analysis::mass_properties(model, 1e-7, 4_000_000).unwrap();
    let expected = volume_of_rulings(model);
    assert!(
        (mass.signed_volume_mm3 / expected - 1.).abs() < 1e-6,
        "{name}: {} {expected}",
        mass.signed_volume_mm3
    );
    mass.signed_volume_mm3
}

#[test]
fn different_sections_are_joined_by_rulings() {
    let pi = std::f64::consts::PI;
    let one = |wire: Vec<Curve>| vec![wire];
    let frustum = loft(&[
        (one(circle(3., [0., 0.])), 0.),
        (one(circle(5., [4., 1.])), 10.),
    ])
    .unwrap();
    let volume = check("circles", &frustum, 6);
    assert!((volume - pi * 10. / 3. * (9. + 15. + 25.)).abs() < 1e-5);

    let square_to_circle = loft(&[(one(square(5.)), 0.), (one(circle(4., [0., 0.])), 10.)]);
    let volume = check("square to circle", &square_to_circle.unwrap(), 10);
    assert!(volume > 160. * pi && volume < 1000.);

    // Four corners joined to four, although their directions differ.
    let slab = polygon(&[[-20., -2.], [20., -2.], [20., 2.], [-20., 2.]]);
    let model = loft(&[(one(slab.clone()), 0.), (one(square(5.)), 10.)]).unwrap();
    check("slab to square", &model, 6);

    let model = loft(&[(one(regular(6, 5.)), 0.), (one(square(4.)), 10.)]).unwrap();
    check("hexagon to square", &model, 12);

    let model = loft(&[(one(spline()), 0.), (one(ellipse(6., 3., [1., 0.])), 8.)]).unwrap();
    check("spline to ellipse", &model, model.faces.len());

    let model = loft(&[
        (one(square(5.)), -3.),
        (one(ellipse(6., 3., [0., 0.])), 4.),
        (one(regular(3, 5.)), 12.),
    ])
    .unwrap();
    check("three stations", &model, model.faces.len());

    // Not convex, but every part is seen from the centre.
    let star: Vec<P2> = (0..10)
        .map(|i| {
            let a = std::f64::consts::TAU * f64::from(i) / 10.;
            let r = if i % 2 == 0 { 8. } else { 4. };
            [r * a.cos(), r * a.sin()]
        })
        .collect();
    let model = loft(&[(one(polygon(&star)), 0.), (one(circle(6., [0., 0.])), 10.)]).unwrap();
    check("star to circle", &model, model.faces.len());
}

#[test]
fn holes_follow_their_boundary() {
    let below = vec![
        square(10.),
        circle(2., [-5., 0.]),
        square(2.)
            .into_iter()
            .map(|mut c| {
                for p in &mut c.control_points {
                    p[0] += 5.;
                }
                c
            })
            .collect(),
    ];
    // The holes are listed the other way round.
    let above = vec![
        circle(12., [1., 0.]),
        ellipse(3., 2., [6., 0.]),
        circle(1., [-6., 1.]),
    ];
    let model = loft(&[(below.clone(), 0.), (above, 10.)]).unwrap();
    check("holes", &model, model.faces.len());
    assert_eq!(model.faces.iter().filter(|f| f.holes.len() == 2).count(), 2);
    assert_eq!(model.shells.len(), 1);

    // A hole missing above, and one that leaves its boundary half way.
    assert!(loft(&[(below, 0.), (vec![circle(12., [0., 0.])], 10.)]).is_err());
    let leaving = loft(&[
        (vec![square(10.), circle(1., [-8., 0.])], 0.),
        (vec![circle(3., [0., 0.]), circle(1., [-1.5, 0.])], 10.),
        (vec![circle(3., [0., 0.]), circle(1., [1.5, 0.])], 20.),
    ]);
    assert!(leaving.is_ok());
}

/// A bracket whose arms end at `reach`, with walls of `wall`.
fn bracket(reach: f64, wall: f64) -> Vec<Curve> {
    polygon(&[
        [0., 0.],
        [reach, 0.],
        [reach, wall],
        [wall, wall],
        [wall, 10. - wall],
        [reach, 10. - wall],
        [reach, 10.],
        [0., 10.],
    ])
}

#[test]
fn sections_with_no_common_centre_are_joined_corner_to_corner() {
    let model = loft(&[
        (vec![bracket(10., 2.)], 0.),
        (vec![bracket(14., 1.)], 10.),
        (vec![bracket(7., 3.)], 15.),
    ])
    .unwrap();
    check("bracket", &model, 18);
    // A bent bar with curved long sides, straightened and turned on the way.
    let bar = |bend: f64, turn: f64| -> Vec<Curve> {
        let (sin, cos) = turn.sin_cos();
        let at = |p: P2| vec![cos * p[0] - sin * p[1], sin * p[0] + cos * p[1]];
        let bow = |a: P2, b: P2, c: P2| Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![at(a), at(b), at(c)],
            weights: vec![1., 0.8, 1.],
            periodic: false,
        };
        vec![
            bow([-20., 0.], [0., bend], [20., 0.]),
            line(at([20., 0.]), at([20., 3.])),
            bow([20., 3.], [0., bend + 3.], [-20., 3.]),
            line(at([-20., 3.]), at([-20., 0.])),
        ]
    };
    let model = loft(&[(vec![bar(40., 0.)], 0.), (vec![bar(5., 0.4)], 10.)]).unwrap();
    check("bar", &model, 6);
}

#[test]
fn sections_without_a_proof_are_refused() {
    let c_shape = bracket(10., 2.);
    // The arms would pass through each other on the way.
    let turned = {
        let mut wire = bracket(10., 2.);
        for p in wire.iter_mut().flat_map(|c| &mut c.control_points) {
            *p = vec![10. - p[0], 10. - p[1]];
        }
        wire
    };
    let code = |r: Result<Model>| r.unwrap_err().code;
    // A hole that would cross the opening on its way to the other arm.
    let holed = |y: f64| vec![bracket(10., 3.), circle(1., [6., y])];
    assert_eq!(
        code(loft(&[(holed(1.5), 0.), (holed(8.5), 10.)])),
        "BREP_UNSUPPORTED_LOFT"
    );
    // Closing the opening into a disc is sound.
    let closing = loft(&[(vec![c_shape], 0.), (vec![circle(5., [5., 5.])], 10.)]).unwrap();
    check("closing", &closing, closing.faces.len());
    assert_eq!(closing.bodies.len(), 1);
    if let Ok(model) = loft(&[(vec![bracket(10., 2.)], 0.), (vec![turned], 10.)]) {
        // Allowed only with a sound result.
        check("turned", &model, 10);
    }
    let round = || vec![circle(5., [0., 0.])];
    assert_eq!(
        code(loft(&[(round(), 0.), (round(), 0.)])),
        "BREP_UNSUPPORTED_LOFT"
    );
    assert_eq!(
        code(loft(&[(round(), 5.), (round(), 0.)])),
        "BREP_UNSUPPORTED_LOFT"
    );
    assert_eq!(code(loft(&[(round(), 0.)])), "BREP_UNSUPPORTED_LOFT");
}

/// Section in the plane through `origin` turned by `angle` about the y axis.
fn tilted(loops: Vec<Vec<Curve>>, origin: [f64; 3], angle: f64) -> LoftSection {
    let (sin, cos) = angle.sin_cos();
    LoftSection {
        loops,
        plane: LoftPlane {
            origin,
            x: [cos, 0., -sin],
            y: [0., 1., 0.],
        },
    }
}
fn mass(model: &Model) -> f64 {
    let mass = crate::analysis::mass_properties(model, 1e-7, 4_000_000).unwrap();
    mass.signed_volume_mm3
}

#[test]
fn sections_in_tilted_planes_are_joined_by_rulings() {
    let pi = std::f64::consts::PI;
    // A cylinder cut aslant: the rulings are its own.
    for angle in [0.5_f64, 1e-4] {
        let stretch = |x: f64| x / angle.cos();
        let mut top = circle(3., [0., 0.]);
        for p in top.iter_mut().flat_map(|c| &mut c.control_points) {
            p[0] = stretch(p[0]);
        }
        let model = profile_loft_in_planes(
            &[
                tilted(vec![circle(3., [0., 0.])], [0.; 3], 0.),
                tilted(vec![top], [0., 0., 10.], angle),
            ],
            1e-7,
        )
        .unwrap();
        assert_eq!(model.faces.len(), 6);
        assert!((mass(&model) / (90. * pi) - 1.).abs() < 1e-6, "{angle}");
    }

    // An elbow of straight chords, from either end and with planes facing any way.
    let bar = |flip: f64| {
        polygon(&[
            [flip * 1., 0.],
            [flip * 3., 0.],
            [flip * 3., 2.],
            [flip * 1., 2.],
        ])
    };
    let quarter = std::f64::consts::FRAC_PI_2;
    let ring = |count: usize, step: f64| -> Vec<LoftSection> {
        (0..count)
            .map(|i| tilted(vec![bar(1.)], [0.; 3], step * i as f64))
            .collect()
    };
    let mut elbow = ring(2, quarter);
    assert!((mass(&profile_loft_in_planes(&elbow, 1e-7).unwrap()) - 8.).abs() < 1e-6);
    elbow.reverse();
    assert!((mass(&profile_loft_in_planes(&elbow, 1e-7).unwrap()) - 8.).abs() < 1e-6);
    elbow[0] = tilted(vec![bar(-1.)], [0.; 3], quarter + std::f64::consts::PI);
    assert!((mass(&profile_loft_in_planes(&elbow, 1e-7).unwrap()) - 8.).abs() < 1e-6);

    // Most of a turn: parts far apart along the loft come near each other.
    let model = profile_loft_in_planes(&ring(8, 0.8), 1e-7).unwrap();
    let expected = 7. * 8. * 0.8_f64.sin();
    assert!((mass(&model) - expected).abs() < 1e-6);
    // More than a turn runs into itself.
    assert_eq!(
        profile_loft_in_planes(&ring(9, 0.8), 1e-7)
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_LOFT"
    );
}

#[test]
fn tilted_sections_of_different_shape_keep_their_holes() {
    let model = profile_loft_in_planes(
        &[
            tilted(vec![square(8.), circle(3., [1., 0.])], [0.; 3], 0.),
            tilted(
                vec![ellipse(9., 6., [0., 0.]), square(2.)],
                [5., 0., 20.],
                0.6,
            ),
            tilted(
                vec![circle(5., [0., 0.]), circle(2., [0., 1.])],
                [25., 1., 30.],
                1.5,
            ),
        ],
        1e-7,
    )
    .unwrap();
    assert_eq!(model.faces.iter().filter(|f| f.holes.len() == 1).count(), 2);
    assert!(mass(&model) > 0.);

    // The second plane cuts through the first section.
    let crossing = profile_loft_in_planes(
        &[
            tilted(vec![square(8.)], [0.; 3], 0.),
            tilted(vec![square(2.)], [0., 0., 3.], 1.),
        ],
        1e-7,
    );
    assert_eq!(crossing.unwrap_err().code, "BREP_UNSUPPORTED_LOFT");
}

#[test]
fn sections_with_different_corners_and_no_common_centre_are_joined() {
    // One corner cut off, another one cut twice.
    let mut points: Vec<P2> = bracket(12., 3.)
        .iter()
        .map(|c| [c.control_points[0][0], c.control_points[0][1]])
        .collect();
    points.splice(0..1, [[0., 1.], [1., 0.]]);
    let cut = || polygon(&points);
    let plain = || bracket(10., 2.);
    let up = loft(&[(vec![plain()], 0.), (vec![cut()], 10.)]).unwrap();
    check("cut", &up, 11);
    let down = loft(&[(vec![cut()], 0.), (vec![plain()], 10.)]).unwrap();
    assert!((mass(&up) - mass(&down)).abs() < 1e-6);
    // The leading station may lie between the others.
    let both = loft(&[(vec![cut()], 0.), (vec![plain()], 10.), (vec![cut()], 20.)]).unwrap();
    assert!((mass(&both) - 2. * mass(&up)).abs() < 1e-6);

    // Smooth boundaries that no point sees whole.
    let bean = |size: f64| {
        let ring: [P2; 8] = [
            [0., 4.],
            [9., 8.],
            [16., 0.],
            [12., -3.],
            [6., 2.],
            [-6., 2.],
            [-12., -3.],
            [-9., 6.],
        ];
        let at = |i: usize| ring[i % 8].map(|c| c * size);
        let middle = |i: usize| {
            let (a, b) = (at(i), at(i + 1));
            vec![(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.]
        };
        (0..8)
            .rev()
            .map(|i| Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                control_points: vec![middle(i + 1), at(i + 1).to_vec(), middle(i)],
                weights: vec![1.; 3],
                periodic: false,
            })
            .collect::<Vec<_>>()
    };
    let model = loft(&[(vec![bean(1.)], 0.), (vec![bean(1.5)], 12.)]).unwrap();
    // Similar sections: the area grows with the square of the size.
    let base = mass(&loft(&[(vec![bean(1.)], 0.), (vec![bean(1.)], 1.)]).unwrap());
    assert!((mass(&model) / (base * 12. * (1. + 1.5 + 2.25) / 3.) - 1.).abs() < 1e-6);
}
