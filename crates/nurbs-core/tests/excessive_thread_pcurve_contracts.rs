//! Excessively redundant contracts for exact thread-pcurve materialization
//! from affine clipping recipes and the trim-candidate pcurve reconstruction.

use nurbs_core::construct::curves::thread::{
    ExactUvVertex, Spec, pcurve_from_exact_vertices, trim_candidates,
};

#[test]
fn exact_recipes_materialize_a_degree_one_pcurve() {
    // z = u + v rectangle clip; a trapezoid that crosses two rectangle edges.
    let vertices = [
        ExactUvVertex::Corner { corner: 0 },
        ExactUvVertex::EdgePlane {
            edge: 0,
            z_limit: 0.5,
        },
        ExactUvVertex::Corner { corner: 2 },
        ExactUvVertex::EdgePlane {
            edge: 3,
            z_limit: 0.5,
        },
    ];
    let approximation = pcurve_from_exact_vertices(&vertices, [0., 1., 1.], 1e-9).unwrap();
    let curve = &approximation.curve;
    curve.validate().unwrap();
    assert_eq!(curve.degree, 1);
    assert_eq!(curve.control_points[0].len(), 2);
    assert!(approximation.max_uv_deviation_upper_bound >= 0.);
    assert!(approximation.max_uv_deviation_upper_bound <= 1e-9);
    assert_eq!(approximation.vertex_enclosures.len(), vertices.len());
    for bounds in &approximation.vertex_enclosures {
        for axis in bounds {
            assert!(axis[0] <= axis[1]);
        }
    }
    // A triangle of corners is also accepted.
    let triangle = [
        ExactUvVertex::Corner { corner: 0 },
        ExactUvVertex::Corner { corner: 1 },
        ExactUvVertex::Corner { corner: 2 },
    ];
    let approximation = pcurve_from_exact_vertices(&triangle, [0., 1., 1.], 1e-9).unwrap();
    approximation.curve.validate().unwrap();
    // Refusals: too few vertices, invalid corner/edge, clipped beyond the edge,
    // invalid affine coefficients and non-positive error.
    let too_few = [
        ExactUvVertex::Corner { corner: 0 },
        ExactUvVertex::Corner { corner: 1 },
    ];
    assert!(pcurve_from_exact_vertices(&too_few, [0., 1., 1.], 1e-9).is_err());
    assert!(
        pcurve_from_exact_vertices(
            &[
                ExactUvVertex::Corner { corner: 0 },
                ExactUvVertex::Corner { corner: 4 },
                ExactUvVertex::Corner { corner: 2 },
            ],
            [0., 1., 1.],
            1e-9
        )
        .is_err()
    );
    assert!(
        pcurve_from_exact_vertices(
            &[
                ExactUvVertex::Corner { corner: 0 },
                ExactUvVertex::EdgePlane {
                    edge: 4,
                    z_limit: 0.5
                },
                ExactUvVertex::Corner { corner: 2 },
            ],
            [0., 1., 1.],
            1e-9
        )
        .is_err()
    );
    assert!(
        pcurve_from_exact_vertices(
            &[
                ExactUvVertex::Corner { corner: 0 },
                ExactUvVertex::EdgePlane {
                    edge: 0,
                    z_limit: 2.0
                },
                ExactUvVertex::Corner { corner: 2 },
            ],
            [0., 1., 1.],
            1e-9
        )
        .is_err()
    );
    assert!(pcurve_from_exact_vertices(&vertices, [0., 0., 1.], 1e-9).is_err());
    assert!(pcurve_from_exact_vertices(&vertices, [0., 1., 1.], 0.).is_err());
}

#[test]
fn trim_candidate_recipes_reconstruct_without_observed_polygons() {
    let candidates = trim_candidates(Spec::default(), [-0.05, 0.05], 1e-3).unwrap();
    assert!(!candidates.candidates.is_empty() || !candidates.unresolved.is_empty());
    for candidate in candidates.candidates.iter().take(4) {
        let pcurve = candidate.pcurve(1e-6).unwrap();
        pcurve.curve.validate().unwrap();
        assert!(pcurve.max_uv_deviation_upper_bound >= 0.);
        assert_eq!(
            pcurve.vertex_enclosures.len(),
            candidate.exact_uv_vertices.len()
        );
        assert!(candidate.within_axial_tolerance);
        assert!(candidate.affine_z_error_upper_bound.is_finite());
        assert!(candidate.retained_z_bounds[0] <= candidate.retained_z_bounds[1]);
    }
    // Invalid trim requests are refused before construction.
    assert!(trim_candidates(Spec::default(), [0.05, -0.05], 1e-3).is_err());
    assert!(trim_candidates(Spec::default(), [-0.05, 0.05], 0.).is_err());
}
