use brep_core::{
    MITER_SHELL_CAPABILITY, Model, analysis::mass_properties, analytic, cuboid, extrude_polygon,
    extrude_polygon_with_holes, miter_shell, transform,
};
use std::f64::consts::PI;

fn shell(m: &Model, open: &[usize], d: f64, expected: f64) -> Model {
    let before = m.clone();
    let sign = if d > 0. { "outward" } else { "inward" };
    let out = miter_shell(m, open, d.abs(), sign, 1_000_000).unwrap();
    assert_eq!(before, *m);
    assert_eq!(out.feature.capability, MITER_SHELL_CAPABILITY);
    assert!(out.audit.ok && out.feature.complete && out.naming_complete);
    let r = out.model;
    r.validate_continuous(1_000_000).unwrap();
    assert!(r.shells.iter().all(|s| s.closed));
    let v = mass_properties(&r, 1e-7, 1_000_000)
        .unwrap()
        .signed_volume_mm3;
    assert!(
        (v - expected).abs() < 2e-6,
        "expected {expected} got {v} with {open:?}, {d}"
    );
    r
}
fn at(m: &Model, i: usize, x: f64) -> usize {
    m.faces
        .iter()
        .position(|f| f.surface.control_points.iter().flatten().all(|p| p[i] == x))
        .unwrap()
}
fn tilted(m: &Model) -> Model {
    transform::affine(
        m,
        [
            [1., 0., 0., -2.],
            [0., 0.6, -0.8, 7.],
            [0., 0.8, 0.6, 3.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

#[test]
fn adjacent_openings_keep_the_rim_on_the_authored_plane() {
    let m = cuboid([0.; 3], [10., 8., 6.]).unwrap();
    let (right, rear, top) = (at(&m, 0, 10.), at(&m, 1, 8.), at(&m, 2, 6.));
    let pair = [right, top];
    shell(&m, &pair, -1., 480. - 9. * 6. * 5.);
    shell(&m, &pair, 1., 11. * 10. * 7. - 480.);
    let corner = [top, rear, right];
    shell(&m, &corner, -1., 480. - 9. * 7. * 5.);
    shell(&m, &corner, 1., 11. * 9. * 7. - 480.);
    let a = shell(&m, &[], -1., 480. - 8. * 6. * 4.);
    assert_eq!(a.bodies[0].inner_shells.len(), 1);
}

#[test]
fn reflex_corner_uses_square_miter_and_resolves_a_disappearing_notch() {
    let m = extrude_polygon(
        &[
            [0., 0.],
            [10., 0.],
            [10., 4.],
            [4., 4.],
            [4., 10.],
            [0., 10.],
        ],
        0.,
        8.,
    )
    .unwrap();
    let top = at(&m, 2, 8.);
    let bottom = at(&m, 2, 0.);
    for (open, hi, ho) in [
        (&[][..], 6., 10.),
        (&[top][..], 7., 9.),
        (&[top, bottom][..], 8., 8.),
    ] {
        shell(&m, open, -1., 64. * 8. - 28. * hi);
        shell(&m, open, 1., 108. * ho - 64. * 8.);
    }
    let slotted = extrude_polygon(
        &[
            [0., 0.],
            [10., 0.],
            [10., 8.],
            [6., 8.],
            [6., 4.],
            [4., 4.],
            [4., 8.],
            [0., 8.],
        ],
        0.,
        6.,
    )
    .unwrap();
    // The 2 mm notch disappears under a 1.25 mm extension on each side.
    shell(&slotted, &[], 1.25, 12.5 * 10.5 * 8.5 - 72. * 6.);
}

#[test]
fn planar_holes_are_retained_and_constrictions_split_the_cavity() {
    let m = extrude_polygon_with_holes(
        &[[0., 0.], [14., 0.], [14., 14.], [0., 14.]],
        &[vec![[5., 5.], [5., 9.], [9., 9.], [9., 5.]]],
        0.,
        8.,
    )
    .unwrap();
    let open = [at(&m, 2, 8.)];
    shell(&m, &open, -1., 180. * 8. - 108. * 7.);
    shell(&m, &open, 1., 252. * 9. - 180. * 8.);
    let narrow = extrude_polygon(
        &[
            [0., 0.],
            [6., 0.],
            [6., 2.],
            [10., 2.],
            [10., 0.],
            [16., 0.],
            [16., 6.],
            [10., 6.],
            [10., 4.],
            [6., 4.],
            [6., 6.],
            [0., 6.],
        ],
        0.,
        6.,
    )
    .unwrap();
    let r = shell(&narrow, &[], -1.25, 80. * 6. - 2. * 3.5_f64.powi(3));
    assert_eq!(r.bodies[0].inner_shells.len(), 2);
}

#[test]
fn blind_pockets_on_either_cylinder_cap_are_rigid_motion_invariant() {
    let cylinder = analytic::cylinder(5., 12.).unwrap();
    for m in [&cylinder, &tilted(&cylinder)] {
        let caps = brep_core::intersections::recognize_cylinder(m)
            .unwrap()
            .unwrap()
            .caps;
        for id in caps {
            let r = shell(m, &[id], -1., PI * (25. * 12. - 16. * 11.));
            assert_eq!(r.faces.len(), 11);
            assert_eq!(r.faces.iter().filter(|f| !f.holes.is_empty()).count(), 1);
            shell(m, &[id], 1., PI * (36. * 13. - 25. * 12.));
        }
        shell(m, &caps, -1., PI * 9. * 12.);
    }
}

fn frustum(a: f64, b: f64, h: f64) -> f64 {
    PI * h * (a * a + a * b + b * b) / 3.
}

#[test]
fn conical_displacement_is_normal_to_the_generator_and_preserves_true_apices() {
    let m = analytic::frustum(6., 3., 8.).unwrap();
    let open = [at(&m, 2, 8.)];
    let d = 1.0_f64.hypot(3. / 8.);
    shell(
        &m,
        &open,
        -1.,
        frustum(6., 3., 8.) - frustum(6. - 3. / 8. - d, 3. - d, 7.),
    );
    shell(
        &m,
        &open,
        1.,
        frustum(6. + 3. / 8. + d, 3. + d, 9.) - frustum(6., 3., 8.),
    );
    let cone = analytic::frustum(0., 6., 8.).unwrap();
    let id = at(&cone, 2, 8.);
    let r = shell(
        &cone,
        &[id],
        -1.,
        frustum(0., 6., 8.) - frustum(0., 4.75, 8. - 5. / 3.),
    );
    assert!(r.edges.iter().any(|e| e.vertices[0] == e.vertices[1]));
    shell(
        &tilted(&cone),
        &[id],
        1.,
        frustum(0., 7.25, 8. + 5. / 3.) - frustum(0., 6., 8.),
    );
}
#[test]
fn hollow_tube_has_two_radial_walls_and_two_distinct_rims_per_opening() {
    let m = analytic::tube(7., 2., 10.).unwrap();
    let ids = [at(&m, 2, 0.), at(&m, 2, 10.)];
    for (open, h) in [(&[][..], 8.), (&ids[..1], 9.), (&ids[..], 10.)] {
        let r = shell(&m, open, -1., PI * (450. - 27. * h));
        assert_eq!(r.bodies.len(), if open.len() == 2 { 2 } else { 1 });
        shell(&m, open, 1., PI * (63. * (20. - h) - 450.));
    }
}
#[test]
fn concentric_closed_supports_have_positive_oriented_material() {
    for d in [-0.5, 0.5] {
        let r = shell(
            &tilted(&analytic::sphere(4.).unwrap()),
            &[],
            d,
            (4. / 3. * PI * ((4. + d).powi(3) - 64.)).abs(),
        );
        assert_eq!(r.bodies[0].inner_shells.len(), 1);
        shell(
            &tilted(&analytic::torus(5., 1.5).unwrap()),
            &[],
            d,
            10. * PI * PI * ((1.5 + d).powi(2) - 2.25).abs(),
        );
    }
}
#[test]
fn collapse_duplicates_noncap_and_budget_cannot_publish_partial_topology() {
    let m = cuboid([0.; 3], [10., 8., 6.]).unwrap();
    let keep = m.clone();
    for (ids, t, b) in [
        (&[][..], 3., 100000),
        (&[0, 0], 1., 100000),
        (&[9], 1., 100000),
        (&[], 1., 1),
        (&[], 0., 100000),
    ] {
        assert!(miter_shell(&m, ids, t, "inward", b).is_err());
    }
    assert_eq!(m, keep);
    for (m, d, sign) in [
        (analytic::cylinder(2., 10.).unwrap(), 2., "inward"),
        (analytic::torus(5., 2.).unwrap(), 3., "outward"),
        (analytic::tube(5., 1., 7.).unwrap(), 1., "outward"),
    ] {
        assert!(miter_shell(&m, &[], d, sign, 100000).is_err());
    }
    let cylinder = analytic::cylinder(5., 10.).unwrap();
    let side = brep_core::intersections::recognize_cylinder(&cylinder)
        .unwrap()
        .unwrap()
        .sides[0];
    assert!(miter_shell(&cylinder, &[side], 1., "outward", 100000).is_err());
}

#[test]
fn closed_cone_and_frustum_use_the_normal_offset_at_both_planes() {
    for d in [-0.5_f64, 0.5] {
        let r = 1.25 * d;
        let f = tilted(&analytic::frustum(8., 2., 8.).unwrap());
        shell(
            &f,
            &[],
            d,
            (frustum(8. + r + 0.75 * d, 2. + r - 0.75 * d, 8. + 2. * d) - frustum(8., 2., 8.))
                .abs(),
        );
        let c = tilted(&analytic::frustum(6., 0., 8.).unwrap());
        shell(
            &c,
            &[],
            d,
            (frustum(6. + r + 0.75 * d, 0., 8. + d + r / 0.75) - frustum(6., 0., 8.)).abs(),
        );
    }
}

#[test]
fn supporting_circles_and_caps_require_strict_clearance() {
    use brep_core::{imprint_pipeline::cavity, solid_audit::audit_solid};
    let shifted = |x: f64, z: f64, m: Model| {
        transform::affine(
            &m,
            [
                [1., 0., 0., x],
                [0., 1., 0., 0.],
                [0., 0., 1., z],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    let accepts = |a: &Model, b: Model| audit_solid(&cavity(a, &b, 1e-6).unwrap()).is_ok();
    let torus = analytic::torus(8., 2.).unwrap();
    for (d, t) in [(0.5, true), (1., false), (1.1, false)] {
        assert_eq!(
            accepts(&torus, shifted(d, 0., analytic::torus(8., 1.).unwrap())),
            t
        );
        assert_eq!(accepts(&torus, analytic::torus(8. + d, 1.).unwrap()), t);
        assert_eq!(
            accepts(
                &analytic::sphere(2.).unwrap(),
                shifted(d, 0., analytic::sphere(1.).unwrap())
            ),
            t
        );
    }
    let drum = analytic::cylinder(5., 8.).unwrap();
    for (z, t) in [(-0.1, false), (0., false), (1., true), (2., false)] {
        assert_eq!(
            accepts(&drum, shifted(0., z, analytic::cylinder(3., 6.).unwrap())),
            t
        );
        assert_eq!(
            accepts(
                &drum,
                shifted(0., z, analytic::frustum(3., 0., 6.).unwrap())
            ),
            t
        );
    }
}

/// The least wall of an inward shell: proven distance from the faces of the
/// source, without the open ones, to the faces that are new.
fn thinnest(source: &Model, open: &[usize], hollow: &Model) -> [f64; 2] {
    let same = |face: usize, own: usize| {
        let (a, b) = (&hollow.faces[face].surface, &source.faces[own].surface);
        a.control_points == b.control_points
    };
    let all = 0..hollow.faces.len();
    let old = |f: &usize| (0..source.faces.len()).any(|own| same(*f, own));
    let rim = |f: &usize| open.iter().any(|own| same(*f, *own));
    let outer: Vec<_> = all.clone().filter(|f| old(f) && !rim(f)).collect();
    let inner: Vec<_> = all.filter(|f| !old(f) && !rim(f)).collect();
    assert!(!outer.is_empty() && !inner.is_empty());
    let limits = brep_core::shell_distance::DistanceLimits {
        tolerance_mm: 0.2,
        tolerance_uv: 1e-9,
        max_cells: 200_000,
        max_domain_cells: 8_000_000,
    };
    let found = brep_core::shell_distance::distance_between_face_sets(
        hollow, &outer, hollow, &inner, limits,
    )
    .unwrap();
    [found.lower_bound_mm, found.upper_bound_mm.unwrap()]
}

/// Bodies of planes and round faces: every wall moves along its normals.
#[test]
fn a_plate_with_a_bore_and_a_rounded_block_become_hollow() {
    let place = |m: &Model, x: f64, y: f64, z: f64| {
        let rows = [
            [1., 0., 0., x],
            [0., 1., 0., y],
            [0., 0., 1., z],
            [0., 0., 0., 1.],
        ];
        transform::affine(m, rows).unwrap()
    };
    let bore = place(&analytic::cylinder(5., 32.).unwrap(), 20., 25., -10.);
    let block = cuboid([0.; 3], [80., 50., 12.]).unwrap();
    let plate = brep_core::boolean(&block, &bore, "difference").unwrap();
    let part = |grow: f64, height: f64| {
        ((80. + 2. * grow) * (50. + 2. * grow) - PI * (5. - grow).powi(2)) * height
    };
    let whole = part(0., 12.);
    let (top, bottom, side) = (at(&plate, 2, 12.), at(&plate, 2, 0.), at(&plate, 0, 80.));
    let cup = shell(&plate, &[top], -1., whole - part(-1., 11.));
    assert_eq!((cup.bodies.len(), cup.shells.len()), (1, 1));
    shell(&plate, &[top, bottom], -1.5, whole - part(-1.5, 12.));
    shell(&plate, &[top], 1., part(1., 13.) - whole);
    let closed = shell(&plate, &[], -1., whole - part(-1., 10.));
    assert_eq!(closed.bodies[0].inner_shells.len(), 1);
    let hollow = mass_properties(&closed, 1e-7, 1_000_000).unwrap();
    assert!((whole - hollow.signed_volume_mm3 - part(-1., 10.)).abs() < 2e-6);
    for (model, open) in [(&cup, vec![top]), (&closed, vec![])] {
        let [low, high] = thinnest(&plate, &open, model);
        assert!(low > 0.8 && (high - 1.).abs() < 1e-6, "{low} {high}");
    }
    let inner = ((80. - 1.) * 48. - PI * 36.) * 10.;
    shell(&plate, &[side], -1., whole - inner);
    // Twice the wall is the whole height, and a bore that closes.
    assert!(miter_shell(&plate, &[], 6., "inward", 1_000_000).is_err());
    assert!(miter_shell(&plate, &[], 5., "outward", 1_000_000).is_err());

    let upright = (block.edges.iter())
        .position(|e| {
            e.vertices
                .iter()
                .all(|v| block.vertices[*v].point[..2] == [80., 50.])
        })
        .unwrap();
    let size = brep_core::analytic_features::EdgeFinish::Round { radius_mm: 6. };
    let round = brep_core::analytic_features::finish_edge(&block, upright, size)
        .unwrap()
        .0;
    let area = |grow: f64| {
        let r: f64 = 6. + grow;
        (80. + 2. * grow) * (50. + 2. * grow) - r * r * (1. - PI / 4.)
    };
    let top = at(&round, 2, 12.);
    shell(&round, &[top], -2., 12. * area(0.) - 10. * area(-2.));
    shell(&round, &[top], 2., 14. * area(2.) - 12. * area(0.));
    // A wall as thick as the radius leaves a sharp edge on its other side.
    for wall in [5.5, 6., 8.] {
        let r: f64 = (6f64 - wall).max(0.);
        let inside = (80. - 2. * wall) * (50. - 2. * wall) - r * r * (1. - PI / 4.);
        let cup = shell(
            &round,
            &[top],
            -wall,
            12. * area(0.) - (12. - wall) * inside,
        );
        let bottom = at(&round, 2, 0.);
        assert!(cup.bodies.len() == 1 && bottom != top);
        shell(&round, &[top, bottom], -wall, 12. * (area(0.) - inside));
    }
}

/// Every opening of a turned box, inward and outward: the rim keeps its plane.
#[test]
fn an_open_box_is_the_same_in_every_position() {
    let straight = cuboid([0.; 3], [10., 8., 6.]).unwrap();
    let (right, rear, top) = (
        at(&straight, 0, 10.),
        at(&straight, 1, 8.),
        at(&straight, 2, 6.),
    );
    for m in [straight.clone(), tilted(&straight)] {
        shell(&m, &[top], 1., 360.);
        shell(&m, &[top, right], 1., 290.);
        shell(&m, &[top, right, rear], 1., 213.);
        shell(&m, &[top], -1., 480. - 8. * 6. * 5.);
        assert_eq!(shell(&m, &[], 1., 480.).shells.len(), 2);
    }
    let hexagon: Vec<[f64; 2]> = (0..6)
        .map(|k| (f64::from(k) * PI / 3.).sin_cos())
        .map(|(y, x)| [10. * x, 10. * y])
        .collect();
    let bar = extrude_polygon(&hexagon, 0., 20.).unwrap();
    let area = |grow: f64| 6. * (10. * 0.75f64.sqrt() + grow).powi(2) / 3f64.sqrt();
    let top = at(&bar, 2, 20.);
    shell(&bar, &[top], 2., 22. * area(2.) - 20. * area(0.));
    shell(&bar, &[top], -2., 20. * area(0.) - 18. * area(-2.));
}

/// The material of a body with a cavity has a wall on each side of the cavity as well.
#[test]
fn a_hollow_body_gets_a_wall_along_its_cavity() {
    let ball = analytic::sphere(10.).unwrap();
    let hole = analytic::sphere(5.).unwrap();
    let hollow = brep_core::boolean(&ball, &hole, "difference").unwrap();
    let v = |r: f64| 4. / 3. * PI * r.powi(3);
    let walls = shell(&hollow, &[], -1., v(10.) - v(9.) + v(6.) - v(5.));
    assert_eq!((walls.bodies.len(), walls.shells.len()), (2, 4));
    shell(&hollow, &[], 1., v(11.) - v(10.) + v(5.) - v(4.));
    // The walls meet, and a cavity that would turn inside out.
    assert!(miter_shell(&hollow, &[], 3., "inward", 1_000_000).is_err());
    assert!(miter_shell(&hollow, &[], 6., "outward", 1_000_000).is_err());
}

/// A box rounded along all edges, with a wall from below its radius to beyond it.
#[test]
fn a_box_rounded_all_over_takes_a_wall_of_any_thickness() {
    use brep_core::edge_finish::{Finish, finish_edges};
    let block = cuboid([0.; 3], [40., 30., 20.]).unwrap();
    let round = |edges: &[usize]| {
        finish_edges(&block, edges, Finish::Round { radius_mm: 3. })
            .unwrap()
            .model
    };
    // Volume of a box with edges and corners of a radius.
    let volume = |[a, b, c]: [f64; 3], r: f64| {
        let [x, y, z] = [a, b, c].map(|s| s - 2. * r);
        x * y * z
            + 2. * r * (x * y + y * z + z * x)
            + PI * r * r * (x + y + z)
            + 4. / 3. * PI * r.powi(3)
    };
    let all: Vec<usize> = (0..block.edges.len()).collect();
    let ball = round(&all);
    let whole = volume([40., 30., 20.], 3.);
    for wall in [2.5, 3., 4.] {
        let r = (3f64 - wall).max(0.);
        let inside = [40., 30., 20.].map(|s: f64| s - 2. * wall);
        for m in [ball.clone(), tilted(&ball)] {
            let hollow = shell(&m, &[], -wall, whole - volume(inside, r));
            assert_eq!(hollow.shells.len(), 2);
        }
    }
    // Open on top: only the other edges are round.
    let low = |i: &usize| {
        let ends = block.edges[*i].vertices.map(|v| block.vertices[v].point[2]);
        ends != [20.; 2]
    };
    let bowl = round(&all.iter().copied().filter(low).collect::<Vec<_>>());
    let half = |s: [f64; 3], r: f64| volume([s[0], s[1], 2. * s[2]], r) / 2.;
    let whole = half([40., 30., 20.], 3.);
    for wall in [2.5, 3., 4.] {
        let r = (3f64 - wall).max(0.);
        let inside = [40. - 2. * wall, 30. - 2. * wall, 20. - wall];
        shell(&bowl, &[at(&bowl, 2, 20.)], -wall, whole - half(inside, r));
    }
}
