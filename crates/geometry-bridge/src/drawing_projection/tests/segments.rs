use super::*;

fn at(x: f64, y: f64) -> Flat {
    [x, y]
}
/// Ends in order, rounded.
fn spans(found: Vec<[Flat; 2]>) -> Vec<[[i64; 2]; 2]> {
    let mut spans: Vec<_> = found.into_iter().map(|ends| ends.map(key)).map(|[a, b]| [a.min(b), a.max(b)]).collect();
    spans.sort_unstable();
    spans
}

#[test]
fn hidden_lines_on_each_other_are_drawn_once_and_not_under_visible_ones() {
    // The same picture along every direction, upright and level ones among them.
    for step in 0..16 {
        let (sin, cos) = (f64::from(step) * std::f64::consts::PI / 8.).sin_cos();
        let put = |t: f64, aside: f64| at(3. + cos * t - sin * aside, -7. + sin * t + cos * aside);
        let piece = |a: f64, b: f64, aside: f64, hidden: bool| ([put(a, aside), put(b, aside)], hidden);
        let found = hidden(&[
            piece(0., 10., 0., true),
            // Against it, beyond its end and on a part of it.
            piece(12., 8., 0., true),
            piece(3., 1., 0., true),
            // Visible over a part of it, in two pieces.
            piece(4., 5., 0., false),
            piece(6., 5., 0., false),
            // Beside it, and apart on the same line.
            piece(0., 10., 0.01, true),
            piece(20., 21., 0., true),
            // Seen as a whole.
            piece(30., 31., 0., true),
            piece(32., 29., 0., false),
            // All but a crumb of it is seen.
            piece(40., 41., 0., true),
            piece(40.002, 41., 0., false),
        ]);
        let expected = vec![[put(0., 0.), put(4., 0.)], [put(6., 0.), put(12., 0.)], [put(0., 0.01), put(10., 0.01)], [put(20., 0.), put(21., 0.)]];
        assert_eq!(spans(found), spans(expected), "{step}");
    }
}
#[test]
fn pieces_join_into_polylines() {
    let piece = |a: [i32; 2], b: [i32; 2], hidden| ([a, b].map(|p| p.map(f64::from)), hidden);
    // A corner whose first leg comes in two parts, given out of order and against each other.
    let corner = |hidden| joined(&[piece([2, 0], [2, 3], hidden), piece([1, 0], [0, 0], hidden), piece([1, 0], [2, 0], hidden)]);
    let chains = corner(false);
    assert_eq!(chains.len(), 1);
    let mut points = chains[0].0.clone();
    if points[0] == at(2., 3.) {
        points.reverse();
    }
    assert_eq!(points, [at(0., 0.), at(2., 0.), at(2., 3.)]);
    // Dashes begin anew at a corner but not along a smooth rim.
    assert_eq!(corner(true).len(), 2);
    let rim: Vec<Piece> = (0..36).map(|i| [i, i + 1].map(|i| (f64::from(i) * std::f64::consts::PI / 36.).sin_cos()).map(|(y, x)| at(x, y))).map(|ends| (ends, true)).collect();
    let chains = joined(&rim);
    assert!(chains.len() == 1 && chains[0].0.len() == 37 && chains[0].1);
    // Another visibility or a third piece ends a line.
    let star = [piece([0, 0], [1, 0], false), piece([1, 0], [2, 1], false), piece([2, -1], [1, 0], false), piece([2, 1], [3, 1], true)];
    assert_eq!(joined(&star).len(), 4);
    let square = [piece([0, 0], [1, 0], false), piece([1, 1], [1, 0], false), piece([1, 1], [0, 1], false), piece([0, 1], [0, 0], false)];
    let closed = joined(&square);
    assert!(closed.len() == 1 && closed[0].0.len() == 5 && closed[0].0[0] == closed[0].0[4], "{closed:?}");
}
#[test]
fn a_circle_from_its_side_is_straight() {
    let arc = |from: f64, to: f64, squash: f64| {
        let half = (to - from) / 2.;
        let point = |angle: f64, r: f64| vec![r * angle.cos(), squash * r * angle.sin(), 0.];
        Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![point(from, 5.), point(from + half, 5. / half.cos()), point(to, 5.)],
            weights: vec![1., half.cos(), 1.],
            periodic: false,
        }
    };
    let [a, b] = straight(&arc(-1., 0.5, 0.)).unwrap().unwrap();
    // It turns back at its rightmost place.
    assert!((a[0] - 5. * 1f64.cos()).abs() < 1e-9 && (b[0] - 5.).abs() < 1e-9 && a[1] == 0. && b[1] == 0., "{a:?} {b:?}");
    assert!(straight(&arc(-1., 0.5, 1e-3)).unwrap().is_none());
    let line = Curve::from_polyline(vec![vec![1., 2., 3.], vec![4., 6., 3.]]).unwrap();
    assert_eq!(straight(&line).unwrap(), Some([[1., 2.], [4., 6.]]));
    let end_on = Curve::from_polyline(vec![vec![1., 2., 3.], vec![1., 2., 7.]]).unwrap();
    assert!(straight(&end_on).unwrap().is_none());
}
