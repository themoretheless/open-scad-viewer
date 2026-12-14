//! Redundant contracts for sketch extrusion, analytic planar profiles and the
//! planar trim/offset arrangement. All areas/volumes are re-derived from
//! independent formulas rather than from the same constructor.

use brep_core::analysis::mass_properties;
use brep_core::operation_contracts::euler_poincare;
use brep_core::sketch::{self, Profile, circle_wire, polygon_wire};
use brep_core::{Model, bezier_profile, planar_trim};
use std::f64::consts::{PI, TAU};

fn measured(model: &Model) -> f64 {
    mass_properties(model, 1e-7, 2_000_000)
        .unwrap()
        .signed_volume_mm3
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

fn assert_relative(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let error = if expected.abs() <= 1e-9 {
        (actual - expected).abs()
    } else {
        (actual - expected).abs() / expected.abs()
    };
    assert!(
        error <= tolerance,
        "{what}: actual={actual} expected={expected}"
    );
}

fn assert_closed(model: &Model) {
    model.validate().unwrap();
    assert!(model.shells.iter().all(|shell| shell.closed));
    let mut uses = vec![0usize; model.edges.len()];
    for shell in &model.shells {
        for use_ in &shell.faces {
            let face = &model.faces[use_.face];
            for loop_ in std::iter::once(&face.outer).chain(&face.holes) {
                for coedge in &model.loops[*loop_].coedges {
                    uses[coedge.edge] += 1;
                }
            }
        }
    }
    for (edge, count) in uses.iter().enumerate() {
        if !model.edges[edge].degenerate {
            assert_eq!(*count, 2, "edge {edge}");
        }
    }
}

fn ring_area(ring: &[[f64; 2]]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.
}

fn ring_perimeter(ring: &[[f64; 2]]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
        .sum()
}

fn loops_area(loops: &[Vec<nurbs_core::curve::Curve>]) -> f64 {
    loops
        .iter()
        .map(|wire| planar_trim::signed_area(wire, 1e-7).unwrap())
        .sum()
}

#[test]
fn sketch_polygon_extrusion_matches_prism_volume_and_area_oracles() {
    let ring = [[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]];
    let area = ring_area(&ring).abs();
    let perimeter = ring_perimeter(&ring);
    for (height, base) in [(3., 0.), (-4., 2.), (0.5, -3.)] {
        let model =
            sketch::extrude(Profile::Polygon(ring.to_vec()), true, height, base, None).unwrap();
        let z0 = base + height.min(0.);
        let z1 = z0 + height.abs();
        let measured = mass_properties(&model, 1e-7, 2_000_000).unwrap();
        assert_relative(
            measured.signed_volume_mm3,
            area * height.abs(),
            1e-9,
            "polygon extrusion volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            2. * area + perimeter * height.abs(),
            1e-9,
            "polygon extrusion area",
        );
        assert_relative(measured.centroid[2], (z0 + z1) / 2., 1e-9, "centroid z");
        let (lo, hi) = bounds(&model);
        assert_relative(lo[2], z0, 1e-12, "z min");
        assert_relative(hi[2], z1, 1e-12, "z max");
        assert_eq!(euler_poincare(&model), 0);
        assert_closed(&model);
    }
}

#[test]
fn sketch_circle_extrusion_matches_cylinder_oracle() {
    for (radius, height, base) in [(2., 3., 0.), (1.25, -2.5, 4.), (0.05, 0.01, -1.)] {
        let model = sketch::extrude(
            Profile::Circle {
                center: [0., 0.],
                radius,
            },
            true,
            height,
            base,
            None,
        )
        .unwrap();
        let z0 = base + height.min(0.);
        let z1 = z0 + height.abs();
        let measured = mass_properties(&model, 1e-7, 2_000_000).unwrap();
        assert_relative(
            measured.signed_volume_mm3,
            PI * radius * radius * height.abs(),
            1e-7,
            "circle extrusion volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            TAU * radius * height.abs() + 2. * PI * radius * radius,
            1e-7,
            "circle extrusion area",
        );
        let (lo, hi) = bounds(&model);
        assert_relative(lo[2], z0, 1e-12, "z min");
        assert_relative(hi[2], z1, 1e-12, "z max");
        assert!((lo[0] + radius).abs() < 1e-9 && (hi[0] - radius).abs() < 1e-9);
        assert_closed(&model);
    }
}

#[test]
fn sketch_plane_placement_rotates_world_bounds_and_preserves_measure() {
    let model = sketch::extrude(
        Profile::Circle {
            center: [0., 0.],
            radius: 1.,
        },
        true,
        2.,
        0.,
        Some([[10., 20., 30.], [0., 1., 0.], [0., 0., 1.]]),
    )
    .unwrap();
    let (lo, hi) = bounds(&model);
    // local x -> world y, local y -> world z, local z -> world x.
    assert!((lo[0] - 10.).abs() < 1e-9 && (hi[0] - 12.).abs() < 1e-9);
    assert!((lo[1] - 19.).abs() < 1e-9 && (hi[1] - 21.).abs() < 1e-9);
    assert!((lo[2] - 29.).abs() < 1e-9 && (hi[2] - 31.).abs() < 1e-9);
    assert_relative(measured(&model), 2. * PI, 1e-7, "rotated volume");
    assert_closed(&model);

    // Invalid sketch combinations are typed refusals.
    for profile in [
        Profile::Polygon(vec![]),
        Profile::Polygon(vec![[0., 0.], [1., 0.]]),
        Profile::Circle {
            center: [0., 0.],
            radius: 0.,
        },
        Profile::Circle {
            center: [f64::NAN, 0.],
            radius: 1.,
        },
    ] {
        assert!(sketch::extrude(profile, true, 1., 0., None).is_err());
    }
    for (closed, height) in [(false, 1.), (true, 0.), (true, f64::NAN)] {
        assert!(
            sketch::extrude(
                Profile::Circle {
                    center: [0., 0.],
                    radius: 1.
                },
                closed,
                height,
                0.,
                None
            )
            .is_err()
        );
    }
}

#[test]
fn sketch_wire_helpers_enforce_profile_domains() {
    let square = polygon_wire(vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.], [0., 0.]]).unwrap();
    assert_eq!(square.len(), 4);
    assert_relative(
        planar_trim::signed_area(&square, 1e-7).unwrap(),
        4.,
        1e-12,
        "square",
    );
    let circle = circle_wire(2.).unwrap();
    assert_eq!(circle.len(), 4);
    assert_relative(
        planar_trim::signed_area(&circle, 1e-7).unwrap(),
        4. * PI,
        1e-12,
        "circle",
    );
    assert!(polygon_wire(vec![[0., 0.], [1., 0.]]).is_err());
    assert!(polygon_wire(vec![[0., 0.], [f64::NAN, 0.], [1., 1.]]).is_err());
    for radius in [0., -1., f64::NAN, 1e7] {
        assert!(circle_wire(radius).is_err(), "radius {radius}");
    }
}

#[test]
fn bezier_profile_nesting_orientation_and_area_contracts() {
    let outer = polygon_wire(vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]]).unwrap();
    let mut hole = polygon_wire(vec![[1., 1.], [3., 1.], [3., 3.], [1., 3.]]).unwrap();
    // Reverse to material-left hole winding (clockwise).
    hole = hole
        .iter()
        .rev()
        .map(|curve| curve.reverse().unwrap())
        .collect();
    let wires = vec![outer.clone(), hole.clone()];
    let (components, depths) = bezier_profile::classify_components(&wires, 1e-7).unwrap();
    assert_eq!(depths, vec![0, 1]);
    assert_eq!(components, vec![(0, vec![1])]);
    assert_relative(
        bezier_profile::validate_profile(&wires, 1e-7).unwrap(),
        12.,
        1e-9,
        "nested profile area",
    );

    // Wrong even-odd winding is refused, then normalized by orient_even_odd.
    let reversed_outer: Vec<_> = outer
        .iter()
        .rev()
        .map(|curve| curve.reverse().unwrap())
        .collect();
    let wrong = vec![reversed_outer.clone(), hole.clone()];
    assert!(bezier_profile::validate_profile(&wrong, 1e-7).is_err());
    let oriented = bezier_profile::orient_even_odd(&wrong, 1e-7).unwrap();
    assert_relative(
        bezier_profile::validate_profile(&oriented, 1e-7).unwrap(),
        12.,
        1e-9,
        "oriented nested area",
    );
    assert_relative(
        bezier_profile::signed_area(&oriented[0], 1e-7).unwrap(),
        16.,
        1e-9,
        "oriented outer",
    );
    assert_relative(
        bezier_profile::signed_area(&oriented[1], 1e-7).unwrap(),
        -4.,
        1e-9,
        "oriented hole",
    );

    assert!(bezier_profile::validate_single_wire(&[], 1e-7).is_err());
    let open =
        vec![nurbs_core::curve::Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.]]).unwrap()];
    assert!(bezier_profile::validate_single_wire(&open, 1e-7).is_err());
}

#[test]
fn planar_trim_boolean_obeys_set_area_identities() {
    let a = polygon_wire(vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]]).unwrap();
    let b = polygon_wire(vec![[1., 0.], [3., 0.], [3., 2.], [1., 2.]]).unwrap();
    let va = loops_area(std::slice::from_ref(&a));
    let vb = loops_area(std::slice::from_ref(&b));
    assert_relative(va, 4., 1e-9, "a");
    assert_relative(vb, 4., 1e-9, "b");

    let mut results = Vec::new();
    for operation in ["union", "intersection", "difference", "xor"] {
        let result = planar_trim::boolean(
            std::slice::from_ref(&a),
            std::slice::from_ref(&b),
            operation,
            1e-7,
        )
        .unwrap();
        planar_trim::validate(&result, 1e-7).unwrap();
        let area = loops_area(&result);
        results.push((operation, area));
    }
    let union = results[0].1;
    let intersection = results[1].1;
    let difference = results[2].1;
    let xor = results[3].1;
    assert_relative(intersection, 2., 1e-9, "intersection");
    assert_relative(union, 6., 1e-9, "union");
    assert_relative(difference, 2., 1e-9, "difference");
    assert_relative(xor, 4., 1e-9, "xor");
    assert_relative(union + intersection, va + vb, 1e-9, "inclusion-exclusion");
    assert_relative(
        difference + intersection,
        va,
        1e-9,
        "difference decomposition",
    );
    assert_relative(xor, union - intersection, 1e-9, "xor symmetric difference");

    // Disjoint operands still have a valid empty intersection.
    let far = polygon_wire(vec![[10., 10.], [11., 10.], [11., 11.], [10., 11.]]).unwrap();
    let empty = planar_trim::boolean(
        std::slice::from_ref(&a),
        std::slice::from_ref(&far),
        "intersection",
        1e-7,
    )
    .unwrap();
    assert!(empty.is_empty());
    planar_trim::validate(&empty, 1e-7).unwrap();
    for operation in ["merge", "", "UNION"] {
        assert!(
            planar_trim::boolean(
                std::slice::from_ref(&a),
                std::slice::from_ref(&b),
                operation,
                1e-7
            )
            .is_err()
        );
    }
    assert!(planar_trim::boolean(&[a], &[b], "union", 0.).is_err());
}

#[test]
fn planar_trim_offset_area_matches_analytic_parallel_region() {
    let square = polygon_wire(vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]]).unwrap();
    let base = loops_area(std::slice::from_ref(&square));
    assert_relative(base, 4., 1e-9, "base");

    let outward = planar_trim::offset(std::slice::from_ref(&square), 0.5, 1e-7).unwrap();
    planar_trim::validate(&outward, 1e-7).unwrap();
    assert_relative(
        loops_area(&outward),
        4. + 8. * 0.5 + PI * 0.25,
        1e-7,
        "outward offset",
    );
    assert_eq!(outward[0].len(), 4 + 4, "four lines and four corner arcs");

    let inward = planar_trim::offset(std::slice::from_ref(&square), -0.25, 1e-7).unwrap();
    planar_trim::validate(&inward, 1e-7).unwrap();
    assert_relative(
        loops_area(&inward),
        (2.0_f64 - 0.5).powi(2),
        1e-7,
        "inward offset",
    );

    assert_eq!(
        planar_trim::offset(std::slice::from_ref(&square), 0., 1e-7).unwrap(),
        vec![square]
    );
    assert!(
        planar_trim::offset(
            &[polygon_wire(vec![[0., 0.], [1., 0.], [1., 1.]]).unwrap()],
            1e-7,
            1e-7
        )
        .is_err()
    );
}

#[test]
fn planar_trim_point_location_is_conservative_on_boundary_and_degenerate_inputs() {
    use planar_trim::PointLocation;
    let square = polygon_wire(vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]]).unwrap();
    assert_eq!(
        planar_trim::locate_point(std::slice::from_ref(&square), [1., 1.], 1e-7).unwrap(),
        PointLocation::Inside
    );
    assert_eq!(
        planar_trim::locate_point(std::slice::from_ref(&square), [-1., 1.], 1e-7).unwrap(),
        PointLocation::Outside
    );
    for point in [[0., 1.], [2., 1.], [1., 0.], [1., 2.]] {
        assert_eq!(
            planar_trim::locate_point(std::slice::from_ref(&square), point, 1e-7).unwrap(),
            PointLocation::Boundary,
            "{point:?}"
        );
    }
    assert!(
        planar_trim::locate_point(std::slice::from_ref(&square), [f64::NAN, 0.], 1e-7).is_err()
    );
    assert_eq!(
        planar_trim::locate_point(&[], [0., 0.], 1e-7).unwrap(),
        PointLocation::Outside
    );
    let open =
        vec![nurbs_core::curve::Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.]]).unwrap()];
    assert!(planar_trim::locate_point(&[open], [0., 0.], 1e-7).is_err());
}

#[test]
fn planar_trim_orientation_normalizes_material_left_loops() {
    let outer = polygon_wire(vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]]).unwrap();
    let hole = polygon_wire(vec![[1., 1.], [1., 3.], [3., 3.], [3., 1.]]).unwrap();
    // Input as authored: outer CCW, hole also CCW (wrong for a material-left
    // profile). Normalization must reverse only the hole.
    let normalized = planar_trim::orient_even_odd(&[outer.clone(), hole.clone()], 1e-7).unwrap();
    planar_trim::validate(&normalized, 1e-7).unwrap();
    assert_relative(loops_area(&normalized), 12., 1e-9, "normalized nested area");
    let components = planar_trim::components(&normalized, 1e-7).unwrap();
    assert_eq!(components.len(), 1);
    assert_eq!(components[0].1.len(), 1);
    assert!(planar_trim::components(&[outer], 1e-7).is_ok());
}
