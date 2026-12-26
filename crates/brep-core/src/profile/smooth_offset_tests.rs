use super::*;

const TOLERANCE: f64 = 1e-7;

fn line(a: P2, b: P2) -> Curve {
    bezier(1, vec![a, b], vec![1.; 2])
}
/// A quarter of an ellipse from `a` to `b` about `c`.
fn quarter(c: P2, a: P2, b: P2) -> Curve {
    let corner = [a[0] + b[0] - c[0], a[1] + b[1] - c[1]];
    bezier(2, vec![a, corner, b], vec![1., 0.5_f64.sqrt(), 1.])
}
fn ellipse(rx: f64, ry: f64) -> Vec<Curve> {
    let at = [[rx, 0.], [0., ry], [-rx, 0.], [0., -ry]];
    (0..4)
        .map(|i| quarter([0.; 2], at[i], at[(i + 1) % 4]))
        .collect()
}
fn area(loops: &[Vec<Curve>]) -> f64 {
    bezier_profile::validate_profile(loops, TOLERANCE).unwrap()
}
/// Largest error of the distance from the result to the source.
fn error(source: &[Vec<Curve>], result: &[Vec<Curve>], distance: f64) -> f64 {
    let sources: Vec<_> = source
        .iter()
        .map(|wire| {
            wire.iter()
                .flat_map(|c| {
                    (0..=4000).map(move |i| {
                        let [a, b] = c.domain();
                        let p = c
                            .evaluate((a + (b - a) * i as f64 / 4000.).min(b))
                            .unwrap()
                            .point;
                        [p[0], p[1]]
                    })
                })
                .collect::<Vec<P2>>()
        })
        .collect();
    let mut worst = 0_f64;
    for curve in result.iter().flatten() {
        let [a, b] = curve.domain();
        for i in 0..=10 {
            let p = curve
                .evaluate((a + (b - a) * i as f64 / 10.).min(b))
                .unwrap()
                .point;
            let gap = sources
                .iter()
                .flat_map(|ring| ring.windows(2))
                .map(|s| to_segment([p[0], p[1]], s[0], s[1]))
                .fold(f64::INFINITY, f64::min);
            worst = worst.max((gap - distance.abs()).abs());
        }
    }
    worst
}

#[test]
fn an_ellipse_keeps_smooth_sides_both_ways() {
    let source = vec![ellipse(9., 5.)];
    for distance in [2., -1.5] {
        let result = offset(&source, distance, 2e-4, TOLERANCE).unwrap();
        assert!(result[0].len() <= 16, "{}", result[0].len());
        let away = error(&source, &result, distance);
        assert!(away < 3e-4, "{away}");
        // Steiner: the area grows by the perimeter and the disc.
        let perimeter: f64 = (0..200_000)
            .map(|i| {
                let t = std::f64::consts::TAU * (i as f64 + 0.5) / 200_000.;
                (9. * t.sin()).hypot(5. * t.cos()) * std::f64::consts::TAU / 200_000.
            })
            .sum();
        let expected = std::f64::consts::PI * (45. + distance * distance) + distance * perimeter;
        assert!(
            (area(&result) - expected).abs() < 0.02,
            "{} {expected}",
            area(&result)
        );
    }
    // Tighter than the end of the ellipse: 25 / 9.
    assert!(offset(&source, -3., 2e-4, TOLERANCE).is_err());
}

#[test]
fn corners_become_arcs_outside_and_crossings_inside() {
    // A plate whose top is half an ellipse, with a notch and a round hole.
    let plate = vec![
        line([-9., 0.], [-2., 0.]),
        line([-2., 0.], [0., 2.]),
        line([0., 2.], [2., 0.]),
        line([2., 0.], [9., 0.]),
        quarter([0., 0.], [9., 0.], [0., 7.]),
        quarter([0., 0.], [0., 7.], [-9., 0.]),
    ];
    let hole: Vec<Curve> = ellipse(1., 1.)
        .iter()
        .rev()
        .map(|c| {
            let mut c = c.reverse().unwrap();
            c.control_points.iter_mut().for_each(|p| p[1] += 4.2);
            c
        })
        .collect();
    let source = vec![plate, hole];
    for distance in [0.5, -0.5] {
        let result = offset(&source, distance, 2e-4, TOLERANCE).unwrap();
        let away = error(&source, &result, distance);
        assert!(away < 3e-4, "{away}");
        assert_eq!((area(&result) - area(&source)) > 0., distance > 0.);
        // The hole stays a circle of four exact arcs.
        assert_eq!(result[1].len(), 4);
        for c in &result[1] {
            let p = c
                .evaluate((c.domain()[0] + c.domain()[1]) / 2.)
                .unwrap()
                .point;
            assert!((p[0].hypot(p[1] - 4.2) - (1. - distance)).abs() < 1e-12);
        }
    }
    // The notch closes, so its sides disappear.
    assert!(offset(&source, 3., 2e-4, TOLERANCE).is_err());
}

#[test]
fn a_result_is_compared_along_its_whole_length() {
    let source = vec![ellipse(9., 5.)];
    let result = offset(&source, 1., 2e-4, TOLERANCE).unwrap();
    let ring = |bump: f64| {
        let (points, _) = chain(&result[0]).unwrap();
        let mut points: Vec<P2> = points.into_iter().step_by(8).collect();
        points[3][0] += bump;
        vec![crate::sketch_wire::polygon_wire(points).unwrap()]
    };
    let sag = 0.05;
    assert!(stays_near(&result, &ring(0.), sag).unwrap());
    assert!(!stays_near(&result, &ring(0.2), sag).unwrap());
    assert!(!stays_near(&result, &[], sag).unwrap());
}
