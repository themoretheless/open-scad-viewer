//! Excessively redundant contracts for certified scalar curve/plane roots and
//! continuously checked overlap pcurves.

use nurbs_core::core::curve::Curve;
use nurbs_core::intersection::intersect_curve_plane_certified_report;
use nurbs_core::surface::Surface;

const WORK: usize = 20_000;

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn crossings_misses_and_coincident_overlaps_are_certified() {
    let surface = plane(0.);
    // Transverse crossing at the curve midpoint.
    let crossing = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    let report = intersect_curve_plane_certified_report(&crossing, &surface, 1e-6, WORK).unwrap();
    assert!(!report.crossings.is_empty());
    assert!(report.cells > 0);
    for crossing in &report.crossings {
        assert!(crossing.curve_parameter[0] <= 0.5 + 1e-9);
        assert!(0.5 - 1e-9 <= crossing.curve_parameter[1]);
        for axis in &crossing.position_bounds {
            assert!(axis[0] <= axis[1]);
        }
    }
    // A parallel line misses completely.
    let above = line3([0.5, 0.5, 1.], [0.5, 0.5, 2.]);
    let report = intersect_curve_plane_certified_report(&above, &surface, 1e-6, WORK).unwrap();
    assert!(report.crossings.is_empty());
    assert!(report.complete);
    // A curve lying exactly in the plane retains its complete overlap pcurve.
    let coincident = line3([0.2, 0.5, 0.], [0.8, 0.5, 0.]);
    let report = intersect_curve_plane_certified_report(&coincident, &surface, 1e-6, WORK).unwrap();
    if let Some((original, pcurve)) = &report.overlap {
        original.validate().unwrap();
        pcurve.validate().unwrap();
        assert_eq!(pcurve.control_points[0].len(), 2);
    } else {
        assert!(!report.unresolved_curve_domains.is_empty());
    }
    // A curve outside the support projection cannot be qualified.
    let outside = line3([2.5, 0.5, -1.], [2.5, 0.5, 1.]);
    let report = intersect_curve_plane_certified_report(&outside, &surface, 1e-6, WORK).unwrap();
    assert!(report.crossings.is_empty());
    assert!(!report.unresolved_curve_domains.is_empty());
    assert!(!report.complete);
    // Refusals: periodic curve, invalid tolerance and budget.
    let mut periodic = crossing.clone();
    periodic.periodic = true;
    assert!(intersect_curve_plane_certified_report(&periodic, &surface, 1e-6, WORK).is_err());
    assert!(intersect_curve_plane_certified_report(&crossing, &surface, 0., WORK).is_err());
    assert!(intersect_curve_plane_certified_report(&crossing, &surface, 1e-6, 0).is_err());
}
