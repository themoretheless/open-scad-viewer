//! Redundant analysis, transform and validation contracts.
//!
//! These tests deliberately attack the model from several directions at once:
//! Green-quadrature mass properties, continuous boundary/volume admission,
//! ray material lengths and raw topology validation. A wrong shared assumption
//! in one helper should be contradicted by at least one independent path.

use brep_core::analysis::mass_properties;
use brep_core::body_analysis::volume_validity;
use brep_core::closed_solid;
use brep_core::operation_contracts::euler_poincare;
use brep_core::{Model, analytic, cuboid, transform};

fn volume(model: &Model) -> f64 {
    mass_properties(model, 1e-7, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn assert_relative(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let error = if expected.abs() <= 1e-9 {
        (actual - expected).abs()
    } else {
        (actual - expected).abs() / expected.abs()
    };
    assert!(
        error <= tolerance,
        "{what}: actual={actual} expected={expected} error={error}"
    );
}

fn limits() -> volume_validity::Limits {
    volume_validity::Limits {
        boundary: brep_core::boundary_embedding::Limits {
            exact_work: 1_000_000,
            trim_pairs: 10_000,
            trim_cells: 100_000,
            trim_domain_cells: 1_000_000,
            spans: 1_000,
            contacts: brep_core::face_contacts::Limits {
                pairs: 10_000,
                cells: 100_000,
                domain_cells: 1_000_000,
                cells_per_pair: 1_000,
                domain_cells_per_pair: 10_000,
            },
        },
        nesting_pairs: 100,
        nesting_cells: 100_000,
        nesting_domain_cells: 1_000_000,
        orientation_cells: 100_000,
        orientation_domain_cells: 1_000_000,
        orientation_spans: 100,
    }
}

fn translated(model: &Model, offset: [f64; 3]) -> Model {
    transform::affine(
        model,
        [
            [1., 0., 0., offset[0]],
            [0., 1., 0., offset[1]],
            [0., 0., 1., offset[2]],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

fn rotated_z(model: &Model, angle: f64) -> Model {
    let (sin, cos) = angle.sin_cos();
    transform::affine(
        model,
        [
            [cos, -sin, 0., 0.],
            [sin, cos, 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

fn scaled(model: &Model, factor: f64) -> Model {
    transform::affine(
        model,
        [
            [factor, 0., 0., 0.],
            [0., factor, 0., 0.],
            [0., 0., factor, 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

#[test]
fn rigid_translation_and_rotation_preserve_measure_and_topology() {
    for source in [
        cuboid([-1., -2., -3.], [2., 3., 4.]).unwrap(),
        analytic::cylinder(2., 5.).unwrap(),
        analytic::sphere_exact(1.75).unwrap(),
    ] {
        let base = mass_properties(&source, 1e-7, 2_000_000).unwrap();
        let offset = [7.5, -3.25, 11.];
        for transformed in [
            translated(&source, offset),
            rotated_z(&source, 0.37),
            translated(&rotated_z(&source, 0.37), offset),
        ] {
            let measured = mass_properties(&transformed, 1e-7, 2_000_000).unwrap();
            assert_relative(
                measured.signed_volume_mm3,
                base.signed_volume_mm3,
                1e-7,
                "rigid volume",
            );
            assert_relative(
                measured.surface_area_mm2,
                base.surface_area_mm2,
                1e-7,
                "rigid area",
            );
            assert_eq!(
                (transformed.vertices.len(), transformed.faces.len()),
                (source.vertices.len(), source.faces.len())
            );
            assert_eq!(
                euler_poincare(&transformed),
                euler_poincare(&source),
                "rigid Euler-Poincare"
            );
            validated(&transformed);
        }
    }
}

fn validated(model: &Model) {
    model.validate().unwrap();
}

#[test]
fn uniform_scaling_obeys_cubic_and_quadratic_measure_laws() {
    let source = analytic::cylinder(1.5, 4.).unwrap();
    let base = mass_properties(&source, 1e-7, 2_000_000).unwrap();
    for factor in [0.25, 0.5, 2., 7.5] {
        let model = scaled(&source, factor);
        let measured = mass_properties(&model, 1e-7, 2_000_000).unwrap();
        assert_relative(
            measured.signed_volume_mm3,
            base.signed_volume_mm3 * factor.powi(3),
            1e-6,
            "scaled volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            base.surface_area_mm2 * factor.powi(2),
            1e-6,
            "scaled area",
        );
        for axis in 0..3 {
            assert_relative(
                measured.centroid[axis],
                base.centroid[axis] * factor,
                1e-6,
                "scaled centroid",
            );
        }
        // Cylinder with r=1.5,h=4: centre of mass is on the axis at h/2;
        // scaling must put it at factor*h/2.
        assert_relative(measured.centroid[2], factor * 2., 1e-6, "scaled z");
        validated(&model);
    }
}

#[test]
fn singular_or_nonfinite_transforms_refuse_atomically() {
    let source = cuboid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let before = format!("{source:?}");
    let identity = [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    let failures = [
        // collapsed x axis
        [
            [0., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
        // all-zero matrix
        [[0.; 4]; 4],
        // non-finite translation
        [
            [1., 0., 0., f64::NAN],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
        // non-affine bottom row
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [1., 0., 0., 1.],
        ],
    ];
    for matrix in failures {
        assert!(transform::affine(&source, matrix).is_err(), "{matrix:?}");
        assert_eq!(format!("{source:?}"), before);
    }
    let identity_transform = transform::affine(&source, identity).unwrap();
    assert_relative(volume(&identity_transform), 24., 1e-9, "identity volume");
}

#[test]
fn validation_rejects_corrupted_incidence_and_geometry_without_panicking() {
    let base = cuboid([0., 0., 0.], [2., 3., 4.]).unwrap();
    type Corruption<'a> = (&'a str, Box<dyn Fn(&mut Model)>);
    let mut corruptions: Vec<Corruption<'_>> = Vec::new();
    corruptions.push((
        "nonfinite-vertex",
        Box::new(|m| m.vertices[0].point[0] = f64::NAN),
    ));
    corruptions.push((
        "dangling-face-loop",
        Box::new(|m| m.faces[0].outer = usize::MAX),
    ));
    corruptions.push((
        "dangling-coedge-edge",
        Box::new(|m| m.loops[0].coedges[0].edge = usize::MAX),
    ));
    corruptions.push((
        "dangling-body-shell",
        Box::new(|m| m.bodies[0].outer_shell = usize::MAX),
    ));
    corruptions.push((
        "missing-shell-face",
        Box::new(|m| {
            m.shells[0].faces.pop();
        }),
    ));
    corruptions.push((
        "reversed-coedge",
        Box::new(|m| {
            m.loops[0].coedges[0].reversed = !m.loops[0].coedges[0].reversed;
        }),
    ));
    corruptions.push((
        "zero-curve-weight",
        Box::new(|m| m.edges[0].curve.weights[0] = 0.),
    ));
    corruptions.push(("negative-tolerance", Box::new(|m| m.tolerance_mm = -1.)));
    corruptions.push((
        "extra-coedge-use",
        Box::new(|m| {
            let duplicate = m.loops[0].coedges[0].clone();
            m.loops[0].coedges.push(duplicate);
        }),
    ));

    for (name, corrupt) in corruptions {
        let mut model = base.clone();
        corrupt(&mut model);
        let result = model.validate();
        assert!(result.is_err(), "{name}: corrupted model validated");
    }

    // The untouched source remains valid after every refused candidate.
    base.validate().unwrap();
}

#[test]
fn empty_model_has_consistent_contracts() {
    let empty = Model::empty(1e-7).unwrap();
    assert!(empty.is_empty());
    assert!(empty.validate().is_ok());
    let report = empty.validate().unwrap();
    assert_eq!(
        (
            report.vertex_count,
            report.edge_count,
            report.face_count,
            report.body_count
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(euler_poincare(&empty), 0);
    assert!(mass_properties(&empty, 1e-7, 1_000).is_err());
    assert!(Model::empty(f64::NAN).is_err());
    assert!(Model::empty(-1.).is_err());
}

#[test]
fn mass_properties_refuses_out_of_range_options_and_open_surfaces() {
    let solid = cuboid([0., 0., 0.], [2., 2., 2.]).unwrap();
    for (tolerance, budget) in [
        (1e-11, 1_000),
        (1e-2, 1_000),
        (1e-7, 99),
        (1e-7, 20_000_001),
        (f64::NAN, 1_000),
    ] {
        let error = mass_properties(&solid, tolerance, budget).unwrap_err();
        assert_eq!(error.code, "BREP_INVALID_ANALYSIS_OPTIONS");
    }
    let mut sheet = solid.clone();
    sheet.bodies.clear();
    for shell in &mut sheet.shells {
        shell.closed = false;
    }
    sheet.rebuild_topology_ids();
    let error = mass_properties(&sheet, 1e-7, 1_000).unwrap_err();
    assert_eq!(error.code, "BREP_UNSUPPORTED_OPERATION");
    assert!(mass_properties(&solid, 1e-7, 20_000_000).is_ok());
}

#[test]
fn loop_uv_wires_close_and_lift_to_the_authored_vertices() {
    for model in [
        cuboid([0., 0., 0.], [2., 3., 4.]).unwrap(),
        analytic::cylinder(2., 4.).unwrap(),
        analytic::sphere(2.).unwrap(),
        analytic::torus(4., 1.).unwrap(),
        analytic::tube(3., 1., 2.).unwrap(),
    ] {
        for face in &model.faces {
            for loop_index in std::iter::once(&face.outer).chain(&face.holes) {
                let loop_ = &model.loops[*loop_index];
                let uv = model.loop_uv(*loop_index, 8).unwrap();
                assert_eq!(uv.len(), loop_.coedges.len() * 8);
                for (slot, coedge) in loop_.coedges.iter().enumerate() {
                    let start = uv[slot * 8];
                    let end = uv[((slot + 1) * 8) % uv.len()];
                    let surface = &face.surface;
                    let p0 = surface.evaluate(start[0], start[1]).unwrap().point;
                    let p1 = surface.evaluate(end[0], end[1]).unwrap().point;
                    let edge = &model.edges[coedge.edge];
                    let expected0 =
                        model.vertices[edge.vertices[usize::from(coedge.reversed)]].point;
                    let expected1 =
                        model.vertices[edge.vertices[usize::from(!coedge.reversed)]].point;
                    for axis in 0..3 {
                        assert!(
                            (p0[axis] - expected0[axis]).abs() < 1e-6,
                            "loop start {loop_index} slot {slot} axis {axis}"
                        );
                        assert!(
                            (p1[axis] - expected1[axis]).abs() < 1e-6,
                            "loop end {loop_index} slot {slot} axis {axis}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn closed_solid_ray_lengths_enclose_analytic_chords() {
    let policy = closed_solid::AdmissionPolicy {
        tolerance_uv: 1e-7,
        max_linear_cells: 100_000,
        geometry: limits(),
    };
    let box_model = cuboid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let admission = closed_solid::qualify(box_model, policy).unwrap();
    assert!(
        admission.solid().is_some(),
        "{:?}",
        admission.geometry().proven
    );
    let solid = admission.solid().unwrap();
    let length = solid
        .ray_material_length_mm([-1., 1.5, 2.], [1., 0., 0.], 10., 200_000, 2_000_000)
        .unwrap();
    assert!(length[0] <= 2. && length[1] >= 2., "{length:?}");
    let error = solid
        .ray_material_length_mm([0., 0., 0.], [0., 0., 1.], -1., 100, 100)
        .unwrap_err();
    assert_eq!(error.code, "BREP_INVALID_INPUT");
}
