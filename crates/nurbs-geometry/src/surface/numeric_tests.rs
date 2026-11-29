use super::*;

#[test]
fn rational_boundary_uses_its_active_origin_without_cancellation() {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0.1, 0., 0.], vec![0.1, 1., 0.]],
            vec![vec![0., 0., 1.], vec![0., 1., 1.]],
        ],
        weights: vec![vec![1., 2.], vec![1., 2.]],
        periodic_u: false,
        periodic_v: false,
    };
    let before = surface.clone();
    let mut cached = SurfaceEvaluator::new(&surface).unwrap();
    let snapshot = SurfaceSampler::new(&surface).unwrap();
    let borrowed = SurfaceRefSampler::new(&surface).unwrap();
    for i in 0..=20 {
        let v = i as f64 / 20.;
        let expected_y = 2. * v / (1. + v);
        let direct = surface.evaluate(1., v).unwrap();
        let ref_eval = borrowed.evaluate(1., v).unwrap();
        let ref_pt = borrowed.point(1., v).unwrap();
        let snap_pt = snapshot.point(1., v).unwrap();
        for axis in 0..3 {
            assert_eq!(ref_eval.point[axis].to_bits(), direct.point[axis].to_bits());
            assert_eq!(ref_pt[axis].to_bits(), direct.point[axis].to_bits());
            assert_eq!(snap_pt[axis].to_bits(), direct.point[axis].to_bits());
        }
        for p in [
            direct,
            cached.evaluate(1., v).unwrap(),
            snapshot.evaluate(1., v).unwrap(),
            ref_eval,
        ] {
            assert_eq!(p.point[0], 0., "v={v}: {:?}", p.point);
            assert_eq!(p.point[2], 1.);
            assert!((p.point[1] - expected_y).abs() <= 4. * f64::EPSILON);
            assert!(p.du.unwrap()[0] < 0.);
            assert!(p.dv.unwrap()[1] > 0.);
        }
    }
    assert_eq!(surface, before);
}

#[test]
fn first_only_evaluation_matches_the_full_jet_bitwise() {
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 2., 1.]],
            vec![vec![1., 0., 2.], vec![1., 1., -1.]],
            vec![vec![3., 0., 0.], vec![2., 2., 1.]],
        ],
        weights: vec![vec![1., 2.], vec![0.5, 1.], vec![3., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap_or_else(|error| panic!("{error}"));
    for (u, v) in [(0., 0.), (0.25, 0.75), (0.5, 0.5), (1., 1.)] {
        let full = surface.evaluate(u, v).unwrap_or_else(|error| panic!("{error}"));
        let (point, derivatives) = surface
            .evaluate_first_validated_with([0., 1.], [0., 1.], 3., u, v)
            .unwrap_or_else(|error| panic!("{error}"));
        let point_only = surface
            .evaluate_point_validated_with([0., 1.], [0., 1.], 3., u, v)
            .unwrap_or_else(|error| panic!("{error}"));
        let (du, dv) = derivatives.unwrap_or_else(|| panic!("first derivatives unavailable"));
        let (full_du, full_dv) = full
            .first_derivatives()
            .unwrap_or_else(|| panic!("full derivatives unavailable"));
        for axis in 0..3 {
            assert_eq!(point[axis].to_bits(), full.point[axis].to_bits());
            assert_eq!(point_only[axis].to_bits(), full.point[axis].to_bits());
            assert_eq!(du[axis].to_bits(), full_du[axis].to_bits());
            assert_eq!(dv[axis].to_bits(), full_dv[axis].to_bits());
        }
    }
}
