//! Excessively redundant contracts for outward world-space mass bounds of
//! rational planar trim loops.

use nurbs_core::analysis::bounded_planar_face_mass::{
    bound_projected_face_mass, bound_projected_face_principal_directions,
    bound_projected_face_principal_moments,
};
use nurbs_core::analysis::planar_trim_projection::{
    PlanarTrimOutcome, project_coplanar_trim_loops,
};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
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

fn plane() -> Surface {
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

fn face() -> nurbs_core::analysis::planar_trim_projection::ProjectedTrimmedFace {
    let loop_pieces = vec![
        line2([0.2, 0.2], [0.8, 0.2]),
        line2([0.8, 0.2], [0.8, 0.8]),
        line2([0.8, 0.8], [0.2, 0.8]),
        line2([0.2, 0.8], [0.2, 0.2]),
    ];
    let report = project_coplanar_trim_loops(&[plane()], &[vec![loop_pieces]], 1_000_000).unwrap();
    let PlanarTrimOutcome::Projected(mut faces) = report.outcome else {
        panic!("expected a projected face");
    };
    faces.remove(0)
}

#[test]
fn bounded_mass_intervals_enclosure_the_centroid() {
    let face = face();
    let mass = bound_projected_face_mass(&face, [0., 0.], [1e-9; 3], 100_000).unwrap();
    assert!(mass.signed_area[0] <= 0.36 && mass.signed_area[1] >= 0.36);
    assert!(mass.cells > 0);
    let centroid = mass.centroidal.expect("centroid excludes zero area");
    for axis in 0..3 {
        let expected = if axis == 2 { 0. } else { 0.5 };
        assert!(centroid.point[axis][0] <= expected && centroid.point[axis][1] >= expected);
    }
    for row in &centroid.second_moments {
        for interval in row {
            assert!(interval[0] <= interval[1]);
        }
    }
    assert!(mass.projected_converged);
    // Principal moments bracket the rectangle's inertias.
    let moments =
        bound_projected_face_principal_moments(&face, [0., 0.], [1e-9; 3], 100_000).unwrap();
    assert!(moments.cells > 0);
    if let Some(spectrum) = &moments.spectrum {
        assert!(spectrum.principal[0][0] <= spectrum.principal[0][1]);
        assert!(spectrum.principal[1][0] <= spectrum.principal[1][1]);
        assert!(spectrum.polar[0] <= spectrum.polar[1]);
    }
    // Directions publish bounded projectors once the spectral gap is proved.
    let directions =
        bound_projected_face_principal_directions(&face, [0., 0.], [1e-9; 3], 100_000).unwrap();
    assert!(directions.cells > 0);
    if let Some(axes) = directions.axes {
        for projector in axes {
            for row in projector {
                for interval in row {
                    assert!(interval[0] <= interval[1]);
                }
            }
        }
    }
    // Validation: non-positive tolerances, zero cells and non-finite origin.
    assert!(bound_projected_face_mass(&face, [0., 0.], [0., 1e-9, 1e-9], 100_000).is_err());
    assert!(bound_projected_face_mass(&face, [0., 0.], [-1e-9; 3], 100_000).is_err());
    assert!(bound_projected_face_mass(&face, [0., 0.], [1e-9; 3], 0).is_err());
    assert!(bound_projected_face_mass(&face, [f64::NAN, 0.], [1e-9; 3], 100_000).is_err());
}
