//! Excessively redundant contracts for original-coefficient curve/surface
//! roots with strict Krawczyk and monotone affine-plane proofs.

use nurbs_core::core::curve::Curve;
use nurbs_core::intersection::certified_curve_surface::{RootProof, intersections};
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
fn transverse_crossings_publish_certified_roots() {
    let surface = plane(0.);
    let crossing = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    let report = intersections(&crossing, &surface, WORK).unwrap();
    assert!(!report.roots.is_empty());
    assert!(report.cells > 0);
    for root in &report.roots {
        let parameter = root.parameter_box;
        // Root parameter box brackets the crossing at the curve midpoint.
        assert!(parameter[0][0] <= 0.5 + 1e-9 && 0.5 - 1e-9 <= parameter[0][1]);
        for axis in &root.position_bounds {
            assert!(axis[0] <= axis[1]);
        }
        assert!(root.crossing_sign != 0);
        match root.proof {
            RootProof::InteriorKrawczyk => assert!(root.existence_domain.is_some()),
            RootProof::MonotoneAffinePlane => assert!(root.existence_domain.is_none()),
        }
    }
    // A parallel line misses the plane entirely.
    let above = line3([0.5, 0.5, 1.], [0.5, 0.5, 2.]);
    let report = intersections(&above, &surface, WORK).unwrap();
    assert!(report.roots.is_empty());
    assert!(report.unresolved.is_empty() || report.complete);
    // Refusals: periodic surface, non-3D curve and zero budget.
    let mut periodic = surface.clone();
    periodic.periodic_u = true;
    assert!(intersections(&crossing, &periodic, WORK).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(intersections(&planar, &surface, WORK).is_err());
    assert!(intersections(&crossing, &surface, 0).is_err());
}
