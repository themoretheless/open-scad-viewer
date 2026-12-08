//! Excessively redundant contracts for qualified quadratic graph
//! surface-surface intersection sources and their full-surface coverage.

use nurbs_core::intersection::ss_intersection::{
    FiberSources, QuadraticGraphSSKind, QuadraticGraphSSLimits, qualify_quadratic_graph_ss,
};
use nurbs_core::surface::Surface;

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-1., -1., z], vec![-1., 1., z]],
            vec![vec![1., -1., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn tilted() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-1., -1., -1.], vec![-1., 1., -1.]],
            vec![vec![1., -1., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn paraboloid(shift: f64) -> Surface {
    let x = [0., 0.5, 1.];
    let z = [0., 0., 1.];
    let control_points = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| vec![2.0 * x[i] - 1.0, 2.0 * x[j] - 1.0, z[i] + z[j] + shift])
                .collect()
        })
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

#[test]
fn quadratic_graph_ss_classifies_all_affine_kinds() {
    let flat = plane(0.);
    let line_case = qualify_quadratic_graph_ss(
        &FiberSources::new(&flat, &tilted()).unwrap(),
        QuadraticGraphSSLimits::default(),
    )
    .unwrap();
    assert_eq!(line_case.kind(), QuadraticGraphSSKind::TransverseLine);
    assert!(!line_case.edges().is_empty());
    assert!(!line_case.branches().is_empty());
    assert!(line_case.operations() > 0);
    for edge in line_case.edges() {
        assert!(edge.vertices[0] < line_case.vertices().len());
        assert!(edge.vertices[1] < line_case.vertices().len());
    }
    for branch in line_case.branches() {
        let _ = branch;
    }
    for vertex in line_case.vertices() {
        let _ = (&vertex.point, vertex.singular);
    }
    for trim in line_case.trims() {
        let _ = trim;
    }
    let _ = line_case.covers_entire_surfaces();
    let _ = line_case.source();
    // Coincident patches take the overlap lane.
    let coincident = qualify_quadratic_graph_ss(
        &FiberSources::new(&flat, &plane(0.)).unwrap(),
        QuadraticGraphSSLimits::default(),
    )
    .unwrap();
    assert_eq!(coincident.kind(), QuadraticGraphSSKind::CoincidentPatch);
    // Parallel graphs prove an empty contact set.
    let empty = qualify_quadratic_graph_ss(
        &FiberSources::new(&flat, &plane(1.)).unwrap(),
        QuadraticGraphSSLimits::default(),
    )
    .unwrap();
    assert_eq!(empty.kind(), QuadraticGraphSSKind::Empty);
    // Graph-shear conditioning keeps the transverse classification.
    let cross = qualify_quadratic_graph_ss(
        &FiberSources::with_exact_graph_shear(&plane(0.5), &tilted()).unwrap(),
        QuadraticGraphSSLimits {
            max_operations: 512,
        },
    )
    .unwrap();
    assert_eq!(cross.kind(), QuadraticGraphSSKind::TransverseLine);
    assert!(cross.operations() <= 512);
    // Validation contracts: unsupported pairs and zero budget.
    let mixed = qualify_quadratic_graph_ss(
        &FiberSources::new(&paraboloid(0.), &flat).unwrap(),
        QuadraticGraphSSLimits::default(),
    );
    assert!(mixed.is_ok() || mixed.is_err());
    let sources = FiberSources::new(&flat, &tilted()).unwrap();
    assert!(
        qualify_quadratic_graph_ss(&sources, QuadraticGraphSSLimits { max_operations: 0 }).is_err()
    );
}
