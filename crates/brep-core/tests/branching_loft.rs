//! Lofts whose sections have different numbers of outlines and holes.
use brep_core::{LoftPlane, LoftSection, Model, analysis, boolean, branching_loft, sketch};
use nurbs_core::curve::Curve;

type P2 = [f64; 2];

fn circle(radius: f64, [x, y]: P2) -> Vec<Curve> {
    let mut wire = sketch::circle_wire(radius).unwrap();
    for p in wire.iter_mut().flat_map(|c| &mut c.control_points) {
        p[0] += x;
        p[1] += y;
    }
    wire
}

fn rect(x: f64, y: f64, [a, b]: P2) -> Vec<Curve> {
    sketch::polygon_wire(vec![
        [a - x, b - y],
        [a + x, b - y],
        [a + x, b + y],
        [a - x, b + y],
    ])
    .unwrap()
}

fn turned(mut wire: Vec<Curve>, angle: f64, [x, y]: P2) -> Vec<Curve> {
    let (sin, cos) = angle.sin_cos();
    for p in wire.iter_mut().flat_map(|c| &mut c.control_points) {
        let q = [p[0], p[1]];
        p[0] = x + cos * q[0] - sin * q[1];
        p[1] = y + sin * q[0] + cos * q[1];
    }
    wire
}

fn level(height: f64, loops: Vec<Vec<Curve>>) -> LoftSection {
    LoftSection {
        loops,
        plane: LoftPlane::level(height),
    }
}

fn volume(model: &Model) -> f64 {
    let mass = analysis::mass_properties(model, 1e-7, 4_000_000).unwrap();
    mass.signed_volume_mm3
}

fn loft(sections: &[LoftSection]) -> Model {
    let model = branching_loft(sections, 1e-7).unwrap();
    model.validate().unwrap();
    model
}

fn near(a: f64, b: f64, slack: f64) {
    assert!((a - b).abs() < slack, "{a} is not {b}");
}

/// One outline below, two above: what both legs hold is counted once.
fn forked(low: Vec<Curve>, high: [Vec<Curve>; 2]) -> Model {
    let whole = loft(&[
        level(0., vec![low.clone()]),
        level(20., high.clone().to_vec()),
    ]);
    let legs = high.map(|h| loft(&[level(0., vec![low.clone()]), level(20., vec![h])]));
    let shared = boolean(&legs[0], &legs[1], "intersection").unwrap();
    let sum = volume(&legs[0]) + volume(&legs[1]) - volume(&shared);
    near(volume(&whole), sum, 1e-4);
    assert_eq!(whole.bodies.len(), 1);
    whole
}

#[test]
fn a_circle_becomes_two() {
    let round = circle(10., [0., 0.]);
    forked(
        round.clone(),
        [circle(4., [-12., 0.]), circle(4., [12., 0.])],
    );
    // The faces of the legs turn from one side of each other to the other along the circle.
    forked(round, [circle(4., [-12., 1.]), circle(6., [9., 0.])]);
}

#[test]
fn a_circle_becomes_two_rectangles() {
    let high = [rect(3., 3., [-9., 0.]), rect(3., 3., [9., 0.])];
    forked(circle(10., [0., 0.]), high);
}

#[test]
fn a_rectangle_becomes_two_circles() {
    let low = rect(10., 6., [0., 0.]);
    forked(low.clone(), [circle(3., [-9., 2.]), circle(4., [9., -1.])]);
    // The walls of both legs touch each other all along the sides of the rectangle.
    forked(low, [circle(3., [-9., 0.]), circle(3., [9., 0.])]);
}

#[test]
fn flat_legs_have_the_volume_of_their_sections() {
    // At the height t the legs are rectangles of the half widths 10 - 7t and 6 - 3t whose
    // centres are 9t away from the middle; they part where 9t = 10 - 7t.
    let model = loft(&[
        level(0., vec![rect(10., 6., [0., 0.])]),
        level(20., vec![rect(3., 3., [-9., 0.]), rect(3., 3., [9., 0.])]),
    ]);
    let area = |t: f64| {
        let (half, deep) = (10. - 7. * t, 6. - 3. * t);
        4. * deep * (2. * half).min(half + 9. * t)
    };
    let simpson = |a: f64, b: f64| (b - a) / 6. * (area(a) + 4. * area(a.midpoint(b)) + area(b));
    let expected = 20. * (simpson(0., 0.625) + simpson(0.625, 1.));
    near(volume(&model), expected, 1e-6);
}

#[test]
fn three_become_one_from_either_end() {
    let three = [[-12., 0.], [12., 0.], [0., 12.]].map(|p| circle(3., p));
    let sections = |heights: [f64; 2]| {
        [
            level(heights[0], three.to_vec()),
            level(heights[1], vec![circle(10., [0., 0.])]),
        ]
    };
    let up = volume(&loft(&sections([0., 20.])));
    let down = volume(&loft(&sections([20., 0.])));
    near(up, 5505.617884, 1e-3);
    near(up, down, 1e-4);
}

#[test]
fn equally_many_outlines_stay_apart() {
    let model = loft(&[
        level(0., vec![rect(2., 2., [-6., 0.]), rect(2., 2., [6., 0.])]),
        level(10., vec![rect(1., 1., [6., 0.]), rect(1., 1., [-6., 0.])]),
    ]);
    assert_eq!(model.bodies.len(), 2);
    near(volume(&model), 2. * 10. / 3. * (16. + 4. + 8.), 1e-6);
}

#[test]
fn a_fork_goes_on_through_more_sections() {
    let feet = [rect(3., 3., [-9., 0.]), rect(3., 3., [9., 0.])];
    let model = loft(&[
        level(-5., vec![rect(10., 6., [0., 0.])]),
        level(0., vec![rect(10., 6., [0., 0.])]),
        level(20., feet.to_vec()),
        level(30., feet.to_vec()),
    ]);
    assert_eq!(model.bodies.len(), 1);
    near(volume(&model), 5. * 240. + 3616.25 + 2. * 10. * 36., 1e-6);
}

#[test]
fn holes_lead_to_holes() {
    // A manifold: one square channel becomes two inside the legs.
    let low = vec![rect(10., 6., [0., 0.]), rect(2., 2., [0., 0.])];
    let high = |legs: f64| {
        vec![
            rect(3., 3., [-9., 0.]),
            rect(1., 1., [-legs, 0.]),
            rect(3., 3., [9., 0.]),
            rect(1., 1., [legs, 0.]),
        ]
    };
    let body = loft(&[level(0., low.clone()), level(20., high(9.))]);
    let channels = loft(&[
        level(0., vec![low[1].clone()]),
        level(20., vec![rect(1., 1., [-9., 0.]), rect(1., 1., [9., 0.])]),
    ]);
    near(volume(&body), 3616.25 - volume(&channels), 1e-5);
    let refused = |low: Vec<Vec<Curve>>, high: Vec<Vec<Curve>>| {
        let error = branching_loft(&[level(0., low), level(20., high)], 1e-7);
        error.unwrap_err().message
    };
    let without = vec![rect(3., 3., [-9., 0.]), rect(3., 3., [9., 0.])];
    assert!(refused(low, without).contains("no hole to lead to"));
}

#[test]
fn a_fork_between_tilted_planes() {
    let (sin, cos) = 0.4f64.sin_cos();
    let model = loft(&[
        level(0., vec![circle(10., [0., 0.])]),
        LoftSection {
            loops: vec![circle(4., [-12., 0.]), circle(4., [12., 0.])],
            plane: LoftPlane {
                origin: [0., 0., 25.],
                x: [cos, 0., sin],
                y: [0., 1., 0.],
            },
        },
    ]);
    assert_eq!(model.bodies.len(), 1);
}

fn refusal(sections: &[LoftSection]) -> String {
    branching_loft(sections, 1e-7).unwrap_err().message
}

#[test]
fn a_row_that_moves_along_itself_stays_a_row() {
    let row = |at: f64| [0., 10., 20.].map(|x| circle(3., [x + at, 0.])).to_vec();
    let model = loft(&[level(0., row(0.)), level(20., row(9.))]);
    assert_eq!(model.bodies.len(), 3);
    near(volume(&model), 540. * std::f64::consts::PI, 1e-5);
    // The walls of tubes keep their thickness however far they move.
    let tubes = |at: f64| {
        let all = [0., 10.].map(|x| [3., 2.].map(|r| circle(r, [x + at, 0.])));
        all.concat()
    };
    let model = loft(&[level(0., tubes(0.)), level(20., tubes(3.))]);
    assert_eq!(model.bodies.len(), 2);
    near(volume(&model), 200. * std::f64::consts::PI, 1e-5);
}

#[test]
fn a_place_between_two_others_leads_to_both() {
    let high = [-10., 10.].map(|x| rect(3., 3., [x, 0.])).to_vec();
    let low = |order: [f64; 3]| order.map(|x| rect(3., 3., [x, 0.])).to_vec();
    let [one, two] = [[-14., 0., 14.], [14., 0., -14.]]
        .map(|order| loft(&[level(0., low(order)), level(20., high.clone())]));
    assert_eq!(one.bodies.len(), 1);
    near(volume(&one), volume(&two), 1e-6);
}

#[test]
fn holes_stay_open_and_inside() {
    // The bar would close the channel that it runs through.
    let plugged = refusal(&[
        level(
            0.,
            vec![
                rect(4., 4., [0., 0.]),
                rect(2., 2., [0., 0.]),
                rect(1., 4., [-9., 0.]),
            ],
        ),
        level(
            20.,
            vec![
                rect(5., 5., [0., 0.]),
                rect(3., 3., [0., 0.]),
                rect(1., 4., [9., 0.]),
            ],
        ),
    ]);
    assert!(plugged.contains("run into each other"), "{plugged}");
    // A channel far thinner than the body breaks out between the legs.
    let open = refusal(&[
        level(
            0.,
            vec![
                rect(100., 100., [0., 0.]),
                rect(50., 50., [400., 0.]),
                rect(0.1, 0.1, [400., 0.]),
            ],
        ),
        level(
            100.,
            vec![
                rect(20., 20., [-60., 0.]),
                rect(20., 20., [0., 0.]),
                rect(20., 20., [60., 0.]),
                rect(0.1, 0.1, [-60., 0.]),
            ],
        ),
    ]);
    assert!(open.contains("leaves the material"), "{open}");
}

#[test]
fn sections_go_one_way() {
    let fork = [-10., 10.].map(|x| rect(3., 3., [x, 0.])).to_vec();
    for back in [10., -10.] {
        let message = refusal(&[
            level(0., vec![rect(10., 6., [0., 0.])]),
            level(20., fork.clone()),
            level(back, vec![rect(10., 6., [0., 0.])]),
        ]);
        assert!(message.contains("between the ones before"), "{message}");
    }
}

#[test]
fn twisted_walls_join() {
    let square = |angle: f64, x: f64| turned(rect(3., 3., [0., 0.]), angle, [x, 0.]);
    let low = rect(10., 6., [0., 0.]);
    forked(low, [square(0.3, -10.), square(-0.8, 10.)]);
    // The seams of the legs leave the circle almost along the walls of each other.
    forked(circle(10., [0., 0.]), [square(0.3, -9.), square(-0.3, 9.)]);
}

#[test]
fn round_legs_stand_at_any_angle_and_height() {
    let legs = |angle: f64| {
        let at = [0., 120., 240.].map(|a: f64| (a + angle).to_radians().sin_cos());
        at.map(|(y, x)| circle(4., [12. * x, 12. * y])).to_vec()
    };
    let round = || vec![circle(10., [0., 0.])];
    for angle in [0., 10., 50.] {
        let model = loft(&[level(0., round()), level(20., legs(angle))]);
        assert_eq!(model.bodies.len(), 1);
        near(volume(&model), 6509.506443, 1e-4);
    }
    let low = loft(&[level(0., round()), level(2., legs(20.))]);
    near(volume(&low), 650.9506443, 1e-4);
}

#[test]
fn a_table_stands_on_round_legs() {
    let legs = [[-16., -16.], [16., -16.], [16., 16.], [-16., 16.]].map(|p| circle(3., p));
    let model = loft(&[
        level(0., vec![rect(20., 20., [0., 0.])]),
        level(20., legs.to_vec()),
    ]);
    assert_eq!(model.bodies.len(), 1);
    near(volume(&model), 23837.2877, 1e-3);
}

#[test]
fn a_rounded_bar_divides() {
    // The slanted walls of both legs begin at one straight edge and part above it.
    let half = |[x, y]: P2, from: f64| {
        let mut wire = turned(circle(6., [0., 0.]), from, [x, y]);
        wire.truncate(wire.len() / 2);
        wire
    };
    let side =
        |from: P2, to: P2| sketch::polygon_wire(vec![from, to, [0., 40.]]).unwrap()[0].clone();
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut bar = half([10., 0.], -quarter);
    bar.push(side([10., 6.], [-10., 6.]));
    bar.extend(half([-10., 0.], quarter));
    bar.push(side([-10., -6.], [10., -6.]));
    let model = loft(&[
        level(0., vec![bar]),
        level(40., [-14., 14.].map(|x| circle(3.5, [x, 0.])).to_vec()),
    ]);
    assert_eq!(model.bodies.len(), 1);
    assert_eq!(model.faces.len(), 19);
}
