use nurbs_core::{curve::Curve, surface::Surface};
use nurbs_intersect::{Plane, SurfaceTrace};

fn saddle() -> Surface {
    let mut s = nurbs_core::patches::plane([0.; 3], [4., 0., 0.], [0., 4., 0.]).unwrap();
    s.control_points[1][1][2] = 16.;
    s.knots_u = vec![0., 0., 4., 4.];
    s.knots_v = vec![0., 0., 4., 4.];
    s
}
fn line(start: [f64; 2], end: [f64; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![3., 3., 7., 7.],
        weights: vec![1., 1.],
        control_points: vec![start.to_vec(), end.to_vec()],
        periodic: false,
    }
}
fn trace(surface: Surface, uv_curve: Curve, plane: Plane) -> SurfaceTrace {
    SurfaceTrace::Pcurve {
        surface,
        uv_curve,
        plane: Some(plane),
        multiplicity: None,
    }
}
fn compare(t: &SurfaceTrace, c: &Curve, range: [f64; 2]) {
    let [a, b] = c.domain();
    for i in 0..=32 {
        let f = f64::from(i) / 32.;
        let actual = c.evaluate(a + (b - a) * f).unwrap().point;
        let source = t.evaluate(range[0] + f * (range[1] - range[0])).unwrap();
        assert!(source.plane_residual < 1e-11);
        for (u, v) in actual.iter().zip(source.point) {
            assert!((u - v).abs() < 1e-11);
        }
    }
}
#[test]
fn lifted_multispan_pcurve_has_a_single_global_fraction_clock() {
    let surface =
        nurbs_core::surface_edit::insert(&saddle(), nurbs_core::surface::Axis::U, 1., 1).unwrap();
    let t = trace(
        surface,
        line([0.; 2], [4.; 2]),
        Plane {
            normal: [1., -1., 0.],
            offset: 0.,
        },
    );
    let curves = t.to_curve_segments().unwrap();
    assert_eq!(curves.len(), 2);
    assert_eq!(curves[0].domain(), [0., 0.25]);
    assert_eq!(curves[1].domain(), [0.25, 1.]);
    for c in &curves {
        compare(&t, c, c.domain());
    }
}
#[test]
fn lifting_composes_the_weights_of_both_non_affine_maps() {
    let mut s = saddle();
    s.weights[1] = vec![2., 2.];
    let mut uv = line([0., 1.], [4., 1.]);
    uv.weights[1] = 2.;
    let t = trace(
        s,
        uv,
        Plane {
            normal: [0., 1., 0.],
            offset: 1.,
        },
    );
    let c = t.to_curve().unwrap();
    assert_eq!(c.weights[1] / c.weights[0], 4.);
    compare(&t, &c, [0., 1.]);
}
#[test]
fn a_non_linear_uv_path_can_stay_in_bounds_with_an_exterior_pole() {
    let uv = Curve {
        degree: 2,
        knots: vec![3., 3., 3., 7., 7., 7.],
        weights: vec![1.; 3],
        control_points: vec![vec![0., 0.], vec![6., 6.], vec![0., 0.]],
        periodic: false,
    };
    let plane = Plane {
        normal: [1., -1., 0.],
        offset: 0.,
    };
    let t = trace(saddle(), uv.clone(), plane);
    compare(&t, &t.to_curve().unwrap(), [0., 1.]);
    let mut outside = uv;
    outside.control_points[1] = vec![10., 10.];
    let t = trace(saddle(), outside, plane);
    assert!(t.to_curve().is_err() && t.to_curve_segments().is_err());
}
#[test]
fn fraction_one_preserves_the_exact_clock_endpoint() {
    let mut s = saddle();
    s.knots_u = vec![-1e8, -1e8, 1e-10, 1e-10];
    let t = SurfaceTrace::Line {
        surface: s,
        plane: Plane {
            normal: [0., 1., 0.],
            offset: 0.,
        },
        start: [-1e8, 0.],
        end: [1e-10, 0.],
    };
    assert_eq!(t.evaluate(1.).unwrap().uv, [1e-10, 0.]);
}
