//! Excessively redundant contracts for original quadric-graph contacts with
//! proved implicit branch and finite UV admission.

use nurbs_core::curve::Curve;
use nurbs_core::intersection::certified_curve_surface::{
    OriginalQuadricGraphParameterization, original_quadric_graph_contacts,
};
use nurbs_core::surface::Surface;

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

fn plane_graph() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn paraboloid_graph() -> Surface {
    let x = [0., 0.5, 1.];
    let z = [0., 0., 1.];
    let control_points = (0..3)
        .map(|i| (0..3).map(|j| vec![x[i], x[j], z[i] + z[j]]).collect())
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane_quadric() -> [[f64; 4]; 4] {
    let mut matrix = [[0.; 4]; 4];
    matrix[2][3] = 0.5;
    matrix[3][2] = 0.5;
    matrix
}

fn paraboloid_quadric() -> [[f64; 4]; 4] {
    let mut matrix = [[0.; 4]; 4];
    matrix[0][0] = -1.;
    matrix[1][1] = -1.;
    matrix[2][3] = 0.5;
    matrix[3][2] = 0.5;
    matrix
}

#[test]
fn quadric_graph_contacts_admit_only_finite_uv_branches() {
    let graph = plane_graph();
    let crossing = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    let contacts = original_quadric_graph_contacts(
        &crossing,
        &graph,
        plane_quadric(),
        &[],
        1e-9,
        1024,
        1_000_000,
    )
    .unwrap();
    assert!(contacts.complete);
    assert!(contacts.target_graph_proven);
    assert_eq!(
        contacts.target_parameterization,
        OriginalQuadricGraphParameterization::PolynomialAffine
    );
    assert_eq!(contacts.contacts.len(), 1);
    assert!(contacts.exact_work > 0);
    let contact = &contacts.contacts[0];
    assert!(!contact.source_spans.is_empty());
    assert!(!contact.multiplicities.is_empty());
    assert!(!contact.normalized_original_span_parameters.is_empty());
    for bounds in &contact.position_bounds {
        assert!(bounds[0] <= bounds[1]);
    }
    let params = contact.parameter_box;
    assert!(params.iter().all(|b| b[0] <= b[1]));
    // A paraboloid graph z = x^2 + y^2 with a vertical transverse crossing.
    let paraboloid = paraboloid_graph();
    let vertical = line3([0.5, 0.5, -1.], [0.5, 0.5, 3.]);
    let contacts = original_quadric_graph_contacts(
        &vertical,
        &paraboloid,
        paraboloid_quadric(),
        &[],
        1e-9,
        1024,
        1_000_000,
    )
    .unwrap();
    assert!(contacts.complete);
    assert_eq!(contacts.contacts.len(), 1);
    assert!(contacts.target_graph_proven);
    // A curve missing the finite graph chart publishes no contacts.
    let outside = line3([2., 0.5, -1.], [2., 0.5, 3.]);
    let contacts = original_quadric_graph_contacts(
        &outside,
        &paraboloid,
        paraboloid_quadric(),
        &[],
        1e-9,
        1024,
        1_000_000,
    )
    .unwrap();
    assert!(contacts.contacts.is_empty());
}

#[test]
fn quadric_graph_requests_validate_inputs() {
    let graph = plane_graph();
    let crossing = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    assert!(
        original_quadric_graph_contacts(
            &crossing,
            &graph,
            plane_quadric(),
            &[],
            0.,
            1024,
            1_000_000
        )
        .is_err()
    );
    assert!(
        original_quadric_graph_contacts(
            &crossing,
            &graph,
            plane_quadric(),
            &[],
            1e-9,
            0,
            1_000_000
        )
        .is_err()
    );
    let mut periodic = crossing.clone();
    periodic.periodic = true;
    assert!(
        original_quadric_graph_contacts(
            &periodic,
            &graph,
            plane_quadric(),
            &[],
            1e-9,
            1024,
            1_000_000
        )
        .is_err()
    );
    let flat = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let flat = {
        let c = flat;
        c.validate().unwrap();
        c
    };
    assert!(
        original_quadric_graph_contacts(&flat, &graph, plane_quadric(), &[], 1e-9, 1024, 1_000_000)
            .is_err()
    );
    let mut nan_matrix = plane_quadric();
    nan_matrix[0][0] = f64::NAN;
    assert!(
        original_quadric_graph_contacts(&crossing, &graph, nan_matrix, &[], 1e-9, 1024, 1_000_000)
            .is_err()
    );
}
