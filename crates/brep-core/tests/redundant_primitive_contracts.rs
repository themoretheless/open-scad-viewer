//! Deliberately redundant contract tests for the authored primitive library.
//!
//! Every assertion here is cross-checked against at least two independent
//! descriptions of the same solid: closed-form analytic formulas, topological
//! invariants (Euler characteristic / edge-use parity), a second surface-ray
//! implementation, and the Green-quadrature mass-property path. The point is
//! not to re-test a single implementation but to make a silent agreement
//! between helpers impossible.

use brep_core::analysis::mass_properties;
use brep_core::body_analysis::volume_validity;
use brep_core::operation_contracts::euler_poincare;
use brep_core::{
    Model, analytic, cuboid, extrude_polygon, extrude_polygon_with_holes, faceted_cylinder,
    ray_parity,
};
use brep_topology::explorer;
use std::f64::consts::{PI, TAU};

fn measured(model: &Model) -> brep_core::analysis::MassProperties {
    mass_properties(model, 1e-7, 2_000_000).unwrap()
}

fn volume_validity_limits() -> volume_validity::Limits {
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

fn ring_area(ring: &[[f64; 2]]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.
}

fn ring_centroid_x(ring: &[[f64; 2]]) -> f64 {
    let area = ring_area(ring);
    let moment = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| (a[0] + b[0]) * (a[0] * b[1] - b[0] * a[1]))
        .sum::<f64>();
    moment / (6. * area)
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

fn bounds(model: &Model) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for vertex in &model.vertices {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(vertex.point[axis]);
            hi[axis] = hi[axis].max(vertex.point[axis]);
        }
    }
    (lo, hi)
}

/// A closed orientable manifold shell must use every non-degenerate edge
/// exactly twice and no edge may be traversed in the same effective direction
/// by both uses.
fn assert_closed_manifold(model: &Model) {
    let report = model.validate().unwrap();
    assert!(report.topology_valid, "{report:?}");
    assert_eq!(report.boundary_edge_count, 0, "{report:?}");
    assert!(explorer::boundary_edges(&model.0).is_empty());
    assert!(explorer::non_manifold_edges(&model.0).is_empty());
    assert!(explorer::isolated_vertices(&model.0).is_empty());
    assert_eq!(explorer::connected_face_components(&model.0), 1);
    assert!(model.shells.iter().all(|shell| shell.closed));
    assert_eq!(model.bodies.len(), 1);

    let mut uses = vec![vec![]; model.edges.len()];
    for shell in &model.shells {
        for use_ in &shell.faces {
            let face = &model.faces[use_.face];
            for loop_ in std::iter::once(&face.outer).chain(&face.holes) {
                for coedge in &model.loops[*loop_].coedges {
                    uses[coedge.edge].push(coedge.reversed ^ use_.reversed);
                }
            }
        }
    }
    for (edge, directions) in uses.iter().enumerate() {
        if model.edges[edge].degenerate {
            continue;
        }
        assert_eq!(directions.len(), 2, "edge {edge} uses");
        assert_ne!(directions[0], directions[1], "edge {edge} orientation");
    }
}

#[test]
fn cuboid_matches_closed_form_volume_area_centroid_and_bounds() {
    for (min, max, centroid) in [
        ([0., 0., 0.], [1., 2., 3.], [0.5, 1., 1.5]),
        ([-4., -2., -1.], [4., 2., 1.], [0., 0., 0.]),
        ([10., -20., 5.], [11.5, -17., 5.25], [10.75, -18.5, 5.125]),
    ] {
        let model = cuboid(min, max).unwrap();
        let extent = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        let expected_volume = extent[0] * extent[1] * extent[2];
        let expected_area =
            2. * (extent[0] * extent[1] + extent[1] * extent[2] + extent[2] * extent[0]);
        let measured = measured(&model);
        assert_relative(measured.signed_volume_mm3, expected_volume, 1e-9, "volume");
        assert_relative(measured.surface_area_mm2, expected_area, 1e-9, "area");
        for axis in 0..3 {
            assert_relative(measured.centroid[axis], centroid[axis], 1e-9, "centroid");
        }
        assert_eq!(bounds(&model), (min, max));
        assert_eq!(
            (model.vertices.len(), model.edges.len(), model.faces.len()),
            (8, 12, 6)
        );
        assert_eq!(euler_poincare(&model), 0);
        assert_closed_manifold(&model);
    }
}

#[test]
fn revolution_primitives_match_independent_closed_forms() {
    struct Case {
        name: &'static str,
        model: Model,
        volume: f64,
        area: f64,
        centroid_z: f64,
        genus: i64,
    }

    let radius = 2.5;
    let height: f64 = 7.;
    let bottom = 3.;
    let top = 1.25;
    let slant = (height * height + (bottom - top) * (bottom - top)).sqrt();
    let tube_outer = 4.;
    let tube_inner = 2.5;
    let sphere_radius = 2.25;
    let torus_major = 5.;
    let torus_minor = 1.25;
    // A rectangular (radius,z) profile revolved through a full turn is an
    // annular cylinder: pi * (r_outer^2 - r_inner^2) * height.
    let annulus_outer = 3.;
    let annulus_inner = 1.;
    let annulus_height = 4.;
    let cases = [
        Case {
            name: "cylinder",
            model: analytic::cylinder(radius, height).unwrap(),
            volume: PI * radius * radius * height,
            area: TAU * radius * height + 2. * PI * radius * radius,
            centroid_z: height / 2.,
            genus: 0,
        },
        Case {
            name: "frustum",
            model: analytic::frustum(bottom, top, height).unwrap(),
            volume: PI * height / 3. * (bottom * bottom + bottom * top + top * top),
            area: PI * (bottom * bottom + top * top) + PI * (bottom + top) * slant,
            centroid_z: height * (bottom * bottom + 2. * bottom * top + 3. * top * top)
                / (4. * (bottom * bottom + bottom * top + top * top)),
            genus: 0,
        },
        Case {
            name: "tube",
            model: analytic::tube(tube_outer, tube_inner, height).unwrap(),
            volume: PI * (tube_outer * tube_outer - tube_inner * tube_inner) * height,
            area: 2. * PI * (tube_outer * tube_outer - tube_inner * tube_inner)
                + TAU * (tube_outer + tube_inner) * height,
            centroid_z: height / 2.,
            genus: 1,
        },
        Case {
            name: "sphere",
            model: analytic::sphere(sphere_radius).unwrap(),
            volume: 4. / 3. * PI * sphere_radius.powi(3),
            area: 4. * PI * sphere_radius * sphere_radius,
            centroid_z: 0.,
            genus: 0,
        },
        Case {
            name: "torus",
            model: analytic::torus(torus_major, torus_minor).unwrap(),
            volume: 2. * PI * PI * torus_major * torus_minor * torus_minor,
            area: 4. * PI * PI * torus_major * torus_minor,
            centroid_z: 0.,
            genus: 1,
        },
        Case {
            name: "revolve-annulus",
            model: analytic::revolve(&[
                [annulus_inner, 0.],
                [annulus_outer, 0.],
                [annulus_outer, annulus_height],
                [annulus_inner, annulus_height],
            ])
            .unwrap(),
            volume: PI
                * (annulus_outer * annulus_outer - annulus_inner * annulus_inner)
                * annulus_height,
            area: 2. * PI * (annulus_outer * annulus_outer - annulus_inner * annulus_inner)
                + TAU * (annulus_outer + annulus_inner) * annulus_height,
            centroid_z: annulus_height / 2.,
            genus: 1,
        },
    ];

    for case in cases {
        let measured = measured(&case.model);
        assert_relative(measured.signed_volume_mm3, case.volume, 1e-6, case.name);
        assert_relative(measured.surface_area_mm2, case.area, 1e-6, case.name);
        assert_relative(measured.centroid[2], case.centroid_z, 1e-6, case.name);
        assert!(measured.centroid[0].abs() < 1e-9, "{}", case.name);
        assert!(measured.centroid[1].abs() < 1e-9, "{}", case.name);
        assert_closed_manifold(&case.model);
        assert_eq!(
            explorer::genus(&case.model.0),
            case.genus,
            "{} genus",
            case.name
        );
        assert_eq!(
            euler_poincare(&case.model),
            -2 * case.genus,
            "{} Euler-Poincare",
            case.name
        );
    }
}

#[test]
fn extruded_polygon_with_holes_matches_shoelace_and_perimeter_oracles() {
    // Concave L-shaped outer contour and one circular-square hole.
    let outer = [[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]];
    let hole = vec![[0.5, 0.5], [0.5, 1.5], [1.5, 1.5], [1.5, 0.5]];
    let z_min = -1.;
    let z_max = 3.;
    let height = z_max - z_min;
    let ring_perimeter = |ring: &[[f64; 2]]| {
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
            .sum::<f64>()
    };
    let area = ring_area(&outer).abs() - ring_area(&hole).abs();
    let perimeter = ring_perimeter(&outer) + ring_perimeter(&hole);
    let model =
        extrude_polygon_with_holes(&outer, std::slice::from_ref(&hole), z_min, z_max).unwrap();
    let measured = measured(&model);
    assert_relative(measured.signed_volume_mm3, area * height, 1e-9, "volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * area + perimeter * height,
        1e-9,
        "area",
    );
    assert_relative(measured.centroid[2], (z_min + z_max) / 2., 1e-9, "z");
    assert_relative(
        measured.centroid[0],
        // First moment of the L minus the hole.
        (ring_area(&outer).abs() * ring_centroid_x(&outer).abs()
            - ring_area(&hole).abs() * ring_centroid_x(&hole).abs())
            / area,
        1e-9,
        "x",
    );
    assert_eq!(model.faces.len(), 2 + outer.len() + hole.len());
    assert_eq!(
        model
            .faces
            .iter()
            .map(|face| face.holes.len())
            .sum::<usize>(),
        2
    );
    assert_eq!(euler_poincare(&model), -2);
    assert_eq!(explorer::genus(&model.0), 1);
    assert_closed_manifold(&model);
}

#[test]
fn faceted_prism_volume_and_topology_agree_with_the_polygon_oracle() {
    for segments in [3usize, 5, 12, 64] {
        let radius = 2.;
        let height = 3.;
        let model = faceted_cylinder(radius, height, segments).unwrap();
        let polygon_area = segments as f64 / 2. * radius * radius * (TAU / segments as f64).sin();
        let measured = measured(&model);
        assert_relative(
            measured.signed_volume_mm3,
            polygon_area * height,
            1e-9,
            "volume",
        );
        assert_closed_manifold(&model);
        assert_eq!(euler_poincare(&model), 0);
        assert_eq!(model.faces.len(), 2 + segments);
    }
}

#[test]
fn surface_rays_cross_primitives_at_analytically_expected_parameters() {
    // A generic ray avoids the authored seams, so every crossing must be
    // isolated and independently satisfy the primitive's implicit equation.
    let crossings = |model: &Model, origin: [f64; 3], direction: [f64; 3]| {
        let report =
            ray_parity::classify_ray(model, origin, direction, 1e-7, 200_000, 2_000_000).unwrap();
        assert!(report.unresolved.is_empty(), "{report:?}");
        assert_eq!(report.parity, Some(false), "{report:?}");
        let mut parameters: Vec<f64> = report
            .crossings
            .iter()
            .map(|crossing| (crossing.parameter[0] + crossing.parameter[1]) / 2.)
            .collect();
        parameters.sort_by(f64::total_cmp);
        parameters
    };
    let on_ray = |origin: [f64; 3], direction: [f64; 3], t: f64| {
        [
            origin[0] + t * direction[0],
            origin[1] + t * direction[1],
            origin[2] + t * direction[2],
        ]
    };

    let box_model = cuboid([0., 0., 0.], [1., 2., 3.]).unwrap();
    let box_parameters = crossings(&box_model, [-1., 0.37, 0.71], [1., 0., 0.]);
    assert_eq!(box_parameters.len(), 2);
    assert!((box_parameters[0] - 1.).abs() < 1e-7);
    assert!((box_parameters[1] - 2.).abs() < 1e-7);

    let sphere_model = analytic::sphere(2.).unwrap();
    let sphere_origin = [-3., 0.37, 0.21];
    let sphere_parameters = crossings(&sphere_model, sphere_origin, [1., 0., 0.]);
    assert_eq!(sphere_parameters.len(), 2);
    for t in &sphere_parameters {
        let point = on_ray(sphere_origin, [1., 0., 0.], *t);
        let radius = point.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!((radius - 2.).abs() < 1e-6, "{point:?} radius={radius}");
    }

    let torus_model = analytic::torus(5., 1.).unwrap();
    let torus_origin = [-10., 0.37, 0.21];
    let torus_parameters = crossings(&torus_model, torus_origin, [1., 0., 0.]);
    assert_eq!(torus_parameters.len(), 4);
    for t in &torus_parameters {
        let point = on_ray(torus_origin, [1., 0., 0.], *t);
        let radial = point[0].hypot(point[1]);
        let residual = (radial - 5.).powi(2) + point[2].powi(2) - 1.;
        assert!(residual.abs() < 1e-5, "{point:?} residual={residual}");
    }

    let cylinder_model = analytic::cylinder(2., 3.).unwrap();
    let cylinder_parameters = crossings(&cylinder_model, [0.37, 0.21, -2.], [0., 0., 1.]);
    assert_eq!(cylinder_parameters.len(), 2);
    assert!((cylinder_parameters[0] - 2.).abs() < 1e-6);
    assert!((cylinder_parameters[1] - 5.).abs() < 1e-6);

    let tube_model = analytic::tube(3., 1., 2.).unwrap();
    let tube_parameters = crossings(&tube_model, [2., 0.13, -1.], [0., 0., 1.]);
    assert_eq!(tube_parameters.len(), 2);
    assert!((tube_parameters[0] - 1.).abs() < 1e-6);
    assert!((tube_parameters[1] - 3.).abs() < 1e-6);
}

#[test]
fn point_parity_matches_known_material_and_void_locations() {
    let box_model = cuboid([0., 0., 0.], [2., 2., 2.]).unwrap();
    for (point, inside) in [
        ([1., 1., 1.], true),
        ([-0.5, 1., 1.], false),
        ([2.5, 1., 1.], false),
        ([1., 1., 1.5], true),
    ] {
        let report = ray_parity::classify_point(
            &box_model,
            point,
            &[[1., 0.3, 0.17], [0.2, 1., 0.31], [0.11, 0.29, 1.]],
            1e-7,
            100_000,
            1_000_000,
        )
        .unwrap();
        assert_eq!(report.parity, Some(inside), "{point:?} {report:?}");
    }

    let torus_model = analytic::torus(4., 1.).unwrap();
    for (point, inside) in [
        ([4.2, 0.3, 0.1], true),
        ([0.3, 4.1, -0.1], true),
        ([0., 0., 0.5], false),
        ([2.8, 0.2, 0.1], false),
        ([4., 0., 1.5], false),
    ] {
        let report = ray_parity::classify_point(
            &torus_model,
            point,
            &[[1., 0.31, 0.17], [0.23, 1., 0.29], [0.19, 0.11, 1.]],
            1e-7,
            200_000,
            2_000_000,
        )
        .unwrap();
        assert_eq!(report.parity, Some(inside), "{point:?} {report:?}");
    }
}

#[test]
fn volume_validity_and_mass_properties_agree_on_closed_primitives() {
    // Two independent admissions of the same authored boundary: the sampled
    // Green quadrature used by mass properties and the continuous boundary /
    // nesting / orientation proof in volume_validity. Neither implies the
    // other at compile time.
    let limits = volume_validity_limits();
    for model in [
        cuboid([0., 0., 0.], [2., 3., 4.]).unwrap(),
        analytic::cylinder(2., 4.).unwrap(),
        analytic::sphere_exact(2.).unwrap(),
    ] {
        let report = volume_validity::inspect(&model, 1e-8, limits).unwrap();
        assert!(report.proven, "volume validity not proven");
        let mass = measured(&model);
        assert!(mass.signed_volume_mm3 > 0.);
        assert!(mass.volume_error_estimate_mm3 < mass.signed_volume_mm3);
    }
}

#[test]
fn invalid_sizes_and_degenerate_inputs_are_refused_without_partial_models() {
    let failures: Vec<(&str, Result<Model, nurbs_core::Error>)> = vec![
        ("cuboid-inverted", cuboid([1., 0., 0.], [0., 1., 1.])),
        ("cuboid-nan", cuboid([0., 0., 0.], [f64::NAN, 1., 1.])),
        ("cylinder-zero", analytic::cylinder(0., 1.)),
        ("cylinder-negative-height", analytic::cylinder(1., -1.)),
        ("frustum-both-zero", analytic::frustum(0., 0., 1.)),
        ("tube-wall", analytic::tube(1., 0.999999, 1.)),
        ("sphere-zero", analytic::sphere(0.)),
        ("torus-horn", analytic::torus(1., 1.)),
        ("faceted-cylinder-segments", faceted_cylinder(1., 1., 2)),
        (
            "extrude-open",
            extrude_polygon(&[[0., 0.], [1., 0.]], 0., 1.),
        ),
        (
            "extrude-clockwise",
            extrude_polygon(&[[0., 0.], [0., 1.], [1., 0.]], 0., 1.),
        ),
        (
            "extrude-bad-z",
            extrude_polygon(&[[0., 0.], [1., 0.], [1., 1.], [0., 1.]], 1., 0.),
        ),
    ];
    for (name, result) in failures {
        let error = result.expect_err(name);
        assert!(!error.code.is_empty(), "{name}: {error:?}");
    }
}

#[test]
#[cfg(feature = "codec")]
fn snapshot_roundtrip_is_byte_identical_for_every_primitive_family() {
    use brep_core::transactions::ModelSnapshot;
    for model in [
        cuboid([-1., 2., 3.], [4., 5., 9.]).unwrap(),
        analytic::cylinder(1.25, 7.).unwrap(),
        analytics_frustum(),
        analytic::tube(3., 1.5, 2.5).unwrap(),
        analytic::sphere(2.).unwrap(),
        analytic::torus(4., 1.).unwrap(),
        extrude_polygon_with_holes(
            &[[0., 0.], [4., 0.], [4., 4.], [0., 4.]],
            &[vec![[1., 1.], [1., 2.], [2., 2.], [2., 1.]]],
            -1.,
            3.,
        )
        .unwrap(),
    ] {
        let snapshot = ModelSnapshot::new(model.clone()).unwrap();
        let encoded = snapshot.to_json().unwrap();
        let restored = ModelSnapshot::from_json(&encoded).unwrap();
        assert_eq!(restored.model(), &model);
        assert_eq!(restored.to_json().unwrap(), encoded);
    }
}

#[cfg(feature = "codec")]
fn analytics_frustum() -> Model {
    analytic::frustum(3., 1.25, 7.).unwrap()
}

#[test]
fn faceted_loft_sweep_revolve_and_sphere_match_polyhedral_oracles() {
    let square = |side: f64, z: f64| {
        vec![
            [-side, -side, z],
            [side, -side, z],
            [side, side, z],
            [-side, side, z],
        ]
    };
    let loft = brep_core::faceted_loft(&[square(1., 0.), square(2., 3.)]).unwrap();
    let area0: f64 = 4.;
    let area1: f64 = 16.;
    let expected_loft_volume = 3. / 3. * (area0 + area1 + (area0 * area1).sqrt());
    assert_relative(volume_of(&loft), expected_loft_volume, 1e-9, "loft volume");
    assert_closed_manifold(&loft);

    let profile = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
    let path = [[0., 0., 0.], [0., 0., 3.]];
    let sweep = brep_core::faceted_sweep(&profile, &path, [0., 1., 0.]).unwrap();
    assert_relative(volume_of(&sweep), 4. * 3., 1e-9, "sweep volume");
    assert_closed_manifold(&sweep);

    let segments = 24;
    let inner = 1.;
    let outer = 3.;
    let height = 2.5;
    let revolved = brep_core::faceted_revolve(
        &[[inner, 0.], [outer, 0.], [outer, height], [inner, height]],
        segments,
    )
    .unwrap();
    let polygon_area = segments as f64 / 2. * (TAU / segments as f64).sin();
    let expected_revolve = polygon_area * (outer * outer - inner * inner) * height;
    assert_relative(
        volume_of(&revolved),
        expected_revolve,
        1e-9,
        "faceted revolve volume",
    );
    assert_closed_manifold(&revolved);

    let expected_sphere = 4. / 3. * PI * 8.;
    let mut previous_error = f64::INFINITY;
    for (radial, latitude) in [(12, 8), (16, 8)] {
        let faceted = brep_core::faceted_sphere(2., radial, latitude).unwrap();
        assert_closed_manifold(&faceted);
        assert_eq!(explorer::genus(&faceted.0), 0);
        let volume = volume_of(&faceted);
        let error = (expected_sphere - volume) / expected_sphere;
        assert!(volume < expected_sphere);
        assert!(error < previous_error, "{radial}x{latitude}: {error}");
        assert!(error < 0.1, "{radial}x{latitude}: {error}");
        previous_error = error;
    }
}

fn volume_of(model: &Model) -> f64 {
    measured(model).signed_volume_mm3
}
