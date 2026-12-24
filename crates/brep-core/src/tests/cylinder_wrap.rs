use super::*;
use crate::sketch::{circle_wire, polygon_wire};

fn moved(wire: Vec<Curve>, by: [f64; 2]) -> Vec<Curve> {
    let shift = |mut c: Curve| {
        c.control_points.iter_mut().for_each(|p| *p = vec![p[0] + by[0], p[1] + by[1]]);
        c
    };
    wire.into_iter().map(shift).collect()
}

fn hole(radius: f64, at: [f64; 2]) -> Vec<Curve> {
    moved(circle_wire(radius).unwrap(), at).iter().rev().map(|c| c.reverse().unwrap()).collect()
}

fn volume(model: &Model) -> f64 {
    crate::analysis::mass_properties(model, 1e-7, 1_000_000).unwrap().signed_volume_mm3
}

/// A strip of the drawing keeps its area on the cylinder, so the volume follows from the area.
fn check(loops: &[Vec<Curve>], area: f64, radius: f64, between: [f64; 2]) -> Model {
    let WrappedProfile { model, error } = wrap_profile(loops, radius, between).unwrap();
    let expected = area * (between[1].powi(2) - between[0].powi(2)) / (2. * radius);
    let found = volume(&model);
    assert!((found - expected).abs() < 1e-5 * expected, "{found} instead of {expected}");
    assert!(error < 1e-7, "{error}");
    for (corner, vertex) in model.vertices.iter().map(|v| (v.point[0].hypot(v.point[1]), v)) {
        assert!(between.iter().any(|r| (corner - r).abs() < 1e-7), "{vertex:?}");
    }
    model
}

#[test]
fn a_drawing_with_a_hole_keeps_its_area_across_every_angle() {
    for start in [-3., 25., 60.] {
        let loops = [
            polygon_wire(vec![[start, 0.], [start + 12., 1.], [start + 11., 9.], [start - 1., 8.]]).unwrap(),
            hole(2., [start + 5., 4.5]),
        ];
        let area = {
            let p = [[0., 0.], [12., 1.], [11., 9.], [-1., 8.]];
            (0..4).map(|i| { let (a, b): ([f64; 2], [f64; 2]) = (p[i], p[(i + 1) % 4]); a[0] * b[1] - a[1] * b[0] }).sum::<f64>() / 2.
        };
        let model = check(&loops, area - PI * 4., 10., [10., 11.5]);
        assert_eq!(model.bodies.len(), 1);
        assert_eq!(model.faces.iter().filter(|f| f.holes.len() == 1).count(), 2);
        check(&loops, area - PI * 4., 10., [8., 10.]);
    }
}

#[test]
fn separate_contours_and_almost_a_full_turn_are_wrapped() {
    let wide = TAU * 10. - 0.5;
    let loops = [
        polygon_wire(vec![[0., 0.], [wide, 0.], [wide, 2.], [0., 2.]]).unwrap(),
        moved(circle_wire(3.).unwrap(), [31., 8.]),
    ];
    let model = check(&loops, 2. * wide + PI * 9., 10., [10., 11.]);
    assert_eq!(model.bodies.len(), 2);
}

#[test]
fn a_drawing_wider_than_a_turn_names_the_place() {
    let wide = polygon_wire(vec![[5., 0.], [70., 0.], [70., 2.], [5., 2.]]).unwrap();
    let error = wrap_profile(&[wide], 10., [10., 11.]).err().unwrap().to_string();
    assert!(error.contains("65.000 mm wide") && error.contains("x = 67.832 mm"), "{error}");
    let square = polygon_wire(vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]).unwrap();
    for between in [[-1., 10.], [10., 10.], [11., 12.], [8., 9.]] {
        assert!(wrap_profile(std::slice::from_ref(&square), 10., between).is_err());
    }
}
