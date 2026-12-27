use super::*;
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

/// Ten pixels to a millimetre, seen from above.
const TOP: View = View([[10., 0., 0., 0.], [0., -10., 0., 0.], [0., 0., 0., 1.]]);
/// Seen along a slope from a point forty millimetres away.
const DEEP: View = View([
    [500., 0., 100., 4000.],
    [0., 500., 100., 4000.],
    [0.1, 0.2, 1., 40.],
]);

#[derive(Clone, Debug)]
struct Circle {
    radius: f64,
}

impl Curve for Circle {
    fn at(&self, t: f64) -> Option<(Point, Point)> {
        let (sin, cos) = (t * TAU).sin_cos();
        let step = self.radius * TAU;
        (0. ..=1.).contains(&t).then_some((
            [self.radius * cos, self.radius * sin, 0.],
            [-step * sin, step * cos, 0.],
        ))
    }
}

fn targets() -> Targets<Circle> {
    Targets::default()
}

fn query(point: Point) -> Query {
    Query {
        point,
        view: TOP,
        radius: 10.,
        path: Path::Free,
        reach: 1e-6,
        anchor: None,
        grid: 0.,
        grid_axes: [true; 3],
        geometry: true,
        construction: true,
        relations: true,
        guides: false,
    }
}

fn caught(targets: &Targets<Circle>, query: &Query) -> (Point, Option<Kind>) {
    let snap = resolve(&[(targets, Frame::WORLD)], query);
    (snap.point, snap.kind)
}

fn close(a: Point, b: Point) {
    assert!(norm(sub(a, b)) < 1e-9, "{a:?} is not {b:?}");
}

/// A turned and moved plane.
fn tilted() -> Frame {
    Frame {
        origin: [3., -2., 5.],
        u: [FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.],
        v: [-0.5, 0.5, FRAC_1_SQRT_2],
    }
}

#[test]
fn a_corner_wins_over_a_closer_edge_and_the_closest_corner_wins() {
    let mut t = targets();
    t.points = vec![([0.; 3], Kind::Vertex), ([0.9, 0., 0.], Kind::Midpoint)];
    t.lines = vec![[[0.; 3], [10., 0., 0.]]];
    assert_eq!(
        caught(&t, &query([0.3, 0.01, 0.])),
        ([0.; 3], Some(Kind::Vertex))
    );
    assert_eq!(
        caught(&t, &query([0.6, 0.01, 0.])),
        ([0.9, 0., 0.], Some(Kind::Midpoint))
    );
    let (point, kind) = caught(&t, &query([5., 0.4, 0.]));
    close(point, [5., 0., 0.]);
    assert_eq!(kind, Some(Kind::Edge));
    assert_eq!(caught(&t, &query([5., 1.1, 0.])), ([5., 1.1, 0.], None));
}

#[test]
fn switched_off_targets_leave_the_edge() {
    let mut t = targets();
    t.points = vec![([5., 0., 0.], Kind::Midpoint)];
    t.lines = vec![[[0.; 3], [10., 0., 0.]], [[5.2, -1., 0.], [5.2, 1., 0.]]];
    let mut q = query([5.1, 0.1, 0.]);
    assert_eq!(caught(&t, &q).1, Some(Kind::Midpoint));
    q.construction = false;
    assert_eq!(caught(&t, &q).1, Some(Kind::Intersection));
    q.relations = false;
    assert_eq!(caught(&t, &q).1, Some(Kind::Edge));
    q.geometry = false;
    assert_eq!(caught(&t, &q).1, None);
}

#[test]
fn the_place_on_a_deep_edge_is_the_one_seen_closest() {
    let line = [[-4., 1., 6.], [9., 3., -12.]];
    let mut t = targets();
    t.lines = vec![line];
    let along = sub(line[1], line[0]);
    for share in [0.1, 0.35, 0.7] {
        let on = add(line[0], scale(along, share));
        let mut q = query(add(on, [0.05, -0.02, 0.03]));
        q.view = DEEP;
        let (point, kind) = caught(&t, &q);
        assert_eq!(kind, Some(Kind::Edge));
        assert!(norm(cross(sub(point, line[0]), along)) < 1e-9 * dot(along, along));
        let screen = DEEP.see(q.point).unwrap();
        let seen = |p: Point| squared(DEEP.see(p).unwrap(), screen);
        for step in [-1e-4, 1e-4] {
            assert!(seen(point) <= seen(add(point, scale(along, step))));
        }
    }
}

#[test]
fn a_curve_is_caught_where_it_is_seen_and_not_on_its_chords() {
    let circle = Circle { radius: 20. };
    let mut t = targets();
    let breaks: Vec<_> = (0..=8).map(|i| f64::from(i) / 8.).collect();
    assert_eq!(t.curve(circle, &breaks), Some(()));
    assert_eq!(t.count(), 9);
    let turn = TAU * 0.0625;
    let q = query([20.3 * turn.cos(), 20.3 * turn.sin(), 0.]);
    let (point, kind) = caught(&t, &q);
    assert_eq!(kind, Some(Kind::Edge));
    // The chord passes fifteen pixels inside of the circle here.
    close(point, [20. * turn.cos(), 20. * turn.sin(), 0.]);
}

#[test]
fn a_curve_seen_from_the_side_is_caught_at_its_farthest_point() {
    let mut t = targets();
    // One part whose chord is seen as a point, five millimetres from the end of the curve.
    assert_eq!(t.curve(Circle { radius: 5. }, &[0.75, 1.]), Some(()));
    assert_eq!(t.curve(Circle { radius: 5. }, &[0., 0.25]), Some(()));
    let mut q = query([5.3, 0., 0.]);
    q.view = View([[10., 0., 0., 0.], [0., 0., -10., 0.], [0., 0., 0., 1.]]);
    let (point, kind) = caught(&t, &q);
    assert_eq!(kind, Some(Kind::Edge));
    close(point, [5., 0., 0.]);
}

#[test]
fn a_curve_without_points_is_refused() {
    assert_eq!(targets().curve(Circle { radius: 1. }, &[0., 1.]), Some(()));
    assert_eq!(targets().curve(Circle { radius: 1. }, &[0., 1., 1.5]), None);
}

#[test]
fn arcs_catch_only_where_they_go() {
    let mut t = targets();
    t.arcs = vec![Arc {
        center: [1., 2., 0.],
        radius: 4.,
        start: 90.,
        sweep: -90.,
    }];
    let on = |angle: f64, r: f64| {
        let (sin, cos) = angle.to_radians().sin_cos();
        [1. + r * cos, 2. + r * sin, 0.]
    };
    let (point, kind) = caught(&t, &query(on(33., 4.2)));
    assert_eq!(kind, Some(Kind::Edge));
    close(point, on(33., 4.));
    // Past the end only the end itself is left.
    close(caught(&t, &query(on(-3., 4.1))).0, on(0., 4.));
    assert_eq!(caught(&t, &query(on(-40., 4.))).1, None);
}

#[test]
fn a_whole_circle_is_caught_across_its_start() {
    let mut t = targets();
    t.arcs = vec![Arc {
        center: [0.; 3],
        radius: 30.,
        start: 10.,
        sweep: 360.,
    }];
    for degrees in [8.7_f64, 10., 11.2, 190.] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (point, kind) = caught(&t, &query([30.5 * cos, 30.5 * sin, 0.]));
        assert_eq!(kind, Some(Kind::Edge));
        close(point, [30. * cos, 30. * sin, 0.]);
    }
}

#[test]
fn lines_and_arcs_cross_in_a_tilted_plane() {
    let frame = tilted();
    let mut t = targets();
    t.lines = vec![
        [[-10., 0., 0.], [10., 0., 0.]],
        [[3., -10., 0.], [3., 10., 0.]],
    ];
    t.arcs = vec![
        Arc {
            center: [0.; 3],
            radius: 5.,
            start: 0.,
            sweep: 180.,
        },
        Arc {
            center: [8., 0., 0.],
            radius: 5.,
            start: 0.,
            sweep: 360.,
        },
    ];
    for (near, exact) in [
        ([3.04, 0.05, 0.], [3., 0., 0.]),
        ([4., 3.05, 0.], [4., 3., 0.]),
        ([3.02, 4.05, 0.], [3., 4., 0.]),
    ] {
        let mut q = query(frame.place(near));
        q.view = DEEP;
        let snap = resolve(&[(&t, frame)], &q);
        assert_eq!(snap.kind, Some(Kind::Intersection), "{near:?}");
        close(snap.point, frame.place(exact));
    }
    // The first circle has no lower half, so nothing crosses there.
    let mut q = query(frame.place([4., -3.02, 0.]));
    q.view = DEEP;
    assert_eq!(resolve(&[(&t, frame)], &q).kind, Some(Kind::Edge));
}

#[test]
fn skew_lines_that_only_seem_to_cross_do_not() {
    let mut t = targets();
    t.lines = vec![[[-5., 0., 0.], [5., 0., 0.]], [[0., -5., 3.], [0., 5., 3.]]];
    assert_eq!(caught(&t, &query([0.1, 0.05, 0.])).1, Some(Kind::Edge));
}

#[test]
fn relations_lead_back_to_the_start_of_the_move() {
    let mut t = targets();
    t.lines = vec![[[0., 5., 0.], [10., 5., 0.]]];
    let mut q = query([4.1, 5.05, 0.]);
    q.anchor = Some([4., 0., 0.]);
    let snap = resolve(&[(&t, Frame::WORLD)], &q);
    assert_eq!(snap.kind, Some(Kind::Perpendicular));
    close(snap.point, [4., 5., 0.]);
    assert_eq!(snap.guide, Some([[4., 0., 0.], snap.point]));

    let frame = tilted();
    let mut t = targets();
    t.arcs = vec![Arc {
        center: [0.; 3],
        radius: 3.,
        start: 0.,
        sweep: 360.,
    }];
    let mut q = query(frame.place([1.85, 2.42, 0.]));
    q.view = DEEP;
    q.anchor = Some(frame.place([5., 0., 0.]));
    let snap = resolve(&[(&t, frame)], &q);
    assert_eq!(snap.kind, Some(Kind::Tangent));
    close(snap.point, frame.place([1.8, 2.4, 0.]));
    // From outside of the plane there is no tangent in it.
    q.anchor = Some(frame.place([5., 0., 1.]));
    assert_eq!(resolve(&[(&t, frame)], &q).kind, Some(Kind::Edge));
}

#[test]
fn a_move_along_an_axis_catches_only_what_it_reaches() {
    let mut t = targets();
    t.points = vec![([4., 0.3, 0.], Kind::Vertex), ([4.4, 0., 0.], Kind::Vertex)];
    let mut q = query([4.1, 0., 0.]);
    q.path = Path::Axis([1., 0., 0.], 0);
    assert_eq!(caught(&t, &q), ([4.4, 0., 0.], Some(Kind::Vertex)));
    // An edge is caught where the axis meets it, not where the pointer is closest to it.
    t.points.clear();
    t.lines = vec![[[3., -2., 0.], [5., 2., 0.]]];
    let (point, kind) = caught(&t, &q);
    close(point, [4., 0., 0.]);
    assert_eq!(kind, Some(Kind::Edge));
}

#[test]
fn a_move_along_a_slope_counts_the_grid_from_its_start() {
    let along = scale([1., 1., 1.], 1. / 3_f64.sqrt());
    let from = [0.25, 0.5, 0.75];
    let mut q = query(add(from, scale(along, 5.3)));
    q.path = Path::Line(from, along);
    q.grid = 2.;
    let (point, kind) = caught(&targets(), &q);
    close(point, add(from, scale(along, 6.)));
    assert_eq!(kind, Some(Kind::Grid));
    let mut t = targets();
    let hit = add(from, scale(along, 5.5));
    t.lines = vec![[sub(hit, [1., -1., 0.]), add(hit, [1., -1., 0.])]];
    let (point, kind) = caught(&t, &q);
    close(point, hit);
    assert_eq!(kind, Some(Kind::Edge));
    q.grid = 0.;
    q.geometry = false;
    assert_eq!(caught(&t, &q).1, None);
}

#[test]
fn a_move_in_a_plane_keeps_its_height() {
    let mut q = query([1.2, 3.4, 7.]);
    q.path = Path::Plane(Frame {
        origin: [0., 0., 7.],
        ..Frame::WORLD
    });
    q.grid = 1.;
    q.grid_axes = [true, true, false];
    let mut t = targets();
    t.points = vec![([1.2, 3.4, 0.], Kind::Vertex)];
    assert_eq!(caught(&t, &q), ([1., 3., 7.], Some(Kind::Grid)));
    t.points.push(([1.5, 3.4, 7.], Kind::Vertex));
    assert_eq!(caught(&t, &q), ([1.5, 3.4, 7.], Some(Kind::Vertex)));
}

#[test]
fn guides_hold_the_level_of_the_start() {
    let mut q = query([7.3, 0.4, 0.]);
    q.anchor = Some([2., 0., 0.]);
    q.guides = true;
    q.grid_axes = [true, true, false];
    let snap = resolve::<Circle>(&[], &q);
    assert_eq!((snap.point, snap.kind), ([7.3, 0., 0.], Some(Kind::Axis)));
    assert_eq!(snap.guide, Some([[2., 0., 0.], [7.3, 0., 0.]]));
    q.grid = 1.;
    assert_eq!(resolve::<Circle>(&[], &q).point, [7., 0., 0.]);
}

#[test]
fn nothing_behind_the_eye_is_caught() {
    let (eye, place) = ([0., 0., -40.], [1., 1., 3.]);
    let mut t = targets();
    // On the same line of sight, but on the other side of the eye.
    t.points = vec![(sub(scale(eye, 2.), place), Kind::Vertex)];
    let mut q = query(place);
    q.view = DEEP;
    assert_eq!(caught(&t, &q), (place, None));
}

#[test]
fn the_pointer_finds_its_place_on_a_plane() {
    let frame = tilted();
    for view in [TOP, DEEP] {
        for place in [[0.; 3], [4.5, -2.25, 0.], [-7., 3., 0.]] {
            let place = frame.place(place);
            let found = view.onto(&frame, view.see(place).unwrap()).unwrap();
            close(found, place);
        }
    }
    let on_edge = Frame {
        origin: [0.; 3],
        u: [1., 0., 0.],
        v: [0., 0., 1.],
    };
    assert_eq!(TOP.onto(&on_edge, [0., 0.]), None);
}

#[test]
fn a_scene_matrix_gives_pixels_from_the_upper_left_corner() {
    let matrix = [
        0.5, 0., 0., 0.1, 0., 0.25, 0., 0., 0., 0., 1., 0., 0., 0., 0.5, 1.,
    ];
    let view = View::of_scene(&matrix, [800., 600.]);
    // Clip coordinates (1.1, 0.5) at depth 2.
    assert_eq!(
        view.see([2., 2., 2.]),
        Some([(0.55 + 1.) * 400., (1. - 0.25) * 300.])
    );
}

#[test]
fn kinds_keep_their_names() {
    for (kind, name) in NAMES {
        assert_eq!((kind.name(), Kind::named(name)), (name, Some(kind)));
    }
    assert_eq!(Kind::named("corner"), None);
}
