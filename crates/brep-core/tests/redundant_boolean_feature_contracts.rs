//! Redundant independent-oracle contracts for B-rep Boolean variants and
//! simple feature edits.
//!
//! Every assertion here is checked against an oracle that is derived outside
//! the operation under test: exact interval volumes for orthogonal boxes,
//! closed-form circular/rectangular section formulas for the analytic and
//! faceted blends, tangent-line polygon shoelace areas for the declared
//! faceted fillet, inclusion-exclusion for regularized Booleans, spherical-cap
//! formulas for the tolerant box/sphere candidate, and extent-addition
//! formulas for the polyhedral Minkowski sum. Configurations that the
//! operation envelope refuses are pinned to their actual typed error code
//! instead of accepting any outcome.

use brep_core::boolean_robustness::{BooleanOperandKind, classify_boolean_operand};
use brep_core::minkowski3d::{
    SourceMesh, certify as minkowski_certify, verify as minkowski_verify,
};
use brep_core::network_boolean::{NetworkEnd, NetworkPiece, network_boolean};
use brep_core::retained_uv_boolean::build_uv_region_sheet;
use brep_core::same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion};
use brep_core::{
    EXACT_ANALYTIC_SHELL_CAPABILITY, EXACT_CONVEX_CHAMFER_CAPABILITY,
    EXACT_CONVEX_PRISM_FILLET_CAPABILITY, EXACT_VARIABLE_RADIUS_FILLET_CAPABILITY,
};
use brep_core::{
    Model, analysis::mass_properties, analytic_chamfer, analytic_fillet, analytic_fillet_chain,
    analytic_shell, boolean, chamfer, chamfer_edges, cuboid, exact_analytic_shell,
    exact_convex_chamfer, exact_convex_prism_fillet, exact_variable_radius_fillet, fillet,
    fillet_edges, sphere, tolerant_boolean, transform,
};
use brep_topology::explorer;
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use std::f64::consts::PI;

// ---------------------------------------------------------------------------
// Shared oracles and helpers
// ---------------------------------------------------------------------------

fn volume(model: &Model) -> f64 {
    if model.is_empty() {
        return 0.;
    }
    mass_properties(model, 1e-7, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn area(model: &Model) -> f64 {
    if model.is_empty() {
        return 0.;
    }
    mass_properties(model, 1e-7, 2_000_000)
        .unwrap()
        .surface_area_mm2
}

fn relative(actual: f64, expected: f64) -> f64 {
    if expected.abs() <= 1e-9 {
        (actual - expected).abs()
    } else {
        (actual - expected).abs() / expected.abs()
    }
}

fn assert_near(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        relative(actual, expected) <= tolerance,
        "{what}: actual={actual} expected={expected} relative={:.3e}",
        relative(actual, expected)
    );
}

fn assert_volume(actual: f64, expected: f64, what: &str) {
    assert_near(actual, expected, 1e-9, what);
}

fn assert_area(actual: f64, expected: f64, what: &str) {
    assert_near(actual, expected, 1e-9, what);
}

fn euler(model: &Model) -> i64 {
    model.vertices.len() as i64 - model.edges.len() as i64 + model.faces.len() as i64
}

/// Closed manifold ownership: no boundary/non-manifold edges, closed shells,
/// two opposite uses per non-degenerate edge, and all faces owned once.
fn assert_closed_solid(model: &Model, expected_components: Option<usize>) {
    assert!(!model.is_empty(), "expected a closed non-empty solid");
    let report = model.validate().unwrap();
    assert!(report.topology_valid, "{report:?}");
    assert_eq!(report.boundary_edge_count, 0, "{report:?}");
    assert!(explorer::boundary_edges(&model.0).is_empty());
    assert!(explorer::non_manifold_edges(&model.0).is_empty());
    assert!(explorer::isolated_vertices(&model.0).is_empty());
    if let Some(expected_components) = expected_components {
        assert_eq!(
            explorer::connected_face_components(&model.0),
            expected_components
        );
    }
    assert_eq!(
        model
            .shells
            .iter()
            .map(|shell| shell.faces.len())
            .sum::<usize>(),
        model.faces.len()
    );
    assert!(model.shells.iter().all(|shell| shell.closed));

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
    for (edge_id, directions) in uses.iter().enumerate() {
        if model.edges[edge_id].degenerate {
            continue;
        }
        assert_eq!(directions.len(), 2, "edge {edge_id} uses");
        assert_ne!(directions[0], directions[1], "edge {edge_id} orientation");
    }
}

fn box_10_8_6() -> Model {
    cuboid([0., 0., 0.], [10., 8., 6.]).unwrap()
}

fn edge_between(model: &Model, a: [f64; 3], b: [f64; 3]) -> usize {
    let close = |p: [f64; 3], q: [f64; 3]| (0..3).all(|axis| (p[axis] - q[axis]).abs() <= 1e-12);
    model
        .edges
        .iter()
        .position(|edge| {
            let p = model.vertices[edge.vertices[0]].point;
            let q = model.vertices[edge.vertices[1]].point;
            (close(p, a) && close(q, b)) || (close(p, b) && close(q, a))
        })
        .unwrap_or_else(|| panic!("edge {a:?}..{b:?} not found"))
}

fn face_on(model: &Model, axis: usize, value: f64) -> usize {
    model
        .faces
        .iter()
        .position(|face| {
            face.surface
                .control_points
                .iter()
                .flatten()
                .all(|point| (point[axis] - value).abs() <= 1e-12)
        })
        .unwrap_or_else(|| panic!("face on axis {axis} = {value} not found"))
}

fn all_faces_planar(model: &Model) -> bool {
    model
        .faces
        .iter()
        .all(|face| face.surface.degree_u == 1 && face.surface.degree_v == 1)
}

fn has_curved_face(model: &Model) -> bool {
    model
        .faces
        .iter()
        .any(|face| face.surface.degree_u > 1 || face.surface.degree_v > 1)
}

/// Tangent-line geometry of the declared faceted fillet around one
/// perpendicular cuboid edge (`radius` in the two adjacent face planes,
/// unit corner coordinates). Returns the removed cross-section area, the
/// facet-polyline length, and the remaining edge intercept on each face.
///
/// Facet `i` is the tangent line at angle `i * (PI / 2) / segments`; its
/// removed-side half-plane is `cos(phi) * s + sin(phi) * t < R`, with
/// `R = radius * (cos(phi) + sin(phi) - 1)`. The removed cross-section is the
/// union of the corner triangles, whose boundary is enumerated explicitly.
fn faceted_fillet_cross_section(radius: f64, segments: usize) -> (f64, f64, f64) {
    let facets: Vec<(f64, f64)> = (1..segments)
        .map(|index| {
            let phi = index as f64 * (PI / 2.) / segments as f64;
            (phi.cos(), phi.sin())
        })
        .collect();
    let line_distance = |(cosine, sine): (f64, f64)| radius * (cosine + sine - 1.);
    let axis_intercept_s = |(cosine, sine): (f64, f64)| line_distance((cosine, sine)) / cosine;
    let last = *facets.last().unwrap();
    let first = facets[0];
    let mut boundary = vec![(axis_intercept_s(last), 0.)];
    for pair in facets.windows(2).rev() {
        let (c1, s1) = pair[1];
        let (c2, s2) = pair[0];
        let r1 = line_distance((c1, s1));
        let r2 = line_distance((c2, s2));
        let determinant = c1 * s2 - c2 * s1;
        boundary.push((
            (r1 * s2 - r2 * s1) / determinant,
            (c1 * r2 - c2 * r1) / determinant,
        ));
    }
    boundary.push((0., line_distance(first) / first.1));

    let mut polygon = vec![(0., 0.)];
    polygon.extend(boundary.iter().copied());
    let area = 0.5
        * polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .map(|(a, b)| a.0 * b.1 - a.1 * b.0)
            .sum::<f64>()
            .abs();
    let chain = boundary
        .windows(2)
        .map(|pair| (pair[0].0 - pair[1].0).hypot(pair[0].1 - pair[1].1))
        .sum();
    (area, chain, axis_intercept_s(last))
}

fn translate(model: &Model, at: [f64; 3]) -> Model {
    transform::affine(
        model,
        [
            [1., 0., 0., at[0]],
            [0., 1., 0., at[1]],
            [0., 0., 1., at[2]],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

// ---------------------------------------------------------------------------
// Fillet / chamfer faceted edge features
// ---------------------------------------------------------------------------

#[test]
fn chamfer_single_edge_matches_triangular_prism_and_area_oracle() {
    let source = box_10_8_6();
    assert_volume(volume(&source), 480., "source volume");
    assert_area(area(&source), 376., "source area");
    // Vertical edge at (x, y) = (10, 8); its length is the 6 mm z extent.
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let cut = chamfer(&source, edge, 1.).unwrap();
    assert_closed_solid(&cut, Some(1));

    // Removed material is a right triangular prism: 0.5 * d^2 * length.
    let length = 6.;
    let removed = 0.5 * 1. * 1. * length;
    assert_volume(volume(&cut), 480. - removed, "chamfer volume");
    assert!(volume(&cut) > 0.);
    // Area: the two edge-adjacent faces lose `length * d` each, the two cap
    // faces lose a d x d right triangle each, and one chamfer face of
    // `length * d * sqrt(2)` is added.
    let expected_area = 376. - 2. * length * 1. - 2. * 0.5 + length * 2f64.sqrt();
    assert_area(area(&cut), expected_area, "chamfer area");
    assert!(
        area(&cut) < area(&source),
        "a chamfer near a convex edge reduces total area"
    );

    // Closed convex polytope counts and Euler characteristic.
    assert_eq!(cut.vertices.len(), 10);
    assert_eq!(cut.edges.len(), 15);
    assert_eq!(cut.faces.len(), 7);
    assert_eq!(euler(&cut), 2);
    assert!(all_faces_planar(&cut));
}

#[test]
fn chamfer_connected_chain_matches_inclusion_exclusion_oracle() {
    let source = box_10_8_6();
    // Two perpendicular top edges meeting at the shared vertex (10, 0, 6):
    // one of length 10 along x, one of length 8 along y.
    let along_x = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);
    let along_y = edge_between(&source, [10., 0., 6.], [10., 8., 6.]);
    let cut = chamfer_edges(&source, &[along_x, along_y], 1.).unwrap();
    assert_closed_solid(&cut, Some(1));

    let first = 0.5 * 1. * 1. * 10.;
    let second = 0.5 * 1. * 1. * 8.;
    // Both removed prisms contain the 1 x 1 x 6 corner neighbourhood; their
    // intersection is a tetrahedral corner region of volume d^3 / 3.
    let overlap = 1. / 3.;
    assert_volume(
        volume(&cut),
        480. - (first + second - overlap),
        "chain volume",
    );
    assert!(area(&cut) > 0.);
    assert!(area(&cut) < area(&source));
    assert_eq!(cut.faces.len(), 8);
    assert_eq!(euler(&cut), 2);
    assert!(all_faces_planar(&cut));
}

#[test]
fn faceted_fillet_volume_matches_tangent_polygon_oracle() {
    let source = box_10_8_6();
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let length = 6.;
    for segments in [2usize, 3, 4, 8] {
        let cut = fillet(&source, edge, 1., segments).unwrap();
        assert_closed_solid(&cut, Some(1));
        let (removed_area, _, _) = faceted_fillet_cross_section(1., segments);
        // Independent closed form for the same tangent polygon: the retained
        // area in the r x r corner square is `n * tan(pi / (4 n))`.
        let closed_form = 1. - segments as f64 * (PI / (4. * segments as f64)).tan();
        assert_near(removed_area, closed_form, 1e-12, "cross-section identity");
        assert_volume(
            volume(&cut),
            480. - length * removed_area,
            &format!("faceted fillet volume segments={segments}"),
        );
        assert!(volume(&cut) < 480.);
        // Declared topology: one planar tangent face per interior tangent
        // plane; V = 2n + 6, E = 3n + 9, F = n + 5.
        assert_eq!(cut.faces.len(), segments + 5, "segments={segments}");
        assert_eq!(cut.vertices.len(), 2 * segments + 6, "segments={segments}");
        assert_eq!(cut.edges.len(), 3 * segments + 9, "segments={segments}");
        assert_eq!(euler(&cut), 2);
        assert!(all_faces_planar(&cut));
    }
}

#[test]
fn faceted_fillet_area_matches_facet_chain_oracle() {
    let source = box_10_8_6();
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let length = 6.;
    for segments in [2usize, 4, 8] {
        let cut = fillet(&source, edge, 1., segments).unwrap();
        let (removed_area, chain, intercept) = faceted_fillet_cross_section(1., segments);
        // Both adjacent faces lose a strip of width `intercept`; both caps
        // lose the removed cross-section; the tangent facets add one extruded
        // rectangle per facet segment.
        let expected_area = 376. - 2. * length * intercept - 2. * removed_area + length * chain;
        assert_area(
            area(&cut),
            expected_area,
            &format!("faceted fillet area segments={segments}"),
        );
    }
}

#[test]
fn fillet_chain_removal_is_bounded_by_independent_single_edge_estimates() {
    let source = box_10_8_6();
    let along_x = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);
    let along_y = edge_between(&source, [10., 0., 6.], [10., 8., 6.]);
    let segments = 8;
    let cut = fillet_edges(&source, &[along_x, along_y], 1., segments).unwrap();
    assert_closed_solid(&cut, Some(1));

    let (removed_area, _, _) = faceted_fillet_cross_section(1., segments);
    let first = removed_area * 10.;
    let second = removed_area * 8.;
    let removed = 480. - volume(&cut);
    // The two independent prism removals overlap near the shared corner, so
    // the union is strictly larger than either single removal and strictly
    // smaller than their sum.
    assert!(
        removed > first.max(second),
        "chain removal {removed} must exceed max({first}, {second})"
    );
    assert!(
        removed < first + second,
        "chain removal {removed} must be less than the sum {}",
        first + second
    );
    assert_eq!(cut.faces.len(), 6 + 2 * (segments - 1));
    assert_eq!(euler(&cut), 2);
}

#[test]
fn edge_features_refuse_oversized_invalid_and_malformed_requests() {
    let source = box_10_8_6();
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let other = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);

    // Sizes that consume adjacent faces are refused as unsupported.
    assert_eq!(
        fillet(&source, edge, 100., 8).unwrap_err().code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    assert_eq!(
        chamfer(&source, edge, 100.).unwrap_err().code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    // Unknown/duplicate/empty selections are selection errors.
    assert_eq!(
        chamfer(&source, usize::MAX, 1.).unwrap_err().code,
        "BREP_INVALID_SELECTION"
    );
    assert_eq!(
        fillet_edges(&source, &[edge, edge], 1., 8)
            .unwrap_err()
            .code,
        "BREP_INVALID_SELECTION"
    );
    assert_eq!(
        chamfer_edges(&source, &[], 1.).unwrap_err().code,
        "BREP_INVALID_SELECTION"
    );
    // Range checks happen before geometry.
    assert_eq!(
        chamfer(&source, edge, 0.).unwrap_err().code,
        "BREP_INVALID_SIZE"
    );
    assert_eq!(
        chamfer(&source, edge, f64::NAN).unwrap_err().code,
        "BREP_INVALID_SIZE"
    );
    assert_eq!(
        fillet(&source, edge, 0., 8).unwrap_err().code,
        "BREP_INVALID_SIZE"
    );
    assert_eq!(
        fillet(&source, edge, 1., 1).unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );
    assert_eq!(
        fillet(&source, edge, 1., 33).unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );
    // A chain whose edges do not share a vertex is refused, not silently cut.
    assert_eq!(
        fillet_edges(&source, &[other, edge], 1., 8)
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    assert_eq!(
        chamfer_edges(&source, &[other, edge], 1.).unwrap_err().code,
        "BREP_UNSUPPORTED_OPERATION"
    );
}

#[test]
fn edge_features_refuse_concave_bodies_and_cavity_operands() {
    // L-shaped orthogonal body: convex_planes must refuse it, and the concave
    // edge itself must never be silently rounded.
    let l_shape = boolean(
        &cuboid([0., 0., 0.], [3., 1., 2.]).unwrap(),
        &cuboid([0., 0., 0.], [1., 3., 2.]).unwrap(),
        "union",
    )
    .unwrap();
    assert_volume(volume(&l_shape), 6. + 6. - 2., "L-shape volume");
    let concave = l_shape
        .edges
        .iter()
        .position(|edge| {
            let a = l_shape.vertices[edge.vertices[0]].point;
            let b = l_shape.vertices[edge.vertices[1]].point;
            a[0] == 1. && a[1] == 1. && b[0] == 1. && b[1] == 1. && a[2] != b[2]
        })
        .unwrap();
    assert_eq!(
        fillet_edges(&l_shape, &[concave], 0.2, 4).unwrap_err().code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    assert_eq!(
        chamfer_edges(&l_shape, &[concave], 0.2).unwrap_err().code,
        "BREP_UNSUPPORTED_OPERATION"
    );

    // A body with an inner shell (cavity) is outside the single convex body
    // envelope of both edge operations.
    let cavity = boolean(
        &cuboid([0., 0., 0.], [4., 4., 4.]).unwrap(),
        &cuboid([1., 1., 1.], [3., 3., 3.]).unwrap(),
        "difference",
    )
    .unwrap();
    assert_eq!(cavity.bodies[0].inner_shells.len(), 1);
    let cavity_edge = cavity
        .edges
        .iter()
        .position(|edge| {
            let a = cavity.vertices[edge.vertices[0]].point;
            let b = cavity.vertices[edge.vertices[1]].point;
            a[2] == 0. && b[2] == 0. && a[0] != b[0]
        })
        .unwrap();
    assert_eq!(
        fillet_edges(&cavity, &[cavity_edge], 0.2, 4)
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    assert_eq!(
        chamfer_edges(&cavity, &[cavity_edge], 0.2)
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_OPERATION"
    );
}

// ---------------------------------------------------------------------------
// Analytic features re-exported at the crate root
// ---------------------------------------------------------------------------

#[test]
fn analytic_fillet_matches_circular_corner_volume_and_area_oracles() {
    let source = box_10_8_6();
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let (cut, certificate) = analytic_fillet(&source, edge, 1.).unwrap();
    assert_eq!(certificate.capability, "analytic-fillet/1");
    assert!(certificate.complete);
    assert!(certificate.permits_topology_change());
    assert_closed_solid(&cut, Some(1));
    assert!(
        has_curved_face(&cut),
        "analytic fillet must retain a cylinder"
    );
    assert!(cut.bodies[0].inner_shells.is_empty());

    let length = 6.;
    // Vertical edge of an orthogonal box: exactly one quarter-cylinder is cut
    // away, so the removed cross-section is 1 - pi/4.
    assert_volume(
        volume(&cut),
        480. - (1. - PI / 4.) * 1. * 1. * length,
        "analytic fillet volume",
    );
    // Faces lose a length x r strip each, caps lose a (1 - pi/4) r^2 corner
    // each, and the quarter cylinder adds length * (pi r / 2).
    let expected_area = 376. - 2. * length * 1. - 2. * (1. - PI / 4.) * 1. + length * PI * 1. / 2.;
    assert_area(area(&cut), expected_area, "analytic fillet area");
    assert_eq!(cut.faces.len(), 7);
    assert_eq!(euler(&cut), 2);
}

#[test]
fn analytic_fillet_refuses_unsupported_edges_radii_and_operands() {
    let source = box_10_8_6();
    let vertical = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let horizontal = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);
    // Only vertical cuboid edges are admitted by the walking-slice construction.
    assert_eq!(
        analytic_fillet(&source, horizontal, 1.).unwrap_err().code,
        "BREP_ANALYTIC_FILLET_REFUSED"
    );
    for radius in [0., -1., f64::NAN, 100.] {
        assert_eq!(
            analytic_fillet(&source, vertical, radius).unwrap_err().code,
            "BREP_ANALYTIC_FILLET_REFUSED",
            "radius={radius}"
        );
    }
    let l_shape = boolean(
        &cuboid([0., 0., 0.], [3., 1., 2.]).unwrap(),
        &cuboid([0., 0., 0.], [1., 3., 2.]).unwrap(),
        "union",
    )
    .unwrap();
    assert_eq!(
        analytic_fillet(&l_shape, 0, 1.).unwrap_err().code,
        "BREP_ANALYTIC_FILLET_REFUSED"
    );
}

#[test]
fn analytic_fillet_chain_rounds_two_vertical_edges() {
    let source = box_10_8_6();
    let first = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let second = edge_between(&source, [0., 0., 0.], [0., 0., 6.]);
    let (cut, certificate) = analytic_fillet_chain(&source, &[first, second], 1.).unwrap();
    assert_eq!(certificate.capability, "analytic-fillet/1");
    assert!(certificate.complete);
    assert_closed_solid(&cut, Some(1));

    let length = 6.;
    assert_volume(
        volume(&cut),
        480. - 2. * (1. - PI / 4.) * length,
        "analytic fillet chain volume",
    );
    let expected_area =
        376. - 4. * length * 1. - 4. * (1. - PI / 4.) * 1. + 2. * length * PI * 1. / 2.;
    assert_area(area(&cut), expected_area, "analytic fillet chain area");
    assert_eq!(cut.faces.len(), 8);
    assert_eq!(euler(&cut), 2);
}

#[test]
fn analytic_chamfer_matches_triangular_cut_volume_and_area_oracles() {
    let source = box_10_8_6();
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let (cut, certificate) = analytic_chamfer(&source, edge, 1.).unwrap();
    assert_eq!(certificate.capability, "analytic-chamfer/1");
    assert!(certificate.complete);
    assert!(certificate.permits_topology_change());
    assert_closed_solid(&cut, Some(1));

    let length = 6.;
    assert_volume(
        volume(&cut),
        480. - 0.5 * 1. * 1. * length,
        "analytic chamfer volume",
    );
    assert_area(
        area(&cut),
        376. - 2. * length * 1. - 1. + length * 2f64.sqrt(),
        "analytic chamfer area",
    );
    // The analytic chamfer claim is planar: no faceted/curved substitute.
    assert!(all_faces_planar(&cut));
    assert_eq!(cut.faces.len(), 7);
    assert_eq!(euler(&cut), 2);
}

#[test]
fn analytic_chamfer_refuses_horizontal_and_invalid_distances() {
    let source = box_10_8_6();
    let vertical = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let horizontal = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);
    assert_eq!(
        analytic_chamfer(&source, horizontal, 1.).unwrap_err().code,
        "BREP_ANALYTIC_CHAMFER_REFUSED"
    );
    for distance in [0., -1., f64::NAN, 100.] {
        assert_eq!(
            analytic_chamfer(&source, vertical, distance)
                .unwrap_err()
                .code,
            "BREP_ANALYTIC_CHAMFER_REFUSED",
            "distance={distance}"
        );
    }
}

#[test]
fn analytic_shell_builds_a_closed_cavity_with_planar_offset_volume() {
    let source = box_10_8_6();
    let (shell, certificate) = analytic_shell(&source, 1.).unwrap();
    assert_eq!(certificate.capability, "analytic-shell/1");
    assert!(certificate.complete);
    assert_closed_solid(&shell, Some(2));
    assert_eq!(shell.bodies.len(), 1);
    assert_eq!(shell.shells.len(), 2);
    assert_eq!(shell.bodies[0].inner_shells.len(), 1);

    // Closed inward offset: cavity is inset by the thickness on all six sides.
    let outer = 10. * 8. * 6.;
    let cavity = (10. - 2.) * (8. - 2.) * (6. - 2.);
    assert_volume(volume(&shell), outer - cavity, "analytic shell volume");
    // Surface area is the outer box plus the exact inner box boundary.
    let outer_area = 2. * (10. * 8. + 10. * 6. + 8. * 6.);
    let inner_area = 2. * (8. * 6. + 8. * 4. + 6. * 4.);
    assert_area(area(&shell), outer_area + inner_area, "analytic shell area");
}

#[test]
fn analytic_shell_refuses_collapse_and_unsupported_operands() {
    let source = box_10_8_6();
    for thickness in [0., -1., f64::NAN, 3.5, 100.] {
        assert_eq!(
            analytic_shell(&source, thickness).unwrap_err().code,
            "BREP_ANALYTIC_SHELL_REFUSED",
            "thickness={thickness}"
        );
    }
    let l_shape = boolean(
        &cuboid([0., 0., 0.], [3., 1., 2.]).unwrap(),
        &cuboid([0., 0., 0.], [1., 3., 2.]).unwrap(),
        "union",
    )
    .unwrap();
    assert_eq!(
        analytic_shell(&l_shape, 0.25).unwrap_err().code,
        "BREP_ANALYTIC_SHELL_REFUSED"
    );
}

// ---------------------------------------------------------------------------
// Exact successor features
// ---------------------------------------------------------------------------

#[test]
fn exact_convex_prism_fillet_matches_circular_corner_oracles() {
    let source = box_10_8_6();
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let rounded = exact_convex_prism_fillet(&source, &[edge], 1.).unwrap();
    assert_eq!(
        rounded.feature.capability,
        EXACT_CONVEX_PRISM_FILLET_CAPABILITY
    );
    assert!(rounded.feature.complete);
    assert!(rounded.audit.ok, "{:?}", rounded.audit);
    assert!(rounded.naming_complete);
    assert_closed_solid(&rounded.model, Some(1));
    // Exact circular profile: faceted joins are not admitted here.
    assert!(has_curved_face(&rounded.model));

    let length = 6.;
    assert_volume(
        volume(&rounded.model),
        480. - (1. - PI / 4.) * length,
        "exact prism fillet volume",
    );
    assert_area(
        area(&rounded.model),
        376. - 2. * length - 2. * (1. - PI / 4.) + length * PI / 2.,
        "exact prism fillet area",
    );
    assert_eq!(rounded.model.faces.len(), 7);
    assert_eq!(euler(&rounded.model), 2);
}

#[test]
fn exact_convex_prism_fillet_rounds_multiple_longitudinal_edges() {
    let source = box_10_8_6();
    let first = edge_between(&source, [0., 0., 0.], [0., 0., 6.]);
    let second = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let rounded = exact_convex_prism_fillet(&source, &[first, second], 1.).unwrap();
    assert!(rounded.audit.ok, "{:?}", rounded.audit);
    assert_closed_solid(&rounded.model, Some(1));
    assert_volume(
        volume(&rounded.model),
        480. - 2. * (1. - PI / 4.) * 6.,
        "two-edge exact prism fillet volume",
    );
    assert_eq!(rounded.model.faces.len(), 8);
    assert_eq!(euler(&rounded.model), 2);
}

#[test]
fn exact_convex_prism_fillet_refuses_cap_chains_and_invalid_radius() {
    let source = box_10_8_6();
    let vertical = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let cap_edge = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);
    // A second selection that is not longitudinal in the first edge's prism
    // frame requires the unavailable valence-3/cap transition proof.
    assert_eq!(
        exact_convex_prism_fillet(&source, &[vertical, cap_edge], 1.)
            .unwrap_err()
            .code,
        "BREP_EXACT_FILLET_REFUSED"
    );
    for radius in [0., -1., f64::NAN] {
        assert_eq!(
            exact_convex_prism_fillet(&source, &[vertical], radius)
                .unwrap_err()
                .code,
            "BREP_EXACT_FILLET_REFUSED",
            "radius={radius}"
        );
    }
}

#[test]
fn exact_convex_chamfer_matches_support_plane_oracles() {
    let source = box_10_8_6();
    let edge = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let cut = exact_convex_chamfer(&source, &[edge], 1.).unwrap();
    assert_eq!(cut.feature.capability, EXACT_CONVEX_CHAMFER_CAPABILITY);
    assert!(cut.audit.ok, "{:?}", cut.audit);
    assert!(cut.naming_complete);
    assert_closed_solid(&cut.model, Some(1));
    assert!(all_faces_planar(&cut.model));
    assert_volume(volume(&cut.model), 480. - 3., "exact chamfer volume");
    assert_area(
        area(&cut.model),
        376. - 2. * 6. - 1. + 6. * 2f64.sqrt(),
        "exact chamfer area",
    );

    // Connected two-edge chain: same inclusion-exclusion oracle as the
    // non-audited faceted chamfer path.
    let along_x = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);
    let along_y = edge_between(&source, [10., 0., 6.], [10., 8., 6.]);
    let chain = exact_convex_chamfer(&source, &[along_x, along_y], 1.).unwrap();
    assert!(chain.audit.ok, "{:?}", chain.audit);
    assert_closed_solid(&chain.model, Some(1));
    assert_volume(
        volume(&chain.model),
        480. - (5. + 4. - 1. / 3.),
        "exact chamfer chain volume",
    );
}

#[test]
fn exact_analytic_shell_matches_planar_offset_volume_oracles() {
    let source = box_10_8_6();
    let top = face_on(&source, 2, 6.);

    // Closed inward offset on all six faces: an inner cavity shell.
    let closed = exact_analytic_shell(&source, &[], 1., "inward").unwrap();
    assert_eq!(closed.feature.capability, EXACT_ANALYTIC_SHELL_CAPABILITY);
    assert!(closed.feature.complete);
    assert!(closed.audit.ok, "{:?}", closed.audit);
    assert!(closed.naming_complete);
    assert_closed_solid(&closed.model, Some(2));
    assert_eq!(closed.model.bodies[0].inner_shells.len(), 1);
    assert_volume(
        volume(&closed.model),
        480. - (10. - 2.) * (8. - 2.) * (6. - 2.),
        "exact closed shell volume",
    );

    // A single opening extends the cavity through the selected +Z face:
    // the cavity reaches z = max but stays inset on the other five faces.
    let open = exact_analytic_shell(&source, &[top], 1., "inward").unwrap();
    assert!(open.audit.ok, "{:?}", open.audit);
    assert_closed_solid(&open.model, Some(1));
    assert!(open.model.bodies[0].inner_shells.is_empty());
    assert_volume(
        volume(&open.model),
        480. - (10. - 2.) * (8. - 2.) * (6. - 1.),
        "exact open-top shell volume",
    );

    // Outward offset: envelope grown by the thickness on all sides minus the
    // original body, i.e. exactly the material added outside the source.
    let outward = exact_analytic_shell(&source, &[], 1., "outward").unwrap();
    assert!(outward.audit.ok, "{:?}", outward.audit);
    assert_closed_solid(&outward.model, Some(2));
    assert_volume(
        volume(&outward.model),
        (10. + 2.) * (8. + 2.) * (6. + 2.) - 480.,
        "exact outward shell volume",
    );
}

#[test]
fn exact_analytic_shell_refuses_adjacent_openings_and_invalid_requests() {
    let source = box_10_8_6();
    let top = face_on(&source, 2, 6.);
    let side = face_on(&source, 0, 10.);
    // Adjacent planar openings need corner-transition ownership that the
    // exact successor does not claim.
    assert_eq!(
        exact_analytic_shell(&source, &[top, side], 1., "inward")
            .unwrap_err()
            .code,
        "BREP_ANALYTIC_SHELL_TRANSITION_REFUSED"
    );
    // Duplicate openings, invalid direction, and invalid thickness are
    // request-level refusals.
    assert_eq!(
        exact_analytic_shell(&source, &[top, top], 1., "inward")
            .unwrap_err()
            .code,
        "BREP_ANALYTIC_SHELL_REFUSED"
    );
    assert_eq!(
        exact_analytic_shell(&source, &[], 1., "sideways")
            .unwrap_err()
            .code,
        "BREP_ANALYTIC_SHELL_REFUSED"
    );
    for thickness in [0., -1., f64::NAN] {
        assert_eq!(
            exact_analytic_shell(&source, &[], thickness, "inward")
                .unwrap_err()
                .code,
            "BREP_ANALYTIC_SHELL_REFUSED",
            "thickness={thickness}"
        );
    }
    // A positive thickness that collapses the cavity is a *feasibility*
    // refusal, distinct from the request-level range refusal above.
    for thickness in [3.5, 100.] {
        assert_eq!(
            exact_analytic_shell(&source, &[], thickness, "inward")
                .unwrap_err()
                .code,
            "BREP_ANALYTIC_SHELL_FEASIBILITY_REFUSED",
            "thickness={thickness}"
        );
    }
}

#[test]
fn exact_variable_radius_fillet_matches_linear_radius_integral() {
    let source = box_10_8_6();
    let vertical = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let rounded = exact_variable_radius_fillet(&source, &[vertical], &[[0.5, 1.]]).unwrap();
    assert_eq!(
        rounded.feature.capability,
        EXACT_VARIABLE_RADIUS_FILLET_CAPABILITY
    );
    assert!(rounded.audit.ok, "{:?}", rounded.audit);
    assert!(rounded.naming_complete);
    assert_closed_solid(&rounded.model, Some(1));
    // The radius law is linear in z, so the removed cross-section is
    // (1 - pi/4) * r(z)^2 and integrates to (r0^2 + r0 r1 + r1^2) / 3.
    let (r0, r1, length) = (0.5, 1.0, 6.);
    let removed = (1. - PI / 4.) * length * (r0 * r0 + r0 * r1 + r1 * r1) / 3.;
    assert_volume(
        volume(&rounded.model),
        480. - removed,
        "variable fillet volume",
    );

    // Any single cuboid edge is admitted through the rigid-frame relocation,
    // including a horizontal one; the same linear-law integral applies.
    let horizontal = edge_between(&source, [0., 0., 6.], [10., 0., 6.]);
    let moved = exact_variable_radius_fillet(&source, &[horizontal], &[[0.5, 1.]]).unwrap();
    assert!(moved.audit.ok, "{:?}", moved.audit);
    assert_closed_solid(&moved.model, Some(1));
    let removed_horizontal = (1. - PI / 4.) * 10. * (r0 * r0 + r0 * r1 + r1 * r1) / 3.;
    assert_volume(
        volume(&moved.model),
        480. - removed_horizontal,
        "variable fillet horizontal-edge volume",
    );
}

#[test]
fn exact_variable_radius_fillet_refuses_constant_law_and_multi_edge_requests() {
    let source = box_10_8_6();
    let vertical = edge_between(&source, [10., 8., 0.], [10., 8., 6.]);
    let second = edge_between(&source, [0., 0., 0.], [0., 0., 6.]);
    // Constant radius must use the constant-radius capabilities, not a
    // silently substituted linear law.
    assert_eq!(
        exact_variable_radius_fillet(&source, &[vertical], &[[1., 1.]])
            .unwrap_err()
            .code,
        "BREP_VARIABLE_RADIUS_FILLET_REFUSED"
    );
    assert_eq!(
        exact_variable_radius_fillet(&source, &[vertical, second], &[[0.5, 1.]])
            .unwrap_err()
            .code,
        "BREP_VARIABLE_RADIUS_FILLET_REFUSED"
    );
    for radii in [[0., 1.], [0.5, -1.], [f64::NAN, 1.]] {
        assert_eq!(
            exact_variable_radius_fillet(&source, &[vertical], &[radii])
                .unwrap_err()
                .code,
            "BREP_VARIABLE_RADIUS_FILLET_REFUSED",
            "radii={radii:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Boolean variants
// ---------------------------------------------------------------------------

#[test]
fn boolean_with_multi_body_operands_obeys_set_identities() {
    // First operand: two disjoint closed bodies (one body per component).
    let left = cuboid([0., 0., 0.], [2., 2., 2.]).unwrap();
    let right = cuboid([5., 0., 0.], [7., 2., 2.]).unwrap();
    let multi = boolean(&left, &right, "union").unwrap();
    assert_eq!(multi.bodies.len(), 2);
    assert_closed_solid(&multi, Some(2));
    let va = 16.;
    assert_volume(volume(&multi), va, "multi-body union volume");

    let cutter = cuboid([1., 1., 1.], [3., 3., 3.]).unwrap();
    let vb = 8.;
    // The cutter overlaps only the first body, in the [1, 2]^3 unit cube.
    let vi = 1.;
    let union = boolean(&multi, &cutter, "union").unwrap();
    let intersection = boolean(&multi, &cutter, "intersection").unwrap();
    let difference = boolean(&multi, &cutter, "difference").unwrap();
    assert_closed_solid(&union, Some(2));
    assert_closed_solid(&intersection, Some(1));
    assert_closed_solid(&difference, Some(2));
    assert_volume(volume(&union), va + vb - vi, "multi-body union");
    assert_volume(volume(&intersection), vi, "multi-body intersection");
    assert_volume(volume(&difference), va - vi, "multi-body difference");
    // Inclusion-exclusion and difference decomposition identities.
    assert_volume(
        volume(&union) + volume(&intersection),
        va + vb,
        "multi-body inclusion-exclusion",
    );
    assert_volume(
        volume(&difference) + volume(&intersection),
        va,
        "multi-body difference decomposition",
    );
}

#[test]
fn boolean_multi_body_cutter_removes_exact_interval_volumes() {
    let big = cuboid([-2., -2., -2.], [4., 4., 4.]).unwrap();
    assert_volume(volume(&big), 6. * 6. * 6., "big box volume");
    // Cutter operand itself has two disjoint bodies, both fully inside `big`.
    let first = cuboid([1., 1., 1.], [2., 2., 2.]).unwrap();
    let second = cuboid([-1., -1., -1.], [0.5, 0.5, 0.5]).unwrap();
    let cutter = boolean(&first, &second, "union").unwrap();
    assert_eq!(cutter.bodies.len(), 2);
    assert_volume(volume(&cutter), 1. + 1.5f64.powi(3), "cutter volume");

    let cut = boolean(&big, &cutter, "difference").unwrap();
    assert_closed_solid(&cut, Some(3));
    assert_eq!(cut.bodies.len(), 1);
    assert_eq!(cut.shells.len(), 3);
    assert_eq!(cut.bodies[0].inner_shells.len(), 2);
    assert_volume(
        volume(&cut),
        216. - 1. - 1.5f64.powi(3),
        "multi-body cutter difference volume",
    );
}

#[test]
fn tolerant_boolean_matches_spherical_cap_and_sphere_oracles() {
    let block = cuboid([-10., -10., -10.], [10., 10., 10.]).unwrap();
    let ball = translate(&sphere(5.).unwrap(), [0.3, -0.7, 8.]);
    let block_volume = 8000.;
    let radius = 5.;
    // The block top is 2 mm below the sphere center, so the sphere piece
    // outside the block is a spherical cap of height h = R - 2 = 3.
    let cap_height = radius - 2.;
    let cap = PI * cap_height * cap_height * (3. * radius - cap_height) / 3.;
    let sphere_volume = 4. / 3. * PI * radius.powi(3);
    assert_near(volume(&ball), sphere_volume, 1e-9, "sphere volume");
    let expected_intersection = sphere_volume - cap;
    let expected_union = block_volume + cap;
    let expected_difference = block_volume - expected_intersection;

    let intersection = tolerant_boolean::boolean(&block, &ball, "intersection").unwrap();
    let union = tolerant_boolean::boolean(&block, &ball, "union").unwrap();
    let difference = tolerant_boolean::boolean(&block, &ball, "difference").unwrap();
    for (name, model, expected) in [
        ("intersection", &intersection, expected_intersection),
        ("union", &union, expected_union),
        ("difference", &difference, expected_difference),
    ] {
        assert_closed_solid(model, Some(1));
        // The tolerant candidate publishes its own achieved tolerance; it must
        // never pose as exact, and it must stay within the documented ceiling.
        assert!(
            model.tolerance_mm >= tolerant_boolean::TOLERANT_FLOOR,
            "{name} tolerance {}",
            model.tolerance_mm
        );
        assert!(
            model.tolerance_mm <= 1e-2,
            "{name} tolerance {}",
            model.tolerance_mm
        );
        assert_near(volume(model), expected, 2e-3, name);
    }
    // The tolerant candidate is the only family reporting this tolerance.
    assert!(block.tolerance_mm < tolerant_boolean::TOLERANT_FLOOR);
    assert!(ball.tolerance_mm < tolerant_boolean::TOLERANT_FLOOR);
}

#[test]
fn tolerant_boolean_refuses_unsupported_operations_and_mixed_operands() {
    let block = cuboid([-10., -10., -10.], [10., 10., 10.]).unwrap();
    let ball = translate(&sphere(5.).unwrap(), [0.3, -0.7, 8.]);
    // Only union/difference/intersection are admitted.
    assert_eq!(
        tolerant_boolean::boolean(&block, &ball, "xor")
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    // Multi-body and open-sheet operands are outside the single-shell solid
    // matrix of the tolerant tracer.
    let multi = boolean(
        &cuboid([0., 0., 0.], [1., 1., 1.]).unwrap(),
        &cuboid([3., 0., 0.], [4., 1., 1.]).unwrap(),
        "union",
    )
    .unwrap();
    assert_eq!(
        tolerant_boolean::boolean(&block, &multi, "union")
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    let mut sheet = cuboid([0., 0., 0.], [1., 1., 1.]).unwrap();
    sheet.bodies.clear();
    for shell in &mut sheet.shells {
        shell.closed = false;
    }
    sheet.rebuild_topology_ids();
    assert_eq!(
        tolerant_boolean::boolean(&block, &sheet, "union")
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_OPERATION"
    );
}

// ---------------------------------------------------------------------------
// Explicit retained sheet split
// ---------------------------------------------------------------------------

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn uv_sheet(outer: &[[f64; 2]], holes: &[Vec<[f64; 2]>]) -> Model {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-10., -10., 10., 10.],
        knots_v: vec![-10., -10., 10., 10.],
        control_points: vec![
            vec![vec![-10., -10., 0.], vec![-10., 10., 0.]],
            vec![vec![10., -10., 0.], vec![10., 10., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    build_uv_region_sheet(
        &surface,
        &[UvRegion {
            outer: outer.to_vec(),
            holes: holes.to_vec(),
        }],
        false,
        1e-7,
        SameSurfaceUvLimits::default(),
    )
    .unwrap()
}

fn ring_area(loop_: &[[f64; 2]]) -> f64 {
    loop_
        .iter()
        .zip(loop_.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        / 2.
}

fn sheet_area(model: &Model) -> f64 {
    model
        .faces
        .iter()
        .map(|face| {
            ring_area(&model.loop_uv(face.outer, 1).unwrap())
                - face
                    .holes
                    .iter()
                    .map(|&hole| ring_area(&model.loop_uv(hole, 1).unwrap()).abs())
                    .sum::<f64>()
        })
        .sum()
}

fn assert_open_sheet(model: &Model) {
    model.validate().unwrap();
    model.validate_continuous(100_000).unwrap();
    assert_eq!(
        classify_boolean_operand(model).unwrap(),
        BooleanOperandKind::Sheet
    );
    assert!(model.bodies.is_empty());
    assert!(model.shells.iter().all(|shell| !shell.closed));
}

#[test]
fn sheet_solid_split_conserves_area_and_returns_shared_curves() {
    let sheet = uv_sheet(&rectangle(-1., -1., 2., 2.), &[]);
    assert!(!sheet.is_empty());
    assert_eq!(
        classify_boolean_operand(&sheet).unwrap(),
        BooleanOperandKind::Sheet
    );
    assert_near(sheet_area(&sheet), 9., 1e-12, "sheet area");
    let solid = cuboid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let split = brep_core::sheet_boolean::split_sheet_by_solid(&sheet, &solid).unwrap();
    assert_open_sheet(&split.inside);
    assert_open_sheet(&split.outside);
    // The sheet is split by the unit cube footprint: inside = 1 mm^2,
    // outside = 9 - 1 = 8 mm^2, and no area is lost or duplicated.
    assert_near(sheet_area(&split.inside), 1., 1e-8, "inside area");
    assert_near(sheet_area(&split.outside), 8., 1e-8, "outside area");
    assert_near(
        sheet_area(&split.inside) + sheet_area(&split.outside),
        sheet_area(&sheet),
        1e-8,
        "split area conservation",
    );
    // The four clipping boundary segments are certified retained curves.
    assert_eq!(split.curves.len(), 4);
    for curve in &split.curves {
        let domain = curve.domain();
        let point = curve.evaluate((domain[0] + domain[1]) / 2.).unwrap().point;
        assert!(point.iter().all(|coordinate| coordinate.is_finite()));
        assert!((point[2]).abs() < 1e-8);
    }
    // The split is deterministic.
    assert_eq!(
        split,
        brep_core::sheet_boolean::split_sheet_by_solid(&sheet, &solid).unwrap()
    );
}

#[test]
fn sheet_solid_split_keeps_holes_and_refuses_unbound_or_wrong_operands() {
    let sheet = uv_sheet(&rectangle(-1., -1., 2., 2.), &[]);
    let solid = cuboid([0., 0., 0.], [1., 1., 1.]).unwrap();

    // Both the authored hole and the hole cut by the cube survive.
    let holed = uv_sheet(
        &rectangle(-1., -1., 2., 2.),
        &[rectangle(-0.5, -0.5, -0.25, -0.25)
            .into_iter()
            .rev()
            .collect()],
    );
    let split = brep_core::sheet_boolean::split_sheet_by_solid(&holed, &solid).unwrap();
    assert_eq!(split.outside.faces[0].holes.len(), 2);
    assert_near(sheet_area(&split.inside), 1., 1e-8, "inside area");
    assert_near(sheet_area(&split.outside), 7.9375, 1e-8, "outside with holes");
    assert_open_sheet(&split.outside);

    // Altering only the carrier breaks the original edge lifts.
    let mut non_affine = sheet.clone();
    non_affine.faces[0].surface.control_points[1][1][2] = 1.;
    assert_eq!(
        brep_core::sheet_boolean::split_sheet_by_solid(&non_affine, &solid)
            .unwrap_err()
            .code,
        "BREP_SHEET_BOOLEAN_UNSUPPORTED"
    );

    // The solid is not a one-face sheet, so it cannot be passed as the sheet.
    assert_eq!(
        brep_core::sheet_boolean::split_sheet_by_solid(&solid, &solid)
            .unwrap_err()
            .code,
        "BREP_SHEET_BOOLEAN_UNSUPPORTED"
    );
    // Refusals are atomic: the original sheet still splits normally.
    let split = brep_core::sheet_boolean::split_sheet_by_solid(&sheet, &solid).unwrap();
    assert_near(sheet_area(&split.inside), 1., 1e-8, "sheet after refusals");
}

// ---------------------------------------------------------------------------
// Network Boolean (caller-supplied intersection network)
// ---------------------------------------------------------------------------

/// Shared rim of two overlapping unit-offset cuboids a=[0,2]^3, b=[1,3]^3.
fn overlapping_cuboid_network(a: &Model, b: &Model) -> Vec<NetworkPiece> {
    let solids = [a, b];
    let rim = [
        [2., 1., 1.],
        [2., 2., 1.],
        [1., 2., 1.],
        [1., 2., 2.],
        [1., 1., 2.],
        [2., 1., 2.],
    ];
    let end = |point: [f64; 3]| {
        let on = std::array::from_fn(|side| {
            let model = solids[side];
            model.edges.iter().enumerate().find_map(|(edge, carrier)| {
                let [a, b] = carrier.vertices.map(|v| model.vertices[v].point);
                let axis = (0..3).find(|&axis| a[axis] != b[axis])?;
                let ratio = (point[axis] - a[axis]) / (b[axis] - a[axis]);
                if !(0. < ratio && ratio < 1.) || (0..3).any(|i| i != axis && point[i] != a[i]) {
                    return None;
                }
                let [lo, hi] = carrier.curve.domain();
                Some((side, edge, lo + ratio * (hi - lo)))
            })
        });
        assert_eq!(
            on.iter().flatten().count(),
            1,
            "network end must lie on exactly one authored edge per operand"
        );
        NetworkEnd::Edges { on, point }
    };
    (0..rim.len())
        .map(|index| {
            let [start, finish] = [rim[index], rim[(index + 1) % rim.len()]];
            let faces = std::array::from_fn(|side| {
                let boundary = if side == 0 { 2. } else { 1. };
                let axis = (0..3)
                    .find(|&i| start[i] == boundary && finish[i] == boundary)
                    .unwrap();
                solids[side]
                    .faces
                    .iter()
                    .position(|face| {
                        face.surface
                            .control_points
                            .iter()
                            .flatten()
                            .all(|p| p[axis] == boundary)
                    })
                    .unwrap()
            });
            let pcurves = std::array::from_fn(|side| {
                let surface = &solids[side].faces[faces[side]].surface;
                let origin = &surface.control_points[0][0];
                let axes = [&surface.control_points[1][0], &surface.control_points[0][1]];
                let knots = [&surface.knots_u, &surface.knots_v];
                let uv = |point: [f64; 3]| {
                    (0..2)
                        .map(|i| {
                            let axis = (0..3).find(|&k| axes[i][k] != origin[k]).unwrap();
                            let unit =
                                (point[axis] - origin[axis]) / (axes[i][axis] - origin[axis]);
                            knots[i][1] + unit * (knots[i][2] - knots[i][1])
                        })
                        .collect::<Vec<_>>()
                };
                Curve::from_polyline(vec![uv(start), uv(finish)]).unwrap()
            });
            NetworkPiece {
                faces,
                curve: Curve::from_polyline(vec![start.to_vec(), finish.to_vec()]).unwrap(),
                pcurves,
                ends: [end(start), end(finish)],
            }
        })
        .collect()
}

#[test]
fn network_boolean_assembles_shared_rim_xor_with_exact_volume() {
    let a = cuboid([0.; 3], [2.; 3]).unwrap();
    let b = cuboid([1.; 3], [3.; 3]).unwrap();
    let pieces = overlapping_cuboid_network(&a, &b);
    assert_eq!(pieces.len(), 6, "closed hexagonal intersection rim");
    let inside = |side: usize, point: [f64; 3]| -> nurbs_core::Result<bool> {
        let lo = if side == 0 { 1. } else { 0. };
        Ok(point.into_iter().all(|x| lo < x && x < lo + 2.))
    };
    let result = network_boolean(&a, &b, "xor", &pieces, &inside, 1e-7).unwrap();
    assert_closed_solid(&result, Some(2));
    assert_eq!(result.bodies.len(), 2);
    assert!(result.shells.iter().all(|shell| shell.closed));
    // Regularized symmetric difference: |A xor B| = |A| + |B| - 2|A n B|.
    assert_volume(volume(&result), 8. + 8. - 2., "network xor volume");
    assert_eq!(euler(&result), 2 * result.bodies.len() as i64);
    // Repeating the same assembly is deterministic.
    assert_eq!(
        result,
        network_boolean(&a, &b, "xor", &pieces, &inside, 1e-7).unwrap()
    );
}

#[test]
fn network_boolean_containment_via_empty_network_obeys_set_algebra() {
    let outer = cuboid([0.; 3], [4.; 3]).unwrap();
    let inner = cuboid([1.; 3], [3.; 3]).unwrap();
    // `inside(operand, p)` reports whether a face point of that operand lies
    // inside the other operand; callers own this material predicate.
    let inside = |side: usize, point: [f64; 3]| -> nurbs_core::Result<bool> {
        let (lo, hi) = if side == 0 { (1., 3.) } else { (0., 4.) };
        Ok(point.into_iter().all(|x| lo < x && x < hi))
    };
    let union = network_boolean(&outer, &inner, "union", &[], &inside, 1e-7).unwrap();
    let intersection = network_boolean(&outer, &inner, "intersection", &[], &inside, 1e-7).unwrap();
    let difference = network_boolean(&outer, &inner, "difference", &[], &inside, 1e-7).unwrap();
    assert_closed_solid(&union, Some(1));
    assert_closed_solid(&intersection, Some(1));
    assert_closed_solid(&difference, Some(2));
    assert_eq!(union.shells.len(), 1);
    assert_eq!(intersection.shells.len(), 1);
    assert_eq!(difference.shells.len(), 2);
    assert_eq!(difference.bodies[0].inner_shells.len(), 1);
    assert_volume(volume(&union), 64., "containment union");
    assert_volume(volume(&intersection), 8., "containment intersection");
    assert_volume(volume(&difference), 64. - 8., "containment difference");

    // Typed refusals: invalid operation, non-positive network tolerance, and a
    // piece whose face index is out of range.
    let a = cuboid([0.; 3], [2.; 3]).unwrap();
    let b = cuboid([1.; 3], [3.; 3]).unwrap();
    let pieces = overlapping_cuboid_network(&a, &b);
    let side_inside = |side: usize, point: [f64; 3]| -> nurbs_core::Result<bool> {
        let lo = if side == 0 { 1. } else { 0. };
        Ok(point.into_iter().all(|x| lo < x && x < lo + 2.))
    };
    assert_eq!(
        network_boolean(&a, &b, "merge", &pieces, &side_inside, 1e-7)
            .unwrap_err()
            .code,
        "BREP_UNSUPPORTED_OPERATION"
    );
    assert_eq!(
        network_boolean(&a, &b, "union", &pieces, &side_inside, 0.)
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT"
    );
    let mut bad = pieces.clone();
    bad[0].faces[0] = usize::MAX;
    assert_eq!(
        network_boolean(&a, &b, "union", &bad, &side_inside, 1e-7)
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT"
    );
}

// ---------------------------------------------------------------------------
// Exact polyhedral Minkowski sum
// ---------------------------------------------------------------------------

fn box_source_mesh(lo: [f64; 3], hi: [f64; 3]) -> SourceMesh {
    let corners = [
        [lo[0], lo[1], lo[2]],
        [hi[0], lo[1], lo[2]],
        [hi[0], hi[1], lo[2]],
        [lo[0], hi[1], lo[2]],
        [lo[0], lo[1], hi[2]],
        [hi[0], lo[1], hi[2]],
        [hi[0], hi[1], hi[2]],
        [lo[0], hi[1], hi[2]],
    ];
    SourceMesh {
        positions: corners.iter().flatten().copied().collect(),
        indices: vec![
            0, 2, 1, 0, 3, 2, // bottom (-z)
            4, 5, 6, 4, 6, 7, // top (+z)
            0, 1, 5, 0, 5, 4, // front (-y)
            3, 7, 6, 3, 6, 2, // back (+y)
            0, 4, 7, 0, 7, 3, // left (-x)
            1, 2, 6, 1, 6, 5, // right (+x)
        ],
    }
}

fn mesh_bounds(positions: &[f64]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for point in positions.as_chunks::<3>().0 {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(point[axis]);
            hi[axis] = hi[axis].max(point[axis]);
        }
    }
    (lo, hi)
}

fn mesh_area(positions: &[f64], indices: &[u32]) -> f64 {
    let point = |index: u32| {
        let index = index as usize;
        [
            positions[3 * index],
            positions[3 * index + 1],
            positions[3 * index + 2],
        ]
    };
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triangle| {
            let (a, b, c) = (point(triangle[0]), point(triangle[1]), point(triangle[2]));
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            0.5 * cross.iter().map(|value| value * value).sum::<f64>().sqrt()
        })
        .sum()
}

#[test]
fn minkowski_sum_of_axis_aligned_boxes_matches_extent_formulas() {
    let a = box_source_mesh([0., 0., 0.], [2., 3., 4.]);
    let b = box_source_mesh([-1., -1., -1.], [1., 1., 1.]);
    let verified = minkowski_certify(&a, &b).unwrap();
    // Minkowski sum of axis-aligned boxes adds extents per axis.
    let extent = [2. + 2., 3. + 2., 4. + 2.];
    assert_volume(
        verified.volume_mm3,
        extent[0] * extent[1] * extent[2],
        "minkowski sum volume",
    );
    assert_eq!(
        verified.exact_volume_mm3,
        ["120".to_string(), "1".to_string()]
    );
    assert_eq!(verified.maximum_coordinate_rounding_mm, 0.);
    let (lo, hi) = mesh_bounds(&verified.positions);
    assert_near(lo[0], -1., 1e-12, "minkowski min x");
    assert_near(lo[1], -1., 1e-12, "minkowski min y");
    assert_near(lo[2], -1., 1e-12, "minkowski min z");
    assert_near(hi[0], -1. + extent[0], 1e-12, "minkowski max x");
    assert_near(hi[1], -1. + extent[1], 1e-12, "minkowski max y");
    assert_near(hi[2], -1. + extent[2], 1e-12, "minkowski max z");
    // The result is the closed box boundary: area oracle from the extents.
    let expected_area =
        2. * (extent[0] * extent[1] + extent[1] * extent[2] + extent[2] * extent[0]);
    assert_near(
        mesh_area(&verified.positions, &verified.indices),
        expected_area,
        1e-9,
        "minkowski sum area",
    );
    // Verification reconstructs the exact construction and must agree.
    let reverified = minkowski_verify(&a, &b, &verified.certificate).unwrap();
    assert_eq!(reverified.certificate, verified.certificate);
    assert_eq!(reverified.volume_mm3, verified.volume_mm3);

    // Translation of an operand is absorbed by the sum: the result is the
    // same box shifted by the translation, so the volume is unchanged.
    let shifted = box_source_mesh([9., 0., 0.], [11., 3., 4.]);
    let shifted_sum = minkowski_certify(&shifted, &b).unwrap();
    assert_volume(shifted_sum.volume_mm3, 120., "translated minkowski volume");
    let (shifted_lo, shifted_hi) = mesh_bounds(&shifted_sum.positions);
    assert_near(shifted_lo[0], 8., 1e-12, "translated minkowski min x");
    assert_near(shifted_hi[0], 12., 1e-12, "translated minkowski max x");
}

#[test]
fn minkowski_sum_refuses_malformed_sources_and_tampered_certificates() {
    let a = box_source_mesh([0., 0., 0.], [2., 3., 4.]);
    let b = box_source_mesh([-1., -1., -1.], [1., 1., 1.]);
    let verified = minkowski_certify(&a, &b).unwrap();

    // Non-closed, inconsistently oriented, non-finite, and out-of-range input
    // meshes are all refused with the family's typed error.
    let mut open = a.clone();
    open.indices.truncate(open.indices.len() - 3);
    assert_eq!(
        minkowski_certify(&open, &b).unwrap_err().code,
        "MINKOWSKI_3D_REFUSED"
    );
    let mut reversed = a.clone();
    reversed.indices.swap(1, 2);
    assert_eq!(
        minkowski_certify(&reversed, &b).unwrap_err().code,
        "MINKOWSKI_3D_REFUSED"
    );
    let mut nonfinite = a.clone();
    nonfinite.positions[0] = f64::NAN;
    assert_eq!(
        minkowski_certify(&nonfinite, &b).unwrap_err().code,
        "MINKOWSKI_3D_REFUSED"
    );
    let mut out_of_range = a.clone();
    out_of_range.indices[0] = u32::MAX;
    assert_eq!(
        minkowski_certify(&out_of_range, &b).unwrap_err().code,
        "MINKOWSKI_3D_REFUSED"
    );

    // The certificate binds the exact source identity and exact boundary; any
    // mutation or source change is refused instead of trusting the producer.
    let mut tampered = verified.certificate.clone();
    tampered.vertices[0][0][0] = "17".to_string();
    assert_eq!(
        minkowski_verify(&a, &b, &tampered).unwrap_err().code,
        "MINKOWSKI_3D_REFUSED"
    );
    let mut changed_source = a.clone();
    changed_source.positions[0] += 0.5;
    assert_eq!(
        minkowski_verify(&changed_source, &b, &verified.certificate)
            .unwrap_err()
            .code,
        "MINKOWSKI_3D_REFUSED"
    );
}
