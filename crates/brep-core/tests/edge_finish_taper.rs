//! Rounds whose radius changes evenly along a straight edge. A section across the edge is
//! the corner less a circle, so the volume is its area for a radius of one times the
//! integral of the squared radius.
use brep_core::analysis::mass_properties;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, boolean, cuboid, cylinder, extrude_polygon, transform::affine};
use std::f64::consts::PI;

type Point = [f64; 3];

fn at(m: &Model, d: Point) -> Model {
    let place = [
        [1., 0., 0., d[0]],
        [0., 1., 0., d[1]],
        [0., 0., 1., d[2]],
        [0., 0., 0., 1.],
    ];
    affine(m, place).unwrap()
}

fn block(a: Point, b: Point) -> Model {
    cuboid(a, b).unwrap()
}

fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-7, 20_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The edge between two points and the finish that starts at the first of them.
fn edge(m: &Model, a: Point, b: Point, [from, to]: [f64; 2]) -> (usize, Finish) {
    let is = |v: usize, p: Point| (0..3).all(|k| near(m.vertices[v].point[k], p[k]));
    for (e, record) in m.edges.iter().enumerate() {
        let [v, w] = record.vertices;
        if is(v, a) && is(w, b) {
            return (
                e,
                Finish::Taper {
                    from_mm: from,
                    to_mm: to,
                },
            );
        }
        if is(v, b) && is(w, a) {
            return (
                e,
                Finish::Taper {
                    from_mm: to,
                    to_mm: from,
                },
            );
        }
    }
    panic!("no edge from {a:?} to {b:?}")
}

/// Area of a corner of an angle outside of a circle of radius one.
fn area(angle: f64) -> f64 {
    1. / (0.5 * angle).tan() - 0.5 * (PI - angle)
}

fn squares(length: f64, [a, b]: [f64; 2]) -> f64 {
    length * (a * a + a * b + b * b) / 3.
}

fn change(m: &Model, a: Point, b: Point, radii: [f64; 2]) -> f64 {
    let (e, finish) = edge(m, a, b, radii);
    let done = finish_edges(m, &[e], finish).unwrap();
    done.model.validate().unwrap();
    assert_eq!(done.runs.len(), 1);
    volume(&done.model) - volume(m)
}

#[test]
fn an_edge_of_a_block() {
    let m = block([0.; 3], [20., 10., 8.]);
    for radii in [[1., 3.], [3., 1.], [0.2, 4.], [2., 2.]] {
        let got = change(&m, [0., 0., 8.], [20., 0., 8.], radii);
        let want = -area(0.5 * PI) * squares(20., radii);
        assert!((got - want).abs() < 1e-5, "{radii:?}: {got} {want}");
    }
    let (e, _) = edge(&m, [0., 0., 8.], [20., 0., 8.], [1.; 2]);
    let zero = finish_edges(
        &m,
        &[e],
        Finish::Taper {
            from_mm: 0.,
            to_mm: 2.,
        },
    );
    assert_eq!(zero.unwrap_err().code, "BREP_EDGE_FINISH_REFUSED");
}

#[test]
fn sharp_blunt_and_inner_corners() {
    let wedge = extrude_polygon(&[[0., 0.], [20., 0.], [20., 20.]], 0., 12.).unwrap();
    let got = change(&wedge, [0., 0., 0.], [0., 0., 12.], [1., 2.]);
    let want = -area(0.25 * PI) * squares(12., [1., 2.]);
    assert!((got - want).abs() < 1e-5, "{got} {want}");
    let ell = [
        [0., 0.],
        [20., 0.],
        [20., 8.],
        [8., 8.],
        [8., 20.],
        [0., 20.],
    ];
    let ell = extrude_polygon(&ell, 0., 12.).unwrap();
    let got = change(&ell, [8., 8., 0.], [8., 8., 12.], [3., 1.]);
    let want = area(0.5 * PI) * squares(12., [3., 1.]);
    assert!((got - want).abs() < 1e-5, "{got} {want}");
}

#[test]
fn a_body_of_another_shape_keeps_the_rest() {
    let m = boolean(
        &block([0.; 3], [30., 20., 10.]),
        &at(&cylinder(4., 12.).unwrap(), [15., 12., -1.]),
        "difference",
    )
    .unwrap();
    let got = change(&m, [0., 0., 10.], [30., 0., 10.], [2., 5.]);
    let want = -area(0.5 * PI) * squares(30., [2., 5.]);
    assert!((got - want).abs() < 1e-5, "{got} {want}");
}

#[test]
fn a_slanted_end_takes_the_radius_on() {
    // The end wall leans by one in two, so a point of a section reaches it later the
    // further it is from the edge.
    let m = extrude_polygon(&[[0., 0.], [20., 0.], [15., 10.], [0., 10.]], 0., 8.).unwrap();
    let got = change(&m, [0., 0., 8.], [20., 0., 8.], [1., 3.]);
    // The section at a height above the edge line, summed over thin slices along it.
    let mut want = 0.;
    let n = 4000;
    for i in 0..n {
        let y = 10. * (f64::from(i) + 0.5) / f64::from(n);
        let end = 20. - 0.5 * y;
        let k = 400;
        for j in 0..k {
            let r = |x: f64| 1. + 0.1 * x;
            let x = end * (f64::from(j) + 0.5) / f64::from(k);
            let r = r(x);
            if y < r {
                let deep = r - (r * r - (r - y) * (r - y)).sqrt();
                want -= deep * end / f64::from(k) * 10. / f64::from(n);
            }
        }
    }
    assert!((got - want).abs() < 2e-3, "{got} {want}");
}

#[test]
fn round_ends_and_tangent_neighbours() {
    // The far end is a round wall around z, the near one a flat face.
    let disc = at(&cylinder(10., 30.).unwrap(), [30., 0., -5.]);
    let m = boolean(&block([0., -5., 0.], [30., 5., 10.]), &disc, "difference").unwrap();
    let far = 30. - (100f64 - 25.).sqrt();
    let got = change(&m, [0., -5., 10.], [far, -5., 10.], [1., 3.]);
    // A boss that stands there ends the run at the same wall.
    let boss = boolean(&block([0., -5., 0.], [30., 5., 10.]), &disc, "union").unwrap();
    let beside = change(&boss, [0., -5., 10.], [far, -5., 10.], [1., 3.]);
    assert!((got - beside).abs() < 1e-5, "{got} {beside}");
    // The run goes on to the wall behind the end of the edge.
    let grow = 2. / far;
    let (n, k) = (2000, 2000);
    let mut want = 0.;
    for i in 0..n {
        let y = 4. * (f64::from(i) + 0.5) / f64::from(n);
        let end = 30. - (100. - (5. - y) * (5. - y)).sqrt();
        for j in 0..k {
            let r = 1. + grow * end * (f64::from(j) + 0.5) / f64::from(k);
            if y < r {
                want -= (r - (y * (2. * r - y)).sqrt()) * end / f64::from(k) * 4. / f64::from(n);
            }
        }
    }
    assert!((got - want).abs() < 2e-3, "{got} {want}");
}

#[test]
fn a_wall_that_bends_across_the_edge_is_followed() {
    let taper = Finish::Taper {
        from_mm: 1.,
        to_mm: 2.,
    };
    // A straight edge between a flat face and a cylinder that runs along it.
    let rod = boolean(
        &cylinder(10., 20.).unwrap(),
        &block([-20., -20., -1.], [4., 20., 21.]),
        "intersection",
    )
    .unwrap();
    let side = (100f64 - 16.).sqrt();
    let (e, _) = edge(&rod, [4., side, 0.], [4., side, 20.], [1.; 2]);
    let out = finish_edges(&rod, &[e], taper).unwrap().model;
    out.validate().unwrap();
    // The space between the ball and the corner, one section after another.
    let gone = |r: f64| {
        let (x, n) = (4. - r, 400);
        let y = ((10. - r) * (10. - r) - x * x).sqrt();
        let from = x * 10. / (10. - r);
        let step = (4. - from) / f64::from(n);
        (0..n)
            .map(|i| {
                let u = from + step * (f64::from(i) + 0.5);
                let ball = y + (r * r - (u - x) * (u - x)).max(0.).sqrt();
                ((100. - u * u).sqrt() - ball) * step
            })
            .sum::<f64>()
    };
    let want: f64 = (0..400)
        .map(|i| 20. / 400. * gone(1. + (f64::from(i) + 0.5) / 400.))
        .sum();
    let got = volume(&rod) - volume(&out);
    assert!((got - want).abs() < 5e-3 * want, "{got} {want}");
    let m = block([0.; 3], [20., 10., 8.]);
    let (e, _) = edge(&m, [0., 0., 8.], [20., 0., 8.], [1.; 2]);
    let wide = Finish::Taper {
        from_mm: 1.,
        to_mm: 9.,
    };
    // Past the lower face at the wide end, and past both faces.
    let wider = Finish::Taper {
        from_mm: 1.,
        to_mm: 40.,
    };
    for (finish, gone) in [(wide, 130.1795), (wider, 1041.1191)] {
        let out = finish_edges(&m, &[e], finish).unwrap().model;
        out.validate().unwrap();
        assert!((volume(&m) - volume(&out) - gone).abs() < 2e-3);
    }
}

#[test]
fn long_edges_and_large_radii() {
    for (size, radii) in [
        ([150., 60., 60.], [10., 20.]),
        ([200., 60., 60.], [20., 40.]),
        ([1000., 30., 30.], [1., 3.]),
        ([2000., 1000., 800.], [100., 300.]),
    ] {
        let m = block([0.; 3], size);
        let [x, _, z] = size;
        let got = change(&m, [0., 0., z], [x, 0., z], radii);
        let want = -area(0.5 * PI) * squares(x, radii);
        assert!(
            (got - want).abs() < 1e-6 * want.abs(),
            "{size:?}: {got} {want}"
        );
    }
}

#[test]
fn a_line_of_two_edges_takes_the_radii_at_the_chosen_one() {
    let whole = block([0.; 3], [30., 20., 10.]);
    let (e, _) = edge(&whole, [0., 0., 10.], [30., 0., 10.], [1.; 2]);
    let [a, b] = whole.edges[e].curve.domain();
    let (m, _) = brep_core::healing::split_edge(&whole, e, a.midpoint(b)).unwrap();
    let (e, finish) = edge(&m, [15., 0., 10.], [30., 0., 10.], [1., 3.]);
    let done = finish_edges(&m, &[e], finish).unwrap();
    let got = volume(&done.model) - volume(&m);
    let want = -area(0.5 * PI) * (squares(15., [1., 3.]) + 15.);
    assert!((got - want).abs() < 1e-5, "{got} {want}");
}
