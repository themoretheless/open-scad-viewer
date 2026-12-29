//! Rounds whose radius changes along an arc, and the edges that go on smoothly from it.
use brep_core::analysis::mass_properties;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, boolean, cuboid, cylinder, transform::affine};
use std::f64::consts::{FRAC_PI_2, PI};

type Point = [f64; 3];

fn at(m: &Model, d: Point) -> Model {
    let row = |i: usize| std::array::from_fn(|k| if k == 3 { d[i] } else { f64::from(i == k) });
    affine(m, [row(0), row(1), row(2), [0., 0., 0., 1.]]).unwrap()
}

fn volume(m: &Model) -> f64 {
    let found = mass_properties(m, 1e-7, 20_000_000).unwrap();
    found.signed_volume_mm3
}

/// The edge between two points that passes through a third one, with the finish that has its
/// first radius at the first point.
fn edge(m: &Model, [a, by, b]: [Point; 3], [from_mm, to_mm]: [f64; 2]) -> (usize, Finish) {
    let near = |p: &[f64], q: Point| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-6);
    for (e, record) in m.edges.iter().enumerate() {
        let [low, high] = record.curve.domain();
        let passes = (0..=2000).any(|i| {
            let t = low + (high - low) * f64::from(i) / 2000.;
            let p = record.curve.evaluate(t).unwrap().point;
            (0..3).all(|k| (p[k] - by[k]).abs() < 2e-3 * (1. + by[0].abs()))
        });
        if !passes {
            continue;
        }
        let [v, w] = record.vertices.map(|v| m.vertices[v].point);
        if near(&v, a) && near(&w, b) {
            return (e, Finish::Taper { from_mm, to_mm });
        }
        if near(&v, b) && near(&w, a) {
            let (from_mm, to_mm) = (to_mm, from_mm);
            return (e, Finish::Taper { from_mm, to_mm });
        }
    }
    panic!("no edge through {by:?}")
}

fn on(radius: f64, angle: f64, z: f64) -> Point {
    [radius * angle.cos(), radius * angle.sin(), z]
}

/// The radius over an arc of a quarter at most: even in the tangent of the half angle.
fn law(angle: f64, extent: f64, [a, b]: [f64; 2]) -> f64 {
    let far = (0.5 * (angle - 0.5 * extent)).tan() / (0.25 * extent).tan();
    a + (b - a) * 0.5 * (far + 1.)
}

/// What a round takes from a square corner on an arc. `side` is minus one where the
/// material lies towards the axis and one where it lies away from it.
fn taken(radius: f64, extent: f64, radii: [f64; 2], side: f64) -> f64 {
    let n = 2000;
    let part = |i: i32| {
        let r = law(extent * f64::from(i) / f64::from(n), extent, radii);
        let area = 1. - 0.25 * PI;
        // The middle of that area is this far from the corner, times the radius.
        let far = (5. / 6. - 0.25 * PI) / area;
        area * r * r * (radius + side * far * r)
    };
    let sum: f64 = (1..n)
        .map(|i| if i % 2 == 1 { 4. } else { 2. } * part(i))
        .sum();
    (part(0) + sum + part(n)) * extent / f64::from(3 * n)
}

#[test]
fn one_quarter_of_a_half_disk() {
    let half = boolean(
        &cylinder(10., 6.).unwrap(),
        &cuboid([-20., 0., -1.], [20., 20., 8.]).unwrap(),
        "intersection",
    )
    .unwrap();
    for radii in [[1., 2.5], [2.5, 1.], [0.3, 3.]] {
        let points = [
            on(10., 0., 6.),
            on(10., 0.5 * FRAC_PI_2, 6.),
            on(10., FRAC_PI_2, 6.),
        ];
        let (e, finish) = edge(&half, points, radii);
        let done = finish_edges(&half, &[e], finish).unwrap();
        // The other quarter keeps the radius of the joint.
        assert_eq!(done.runs.len(), 2);
        let got = volume(&half) - volume(&done.model);
        let want = taken(10., FRAC_PI_2, radii, -1.) + taken(10., FRAC_PI_2, [radii[1]; 2], -1.);
        assert!((got - want).abs() < 1e-4, "{radii:?}: {got} {want}");
    }
}

#[test]
fn an_inner_arc_and_a_hole() {
    // A quarter of a boss stands in a corner of a tray, and a quarter of a bore opens there.
    let corner = cuboid([0.; 3], [30., 30., 4.]).unwrap();
    let quarter = |r: f64, low: f64, high: f64| {
        boolean(
            &at(&cylinder(r, high - low).unwrap(), [0., 0., low]),
            &cuboid([0., 0., -10.], [40., 40., 40.]).unwrap(),
            "intersection",
        )
        .unwrap()
    };
    let boss = boolean(&corner, &quarter(12., 2., 14.), "union").unwrap();
    let points = |r: f64, z: f64| [0., 0.5 * FRAC_PI_2, FRAC_PI_2].map(|a| on(r, a, z));
    let (e, finish) = edge(&boss, points(12., 4.), [1., 3.]);
    let done = finish_edges(&boss, &[e], finish).unwrap();
    let got = volume(&done.model) - volume(&boss);
    let want = taken(12., FRAC_PI_2, [1., 3.], 1.);
    assert!((got - want).abs() < 1e-4, "{got} {want}");
    let bore = boolean(&corner, &quarter(12., -2., 6.), "difference").unwrap();
    let (e, finish) = edge(&bore, points(12., 4.), [2., 0.5]);
    let done = finish_edges(&bore, &[e], finish).unwrap();
    let got = volume(&bore) - volume(&done.model);
    let want = taken(12., FRAC_PI_2, [2., 0.5], 1.);
    assert!((got - want).abs() < 1e-4, "{got} {want}");
}

#[test]
fn straight_edges_go_on_with_the_radius_of_the_joint() {
    let slot = boolean(
        &cuboid([-20., -8., 0.], [0., 8., 6.]).unwrap(),
        &cylinder(8., 6.).unwrap(),
        "union",
    )
    .unwrap();
    let area = 1. - 0.25 * PI;
    // The arc grows between two lines; the other arc keeps the larger radius.
    let points = [
        on(8., 0., 6.),
        on(8., 0.5 * FRAC_PI_2, 6.),
        on(8., FRAC_PI_2, 6.),
    ];
    let (e, finish) = edge(&slot, points, [2., 1.]);
    let done = finish_edges(&slot, &[e], finish).unwrap();
    let got = volume(&slot) - volume(&done.model);
    let want = taken(8., FRAC_PI_2, [2., 1.], -1.)
        + taken(8., FRAC_PI_2, [2.; 2], -1.)
        + 20. * area * (1. + 4.);
    assert!((got - want).abs() < 1e-4, "{got} {want}");
    // A line grows, both arcs and the line beyond them keep its radius at the joint.
    let points = [[0., 8., 6.], [-10., 8., 6.], [-20., 8., 6.]];
    let (e, finish) = edge(&slot, points, [1.5, 3.]);
    let done = finish_edges(&slot, &[e], finish).unwrap();
    let got = volume(&slot) - volume(&done.model);
    let want = taken(8., FRAC_PI_2, [1.5; 2], -1.) * 2.
        + 20. * area * 1.5 * 1.5
        + 20. * area * (1.5 * 1.5 + 1.5 * 3. + 3. * 3.) / 3.;
    assert!((got - want).abs() < 1e-4, "{got} {want}");
}

#[test]
fn a_slanted_end_and_a_bent_wall() {
    // The disk is cut beside its middle, so the arc meets the cut at an angle.
    let part = boolean(
        &cylinder(10., 6.).unwrap(),
        &cuboid([4., -20., -1.], [20., 20., 8.]).unwrap(),
        "intersection",
    )
    .unwrap();
    let end = (0.4f64).acos();
    let points = [on(10., 0., 6.), on(10., 0.5 * end, 6.), on(10., end, 6.)];
    let (e, finish) = edge(&part, points, [1., 2.]);
    let done = finish_edges(&part, &[e], finish).unwrap();
    done.model.validate().unwrap();
    let got = volume(&part) - volume(&done.model);
    // Thin rings of the section, each up to the plane that ends it.
    let (n, k) = (400, 400);
    let mut want = 0.;
    for i in 0..n {
        let deep = 2.2 * (f64::from(i) + 0.5) / f64::from(n);
        let rho = 10. - deep;
        let last = (4. / rho).acos();
        for j in 0..k {
            let angle = last * (f64::from(j) + 0.5) / f64::from(k);
            for (angle, radii) in [(angle, [1., 2.]), (angle, [1., 1.])] {
                let r = law(angle, end, radii);
                if deep < r {
                    let high = r - (r * r - (r - deep) * (r - deep)).sqrt();
                    want += high * rho * last / f64::from(k) * 2.2 / f64::from(n);
                }
            }
        }
    }
    assert!((got - want).abs() < 2e-3 * want, "{got} {want}");
}

#[test]
fn a_whole_circle_needs_one_radius() {
    let disk = cylinder(10., 6.).unwrap();
    let points = [
        on(10., 0., 6.),
        on(10., 0.5 * FRAC_PI_2, 6.),
        on(10., FRAC_PI_2, 6.),
    ];
    let (e, finish) = edge(&disk, points, [1., 2.]);
    let error = finish_edges(&disk, &[e], finish).unwrap_err();
    assert_eq!(error.code, "BREP_EDGE_FINISH_REFUSED");
    assert!(error.message.contains("one radius"), "{error:?}");
}

#[test]
fn large_arcs() {
    for radius in [200., 1000.] {
        let high = 0.8 * radius;
        let half = boolean(
            &cylinder(radius, high).unwrap(),
            &cuboid([-2. * radius, 0., -1.], [2. * radius, 2. * radius, radius]).unwrap(),
            "intersection",
        )
        .unwrap();
        let points = [0., 0.5 * FRAC_PI_2, FRAC_PI_2].map(|a| on(radius, a, high));
        let radii = [0.02 * radius, 0.1 * radius];
        for (radii, even) in [(radii, false), ([radii[1]; 2], true)] {
            let (e, mut finish) = edge(&half, points, radii);
            if even {
                finish = Finish::Round {
                    radius_mm: radii[1],
                };
            }
            let done = finish_edges(&half, &[e], finish).unwrap();
            let got = volume(&half) - volume(&done.model);
            let want =
                taken(radius, FRAC_PI_2, radii, -1.) + taken(radius, FRAC_PI_2, [radii[1]; 2], -1.);
            assert!(
                (got - want).abs() < 1e-5 * want,
                "{radius} {radii:?}: {got} {want}"
            );
        }
    }
}
