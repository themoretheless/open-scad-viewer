//! Faces that replace an edge and take over the curvature of both neighbours.
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, analysis, boolean, cuboid, cylinder, prism, sphere, transform};
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn unit(a: V3) -> V3 {
    let size = dot(a, a).sqrt();
    a.map(|x| x / size)
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn volume(m: &Model) -> f64 {
    let found = analysis::mass_properties(m, 1e-6, 5_000_000);
    found.unwrap().signed_volume_mm3
}

fn smooth(size: f64) -> Finish {
    Finish::Smooth {
        from_mm: size,
        to_mm: size,
    }
}

/// Edges with three inner points that a test takes.
fn edges(m: &Model, take: impl Fn(V3) -> bool) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, edge) in m.edges.iter().enumerate() {
        let [a, b] = edge.curve.domain();
        let on = |s: f64| {
            let p = edge.curve.evaluate(a + (b - a) * s).unwrap().point;
            take([p[0], p[1], p[2]])
        };
        if !edge.degenerate && [0.2, 0.5, 0.7].into_iter().all(on) {
            out.push(i);
        }
    }
    out
}

fn jet(s: &Surface, uv: [f64; 2]) -> [V3; 3] {
    let e = s.evaluate(uv[0], uv[1]).unwrap();
    let (u, v) = e.first_derivatives().unwrap();
    [e.point, u, v]
}

/// The step in the parameters for a step along the surface.
fn step([_, a, b]: &[V3; 3], along: V3) -> [f64; 2] {
    let (e, f, g) = (dot(*a, *a), dot(*a, *b), dot(*b, *b));
    let (p, q) = (dot(along, *a), dot(along, *b));
    let det = e * g - f * f;
    [(p * g - q * f) / det, (q * e - p * f) / det]
}

/// The unit normal and the curvature in a direction, from differences of normals.
fn bend(s: &Surface, uv: [f64; 2], along: V3) -> (V3, f64) {
    let normal = |uv: [f64; 2]| {
        let [_, a, b] = jet(s, uv);
        unit(cross(a, b))
    };
    let speed = step(&jet(s, uv), along);
    let ends = [&s.knots_u, &s.knots_v].map(|k| [k[0], k[k.len() - 1]]);
    let at = |h: f64| [0, 1].map(|k| uv[k] + h * speed[k]);
    let inside = |h: f64| (0..2).all(|k| (ends[k][0]..=ends[k][1]).contains(&at(h)[k]));
    let small = 1e-4 / speed[0].hypot(speed[1]);
    let h = if inside(2. * small) { small } else { -small };
    let (n, one, two) = (normal(uv), normal(at(h)), normal(at(2. * h)));
    let turn: V3 = std::array::from_fn(|k| (4. * one[k] - 3. * n[k] - two[k]) / (2. * h));
    (n, -dot(turn, along))
}

/// The largest angle and difference of curvatures across the long sides of all blends, and
/// the tightest radius in the middle of one.
fn measured(m: &Model) -> (f64, f64, usize) {
    let (mut angle, mut curvature, mut count) = (0_f64, 0_f64, 0);
    for (i, face) in m.faces.iter().enumerate() {
        if face.surface.degree_v != 5 {
            continue;
        }
        count += 1;
        for own in &m.loops[face.outer].coedges {
            let [a, b] = own.pcurve.domain();
            let on = |t: f64| {
                let p = own.pcurve.evaluate(a + (b - a) * t).unwrap().point;
                [p[0], p[1]]
            };
            let side = on(0.5)[1];
            if (on(0.2)[1] - side).abs() > 1e-9 || (1e-9..=1. - 1e-9).contains(&side) {
                continue;
            }
            for (j, other) in m.faces.iter().enumerate().filter(|x| x.0 != i) {
                let loops = other.holes.iter().chain([&other.outer]);
                let mut uses = loops.flat_map(|l| &m.loops[*l].coedges);
                let Some(there) = uses.find(|c| c.edge == own.edge) else {
                    continue;
                };
                for t in [0.2, 0.5, 0.7] {
                    let uv = on(t);
                    let [p, _, across] = jet(&face.surface, uv);
                    let along = unit(across);
                    let [x, y] = there.pcurve.domain();
                    let s = if own.reversed == there.reversed {
                        t
                    } else {
                        1. - t
                    };
                    let start = there.pcurve.evaluate(x + (y - x) * s).unwrap().point;
                    let mut foot = [start[0], start[1]];
                    let knots = [&other.surface.knots_u, &other.surface.knots_v];
                    for _ in 0..20 {
                        let here = jet(&other.surface, foot);
                        let by = step(&here, sub(p, here[0]));
                        for k in 0..2 {
                            let ends = (knots[k][0], knots[k][knots[k].len() - 1]);
                            foot[k] = (foot[k] + by[k]).clamp(ends.0, ends.1);
                        }
                    }
                    let gap = sub(p, jet(&other.surface, foot)[0]);
                    assert!(dot(gap, gap).sqrt() < 1e-6, "face {j}: {gap:?}");
                    let (n, k) = bend(&face.surface, uv, along);
                    let (m, l) = bend(&other.surface, foot, along);
                    let turn = cross(n, m);
                    angle = angle.max(dot(turn, turn).sqrt());
                    curvature = curvature.max((k - dot(n, m).signum() * l).abs());
                }
            }
        }
    }
    (angle, curvature, count)
}

/// The body with finished edges after all checks, and the change of its volume.
fn finished(m: &Model, chosen: &[usize], finish: Finish, blends: usize) -> (Model, f64) {
    let out = finish_edges(m, chosen, finish).unwrap().model;
    out.validate().unwrap();
    let (angle, curvature, count) = measured(&out);
    assert_eq!(count, blends);
    assert!(angle < 1e-6 && curvature < 2e-6, "{angle:e} {curvature:e}");
    let change = volume(&out) - volume(m);
    (out, change)
}

fn moved(m: &Model, by: V3) -> Model {
    let [x, y, z] = by;
    let to = [
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.],
    ];
    transform::affine(m, to).unwrap()
}

fn plate() -> Model {
    cuboid([0., 0., 0.], [10., 20., 5.]).unwrap()
}

/// Area between a square corner and the section with its controls at 0.3 and 0.65.
const AREA: f64 = 0.160_912_698_412_698_4;

#[test]
fn a_straight_edge_loses_the_area_of_the_section() {
    let m = plate();
    let edge = edges(&m, |p| p[2] > 4.99 && p[0] > 9.99);
    let (_, change) = finished(&m, &edge, smooth(1.), 1);
    assert!((change + 20. * AREA).abs() < 1e-6, "{change}");
    // The section grows with the square of the size, which is even along the edge.
    let law = |from_mm, to_mm| Finish::Smooth { from_mm, to_mm };
    for finish in [law(1., 1.5), law(1.5, 1.)] {
        let (_, change) = finished(&m, &edge, finish, 1);
        let mean = (1. + 1.5 + 2.25) / 3.;
        assert!((change + 20. * AREA * mean).abs() < 1e-6, "{change}");
    }
}

#[test]
fn curved_neighbours_hand_over_their_curvature() {
    let hole = moved(&cylinder(2., 20.).unwrap(), [5., 8., -5.]);
    let near = |p: V3| (p[0] - 5.).hypot(p[1] - 8.) < 2.1 && (p[2] - 5.).abs() < 1e-6;
    let drilled = boolean(&plate(), &hole, "difference").unwrap();
    let rim = edges(&drilled, near);
    let (_, cut) = finished(&drilled, &rim, smooth(0.7), rim.len());
    let boss = boolean(&plate(), &hole, "union").unwrap();
    let foot = edges(&boss, near);
    let (_, fill) = finished(&boss, &foot, smooth(0.7), foot.len());
    // The foot of the boss is filled by what the rim of the hole loses.
    assert!((cut + fill).abs() < 1e-5, "{cut} {fill}");

    let slab = cuboid([-20., -20., -3.], [20., 20., 4.]).unwrap();
    let ball = boolean(&sphere(10.).unwrap(), &slab, "intersection").unwrap();
    let rim = edges(&ball, |p| (p[2] - 4.).abs() < 1e-6);
    finished(&ball, &rim, smooth(1.), rim.len());
}

#[test]
fn a_spline_wall_and_the_joint_of_two_pipes_are_finished() {
    let line = |a: [f64; 2], b: [f64; 2]| Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    };
    let points = [
        [10., 0.],
        [10., 3.],
        [13., 6.],
        [8., 10.],
        [10., 14.],
        [10., 20.],
    ];
    let side = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 2., 3., 3., 3., 3.],
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; 6],
        periodic: false,
    };
    let outline = vec![
        line([0., 0.], [10., 0.]),
        side,
        line([10., 20.], [0., 20.]),
        line([0., 20.], [0., 0.]),
    ];
    let wavy = prism::extrude(&[outline], 0., 5.).unwrap();
    let top = edges(&wavy, |p| {
        p[2] > 4.99 && p[0] > 7. && p[1] > 0.01 && p[1] < 19.99
    });
    finished(&wavy, &top, smooth(1.), top.len());

    let post = moved(&cylinder(3., 20.).unwrap(), [0., 0., -10.]);
    let turned = [
        [0., 0., 1., 0.],
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 0., 1.],
    ];
    let branch = transform::affine(&cylinder(2., 10.).unwrap(), turned).unwrap();
    let tee = boolean(&post, &branch, "union").unwrap();
    let joint = edges(&tee, |p| {
        p[0] > 1. && (p[1].hypot(p[2]) - 2.).abs() < 1e-3 && (p[0].hypot(p[1]) - 3.).abs() < 1e-3
    });
    let (_, fill) = finished(&tee, &joint, smooth(0.5), joint.len());
    assert!(fill > 0.2 && fill < 0.3, "{fill}");
}

#[test]
fn a_larger_face_across_a_corner_leads_the_others() {
    let m = plate();
    let top = edges(&m, |p| p[2] > 4.99);
    let refused = finish_edges(&m, &top, smooth(1.)).unwrap_err();
    assert!(refused.message.contains("finish the edge across it first"));

    let upright = edges(&m, |p| p[2] > 0.5 && p[2] < 4.5);
    let (first, _) = finished(&m, &upright, smooth(1.5), 4);
    let ring = edges(&first, |p| p[2] > 4.99);
    assert_eq!(ring.len(), 8);
    let (whole, change) = finished(&first, &ring[..1], smooth(1.), 12);
    let longest = 60. * AREA;
    assert!(change < -0.9 * longest && change > -longest, "{change}");
    // The new body takes part in later cuts.
    let half = cuboid([-1., -1., -1.], [5., 9., 9.]).unwrap();
    let parts =
        ["difference", "intersection"].map(|op| volume(&boolean(&whole, &half, op).unwrap()));
    assert!(
        (parts[0] + parts[1] - volume(&whole)).abs() < 1e-3,
        "{parts:?}"
    );
}

#[test]
fn what_cannot_be_smooth_is_refused() {
    let m = plate();
    let top = edges(&m, |p| p[2] > 4.99);
    let law = Finish::Smooth {
        from_mm: 1.,
        to_mm: 2.,
    };
    assert!(finish_edges(&m, &top, law).is_err());
    let one = edges(&m, |p| p[2] > 4.99 && p[0] > 9.99);
    for size in [6., f64::NAN, 0.] {
        assert!(finish_edges(&m, &one, smooth(size)).is_err());
    }
}

/// How far the points of the smooth faces of a body lie outside of a region.
fn outside(m: &Model, height: impl Fn(V3) -> f64) -> f64 {
    let mut most = f64::NEG_INFINITY;
    for s in m.faces.iter().map(|f| &f.surface) {
        if s.degree_v != 5 {
            continue;
        }
        let [a, b] = [s.knots_u[0], s.knots_u[s.knots_u.len() - 1]];
        for i in 0..=20 {
            for j in 0..=40 {
                let u = a + (b - a) * f64::from(i) / 20.;
                let p = s.evaluate(u, f64::from(j) / 40.).unwrap().point;
                most = most.max(height([p[0], p[1], p[2]]));
            }
        }
    }
    most
}

#[test]
fn a_large_size_beside_a_bent_wall_stays_inside() {
    let ball = sphere(10.).unwrap();
    let above = cuboid([-20., -20., 1.], [20., 20., 20.]).unwrap();
    let dome = boolean(&ball, &above, "intersection").unwrap();
    let rim = edges(&dome, |p| (p[2] - 1.).abs() < 1e-6);
    let rod = cylinder(5., 12.).unwrap();
    let left = cuboid([-9., -9., -1.], [0., 9., 20.]).unwrap();
    let half = boolean(&rod, &left, "intersection").unwrap();
    let long = edges(&half, |p| p[0].abs() < 1e-6 && p[1].abs() > 4.999);
    let mut taken = 0.;
    for size in [1., 3., 4., 4.4] {
        let out = finish_edges(&dome, &rim, smooth(size)).unwrap().model;
        out.validate().unwrap();
        let far = outside(&out, |p| (dot(p, p).sqrt() - 10.).max(1. - p[2]));
        assert!(far < 1e-6, "{size}: {far}");
        let now = volume(&dome) - volume(&out);
        assert!(now > 1.5 * taken, "{size}: {now} after {taken}");
        taken = now;
    }
    for size in [1., 2., 2.2] {
        let out = finish_edges(&half, &long, smooth(size)).unwrap().model;
        out.validate().unwrap();
        let far = outside(&out, |p| (p[0].hypot(p[1]) - 5.).max(p[0]));
        assert!(far < 1e-6, "{size}: {far}");
        assert!(volume(&out) < volume(&half) - 1.);
    }
}

#[test]
fn a_tiny_bend_in_an_edge_is_no_corner() {
    for bend in [1e-8, 1e-6, 5e-5] {
        let points = [
            [0., 0.],
            [10., 0.],
            [10., 10.],
            [10.0f64.mul_add(-bend, 10.), 20.],
            [0., 20.],
        ];
        let line = |i: usize| Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![points[i].to_vec(), points[(i + 1) % 5].to_vec()],
            weights: vec![1.; 2],
            periodic: false,
        };
        let m = prism::extrude(&[(0..5).map(line).collect()], 0., 8.).unwrap();
        let side = edges(&m, |p| p[2] > 7.999 && p[0] > 9.9);
        assert_eq!(side.len(), 2);
        let bevel = Finish::Bevel { distance_mm: 3. };
        for (finish, area) in [(smooth(3.), 9. * AREA), (bevel, 4.5)] {
            let out = finish_edges(&m, &side[..1], finish).unwrap();
            out.model.validate().unwrap();
            assert_eq!(out.runs[0].edges.len(), 2);
            let taken = volume(&m) - volume(&out.model);
            assert!((taken - 20. * area).abs() < 1e-5, "{bend} {taken}");
        }
    }
}

#[test]
fn both_sizes_have_to_be_numbers() {
    let m = cuboid([0.; 3], [10.; 3]).unwrap();
    for (from_mm, to_mm) in [(1., f64::NAN), (f64::NAN, 1.), (1., f64::INFINITY)] {
        for finish in [
            Finish::Smooth { from_mm, to_mm },
            Finish::Taper { from_mm, to_mm },
        ] {
            let error = finish_edges(&m, &[0], finish).unwrap_err();
            assert_eq!(error.code, "BREP_EDGE_FINISH_REFUSED");
        }
    }
}
