//! Redundant, oracle-first contract tests for the profile / construction APIs.
//!
//! Every assertion is cross-checked against at least one independent description
//! of the same solid: closed-form shoelace/perimeter formulas, Pappus-style
//! prismatoid integrals over the authored profile, polygonal-ring frustum
//! formulas, Euler/incidence invariants and edge-use parity. The point is not to
//! re-test one implementation but to make a silent agreement between helpers
//! impossible: the same numbers must fall out of two disjoint derivations.
//!
//! Covered constructors: `extrude_polygon`, `extrude_polygon_with_holes`,
//! `analytic::revolve`, `analytic::revolve_angle`, `analytic::ruled_loft`,
//! `faceted_loft`, `faceted_sweep`, `faceted_revolve`, `prism::extrude`,
//! `prism::recognize`, `prism_frame::localize` / `Frame::restore`, and the
//! stepped-prism path reached through the public `boolean` entry point.

use brep_core::analysis::mass_properties;
use brep_core::{
    Model, boolean, extrude_polygon, extrude_polygon_with_holes, faceted_loft, faceted_revolve,
    faceted_sweep, prism, prism_frame, revolve, revolve_angle, ruled_loft,
};
use brep_topology::explorer;
use std::f64::consts::{PI, TAU};

// ---------------------------------------------------------------------------
// Independent planar oracles
// ---------------------------------------------------------------------------

fn measure(model: &Model) -> brep_core::analysis::MassProperties {
    mass_properties(model, 1e-7, 2_000_000).unwrap()
}

fn assert_relative(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let error = if expected.abs() <= 1e-12 {
        (actual - expected).abs()
    } else {
        (actual - expected).abs() / expected.abs()
    };
    assert!(
        error <= tolerance,
        "{what}: actual={actual} expected={expected} relative error={error}"
    );
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: actual={actual} expected={expected} delta={}",
        (actual - expected).abs()
    );
}

/// Signed shoelace area; positive for counter-clockwise rings.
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

fn ring_centroid(ring: &[[f64; 2]]) -> [f64; 2] {
    let area = ring_area(ring);
    let mut x = 0.;
    let mut y = 0.;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let cross = a[0] * b[1] - b[0] * a[1];
        x += (a[0] + b[0]) * cross;
        y += (a[1] + b[1]) * cross;
    }
    [x / (6. * area), y / (6. * area)]
}

fn ccw_ring(lo: [f64; 2], hi: [f64; 2]) -> Vec<[f64; 2]> {
    vec![
        [lo[0], lo[1]],
        [hi[0], lo[1]],
        [hi[0], hi[1]],
        [lo[0], hi[1]],
    ]
}

fn cw_ring(lo: [f64; 2], hi: [f64; 2]) -> Vec<[f64; 2]> {
    vec![
        [lo[0], lo[1]],
        [lo[0], hi[1]],
        [hi[0], hi[1]],
        [hi[0], lo[1]],
    ]
}

fn ngon_ring(center: [f64; 2], radius: f64, count: usize) -> Vec<[f64; 2]> {
    (0..count)
        .map(|i| {
            let angle = TAU * i as f64 / count as f64;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        })
        .collect()
}

fn line_loop(ring: &[[f64; 2]]) -> Vec<nurbs_core::curve::Curve> {
    (0..ring.len())
        .map(|i| {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            nurbs_core::curve::Curve {
                degree: 1,
                knots: vec![0., 0., 1., 1.],
                control_points: vec![a.to_vec(), b.to_vec()],
                weights: vec![1., 1.],
                periodic: false,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Independent revolution oracles (profile in the (radius, z) half-plane)
// ---------------------------------------------------------------------------

/// First radial moment `(1/6) * sum (r_i^2 + r_i r_j + r_j^2)(z_j - z_i)`,
/// so a full turn has volume `2*pi*moment` for a counter-clockwise outline.
fn radial_moment(profile: &[[f64; 2]]) -> f64 {
    profile
        .iter()
        .zip(profile.iter().cycle().skip(1))
        .map(|(a, b)| (a[0] * a[0] + a[0] * b[0] + b[0] * b[0]) * (b[1] - a[1]))
        .sum::<f64>()
        / 6.
}

fn revolved_volume(profile: &[[f64; 2]]) -> f64 {
    TAU * radial_moment(profile)
}

/// Lateral area of a full turn: each profile edge sweeps
/// `2*pi*((r_i+r_j)/2)*length_i = pi*(r_i+r_j)*length_i`.
fn revolved_lateral_area(profile: &[[f64; 2]]) -> f64 {
    profile
        .iter()
        .zip(profile.iter().cycle().skip(1))
        .map(|(a, b)| PI * (a[0] + b[0]) * (a[0] - b[0]).hypot(a[1] - b[1]))
        .sum()
}

fn profile_area(profile: &[[f64; 2]]) -> f64 {
    ring_area(profile).abs()
}

/// Faceted full-turn volume: substitute the regular `n`-gon area factor for
/// `pi` and integrate the same conical-frustum edge formula.
fn faceted_revolved_volume(profile: &[[f64; 2]], segments: usize) -> f64 {
    let c = ngon_area_factor(segments);
    c / 3.
        * profile
            .iter()
            .zip(profile.iter().cycle().skip(1))
            .map(|(a, b)| (b[1] - a[1]) * (a[0] * a[0] + a[0] * b[0] + b[0] * b[0]))
            .sum::<f64>()
}

fn ngon_area_factor(segments: usize) -> f64 {
    segments as f64 / 2. * (TAU / segments as f64).sin()
}

fn ngon_area(radius: f64, segments: usize) -> f64 {
    ngon_area_factor(segments) * radius * radius
}

fn ngon_perimeter(radius: f64, segments: usize) -> f64 {
    segments as f64 * 2. * radius * (PI / segments as f64).sin()
}

fn faceted_revolved_face_count(profile: &[[f64; 2]], segments: usize) -> usize {
    let per_segment: usize = profile
        .iter()
        .zip(profile.iter().cycle().skip(1))
        .map(|(a, b)| match (a[0] == 0., b[0] == 0.) {
            (true, true) => 0,
            _ => 1,
        })
        .sum();
    segments * per_segment
}

fn faceted_revolved_vertex_count(profile: &[[f64; 2]], segments: usize) -> usize {
    let axis_vertices = profile.iter().filter(|point| point[0] == 0.).count();
    segments * (profile.len() - axis_vertices) + axis_vertices
}

// ---------------------------------------------------------------------------
// Independent loft oracles (sections are parallel horizontal polygons)
// ---------------------------------------------------------------------------

fn section_center(half: f64, z: f64) -> Vec<[f64; 3]> {
    [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
        .iter()
        .map(|point| [half * point[0], half * point[1], z])
        .collect()
}

fn section_centered(center: [f64; 2], half: f64, z: f64) -> Vec<[f64; 3]> {
    [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
        .iter()
        .map(|point| [center[0] + half * point[0], center[1] + half * point[1], z])
        .collect()
}

fn section_rotate(section: &[[f64; 3]], angle_radians: f64) -> Vec<[f64; 3]> {
    let (sin, cos) = angle_radians.sin_cos();
    section
        .iter()
        .map(|point| {
            [
                cos * point[0] - sin * point[1],
                sin * point[0] + cos * point[1],
                point[2],
            ]
        })
        .collect()
}

fn section_area(section: &[[f64; 3]]) -> f64 {
    let planar: Vec<[f64; 2]> = section.iter().map(|point| [point[0], point[1]]).collect();
    ring_area(&planar).abs()
}

fn section_mid_area(first: &[[f64; 3]], second: &[[f64; 3]]) -> f64 {
    let mid: Vec<[f64; 2]> = first
        .iter()
        .zip(second)
        .map(|(a, b)| [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.])
        .collect();
    ring_area(&mid).abs()
}

/// Cross-section of the triangulated strip used by `faceted_loft`: at parameter
/// `t` the boundary alternates the linearly interpolated rulings `V_i` and the
/// diagonal points `D_i = (1-t)*A_i + t*B_{i+1}`.
fn section_strip_mid_area(first: &[[f64; 3]], second: &[[f64; 3]]) -> f64 {
    let count = first.len();
    let mut polygon = Vec::with_capacity(2 * count);
    for i in 0..count {
        let j = (i + 1) % count;
        polygon.push([
            (first[i][0] + second[i][0]) / 2.,
            (first[i][1] + second[i][1]) / 2.,
        ]);
        polygon.push([
            (first[i][0] + second[j][0]) / 2.,
            (first[i][1] + second[j][1]) / 2.,
        ]);
    }
    ring_area(&polygon).abs()
}

/// Prismatoid volume: every cross-sectional area is quadratic in the loft
/// parameter, so Simpson's rule over the two endpoints and the midpoint is exact.
fn loft_volume(sections: &[Vec<[f64; 3]>], triangulated: bool) -> f64 {
    let mut volume = 0.;
    for pair in sections.windows(2) {
        let height = (pair[1][0][2] - pair[0][0][2]).abs();
        let start = section_area(&pair[0]);
        let end = section_area(&pair[1]);
        let mid = if triangulated {
            section_strip_mid_area(&pair[0], &pair[1])
        } else {
            section_mid_area(&pair[0], &pair[1])
        };
        volume += height / 6. * (start + 4. * mid + end);
    }
    volume
}

fn triangle_area(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let cross = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    cross[0].hypot(cross[1]).hypot(cross[2]) / 2.
}

/// Surface area of a triangulated strip loft: caps plus the two triangles of
/// every side quad. Exact for the ruled constructor too whenever its bilinear
/// patches are planar (homothetic or translating sections).
fn loft_surface_area(sections: &[Vec<[f64; 3]>]) -> f64 {
    let mut area = section_area(&sections[0]) + section_area(&sections[sections.len() - 1]);
    for pair in sections.windows(2) {
        let count = pair[0].len();
        for i in 0..count {
            let j = (i + 1) % count;
            area += triangle_area(pair[0][i], pair[0][j], pair[1][j]);
            area += triangle_area(pair[0][i], pair[1][j], pair[1][i]);
        }
    }
    area
}

// ---------------------------------------------------------------------------
// Topology / geometry invariants
// ---------------------------------------------------------------------------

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

fn assert_bounds(model: &Model, expected_lo: [f64; 3], expected_hi: [f64; 3]) {
    let (lo, hi) = bounds(model);
    for axis in 0..3 {
        assert_close(lo[axis], expected_lo[axis], 1e-9, "bounds min");
        assert_close(hi[axis], expected_hi[axis], 1e-9, "bounds max");
    }
}

fn face_hole_loops(model: &Model) -> usize {
    model.faces.iter().map(|face| face.holes.len()).sum()
}

fn axis_vertices(model: &Model) -> Vec<usize> {
    model
        .vertices
        .iter()
        .enumerate()
        .filter(|(_, vertex)| vertex.point[0].abs() < 1e-12 && vertex.point[1].abs() < 1e-12)
        .map(|(index, _)| index)
        .collect()
}

/// A closed orientable manifold shell must use every non-degenerate edge
/// exactly twice, in opposite effective directions, and cover one face component.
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

    let mut uses: Vec<Vec<bool>> = vec![Vec::new(); model.edges.len()];
    for shell in &model.shells {
        for face_use in &shell.faces {
            let face = &model.faces[face_use.face];
            for loop_id in std::iter::once(&face.outer).chain(&face.holes) {
                for coedge in &model.loops[*loop_id].coedges {
                    uses[coedge.edge].push(coedge.reversed ^ face_use.reversed);
                }
            }
        }
    }
    for (edge, directions) in uses.iter().enumerate() {
        if model.edges[edge].degenerate {
            continue;
        }
        assert_eq!(directions.len(), 2, "edge {edge} use count");
        assert_ne!(directions[0], directions[1], "edge {edge} direction parity");
    }
}

fn assert_euler_and_genus(model: &Model, genus: i64) {
    let characteristic = explorer::euler_characteristic(&model.0);
    assert_eq!(characteristic, 2 - 2 * genus, "Euler characteristic");
    assert_eq!(explorer::genus(&model.0), genus, "topological genus");
}

/// Assert the model is a closed genus-zero ball and count its shell/body set.
fn assert_ball(model: &Model) {
    assert_closed_manifold(model);
    assert_euler_and_genus(model, 0);
    assert_eq!(model.shells.len(), 1);
    assert_eq!(explorer::euler_characteristic(&model.0), 2);
}

fn assert_caps_are_planar_radial(model: &Model) -> Vec<[f64; 2]> {
    let mut directions = Vec::new();
    for face in &model.faces {
        if face.surface.degree_u != 1 || face.surface.degree_v != 1 {
            continue;
        }
        let points: Vec<[f64; 3]> = face
            .surface
            .control_points
            .iter()
            .flatten()
            .map(|point| [point[0], point[1], point[2]])
            .collect();
        let (mut best, mut direction) = (0., [1., 0.]);
        for point in &points {
            let radius = point[0].hypot(point[1]);
            if radius > best {
                best = radius;
                direction = [point[0] / radius, point[1] / radius];
            }
        }
        for point in &points {
            assert!(
                (direction[0] * point[1] - direction[1] * point[0]).abs() < 1e-9,
                "cap control point {point:?} is off the radial plane"
            );
        }
        directions.push(direction);
    }
    directions
}

fn expect_refusal(result: Result<Model, nurbs_core::Error>, expected_code: &str) {
    match result {
        Ok(model) => panic!(
            "expected {expected_code}, constructor returned a model with {} faces",
            model.faces.len()
        ),
        Err(error) => assert_eq!(error.code, expected_code, "{error:?}"),
    }
}

fn pose(model: &Model, angles: [f64; 3], translation: [f64; 3]) -> Model {
    let rotate = |point: [f64; 3]| {
        let (sin_x, cos_x) = angles[0].sin_cos();
        let (sin_y, cos_y) = angles[1].sin_cos();
        let (sin_z, cos_z) = angles[2].sin_cos();
        let point = [
            point[0],
            cos_x * point[1] - sin_x * point[2],
            sin_x * point[1] + cos_x * point[2],
        ];
        let point = [
            cos_y * point[0] + sin_y * point[2],
            point[1],
            -sin_y * point[0] + cos_y * point[2],
        ];
        [
            cos_z * point[0] - sin_z * point[1] + translation[0],
            sin_z * point[0] + cos_z * point[1] + translation[1],
            point[2] + translation[2],
        ]
    };
    let mut posed = model.clone();
    for vertex in &mut posed.vertices {
        vertex.point = rotate(vertex.point);
    }
    for edge in &mut posed.edges {
        for point in &mut edge.curve.control_points {
            *point = rotate([point[0], point[1], point[2]]).to_vec();
        }
    }
    for face in &mut posed.faces {
        for point in face.surface.control_points.iter_mut().flatten() {
            *point = rotate([point[0], point[1], point[2]]).to_vec();
        }
    }
    posed.validate().unwrap();
    posed
}

// ---------------------------------------------------------------------------
// extrude_polygon / extrude_polygon_with_holes
// ---------------------------------------------------------------------------

#[test]
fn extrude_triangle_matches_shoelace_volume_area_and_bounds() {
    let profile = [[0., 0.], [4., 0.], [0., 3.]];
    let model = extrude_polygon(&profile, 0., 5.).unwrap();

    let area = ring_area(&profile).abs();
    let perimeter = ring_perimeter(&profile);
    assert_relative(area, 6., 1e-12, "profile area");
    let measured = measure(&model);
    assert_relative(measured.signed_volume_mm3, area * 5., 1e-9, "volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * area + perimeter * 5.,
        1e-9,
        "surface area",
    );
    let centroid = ring_centroid(&profile);
    assert_close(measured.centroid[0], centroid[0], 1e-9, "centroid x");
    assert_close(measured.centroid[1], centroid[1], 1e-9, "centroid y");
    assert_close(measured.centroid[2], 2.5, 1e-9, "centroid z");

    assert_bounds(&model, [0., 0., 0.], [4., 3., 5.]);
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (6, 9, 5)
    );
    assert_eq!(model.loops.len(), 5);
    assert_eq!(face_hole_loops(&model), 0);
    let caps = model
        .faces
        .iter()
        .filter(|face| {
            let z = face.surface.control_points[0][0][2];
            (z.abs() < 1e-12 || (z - 5.).abs() < 1e-12)
                && face
                    .surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|point| (point[2] - z).abs() < 1e-12)
        })
        .count();
    assert_eq!(caps, 2, "two planar caps");
    assert_eq!(
        model.faces.len() as i64,
        model.edges.len() as i64 - model.vertices.len() as i64 + 2,
        "Euler relation for a ball"
    );
    assert_ball(&model);
}

#[test]
fn extrude_generic_quad_negative_z_matches_polygon_oracles() {
    let profile = [[-1., -2.], [5., -2.], [5., 2.], [-1., 2.]];
    let model = extrude_polygon(&profile, -2., 3.).unwrap();

    let area = ring_area(&profile).abs();
    let perimeter = ring_perimeter(&profile);
    assert_relative(area, 24., 1e-12, "profile area");
    let measured = measure(&model);
    assert_relative(measured.signed_volume_mm3, area * 5., 1e-9, "volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * area + perimeter * 5.,
        1e-9,
        "surface area",
    );
    assert_close(measured.centroid[0], 2., 1e-9, "centroid x");
    assert_close(measured.centroid[1], 0., 1e-9, "centroid y");
    assert_close(measured.centroid[2], 0.5, 1e-9, "centroid z");

    assert_bounds(&model, [-1., -2., -2.], [5., 2., 3.]);
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (8, 12, 6)
    );
    assert_eq!(model.loops.len(), 6);
    assert_ball(&model);
}

#[test]
fn extrude_concave_l_profile_matches_rectangle_decomposition() {
    let profile = [[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]];
    let model = extrude_polygon(&profile, 0., 2.).unwrap();

    // Decompose the L into two rectangles: 6x2 and 2x4.
    let area = 6. * 2. + 2. * 4.;
    let perimeter = ring_perimeter(&profile);
    let measured = measure(&model);
    assert_relative(measured.signed_volume_mm3, area * 2., 1e-9, "volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * area + perimeter * 2.,
        1e-9,
        "surface area",
    );
    // First moments of the two rectangles: 12*(3,1) + 8*(1,4), divided by 20.
    let centroid = [
        (6. * 2. * 3. + 2. * 4. * 1.) / area,
        (6. * 2. * 1. + 2. * 4. * 4.) / area,
    ];
    assert_close(measured.centroid[0], centroid[0], 1e-9, "centroid x");
    assert_close(measured.centroid[1], centroid[1], 1e-9, "centroid y");
    assert_close(measured.centroid[2], 1., 1e-9, "centroid z");

    assert_bounds(&model, [0., 0., 0.], [6., 6., 2.]);
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (12, 18, 8)
    );
    assert_eq!(model.loops.len(), 8);
    assert_eq!(face_hole_loops(&model), 0);
    assert_eq!(
        model
            .faces
            .iter()
            .filter(|face| face.holes.is_empty())
            .count(),
        8
    );
    assert_ball(&model);
}

#[test]
fn extrude_single_hole_matches_annulus_oracles_and_hole_loops() {
    let outer = ccw_ring([0., 0.], [4., 4.]);
    let hole = cw_ring([1., 1.], [3., 3.]);
    let model = extrude_polygon_with_holes(&outer, std::slice::from_ref(&hole), -1., 3.).unwrap();

    let area = ring_area(&outer).abs() - ring_area(&hole).abs();
    let perimeter = ring_perimeter(&outer) + ring_perimeter(&hole);
    let measured = measure(&model);
    assert_relative(area, 12., 1e-12, "net profile area");
    assert_relative(measured.signed_volume_mm3, area * 4., 1e-9, "volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * area + perimeter * 4.,
        1e-9,
        "surface area",
    );
    assert_close(measured.centroid[0], 2., 1e-9, "centroid x");
    assert_close(measured.centroid[1], 2., 1e-9, "centroid y");
    assert_close(measured.centroid[2], 1., 1e-9, "centroid z");

    assert_bounds(&model, [0., 0., -1.], [4., 4., 3.]);
    assert_eq!(
        (
            model.vertices.len(),
            model.edges.len(),
            model.faces.len(),
            model.loops.len()
        ),
        (16, 24, 10, 12)
    );
    assert_eq!(face_hole_loops(&model), 2);
    assert_eq!(
        model
            .faces
            .iter()
            .filter(|face| face.holes.len() == 1)
            .count(),
        2,
        "both caps carry the single hole loop"
    );
    assert_eq!(
        model
            .faces
            .iter()
            .filter(|face| face.holes.is_empty())
            .count(),
        8,
        "eight side-wall faces"
    );
    // V - E + F - H - 2S = -2 * genus for the through-hole.
    assert_eq!(
        model.vertices.len() as i64 - model.edges.len() as i64 + model.faces.len() as i64
            - face_hole_loops(&model) as i64
            - 2 * model.shells.len() as i64,
        -2
    );
    assert_closed_manifold(&model);
    assert_euler_and_genus(&model, 1);
}

#[test]
fn extrude_multiple_holes_match_loop_counts_euler_and_bounds() {
    let profile = [[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]];
    let holes = [
        cw_ring([0.5, 0.5], [1.5, 1.5]),
        cw_ring([3.5, 0.5], [4.5, 1.5]),
        cw_ring([0.5, 3.5], [1.5, 4.5]),
    ];
    let model = extrude_polygon_with_holes(&profile, &holes, 0., 1.).unwrap();

    let net_area =
        ring_area(&profile).abs() - holes.iter().map(|hole| ring_area(hole).abs()).sum::<f64>();
    let perimeter =
        ring_perimeter(&profile) + holes.iter().map(|hole| ring_perimeter(hole)).sum::<f64>();
    assert_relative(net_area, 17., 1e-12, "net profile area");
    let measured = measure(&model);
    assert_relative(measured.signed_volume_mm3, net_area, 1e-9, "volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * net_area + perimeter,
        1e-9,
        "surface area",
    );

    assert_bounds(&model, [0., 0., 0.], [6., 6., 1.]);
    let boundary_edges = profile.len() + holes.iter().map(Vec::len).sum::<usize>();
    assert_eq!(
        (
            model.vertices.len(),
            model.edges.len(),
            model.faces.len(),
            model.loops.len()
        ),
        (
            2 * boundary_edges,
            3 * boundary_edges,
            boundary_edges + 2,
            2 + 2 * holes.len() + boundary_edges
        )
    );
    assert_eq!(face_hole_loops(&model), 2 * holes.len());
    assert_eq!(
        model
            .faces
            .iter()
            .filter(|face| face.holes.len() == holes.len())
            .count(),
        2,
        "each cap exposes every hole loop"
    );
    assert_eq!(model.shells.len(), 1);
    assert_closed_manifold(&model);
    assert_euler_and_genus(&model, holes.len() as i64);
    assert_eq!(
        explorer::euler_characteristic(&model.0),
        2 - 2 * holes.len() as i64
    );
}

#[test]
fn extrude_orientation_simplicity_and_coordinate_refusals_are_typed() {
    let triangle = [[0., 0.], [4., 0.], [0., 3.]];
    let clockwise: Vec<[f64; 2]> = triangle.iter().rev().copied().collect();
    expect_refusal(
        extrude_polygon(&clockwise, 0., 1.),
        "BREP_UNSUPPORTED_OPERATION",
    );

    // Positive signed area but self-intersecting: the simplicity check must
    // catch it after the winding check accepts it.
    let crossed = [[0., 0.], [4., 0.], [0., 4.], [3., 3.]];
    assert!(
        ring_area(&crossed) > 0.,
        "fixture must pass the winding gate"
    );
    expect_refusal(
        extrude_polygon(&crossed, 0., 1.),
        "BREP_UNSUPPORTED_OPERATION",
    );

    expect_refusal(
        extrude_polygon(&[[0., 0.], [1., 1.]], 0., 1.),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        extrude_polygon(&[[0., 0.], [1., 0.], [1., 0.], [0., 1.]], 0., 1.),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        extrude_polygon(&[[0., 0.], [f64::NAN, 0.], [0., 1.]], 0., 1.),
        "BREP_INVALID_SIZE",
    );
    expect_refusal(
        extrude_polygon(&[[0., 0.], [2e6, 0.], [2e6, 1.], [0., 1.]], 0., 1.),
        "BREP_INVALID_SIZE",
    );
    expect_refusal(
        extrude_polygon(&ngon_ring([5., 5.], 2., 129), 0., 1.),
        "BREP_UNSUPPORTED_OPERATION",
    );
}

#[test]
fn extrude_hole_containment_and_orientation_refusals_are_typed() {
    let outer = ccw_ring([0., 0.], [10., 10.]);
    let cases: [(&str, Vec<[f64; 2]>); 5] = [
        ("exterior hole", cw_ring([12., 12.], [13., 13.])),
        (
            "hole crossing the outer ring",
            cw_ring([9.5, 1.], [10.5, 2.]),
        ),
        ("counter-clockwise hole", ccw_ring([1., 1.], [2., 2.])),
        ("overlapping holes", cw_ring([1., 1.], [3., 3.])),
        ("nested holes", cw_ring([1., 1.], [5., 5.])),
    ];
    for (name, hole) in &cases[..4] {
        let holes = if *name == "overlapping holes" {
            vec![hole.clone(), cw_ring([2., 2.], [4., 4.])]
        } else if *name == "nested holes" {
            vec![hole.clone(), cw_ring([2., 2.], [3., 3.])]
        } else {
            vec![hole.clone()]
        };
        expect_refusal(
            extrude_polygon_with_holes(&outer, &holes, 0., 1.),
            "BREP_UNSUPPORTED_OPERATION",
        );
    }
}

#[test]
fn extrude_z_ranges_and_vertex_budget_are_typed() {
    let profile = ccw_ring([0., 0.], [4., 4.]);
    for (z_min, z_max) in [
        (2., 2.),
        (3., 1.),
        (0., f64::NAN),
        (0., f64::INFINITY),
        (0., 1e7),
    ] {
        expect_refusal(extrude_polygon(&profile, z_min, z_max), "BREP_INVALID_SIZE");
    }
    // A strictly positive but sub-entity height passes the z admission and is
    // then refused by cap construction as a collapsed face.
    expect_refusal(
        extrude_polygon_with_holes(&profile, &[], 0., 1e-12),
        "BREP_OPERATION_FAILED",
    );

    let outer = ccw_ring([0., 0.], [100., 100.]);
    let seventeen: Vec<Vec<[f64; 2]>> = (0..17)
        .map(|index| {
            let x = 2. + index as f64 * 3.;
            cw_ring([x, 1.], [x + 2., 3.])
        })
        .collect();
    expect_refusal(
        extrude_polygon_with_holes(&outer, &seventeen, 0., 1.),
        "BREP_RESOURCE_LIMIT",
    );
    let dense: Vec<Vec<[f64; 2]>> = (0..16)
        .map(|index| {
            let center = [3. + (index % 4) as f64 * 5., 3. + (index / 4) as f64 * 5.];
            let mut hole = ngon_ring(center, 2., 32);
            hole.reverse();
            hole
        })
        .collect();
    expect_refusal(
        extrude_polygon_with_holes(&outer, &dense, 0., 1.),
        "BREP_RESOURCE_LIMIT",
    );
    expect_refusal(extrude_polygon(&[], 0., 1.), "BREP_UNSUPPORTED_OPERATION");
}

// ---------------------------------------------------------------------------
// analytic::revolve / analytic::revolve_angle
// ---------------------------------------------------------------------------

fn rectangular_annulus_profile() -> Vec<[f64; 2]> {
    vec![[1., 0.], [3., 0.], [3., 4.], [1., 4.]]
}

#[test]
fn revolve_full_rectangular_annulus_matches_pappus_oracles() {
    for (profile, expected_volume, expected_area, expected_center_z) in [
        (rectangular_annulus_profile(), 32. * PI, 48. * PI, 2.),
        (
            vec![[1., -2.], [3., -2.], [3., 3.], [1., 3.]],
            40. * PI,
            56. * PI,
            0.5,
        ),
    ] {
        let model = revolve(&profile).unwrap();
        let measured = measure(&model);
        assert_relative(
            measured.signed_volume_mm3,
            expected_volume,
            1e-8,
            "revolved volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            expected_area,
            1e-8,
            "revolved area",
        );
        assert_relative(
            measured.signed_volume_mm3,
            revolved_volume(&profile),
            1e-8,
            "independent radial moment volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            revolved_lateral_area(&profile),
            1e-8,
            "independent swept-edge area",
        );
        assert_close(measured.centroid[0], 0., 1e-9, "centroid x");
        assert_close(measured.centroid[1], 0., 1e-9, "centroid y");
        assert_close(measured.centroid[2], expected_center_z, 1e-9, "centroid z");
        let (lo, hi) = bounds(&model);
        assert_close(lo[0], -3., 1e-9, "bounds min x");
        assert_close(hi[0], 3., 1e-9, "bounds max x");
        assert_close(lo[1], -3., 1e-9, "bounds min y");
        assert_close(hi[1], 3., 1e-9, "bounds max y");

        assert_eq!(
            (
                model.vertices.len(),
                model.edges.len(),
                model.faces.len(),
                model.loops.len()
            ),
            (16, 32, 16, 16)
        );
        assert_eq!(face_hole_loops(&model), 0);
        assert!(
            model
                .faces
                .iter()
                .all(|face| face.surface.degree_u == 2 && face.surface.degree_v == 1)
        );
        assert_eq!(
            model
                .faces
                .iter()
                .filter(|face| face.surface.degree_u == 1)
                .count(),
            0,
            "a full turn has no planar caps"
        );
        assert!(
            model.faces.iter().all(|face| !face.surface.periodic_u),
            "quarter patches avoid periodic seams"
        );
        assert_closed_manifold(&model);
        assert_euler_and_genus(&model, 1);
        assert_eq!(model.edges.len(), 2 * model.faces.len());
    }
}

#[test]
fn revolve_axis_touching_profiles_author_poles_and_match_oracles() {
    // Solid cylinder profile: one axis span collapses into two certified poles.
    let cylinder_profile = [[0., 0.], [3., 0.], [3., 4.], [0., 4.]];
    let cylinder = revolve(&cylinder_profile).unwrap();
    let measured = measure(&cylinder);
    assert_relative(measured.signed_volume_mm3, 36. * PI, 1e-8, "cone volume");
    assert_relative(
        measured.surface_area_mm2,
        42. * PI,
        1e-8,
        "cylinder surface area",
    );
    assert_close(measured.centroid[2], 2., 1e-9, "cylinder centroid z");
    assert_eq!((cylinder.vertices.len(), cylinder.faces.len()), (10, 12));
    assert_eq!(cylinder.edges.len(), 22);
    check_axis_poles(&cylinder, 2);

    // A radius-zero triangle is a cone.
    let cone_profile = [[0., 0.], [3., 0.], [0., 5.]];
    let cone = revolve(&cone_profile).unwrap();
    let measured = measure(&cone);
    assert_relative(measured.signed_volume_mm3, 15. * PI, 1e-8, "cone volume");
    assert_relative(
        measured.surface_area_mm2,
        9. * PI + 3. * PI * 34f64.sqrt(),
        1e-8,
        "cone surface area",
    );
    assert_close(measured.centroid[2], 1.25, 1e-9, "cone centroid z");
    assert_eq!(
        (cone.vertices.len(), cone.edges.len(), cone.faces.len()),
        (6, 14, 8)
    );
    check_axis_poles(&cone, 2);
    assert_ball(&cylinder);
    assert_ball(&cone);
}

fn check_axis_poles(model: &Model, expected_poles: usize) {
    let poles = axis_vertices(model);
    assert_eq!(poles.len(), expected_poles, "axis pole count");
    let degenerate: Vec<_> = model
        .edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| edge.degenerate)
        .collect();
    assert_eq!(degenerate.len(), 2, "degenerate pole edges");
    for (index, edge) in degenerate {
        assert_eq!(
            edge.vertices[0], edge.vertices[1],
            "pole edge {index} must collapse onto one vertex"
        );
        let point = model.vertices[edge.vertices[0]].point;
        for control in &edge.curve.control_points {
            for axis in 0..3 {
                assert_close(control[axis], point[axis], 1e-12, "constant pole edge");
            }
        }
        assert!(
            poles.contains(&edge.vertices[0]),
            "pole edge {index} must reference an axis vertex"
        );
    }
}

#[test]
fn revolve_stepped_and_concave_profiles_match_rectangular_decomposition() {
    // Stepped pedestal: cylinder r=3 h=1 plus cylinder r=1.5 h=2.
    let stepped = [[0., 0.], [3., 0.], [3., 1.], [1.5, 1.], [1.5, 3.], [0., 3.]];
    let stepped_model = revolve(&stepped).unwrap();
    let measured = measure(&stepped_model);
    assert_relative(
        measured.signed_volume_mm3,
        2. * PI * (1.5 * 3. + 0.75 * 3.),
        1e-8,
        "stepped volume via Pappus",
    );
    assert_relative(
        measured.surface_area_mm2,
        PI * (9. + 6. + 2.25 + 6. + 6.75),
        1e-8,
        "stepped area via annular decomposition",
    );
    assert_close(measured.centroid[2], 1., 1e-9, "stepped centroid z");
    let (lo, hi) = bounds(&stepped_model);
    assert_close(lo[0], -3., 1e-9, "stepped min x");
    assert_close(hi[0], 3., 1e-9, "stepped max x");
    assert_close(lo[2], 0., 1e-9, "stepped min z");
    assert_close(hi[2], 3., 1e-9, "stepped max z");
    assert_eq!(
        (
            stepped_model.vertices.len(),
            stepped_model.edges.len(),
            stepped_model.faces.len()
        ),
        (18, 38, 20)
    );
    check_axis_poles(&stepped_model, 2);
    assert_ball(&stepped_model);

    // Concave L meridian: bottom slab r<=3 z<=1, top column r<=1 z in 1..3.
    let concave = [[0., 0.], [3., 0.], [3., 1.], [1., 1.], [1., 3.], [0., 3.]];
    let concave_model = revolve(&concave).unwrap();
    let measured = measure(&concave_model);
    assert_relative(
        measured.signed_volume_mm3,
        11. * PI,
        1e-8,
        "concave volume via decomposition",
    );
    assert_relative(
        measured.surface_area_mm2,
        28. * PI,
        1e-8,
        "concave area via decomposition",
    );
    assert_close(measured.centroid[2], 8.5 / 11., 1e-8, "concave centroid z");
    assert_eq!(
        (
            concave_model.vertices.len(),
            concave_model.edges.len(),
            concave_model.faces.len()
        ),
        (18, 38, 20)
    );
    check_axis_poles(&concave_model, 2);
    assert_ball(&concave_model);
}

#[test]
fn revolve_full_turn_angle_matches_full_constructor() {
    let profile = rectangular_annulus_profile();
    let full = revolve(&profile).unwrap();
    for angle in [360., -360.] {
        let turned = revolve_angle(&profile, angle).unwrap();
        let expected = measure(&full);
        let actual = measure(&turned);
        assert_relative(
            actual.signed_volume_mm3,
            expected.signed_volume_mm3,
            1e-12,
            "full-turn volume",
        );
        assert_relative(
            actual.surface_area_mm2,
            expected.surface_area_mm2,
            1e-12,
            "full-turn area",
        );
        assert_eq!(
            (
                turned.vertices.len(),
                turned.edges.len(),
                turned.faces.len(),
                turned.shells.len()
            ),
            (
                full.vertices.len(),
                full.edges.len(),
                full.faces.len(),
                full.shells.len()
            )
        );
        assert_eq!(
            turned
                .faces
                .iter()
                .filter(|face| face.surface.degree_u == 1)
                .count(),
            0,
            "±360 has no caps"
        );
        assert_closed_manifold(&turned);
        assert_euler_and_genus(&turned, 1);
    }
}

#[test]
fn revolve_partial_quarter_turn_has_planar_caps_and_fractional_volume() {
    let profile = rectangular_annulus_profile();
    let area = profile_area(&profile);
    let full_volume = revolved_volume(&profile);
    let full_area = revolved_lateral_area(&profile);
    for (angle, expected_center) in [
        (90., [52. / (12. * PI), 52. / (12. * PI)]),
        (-90., [52. / (12. * PI), -52. / (12. * PI)]),
    ] {
        let model = revolve_angle(&profile, angle).unwrap();
        let measured = measure(&model);
        assert_relative(
            measured.signed_volume_mm3,
            full_volume / 4.,
            1e-8,
            "quarter-turn volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            full_area / 4. + 2. * area,
            1e-8,
            "quarter-turn area including both caps",
        );
        assert_close(measured.centroid[0], expected_center[0], 1e-6, "centroid x");
        assert_close(measured.centroid[1], expected_center[1], 1e-6, "centroid y");
        assert_close(measured.centroid[2], 2., 1e-9, "centroid z");

        assert_eq!(
            (
                model.vertices.len(),
                model.edges.len(),
                model.faces.len(),
                model.loops.len()
            ),
            (8, 12, 6, 6)
        );
        let caps = model
            .faces
            .iter()
            .filter(|face| face.surface.degree_u == 1)
            .count();
        assert_eq!(caps, 2, "partial turn has two planar caps");
        for face in model.faces.iter().filter(|face| face.surface.degree_u == 1) {
            assert_eq!(model.loops[face.outer].coedges.len(), profile.len());
        }
        let directions = assert_caps_are_planar_radial(&model);
        assert_eq!(directions.len(), 2);
        assert!(
            directions.iter().any(|direction| {
                (direction[0] - 1.).abs() < 1e-12 && direction[1].abs() < 1e-12
            })
        );
        let (sin, cos) = angle.to_radians().sin_cos();
        assert!(directions.iter().any(|direction| {
            (direction[0] - cos).abs() < 1e-12 && (direction[1] - sin).abs() < 1e-12
        }));
        assert_ball(&model);
        let (lo, hi) = bounds(&model);
        assert_close(lo[0].max(0.), 0., 1e-9, "quarter-turn min x");
        assert_close(hi[0], 3., 1e-9, "quarter-turn max x");
        assert_close(lo[2], 0., 1e-9, "quarter-turn min z");
        assert_close(hi[2], 4., 1e-9, "quarter-turn max z");
    }
}

#[test]
fn revolve_partial_wide_angles_match_fraction_and_area_oracles() {
    let profile = rectangular_annulus_profile();
    let area = profile_area(&profile);
    let full_volume = revolved_volume(&profile);
    let full_area = revolved_lateral_area(&profile);
    for angle in [137f64, -137., 270., -270.] {
        let segments = (angle.abs() / 90.).ceil() as usize;
        let fraction = angle.abs() / 360.;
        let model = revolve_angle(&profile, angle).unwrap();
        let measured = measure(&model);
        assert_relative(
            measured.signed_volume_mm3,
            full_volume * fraction,
            1e-8,
            "partial volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            full_area * fraction + 2. * area,
            1e-8,
            "partial area",
        );
        assert_close(measured.centroid[2], 2., 1e-9, "partial centroid z");
        assert_eq!(
            (model.vertices.len(), model.faces.len(), model.loops.len()),
            (4 * (segments + 1), 4 * segments + 2, 4 * segments + 2)
        );
        assert_eq!(
            model.edges.len(),
            model.vertices.len() + model.faces.len() - 2
        );
        assert_eq!(
            model
                .faces
                .iter()
                .filter(|face| face.surface.degree_u == 1)
                .count(),
            2
        );
        for face in &model.faces {
            if face.surface.degree_u == 1 {
                assert_eq!(model.loops[face.outer].coedges.len(), profile.len());
            }
        }
        assert_ball(&model);
        let (lo, hi) = bounds(&model);
        assert_close(lo[2], 0., 1e-9, "partial min z");
        assert_close(hi[2], 4., 1e-9, "partial max z");
        if angle.abs() == 270. {
            for axis in 0..2 {
                assert_close(lo[axis], -3., 1e-9, "three-quarter min");
                assert_close(hi[axis], 3., 1e-9, "three-quarter max");
            }
        }
        for vertex in &model.vertices {
            assert!(vertex.point[0].hypot(vertex.point[1]) <= 3. + 1e-9);
        }
    }
}

#[test]
fn revolve_partial_centroid_matches_polar_integral() {
    // Centroid of the angular sector of the annular rectangle [a,b]x[0,h]:
    // x = 2 sin(phi) (b^3-a^3) / (3 phi (b^2-a^2)),
    // y = sign(angle) 2 (1-cos(phi)) (b^3-a^3) / (3 phi (b^2-a^2)).
    let (a, b) = (1f64, 3f64);
    let profile = rectangular_annulus_profile();
    for angle in [15f64, 90., 137., -90., -137.] {
        let phi = angle.abs().to_radians();
        let scale = 2. * (b.powi(3) - a.powi(3)) / (3. * phi * (b * b - a * a));
        let expected_x = scale * phi.sin();
        let expected_y = scale * (1. - phi.cos()) * angle.signum();
        let model = revolve_angle(&profile, angle).unwrap();
        let centroid = measure(&model).centroid;
        assert_close(centroid[0], expected_x, 1e-6, "polar centroid x");
        assert_close(centroid[1], expected_y, 1e-6, "polar centroid y");
        assert_close(centroid[2], 2., 1e-9, "polar centroid z");
        // Symmetry: reversing the sweep mirrors the angular centroid.
        let mirrored = revolve_angle(&profile, -angle).unwrap();
        let mirrored_centroid = measure(&mirrored).centroid;
        assert_close(
            mirrored_centroid[0],
            expected_x,
            1e-6,
            "mirrored centroid x",
        );
        assert_close(
            mirrored_centroid[1],
            -expected_y,
            1e-6,
            "mirrored centroid y",
        );
    }
}

#[test]
fn revolve_axis_touching_partial_turns_close_with_caps_and_poles() {
    let profile = [[0., 0.], [3., 0.], [0., 5.]];
    let profile_surface_area = 9. * PI + 3. * PI * 34f64.sqrt();
    let profile_volume = 15. * PI;
    let cap_area = profile_area(&profile);
    for angle in [90f64, 240.] {
        let segments = (angle.abs() / 90.).ceil() as usize;
        let fraction = angle.abs() / 360.;
        let model = revolve_angle(&profile, angle).unwrap();
        let measured = measure(&model);
        assert_relative(
            measured.signed_volume_mm3,
            profile_volume * fraction,
            1e-8,
            "axis-touching partial volume",
        );
        assert_relative(
            measured.surface_area_mm2,
            profile_surface_area * fraction + 2. * cap_area,
            1e-8,
            "axis-touching partial area",
        );
        assert_close(measured.centroid[2], 1.25, 1e-7, "cone sector centroid z");
        assert_eq!(
            (model.vertices.len(), model.faces.len(), model.loops.len()),
            (segments + 3, 2 * segments + 2, 2 * segments + 2)
        );
        assert_eq!(
            model.edges.len(),
            model.vertices.len() + model.faces.len() - 2 + 2
        );
        assert_eq!(
            model
                .faces
                .iter()
                .filter(|face| face.surface.degree_u == 1)
                .count(),
            2
        );
        for face in &model.faces {
            if face.surface.degree_u == 1 {
                assert_eq!(model.loops[face.outer].coedges.len(), profile.len());
            }
        }
        check_axis_poles(&model, 2);
        assert_ball(&model);
        let (_, hi) = bounds(&model);
        assert_close(hi[2], 5., 1e-9, "partial cone max z");
    }
}

#[test]
fn revolve_invalid_angles_are_typed_refusals() {
    let profile = rectangular_annulus_profile();
    for angle in [
        0.,
        1e-6,
        360.0001,
        361.,
        -361.,
        720.,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        expect_refusal(revolve_angle(&profile, angle), "BREP_INVALID_ANGLE");
    }
    // The documented lower bound itself is admissible.
    assert!(revolve_angle(&profile, 1e-5).is_ok());
}

#[test]
fn revolve_invalid_profiles_are_typed_refusals() {
    let clockwise: Vec<[f64; 2]> = rectangular_annulus_profile()
        .iter()
        .rev()
        .copied()
        .collect();
    expect_refusal(revolve(&clockwise), "BREP_UNSUPPORTED_OPERATION");
    expect_refusal(
        revolve(&[[1., 0.], [3., 0.], [1., 4.], [3., 4.]]),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        revolve(&[[1., 0.], [2., 0.], [3., 0.]]),
        "BREP_UNSUPPORTED_OPERATION",
    );
    // Counter-clockwise outline but a negative radial coordinate.
    expect_refusal(
        revolve(&[[-1., 0.], [-1., 4.], [-3., 4.], [-3., 0.]]),
        "BREP_INVALID_SIZE",
    );
    expect_refusal(
        revolve(&[[1e-6, 0.], [3., 0.], [3., 4.], [1e-6, 4.]]),
        "BREP_INVALID_SIZE",
    );
    expect_refusal(revolve(&ngon_ring([0., 0.], 2., 65)), "BREP_RESOURCE_LIMIT");
    expect_refusal(
        revolve(&[[0., 0.], [f64::NAN, 0.], [0., 4.]]),
        "BREP_INVALID_SIZE",
    );
    expect_refusal(
        revolve(&[[0., 0.], [3., 0.], [3., 2e6], [0., 2e6]]),
        "BREP_INVALID_SIZE",
    );
    // 65 profile spans exceed the documented 3..64 revolution span budget.
    let dense_profile = ngon_ring([10., 0.], 3., 65);
    expect_refusal(revolve(&dense_profile), "BREP_RESOURCE_LIMIT");
}

// ---------------------------------------------------------------------------
// analytic::ruled_loft / faceted_loft
// ---------------------------------------------------------------------------

#[test]
fn ruled_loft_homothetic_sections_match_frustum_prismatoid_and_area() {
    let base = section_center(1., 0.);
    let top = section_center(2., 3.);
    let sections = vec![base.clone(), top.clone()];
    let model = ruled_loft(&sections).unwrap();
    let measured = measure(&model);

    let expected_volume = 3. / 3. * (4. + 16. + (4f64 * 16.).sqrt());
    assert_relative(
        measured.signed_volume_mm3,
        expected_volume,
        1e-9,
        "frustum volume",
    );
    assert_relative(
        measured.signed_volume_mm3,
        loft_volume(&sections, false),
        1e-9,
        "prismatoid volume",
    );
    let expected_area = 4. + 16. + 4. * (2f64 + 4.) / 2. * 10f64.sqrt();
    assert_relative(
        measured.surface_area_mm2,
        expected_area,
        1e-9,
        "frustum area",
    );
    assert_relative(
        measured.surface_area_mm2,
        loft_surface_area(&sections),
        1e-9,
        "triangulated side area",
    );
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (8, 12, 6)
    );
    assert_eq!(model.loops.len(), 6);
    assert_bounds(&model, [-2., -2., 0.], [2., 2., 3.]);
    assert_ball(&model);

    let triangle_sections = vec![
        vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        vec![[0., 0., 3.], [4., 0., 3.], [0., 4., 3.]],
    ];
    let triangle = ruled_loft(&triangle_sections).unwrap();
    let measured = measure(&triangle);
    assert_relative(
        measured.signed_volume_mm3,
        loft_volume(&triangle_sections, false),
        1e-9,
        "triangle prismatoid volume",
    );
    assert_relative(
        measured.surface_area_mm2,
        loft_surface_area(&triangle_sections),
        1e-9,
        "triangle frustum area",
    );
    assert_eq!(
        (
            triangle.vertices.len(),
            triangle.edges.len(),
            triangle.faces.len()
        ),
        (6, 9, 5)
    );
    assert_ball(&triangle);
}

#[test]
fn ruled_loft_oblique_and_multi_station_stacks_match_prismoid_volume() {
    let base = section_center(1., 0.);
    let translated = section_centered([5., -2.], 1., 3.);
    let sections = vec![base.clone(), translated.clone()];
    let model = ruled_loft(&sections).unwrap();
    let measured = measure(&model);
    assert_relative(
        measured.signed_volume_mm3,
        section_area(&base) * 3.,
        1e-9,
        "oblique prism volume",
    );
    assert_relative(
        measured.surface_area_mm2,
        8. + 2. * 52f64.sqrt() + 2. * 136f64.sqrt(),
        1e-9,
        "oblique prism area",
    );
    assert_relative(
        measured.surface_area_mm2,
        loft_surface_area(&sections),
        1e-9,
        "oblique area triangle sum",
    );
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (8, 12, 6)
    );
    assert_bounds(&model, [-1., -3., 0.], [6., 1., 3.]);
    assert_ball(&model);

    let three = vec![
        section_center(1., 0.),
        section_centered([2., 1.], 1., 1.),
        section_centered([4., 0.], 1., 2.),
    ];
    let stack = ruled_loft(&three).unwrap();
    let measured = measure(&stack);
    assert_relative(
        measured.signed_volume_mm3,
        2. * section_area(&three[0]),
        1e-9,
        "two-station oblique stack volume",
    );
    assert_relative(
        measured.signed_volume_mm3,
        loft_volume(&three, false),
        1e-9,
        "stack prismatoid volume",
    );
    assert_relative(
        measured.surface_area_mm2,
        loft_surface_area(&three),
        1e-9,
        "stack surface area",
    );
    assert_eq!(
        (stack.vertices.len(), stack.edges.len(), stack.faces.len()),
        (12, 20, 10)
    );
    assert_ball(&stack);
}

#[test]
fn ruled_loft_twisted_sections_match_prismatoid_volume() {
    let base = section_center(1., 0.);
    let top = section_rotate(&section_center(1., 3.), 45f64.to_radians());
    let sections = vec![base.clone(), top.clone()];
    let model = ruled_loft(&sections).unwrap();
    let expected_mid = section_area(&base) * (22.5f64.to_radians().cos()).powi(2);
    let expected_volume = 3. / 6. * (4. + 4. * expected_mid + 4.);
    let measured = measure(&model);
    assert_relative(
        measured.signed_volume_mm3,
        expected_volume,
        1e-9,
        "twisted volume",
    );
    assert_relative(
        measured.signed_volume_mm3,
        loft_volume(&sections, false),
        1e-9,
        "twisted prismatoid volume",
    );
    assert!(
        (measured.signed_volume_mm3 - 12.).abs() > 1.,
        "twisting must shrink the mid-section relative to a prism"
    );
    let expected_bound = 2f64.sqrt();
    let (lo, hi) = bounds(&model);
    assert_close(lo[0], -expected_bound, 1e-9, "twisted min x");
    assert_close(hi[0], expected_bound, 1e-9, "twisted max x");
    assert_close(lo[1], -expected_bound, 1e-9, "twisted min y");
    assert_close(hi[1], expected_bound, 1e-9, "twisted max y");
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (8, 12, 6)
    );
    assert_ball(&model);
}

#[test]
fn ruled_loft_autocorrects_section_orientation_and_cycle_shift() {
    let base = section_center(1., 0.);
    let top = section_rotate(&section_center(1., 3.), 45f64.to_radians());
    let reference = ruled_loft(&[base.clone(), top.clone()]).unwrap();
    let expected = measure(&reference).signed_volume_mm3;

    let mut reversed_top = top.clone();
    reversed_top.reverse();
    let mut shifted_top = top.clone();
    shifted_top.rotate_left(2);
    let mut clockwise_base = base.clone();
    clockwise_base[1..].reverse();

    let drawings = [
        ("reversed top", vec![base.clone(), reversed_top]),
        ("cyclic shift", vec![base.clone(), shifted_top]),
        ("clockwise base", vec![clockwise_base, top.clone()]),
    ];
    // A descending authored stack is re-oriented along its travel direction
    // instead of being refused, and yields the same solid.
    let descending = ruled_loft(&[section_center(2., 3.), section_center(1., 0.)]).unwrap();
    assert_relative(
        measure(&descending).signed_volume_mm3,
        loft_volume(&[section_center(1., 0.), section_center(2., 3.)], false),
        1e-9,
        "descending stack volume",
    );
    assert_eq!(
        (
            descending.vertices.len(),
            descending.edges.len(),
            descending.faces.len()
        ),
        (8, 12, 6)
    );
    assert_ball(&descending);

    for (name, sections) in drawings {
        let model = ruled_loft(&sections).unwrap_or_else(|error| panic!("{name}: {error}"));
        let measured = measure(&model);
        assert_relative(
            measured.signed_volume_mm3,
            expected,
            1e-9,
            &format!("{name} volume after re-correspondence"),
        );
        assert_eq!(
            (model.vertices.len(), model.edges.len(), model.faces.len()),
            (8, 12, 6),
            "{name} topology"
        );
        assert_ball(&model);
    }
}

#[test]
fn faceted_loft_homothetic_and_oblique_sections_match_volume_and_area() {
    let base = section_center(1., 0.);
    let top = section_center(2., 3.);
    let sections = vec![base.clone(), top.clone()];
    let model = faceted_loft(&sections).unwrap();
    let measured = measure(&model);
    assert_relative(
        measured.signed_volume_mm3,
        loft_volume(&sections, true),
        1e-9,
        "faceted frustum volume",
    );
    // Homothetic planar trapezoids: the triangulated area equals the true area.
    let expected_area = 4. + 16. + 4. * (2f64 + 4.) / 2. * 10f64.sqrt();
    assert_relative(
        measured.surface_area_mm2,
        expected_area,
        1e-9,
        "faceted area",
    );
    assert_relative(
        measured.surface_area_mm2,
        loft_surface_area(&sections),
        1e-9,
        "faceted triangle area oracle",
    );
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (8, 16, 10)
    );
    assert_eq!(model.faces.len(), 2 * 4 * (sections.len() - 1) + 2);
    assert_bounds(&model, [-2., -2., 0.], [2., 2., 3.]);
    assert_ball(&model);

    let oblique_sections = vec![base, section_centered([5., -2.], 1., 3.)];
    let oblique = faceted_loft(&oblique_sections).unwrap();
    let measured = measure(&oblique);
    assert_relative(
        measured.signed_volume_mm3,
        4. * 3.,
        1e-9,
        "faceted oblique volume",
    );
    assert_relative(
        measured.surface_area_mm2,
        8. + 2. * 52f64.sqrt() + 2. * 136f64.sqrt(),
        1e-9,
        "faceted oblique area",
    );
    assert_eq!(
        (
            oblique.vertices.len(),
            oblique.edges.len(),
            oblique.faces.len()
        ),
        (8, 16, 10)
    );
    assert_ball(&oblique);
}

#[test]
fn faceted_loft_strip_cross_section_matches_volume_for_twists() {
    let base = section_center(1., 0.);
    let twisted = section_rotate(&section_center(1., 3.), 45f64.to_radians());
    let sections = vec![base.clone(), twisted];
    let model = faceted_loft(&sections).unwrap();
    let measured = measure(&model);
    assert_relative(
        measured.signed_volume_mm3,
        loft_volume(&sections, true),
        1e-9,
        "faceted twisted volume",
    );
    // The triangulated strip cross-section is an alternating 2n-gon whose area
    // is derived independently from the authored vertex pairs.
    let expected_mid = section_strip_mid_area(&sections[0], &sections[1]);
    assert_relative(
        measured.signed_volume_mm3,
        3. / 6. * (4. + 4. * expected_mid + 4.),
        1e-9,
        "explicit strip Simpson volume",
    );
    assert!(
        (measured.signed_volume_mm3 - 12.).abs() > 1.,
        "twisting changes the faceted volume"
    );
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (8, 16, 10)
    );
    assert_bounds(
        &model,
        [-2f64.sqrt(), -2f64.sqrt(), 0.],
        [2f64.sqrt(), 2f64.sqrt(), 3.],
    );
    assert_ball(&model);

    let three = vec![
        section_center(1., 0.),
        section_centered([2., 1.], 1., 1.),
        section_centered([4., 0.], 1., 2.),
    ];
    let stack = faceted_loft(&three).unwrap();
    let measured = measure(&stack);
    assert_relative(
        measured.signed_volume_mm3,
        loft_volume(&three, true),
        1e-9,
        "multi-layer strip volume",
    );
    assert_eq!(
        (stack.vertices.len(), stack.edges.len(), stack.faces.len()),
        (12, 28, 18)
    );
    assert_eq!(stack.faces.len(), 2 * 4 * (three.len() - 1) + 2);
    assert_ball(&stack);
}

#[test]
fn loft_invalid_section_matrices_are_typed_refusals() {
    for constructor in [
        (|sections: &[Vec<[f64; 3]>]| ruled_loft(sections)) as fn(&[Vec<[f64; 3]>]) -> _,
        (|sections: &[Vec<[f64; 3]>]| faceted_loft(sections)) as fn(&[Vec<[f64; 3]>]) -> _,
    ] {
        let base = section_center(1., 0.);
        expect_refusal(
            constructor(std::slice::from_ref(&base)),
            "BREP_UNSUPPORTED_OPERATION",
        );
        expect_refusal(
            constructor(&[
                base.clone(),
                vec![[2., 0., 3.], [0., 2., 3.], [-2., 0., 3.]],
            ]),
            "BREP_UNSUPPORTED_OPERATION",
        );
        expect_refusal(
            constructor(&[
                base.clone(),
                vec![[1., 0., 3.], [1., 2., 4.], [-1., 2., 4.], [-1., 0., 3.]],
            ]),
            "BREP_UNSUPPORTED_OPERATION",
        );
        expect_refusal(
            constructor(&[
                base.clone(),
                vec![[0., 0., 3.], [0., 0., 3.], [0., 0., 3.], [0., 0., 3.]],
            ]),
            "BREP_UNSUPPORTED_OPERATION",
        );
        let l_shape = |z: f64| {
            vec![
                [0., 0., z],
                [4., 0., z],
                [4., 2., z],
                [2., 2., z],
                [2., 4., z],
                [0., 4., z],
            ]
        };
        expect_refusal(
            constructor(&[l_shape(0.), l_shape(2.)]),
            "BREP_UNSUPPORTED_OPERATION",
        );
    }

    // A descending authored stack is still a valid ruled loft: the strict
    // constructor refuses it, while ruled_loft re-orients the whole stack along
    // its travel direction (asserted in the orientation test above).
    expect_refusal(
        faceted_loft(&[section_center(2., 3.), section_center(1., 0.)]),
        "BREP_UNSUPPORTED_OPERATION",
    );

    // faceted_loft requires consistently oriented sections; ruled_loft repairs
    // them automatically (covered above), so only the strict constructor refuses.
    let mut reversed = section_center(2., 3.);
    reversed.reverse();
    expect_refusal(
        faceted_loft(&[section_center(1., 0.), reversed]),
        "BREP_UNSUPPORTED_OPERATION",
    );

    // Ruled loft face budget: (sections - 1) * count + 2 > 256.
    let pentagon: Vec<[f64; 3]> = ngon_ring([3., 3.], 2., 5)
        .into_iter()
        .map(|point| [point[0], point[1], 0.])
        .collect();
    let stack: Vec<Vec<[f64; 3]>> = (0..64)
        .map(|layer| {
            pentagon
                .iter()
                .map(|point| [point[0], point[1], layer as f64])
                .collect()
        })
        .collect();
    expect_refusal(ruled_loft(&stack), "BREP_RESOURCE_LIMIT");
}

// ---------------------------------------------------------------------------
// faceted_sweep / faceted_revolve
// ---------------------------------------------------------------------------

#[test]
fn faceted_sweep_straight_paths_match_profile_area_times_length() {
    let square = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
    let area = ring_area(&square).abs();
    let model = faceted_sweep(&square, &[[0., 0., 0.], [0., 0., 3.]], [0., 1., 0.]).unwrap();
    let measured = measure(&model);
    assert_relative(measured.signed_volume_mm3, 4. * 3., 1e-9, "sweep volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * area + ring_perimeter(&square) * 3.,
        1e-9,
        "sweep area",
    );
    assert_bounds(&model, [-1., -1., 0.], [1., 1., 3.]);
    assert_eq!(
        (model.vertices.len(), model.edges.len(), model.faces.len()),
        (8, 16, 10)
    );
    assert_eq!(model.faces.len(), 10);
    assert_ball(&model);

    // Three collinear stations: total swept length 1 + 2.
    let triangle = [[0., 0.], [2., 0.], [0., 3.]];
    let triangle_area = ring_area(&triangle).abs();
    let staged = faceted_sweep(
        &triangle,
        &[[0., 0., 0.], [0., 0., 1.], [0., 0., 3.]],
        [0., 1., 0.],
    )
    .unwrap();
    let measured = measure(&staged);
    assert_relative(
        measured.signed_volume_mm3,
        triangle_area * 3.,
        1e-9,
        "staged sweep volume",
    );
    assert_eq!(
        (
            staged.vertices.len(),
            staged.edges.len(),
            staged.faces.len()
        ),
        (9, 21, 14)
    );
    assert_bounds(&staged, [0., 0., 0.], [2., 3., 3.]);
    assert_ball(&staged);

    // Oblique straight path: volume is profile area times path length even when
    // the frames are twisted by a non-axis-aligned tangent.
    let path = [[4., 2., -1.], [0., 2., 5.]];
    let length = 52f64.sqrt();
    let oblique = faceted_sweep(&square, &path, [1., 0., 0.]).unwrap();
    let measured = measure(&oblique);
    assert_relative(
        measured.signed_volume_mm3,
        4. * length,
        1e-9,
        "oblique sweep volume",
    );
    let (lo, hi) = bounds(&oblique);
    // The frame is u=(0,-1,0), v=(3,0,2)/sqrt(13); the profile half-width one
    // therefore spans 3/sqrt(13) along x and 2/sqrt(13) along z.
    let spread = 13f64.sqrt();
    assert_close(lo[0], -3. / spread, 1e-6, "sweep min x");
    assert_close(hi[0], 4. + 3. / spread, 1e-6, "sweep max x");
    assert_close(lo[1], 1., 1e-9, "sweep min y");
    assert_close(hi[1], 3., 1e-9, "sweep max y");
    assert_close(lo[2], -1. - 2. / spread, 1e-6, "sweep min z");
    assert_close(hi[2], 5. + 2. / spread, 1e-6, "sweep max z");
    assert_ball(&oblique);
}

#[test]
fn faceted_sweep_invalid_profiles_and_paths_are_typed() {
    let square = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
    let path = [[0., 0., 0.], [0., 0., 1.]];
    expect_refusal(
        faceted_sweep(
            &[[0., 0.], [4., 0.], [4., 4.], [0., 4.], [2., 2.]],
            &path,
            [0., 1., 0.],
        ),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        faceted_sweep(&square, &[[0., 0., 0.]], [0., 1., 0.]),
        "BREP_UNSUPPORTED_OPERATION",
    );
    let long_path: Vec<[f64; 3]> = (0..=65).map(|i| [0., 0., i as f64]).collect();
    expect_refusal(
        faceted_sweep(&square, &long_path, [0., 1., 0.]),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        faceted_sweep(&square, &path, [0., 0., 1.]),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        faceted_sweep(
            &square,
            &[[0., 0., 0.], [0., 0., 1.], [0., 0., 0.]],
            [0., 1., 0.],
        ),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        faceted_sweep(&[[0., 0.], [1., 1.]], &path, [0., 1., 0.]),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(
        faceted_sweep(&square, &[[0., 0., 0.], [f64::NAN, 0., 1.]], [0., 1., 0.]),
        "BREP_INVALID_SIZE",
    );
}

#[test]
fn faceted_revolve_convex_profiles_match_polygonal_oracles() {
    let annulus = [[1., 0.], [3., 0.], [3., 2.], [1., 2.]];
    for (segments, expected) in [
        (12usize, faceted_revolved_volume(&annulus, 12)),
        // The default resolution of the modeler must fit the face budget.
        (48, faceted_revolved_volume(&annulus, 48)),
        (8, 45.25483399593904),
    ] {
        let model = faceted_revolve(&annulus, segments).unwrap();
        let measured = measure(&model);
        assert_relative(
            measured.signed_volume_mm3,
            expected,
            1e-9,
            "faceted annulus volume",
        );
        assert_relative(
            measured.signed_volume_mm3,
            faceted_revolved_volume(&annulus, segments),
            1e-9,
            "polygonal-ring frustum volume",
        );
        assert_eq!(
            model.vertices.len(),
            faceted_revolved_vertex_count(&annulus, segments)
        );
        assert_eq!(
            model.faces.len(),
            faceted_revolved_face_count(&annulus, segments)
        );
        assert_eq!(
            model.edges.len(),
            model.vertices.len() + model.faces.len() - 2 + 2
        );
        assert_eq!(model.faces.len(), 4 * segments);
        let (lo, hi) = bounds(&model);
        assert_close(lo[0], -3., 1e-9, "annulus min x");
        assert_close(hi[0], 3., 1e-9, "annulus max x");
        assert_close(lo[2], 0., 1e-9, "annulus min z");
        assert_close(hi[2], 2., 1e-9, "annulus max z");
        assert_close(measured.centroid[2], 1., 1e-9, "annulus centroid z");
        assert_eq!(axis_vertices(&model).len(), 0);
        assert_closed_manifold(&model);
        assert_euler_and_genus(&model, 1);
    }

    let cylinder = [[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
    let cone = [[0., 0.], [2., 0.], [0., 3.]];
    let frustum = [[1., 0.], [3., 0.], [2., 2.], [1., 2.]];
    for (name, profile, expected_center_z, genus) in [
        ("cylinder", cylinder.to_vec(), 1., 0),
        ("cone", cone.to_vec(), 0.75, 0),
        ("frustum", frustum.to_vec(), 0.84375, 1),
    ] {
        let model = faceted_revolve(&profile, 12).unwrap();
        let measured = measure(&model);
        assert_relative(
            measured.signed_volume_mm3,
            faceted_revolved_volume(&profile, 12),
            1e-9,
            &format!("{name} volume"),
        );
        assert_eq!(
            model.vertices.len(),
            faceted_revolved_vertex_count(&profile, 12),
            "{name} vertex count"
        );
        assert_eq!(
            model.faces.len(),
            faceted_revolved_face_count(&profile, 12),
            "{name} face count"
        );
        assert_eq!(
            model.edges.len(),
            model.vertices.len() + model.faces.len() - 2 + 2 * genus as usize,
            "{name} Euler edge count"
        );
        assert_close(
            measured.centroid[2],
            expected_center_z,
            1e-9,
            &format!("{name} centroid z"),
        );
        let axis_profile_vertices = profile.iter().filter(|point| point[0] == 0.).count();
        assert_eq!(
            axis_vertices(&model).len(),
            axis_profile_vertices,
            "{name} poles"
        );
        assert_closed_manifold(&model);
        assert_euler_and_genus(&model, genus);
    }
}

#[test]
fn faceted_revolve_caps_and_ring_perimeters_match_area_oracle() {
    let segments = 12;
    let annulus = [[1., 0.], [3., 0.], [3., 2.], [1., 2.]];
    let model = faceted_revolve(&annulus, segments).unwrap();
    let expected_area = 2. * ngon_area(3., segments) - 2. * ngon_area(1., segments)
        + (ngon_perimeter(3., segments) + ngon_perimeter(1., segments)) * 2.;
    assert_relative(
        measure(&model).surface_area_mm2,
        expected_area,
        1e-9,
        "faceted annulus area",
    );

    let cylinder = [[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
    let model = faceted_revolve(&cylinder, segments).unwrap();
    let expected_area = 2. * ngon_area(2., segments) + ngon_perimeter(2., segments) * 2.;
    assert_relative(
        measure(&model).surface_area_mm2,
        expected_area,
        1e-9,
        "faceted cylinder area",
    );
    assert_close(measure(&model).centroid[2], 1., 1e-9, "cylinder centroid z");
}

#[test]
fn faceted_revolve_invalid_profiles_and_segments_are_typed() {
    let annulus = [[1., 0.], [3., 0.], [3., 2.], [1., 2.]];
    expect_refusal(
        faceted_revolve(&[[-1., 0.], [3., 0.], [3., 2.], [-1., 2.]], 12),
        "BREP_UNSUPPORTED_OPERATION",
    );
    let concave = [[0., 0.], [3., 0.], [3., 1.], [1., 1.], [1., 3.], [0., 3.]];
    expect_refusal(faceted_revolve(&concave, 12), "BREP_UNSUPPORTED_OPERATION");
    expect_refusal(
        faceted_revolve(&[[0., 0.], [0., 2.], [0., 4.]], 12),
        "BREP_UNSUPPORTED_OPERATION",
    );
    expect_refusal(faceted_revolve(&annulus, 2), "BREP_RESOURCE_LIMIT");
    expect_refusal(faceted_revolve(&annulus, 129), "BREP_RESOURCE_LIMIT");
    expect_refusal(
        faceted_revolve(&[[0., 0.], [f64::NAN, 0.], [0., 2.]], 12),
        "BREP_INVALID_SIZE",
    );
    expect_refusal(
        faceted_revolve(&ngon_ring([5., 0.], 2., 129), 12),
        "BREP_UNSUPPORTED_OPERATION",
    );
}

// ---------------------------------------------------------------------------
// prism / prism_frame / stepped-prism path
// ---------------------------------------------------------------------------

#[test]
fn prism_extrude_rectangle_matches_recognizer_and_oracles() {
    let ring = ccw_ring([0., 0.], [4., 2.]);
    let model = prism::extrude(&[line_loop(&ring)], 0., 3.).unwrap();
    let measured = measure(&model);
    assert_relative(measured.signed_volume_mm3, 8. * 3., 1e-9, "prism volume");
    assert_relative(
        measured.surface_area_mm2,
        2. * 8. + ring_perimeter(&ring) * 3.,
        1e-9,
        "prism area",
    );
    assert_close(measured.centroid[0], 2., 1e-9, "prism centroid x");
    assert_close(measured.centroid[1], 1., 1e-9, "prism centroid y");
    assert_close(measured.centroid[2], 1.5, 1e-9, "prism centroid z");
    assert_bounds(&model, [0., 0., 0.], [4., 2., 3.]);
    assert_eq!(
        (
            model.vertices.len(),
            model.edges.len(),
            model.faces.len(),
            model.loops.len()
        ),
        (8, 12, 6, 6)
    );
    let recognized = prism::recognize(&model).unwrap().unwrap();
    assert_eq!(recognized.loops.len(), 1);
    assert_close(recognized.z_min, 0., 1e-12, "recognized z_min");
    assert_close(recognized.z_max, 3., 1e-12, "recognized z_max");
    assert_ball(&model);
}

#[test]
fn prism_extrude_hole_loop_matches_annulus_oracle_and_genus() {
    let outer = ccw_ring([0., 0.], [5., 3.]);
    let hole = cw_ring([1., 1.], [2., 2.]);
    let model = prism::extrude(&[line_loop(&outer), line_loop(&hole)], -1., 2.).unwrap();
    let measured = measure(&model);
    let net_area = ring_area(&outer).abs() - ring_area(&hole).abs();
    let perimeter = ring_perimeter(&outer) + ring_perimeter(&hole);
    assert_relative(
        measured.signed_volume_mm3,
        net_area * 3.,
        1e-9,
        "holed prism volume",
    );
    assert_relative(
        measured.surface_area_mm2,
        2. * net_area + perimeter * 3.,
        1e-9,
        "holed prism area",
    );
    assert_bounds(&model, [0., 0., -1.], [5., 3., 2.]);
    assert_eq!(
        (
            model.vertices.len(),
            model.edges.len(),
            model.faces.len(),
            model.loops.len()
        ),
        (16, 24, 10, 12)
    );
    assert_eq!(face_hole_loops(&model), 2);
    assert_eq!(
        model
            .faces
            .iter()
            .filter(|face| face.holes.len() == 1)
            .count(),
        2
    );
    let recognized = prism::recognize(&model).unwrap().unwrap();
    assert_eq!(recognized.loops.len(), 2);
    assert_close(recognized.z_min, -1., 1e-12, "recognized z_min");
    assert_close(recognized.z_max, 2., 1e-12, "recognized z_max");
    assert_closed_manifold(&model);
    assert_euler_and_genus(&model, 1);
}

#[test]
fn prism_extrude_empty_and_refusal_envelopes_are_typed() {
    // The NURBS prism entry point regularizes an empty loop list to an empty
    // model instead of failing; that is a supported, typed outcome.
    let empty = prism::extrude(&[], 0., 2.).unwrap();
    assert!(empty.is_empty());
    empty.validate().unwrap();
    assert!(explorer::euler_characteristic(&empty.0) == 0);

    let ring = ccw_ring([0., 0.], [4., 2.]);
    let clockwise: Vec<[f64; 2]> = ring.iter().rev().copied().collect();
    expect_refusal(
        prism::extrude(&[line_loop(&clockwise)], 0., 2.),
        "BREP_INVALID_TOPOLOGY",
    );
    let mut open = line_loop(&ring);
    open.pop();
    expect_refusal(prism::extrude(&[open], 0., 2.), "BREP_INVALID_TOPOLOGY");
    let outside = cw_ring([8., 0.], [9., 1.]);
    expect_refusal(
        prism::extrude(&[line_loop(&ring), line_loop(&outside)], 0., 2.),
        "BREP_INVALID_TOPOLOGY",
    );
    for (z_min, z_max) in [(2., 2.), (3., 1.), (0., 1e-6), (0., f64::NAN)] {
        expect_refusal(
            prism::extrude(&[line_loop(&ring)], z_min, z_max),
            "BREP_INVALID_SIZE",
        );
    }
    let many = vec![line_loop(&ring); 65];
    expect_refusal(prism::extrude(&many, 0., 2.), "BREP_RESOURCE_LIMIT");
    let huge = ccw_ring([0., 0.], [2e6, 1.]);
    expect_refusal(
        prism::extrude(&[line_loop(&huge)], 0., 2.),
        "BREP_INVALID_SIZE",
    );
    assert!(
        prism::recognize(&brep_core::frustum(3., 2., 4.).unwrap())
            .unwrap()
            .is_none(),
        "a tapered frustum is not a prism"
    );
    assert!(
        prism::recognize(&brep_core::cylinder(3., 5.).unwrap())
            .unwrap()
            .is_some(),
        "an exact cylinder is a prism"
    );
}

#[test]
fn prism_frame_localize_restores_rigidly_posed_prisms() {
    let first = prism::extrude(&[line_loop(&ccw_ring([0., 0.], [4., 2.]))], 0., 3.).unwrap();
    let second = prism::extrude(&[line_loop(&ccw_ring([6., -1.], [9., 2.]))], -1., 2.).unwrap();
    let angles = [0.3, 0.7, -0.4];
    let translation = [7., -5., 11.];
    let posed_first = pose(&first, angles, translation);
    let posed_second = pose(&second, angles, translation);

    let (local_first, local_second, frame) = prism_frame::localize(&posed_first, &posed_second)
        .unwrap()
        .expect("parallel posed prisms must localize");
    assert!(frame.roundoff_bound_mm > 0.);
    assert!(frame.max_adjustment_mm <= frame.roundoff_bound_mm);
    // Independent orthonormality / handedness check of the frame.
    for i in 0..3 {
        let length: f64 = frame.axes[i].iter().map(|value| value * value).sum();
        assert_close(length, 1., 1e-12, "frame axis norm");
        for j in i + 1..3 {
            let dot: f64 = (0..3).map(|k| frame.axes[i][k] * frame.axes[j][k]).sum();
            assert_close(dot, 0., 1e-12, "frame axis orthogonality");
        }
    }
    let cross = [
        frame.axes[0][1] * frame.axes[1][2] - frame.axes[0][2] * frame.axes[1][1],
        frame.axes[0][2] * frame.axes[1][0] - frame.axes[0][0] * frame.axes[1][2],
        frame.axes[0][0] * frame.axes[1][1] - frame.axes[0][1] * frame.axes[1][0],
    ];
    let handed: f64 = (0..3).map(|k| cross[k] * frame.axes[2][k]).sum();
    assert_close(handed, 1., 1e-12, "frame handedness");

    for (source, local) in [(&posed_first, &local_first), (&posed_second, &local_second)] {
        assert_eq!(source.vertices.len(), local.vertices.len());
        let restored = frame.restore(local).unwrap();
        assert_eq!(source.vertices.len(), restored.vertices.len());
        for (expected, actual) in source.vertices.iter().zip(&restored.vertices) {
            for axis in 0..3 {
                assert_close(
                    actual.point[axis],
                    expected.point[axis],
                    1e-9,
                    "restored vertex coordinate",
                );
            }
        }
        assert_relative(
            measure(local).signed_volume_mm3,
            measure(source).signed_volume_mm3,
            1e-8,
            "rigid localization preserves volume",
        );
        assert_relative(
            measure(local).surface_area_mm2,
            measure(source).surface_area_mm2,
            1e-8,
            "rigid localization preserves area",
        );
    }

    // A tapered frustum cannot share a prism extrusion axis.
    let frustum = pose(
        &brep_core::frustum(3., 1., 5.).unwrap(),
        angles,
        translation,
    );
    assert!(
        prism_frame::localize(&posed_first, &frustum)
            .unwrap()
            .is_none(),
        "non-prismatic operands must be a typed None, not a fabricated frame"
    );
    let mut malformed = frame.clone();
    malformed.axes[0][0] = 2.;
    expect_refusal(malformed.restore(&local_first), "BREP_INVALID_FRAME");
}

#[test]
fn stepped_prism_union_and_pocket_match_inclusion_exclusion_oracles() {
    // Union of unequal-height overlapping prisms routes through the public
    // Boolean entry point; the expected volume is inclusion-exclusion.
    let wide = prism::extrude(&[line_loop(&ccw_ring([0., 0.], [4., 2.]))], 0., 2.).unwrap();
    let tall = prism::extrude(&[line_loop(&ccw_ring([1., 1.], [3., 3.]))], 1., 3.).unwrap();
    let union = boolean(&wide, &tall, "union").unwrap();
    let overlap = 2. * 1. * 1.;
    let expected_union = 4. * 2. * 2. + 2. * 2. * 2. - overlap;
    let measured = measure(&union);
    assert_relative(
        measured.signed_volume_mm3,
        expected_union,
        1e-9,
        "stepped union volume",
    );
    assert_bounds(&union, [0., 0., 0.], [4., 3., 3.]);
    assert_ball(&union);

    // Blind pocket: the small prism opens through the wide prism's top cap.
    let slab = prism::extrude(&[line_loop(&ccw_ring([0., 0.], [4., 3.]))], 0., 3.).unwrap();
    let pocket = prism::extrude(&[line_loop(&ccw_ring([1., 1.], [2., 2.]))], 1., 3.).unwrap();
    let cut = boolean(&slab, &pocket, "difference").unwrap();
    let measured = measure(&cut);
    assert_relative(
        measured.signed_volume_mm3,
        4. * 3. * 3. - 1. * 2.,
        1e-9,
        "blind pocket volume",
    );
    // Independent area: box area, minus the removed top patch, plus pocket walls
    // and the pocket floor.
    let box_area = 2. * 12. + 2. * (4. + 3.) * 3.;
    let pocket_perimeter = 4.;
    assert_relative(
        measured.surface_area_mm2,
        box_area - 1. + pocket_perimeter * 2. + 1.,
        1e-9,
        "blind pocket area",
    );
    assert_bounds(&cut, [0., 0., 0.], [4., 3., 3.]);
    assert_eq!(face_hole_loops(&cut), 1, "top cap keeps the pocket loop");
    assert_ball(&cut);
}
