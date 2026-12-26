//! Redundant independent-oracle contracts for B-rep distance, nesting,
//! orientation, seam-closure and face-contact analysis.
//!
//! Every test re-derives its expectation from outside the analysed module:
//! analytic box/cylinder gaps, exact symmetry, ray-crossing geometry, edge
//! incidence (each closed edge is used exactly twice), shell Euler
//! characteristics or body ownership. A shared sampling assumption therefore
//! cannot satisfy both the oracle and the report. Conservative refusals are
//! encoded as precisely as positive verdicts: unresolved work must never be
//! promoted to a disjointness, containment or orientation claim.

use std::collections::{BTreeMap, BTreeSet};

use brep_core::body_analysis::volume_validity;
use brep_core::{
    Model, analytic, boundary_agreement, cuboid, face_contacts, operations, prism, shell_distance,
    shell_nesting, shell_orientation, shell_relation, solid_audit, solid_distance, transform,
    watertight,
};
use nurbs_core::curve::Curve;
use nurbs_core::curve_surface_agreement::Status;

const TOL_MM: f64 = 1e-5;
const TOL_UV: f64 = 1e-7;
const MAX_CELLS: usize = 100_000;
const MAX_DOMAIN_CELLS: usize = 1_000_000;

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

fn point_gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn box_bounds(model: &Model) -> ([f64; 3], [f64; 3]) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for vertex in &model.vertices {
        for axis in 0..3 {
            min[axis] = min[axis].min(vertex.point[axis]);
            max[axis] = max[axis].max(vertex.point[axis]);
        }
    }
    (min, max)
}

/// Euclidean distance between two axis-aligned boxes. Zero when they overlap,
/// including when one strictly contains the other; this is a boundary gap only
/// for disjoint boxes.
fn box_gap(a: &Model, b: &Model) -> f64 {
    let (amin, amax) = box_bounds(a);
    let (bmin, bmax) = box_bounds(b);
    (0..3)
        .map(|axis| {
            let gap = (amin[axis] - bmax[axis])
                .max(bmin[axis] - amax[axis])
                .max(0.);
            gap * gap
        })
        .sum::<f64>()
        .sqrt()
}

/// Original faces whose complete control net lies on `axis == value` (planar
/// coordinate planes of a cuboid primitive).
fn faces_on_plane(model: &Model, axis: usize, value: f64) -> Vec<usize> {
    model
        .faces
        .iter()
        .enumerate()
        .filter(|(_, face)| {
            face.surface
                .control_points
                .iter()
                .flatten()
                .all(|point| (point[axis] - value).abs() < 1e-9)
        })
        .map(|(index, _)| index)
        .collect()
}

fn sd_limits(max_cells: usize, max_domain_cells: usize) -> shell_distance::DistanceLimits {
    shell_distance::DistanceLimits {
        tolerance_mm: TOL_MM,
        tolerance_uv: TOL_UV,
        max_cells,
        max_domain_cells,
    }
}

fn volume_limits() -> volume_validity::Limits {
    volume_validity::Limits {
        boundary: brep_core::boundary_embedding::Limits {
            exact_work: 1_000_000,
            trim_pairs: 10_000,
            trim_cells: 100_000,
            trim_domain_cells: 1_000_000,
            spans: 1_000,
            contacts: contact_limits(),
        },
        nesting_pairs: 100,
        nesting_cells: 100_000,
        nesting_domain_cells: 1_000_000,
        orientation_cells: 100_000,
        orientation_domain_cells: 1_000_000,
        orientation_spans: 100,
    }
}

fn solid_limits() -> solid_distance::Limits {
    solid_distance::Limits {
        validity: volume_limits(),
        pairs: 100,
        contact_pairs: 1_000,
        cells: MAX_CELLS,
        domain_cells: MAX_DOMAIN_CELLS,
    }
}

fn contact_limits() -> face_contacts::Limits {
    face_contacts::Limits {
        pairs: 10_000,
        cells: MAX_CELLS,
        domain_cells: MAX_DOMAIN_CELLS,
        cells_per_pair: 1_000,
        domain_cells_per_pair: 10_000,
    }
}

fn total_coedges(model: &Model) -> usize {
    model.loops.iter().map(|loop_| loop_.coedges.len()).sum()
}

fn edge_use_counts(model: &Model) -> BTreeMap<usize, usize> {
    let mut counts = BTreeMap::new();
    for face in &model.faces {
        for wire in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &model.loops[*wire].coedges {
                *counts.entry(coedge.edge).or_insert(0) += 1;
            }
        }
    }
    counts
}

fn edge_face_incidence(model: &Model) -> BTreeMap<usize, BTreeSet<usize>> {
    let mut incidence: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (face, definition) in model.faces.iter().enumerate() {
        for wire in std::iter::once(&definition.outer).chain(&definition.holes) {
            for coedge in &model.loops[*wire].coedges {
                incidence.entry(coedge.edge).or_default().insert(face);
            }
        }
    }
    incidence
}

/// Face pairs that share at least one topological edge, i.e. touching faces.
fn adjacent_face_pairs(model: &Model) -> BTreeSet<[usize; 2]> {
    let mut pairs = BTreeSet::new();
    for faces in edge_face_incidence(model).values() {
        let faces = faces.iter().copied().collect::<Vec<_>>();
        for first in 0..faces.len() {
            for second in first + 1..faces.len() {
                pairs.insert([faces[first], faces[second]]);
            }
        }
    }
    pairs
}

/// Euler-Poincare characteristic `V - E + F - H` of one authored shell, with
/// `H` counting inner (hole) loops of its faces.
fn shell_euler(model: &Model, shell: usize) -> i64 {
    let mut vertices = BTreeSet::new();
    let mut edges = BTreeSet::new();
    let mut hole_loops = 0_i64;
    for use_ in &model.shells[shell].faces {
        let face = &model.faces[use_.face];
        hole_loops += face.holes.len() as i64;
        for wire in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &model.loops[*wire].coedges {
                let edge = &model.edges[coedge.edge];
                if !edge.degenerate {
                    edges.insert(coedge.edge);
                    vertices.insert(edge.vertices[0]);
                    vertices.insert(edge.vertices[1]);
                }
            }
        }
    }
    vertices.len() as i64 - edges.len() as i64 + model.shells[shell].faces.len() as i64 - hole_loops
}

fn assert_shell_gap(
    report: &shell_distance::ShellDistance,
    expected: f64,
    max_cells: usize,
    max_domain_cells: usize,
    what: &str,
) {
    assert!(
        report.converged,
        "{what}: {} [{}, {:?}]",
        report.reason, report.lower_bound_mm, report.upper_bound_mm
    );
    assert_eq!(report.reason, "tolerance", "{what}");
    let upper = report
        .upper_bound_mm
        .unwrap_or_else(|| panic!("{what}: converged without an upper bound"));
    assert!(
        report.lower_bound_mm <= expected,
        "{what}: lower bound {} exceeds expected {expected}",
        report.lower_bound_mm
    );
    assert!(
        expected <= upper,
        "{what}: upper bound {upper} is below expected {expected}"
    );
    assert!(
        upper - report.lower_bound_mm <= TOL_MM,
        "{what}: unresolved interval width {}",
        upper - report.lower_bound_mm
    );
    assert!(
        report.cells <= max_cells && report.domain_cells <= max_domain_cells,
        "{what}: work exceeded its budget"
    );
    assert!(
        report.evaluated_pairs <= report.pairs,
        "{what}: evaluated more pairs than enumerated"
    );
}

fn assert_shell_witness(
    a: &Model,
    b: &Model,
    report: &shell_distance::ShellDistance,
    expected: f64,
    what: &str,
) {
    let faces = report
        .faces
        .unwrap_or_else(|| panic!("{what}: missing witness face pair"));
    let witness = report
        .witness
        .as_ref()
        .unwrap_or_else(|| panic!("{what}: missing admitted witness"));
    let uv = witness
        .parameters
        .unwrap_or_else(|| panic!("{what}: witness without parameters"));
    let points = witness
        .points
        .unwrap_or_else(|| panic!("{what}: witness without admitted points"));
    let upper = report
        .upper_bound_mm
        .unwrap_or_else(|| panic!("{what}: witness without upper bound"));
    for (side, model) in [a, b].into_iter().enumerate() {
        assert!(
            faces[side] < model.faces.len(),
            "{what}: witness face index outside the model"
        );
        let evaluated = model.faces[faces[side]]
            .surface
            .evaluate(uv[side][0], uv[side][1])
            .unwrap()
            .point;
        for axis in 0..3 {
            assert!(
                (evaluated[axis] - points[side][axis]).abs() < 1e-9,
                "{what}: admitted point {side} is not on its original face"
            );
        }
    }
    let sampled = point_gap(points[0], points[1]);
    assert!(
        (sampled - expected).abs() <= TOL_MM,
        "{what}: admitted point gap {sampled} disagrees with analytic {expected}"
    );
    assert!(
        sampled <= upper + 1e-9,
        "{what}: admitted gap {sampled} exceeds the reported upper bound {upper}"
    );
}

fn assert_symmetric_shell_results(
    forward: &shell_distance::ShellDistance,
    backward: &shell_distance::ShellDistance,
    expected: f64,
    what: &str,
) {
    let forward_upper = forward.upper_bound_mm.unwrap();
    let backward_upper = backward.upper_bound_mm.unwrap();
    assert!(
        forward.lower_bound_mm <= backward_upper && backward.lower_bound_mm <= forward_upper,
        "{what}: symmetric queries produced disjoint intervals"
    );
    assert!(
        (forward_upper - backward_upper).abs() <= TOL_MM,
        "{what}: symmetric upper bounds differ by {}",
        (forward_upper - backward_upper).abs()
    );
    assert!(
        forward.lower_bound_mm <= expected && expected <= forward_upper,
        "{what}: forward interval excludes {expected}"
    );
    assert!(
        backward.lower_bound_mm <= expected && expected <= backward_upper,
        "{what}: backward interval excludes {expected}"
    );
}

fn assert_solid_gap(report: &solid_distance::Report, expected: f64, what: &str) {
    assert!(
        report.validity.iter().all(|validity| validity.proven),
        "{what}: volume validity was not proven"
    );
    assert!(
        report.converged,
        "{what}: {} {:?}",
        report.reason, report.distance_interval_mm
    );
    assert_eq!(report.reason, "separated-volumes", "{what}");
    assert_eq!(report.material_overlap, Some(false), "{what}");
    let interval = report
        .distance_interval_mm
        .unwrap_or_else(|| panic!("{what}: converged without a distance interval"));
    assert!(
        interval[0] <= expected && expected <= interval[1],
        "{what}: interval {interval:?} excludes analytic gap {expected}"
    );
    assert!(
        interval[1] - interval[0] <= TOL_MM,
        "{what}: unresolved interval width {}",
        interval[1] - interval[0]
    );
    assert_eq!(report.pairs.len(), report.total_pairs, "{what}");
    assert!(
        report.cells <= MAX_CELLS && report.domain_cells <= MAX_DOMAIN_CELLS,
        "{what}: work exceeded its budget"
    );
}

fn assert_solid_witness(
    a: &Model,
    b: &Model,
    report: &solid_distance::Report,
    expected: f64,
    what: &str,
) {
    let upper = report.distance_interval_mm.unwrap()[1];
    let witness = report
        .separation_witness(a, b)
        .unwrap_or_else(|| panic!("{what}: missing separation witness"));
    let uv = witness
        .geometry
        .parameters
        .unwrap_or_else(|| panic!("{what}: witness without parameters"));
    let points = witness
        .geometry
        .points
        .unwrap_or_else(|| panic!("{what}: witness without admitted points"));
    for (side, model) in [a, b].into_iter().enumerate() {
        assert!(
            witness.faces[side] < model.faces.len(),
            "{what}: witness face index outside the model"
        );
        let evaluated = model.faces[witness.faces[side]]
            .surface
            .evaluate(uv[side][0], uv[side][1])
            .unwrap()
            .point;
        for axis in 0..3 {
            assert!(
                (evaluated[axis] - points[side][axis]).abs() < 1e-9,
                "{what}: witness point {side} is not on its original face"
            );
        }
    }
    let sampled = point_gap(points[0], points[1]);
    assert!(
        (sampled - expected).abs() <= TOL_MM,
        "{what}: witness gap {sampled} disagrees with analytic {expected}"
    );
    assert!(
        (sampled - upper).abs() <= TOL_MM,
        "{what}: witness gap {sampled} disagrees with the published upper bound {upper}"
    );
}

fn polyline_loop(points: &[[f64; 2]]) -> Vec<Curve> {
    let mut closed = points.to_vec();
    closed.push(points[0]);
    vec![Curve::from_polyline(closed.into_iter().map(|point| point.to_vec()).collect()).unwrap()]
}

/// Square plate with one square through-hole: 10 faces, 24 edges, one shell with
/// Euler characteristic `V - E + F - H = 16 - 24 + 10 - 2 = 0`.
fn hole_plate() -> Model {
    let outer = polyline_loop(&[[0., 0.], [10., 0.], [10., 10.], [0., 10.]]);
    let hole = polyline_loop(&[[4., 4.], [4., 6.], [6., 6.], [6., 4.]]);
    prism::extrude(&[outer, hole], -1., 0.).unwrap()
}

/// One open box: a cuboid with one planar face (and its private outer loop)
/// removed. The remaining shell has four boundary edges and every remaining
/// edge/lift use is structurally intact.
fn open_box() -> Model {
    let mut model = cuboid([0.; 3], [1.; 3]).unwrap();
    let removed_face = 0;
    let removed_loop = model.faces[removed_face].outer;
    model.loops.remove(removed_loop);
    for face in &mut model.faces {
        if face.outer > removed_loop {
            face.outer -= 1;
        }
        for hole in &mut face.holes {
            if *hole > removed_loop {
                *hole -= 1;
            }
        }
    }
    model.faces.remove(removed_face);
    for shell in &mut model.shells {
        shell.faces.retain(|use_| use_.face != removed_face);
        for use_ in &mut shell.faces {
            if use_.face > removed_face {
                use_.face -= 1;
            }
        }
        shell.closed = false;
    }
    model.bodies.clear();
    model.rebuild_topology_ids();
    model
}

/// Verify that the last certified ray crossing of an interior point really lies
/// on the query ray, independently of the module's own normal evidence.
fn assert_last_crossing_on_ray(
    model: &Model,
    report: &shell_orientation::Report,
    point: [f64; 3],
    direction: [f64; 3],
    what: &str,
) {
    let crossing = report
        .ray
        .crossings
        .last()
        .unwrap_or_else(|| panic!("{what}: no certified crossing"));
    assert_eq!(report.face, Some(crossing.face), "{what}");
    assert!(crossing.face < model.faces.len(), "{what}");
    let uv = [
        0.5 * (crossing.uv[0][0] + crossing.uv[0][1]),
        0.5 * (crossing.uv[1][0] + crossing.uv[1][1]),
    ];
    let hit = model.faces[crossing.face]
        .surface
        .evaluate(uv[0], uv[1])
        .unwrap()
        .point;
    let direction_squared = direction.iter().map(|value| value * value).sum::<f64>();
    let ahead = (0..3)
        .map(|axis| (hit[axis] - point[axis]) * direction[axis])
        .sum::<f64>()
        / direction_squared;
    assert!(
        ahead > 0.,
        "{what}: crossing lies behind the interior point"
    );
    let on_ray = [
        point[0] + ahead * direction[0],
        point[1] + ahead * direction[1],
        point[2] + ahead * direction[2],
    ];
    assert!(
        point_gap(hit, on_ray) <= 1e-4,
        "{what}: crossing deviates from the ray by {}",
        point_gap(hit, on_ray)
    );
}

// ---------------------------------------------------------------------------
// shell_distance: global distance between complete trimmed boundary images.
// ---------------------------------------------------------------------------

#[test]
fn shell_distance_disjoint_boxes_match_analytic_axis_gaps_and_symmetry() {
    let a = cuboid([0.; 3], [1.; 3]).unwrap();
    for offset in [[3., 0., 0.], [1., 2., 0.], [2., 3., 4.], [-2., 0.5, 0.5]] {
        let b = translated(&a, offset);
        let expected = box_gap(&a, &b);
        let label = format!("boxes at {offset:?}");
        let forward =
            shell_distance::distance(&a, &b, TOL_MM, TOL_UV, MAX_CELLS, MAX_DOMAIN_CELLS).unwrap();
        assert_shell_gap(&forward, expected, MAX_CELLS, MAX_DOMAIN_CELLS, &label);
        assert_shell_witness(&a, &b, &forward, expected, &label);
        assert_eq!(forward.pairs, a.faces.len() * b.faces.len(), "{label}");
        let backward =
            shell_distance::distance(&b, &a, TOL_MM, TOL_UV, MAX_CELLS, MAX_DOMAIN_CELLS).unwrap();
        assert_shell_gap(&backward, expected, MAX_CELLS, MAX_DOMAIN_CELLS, &label);
        assert_symmetric_shell_results(&forward, &backward, expected, &label);
    }
}

#[test]
fn shell_distance_adjacent_overlapping_and_nested_boxes_keep_the_boundary_gap() {
    let a = cuboid([0.; 3], [1.; 3]).unwrap();
    // Touching boxes: the boundary distance is exactly zero, not a positive gap.
    let touching = translated(&a, [1., 0., 0.]);
    assert_eq!(box_gap(&a, &touching), 0.);
    let report =
        shell_distance::distance(&a, &touching, TOL_MM, TOL_UV, MAX_CELLS, MAX_DOMAIN_CELLS)
            .unwrap();
    assert_shell_gap(&report, 0., MAX_CELLS, MAX_DOMAIN_CELLS, "touching boxes");
    assert!(
        report.lower_bound_mm.abs() <= 1e-12,
        "touching boxes must keep a zero lower bound, got {}",
        report.lower_bound_mm
    );
    assert_shell_witness(&a, &touching, &report, 0., "touching boxes");

    // Overlapping boxes: the boundary distance is also zero.
    let overlapping = translated(&a, [0.5, 0., 0.]);
    let report = shell_distance::distance(
        &a,
        &overlapping,
        TOL_MM,
        TOL_UV,
        MAX_CELLS,
        MAX_DOMAIN_CELLS,
    )
    .unwrap();
    assert_shell_gap(
        &report,
        0.,
        MAX_CELLS,
        MAX_DOMAIN_CELLS,
        "overlapping boxes",
    );
    assert!(report.lower_bound_mm.abs() <= 1e-12);

    // A contained shell still has a positive boundary clearance even though the
    // filled volumes intersect. Shell distance is deliberately not containment.
    let outer = cuboid([0.; 3], [10.; 3]).unwrap();
    let inner = translated(&a, [2., 2., 2.]);
    let report =
        shell_distance::distance(&outer, &inner, TOL_MM, TOL_UV, MAX_CELLS, MAX_DOMAIN_CELLS)
            .unwrap();
    assert_shell_gap(&report, 2., MAX_CELLS, MAX_DOMAIN_CELLS, "nested boxes");
    assert!(
        report.lower_bound_mm > 0.,
        "a strictly annotated nested shell must keep a positive boundary gap"
    );
    assert_shell_witness(&outer, &inner, &report, 2., "nested boxes");
}

#[test]
fn shell_distance_cylinders_match_analytic_radial_and_axial_gaps() {
    let a = analytic::cylinder(2., 4.).unwrap();
    // Lateral offset 7 with radius 2 leaves 7 - 2*2 = 3 mm; axial offset 7 of a
    // 4 mm high cylinder leaves 7 - 4 = 3 mm.
    for (offset, expected) in [([7., 0., 0.], 3.), ([0., 0., 7.], 3.)] {
        let b = translated(&a, offset);
        let label = format!("cylinders at {offset:?}");
        let forward =
            shell_distance::distance(&a, &b, TOL_MM, TOL_UV, 200_000, MAX_DOMAIN_CELLS).unwrap();
        assert_shell_gap(&forward, expected, 200_000, MAX_DOMAIN_CELLS, &label);
        assert_shell_witness(&a, &b, &forward, expected, &label);
        let backward =
            shell_distance::distance(&b, &a, TOL_MM, TOL_UV, 200_000, MAX_DOMAIN_CELLS).unwrap();
        assert_shell_gap(&backward, expected, 200_000, MAX_DOMAIN_CELLS, &label);
        assert_symmetric_shell_results(&forward, &backward, expected, &label);
    }
}

#[test]
fn distance_between_face_sets_selects_subsets_and_refuses_invalid_groups() {
    let a = cuboid([0.; 3], [1.; 3]).unwrap();
    let b = translated(&a, [3., 0., 0.]);
    let faces_a = faces_on_plane(&a, 0, 1.);
    let faces_b = faces_on_plane(&b, 0, 3.);
    // A unit cuboid has exactly one +X face and one -X face respectively.
    assert_eq!(faces_a.len(), 1);
    assert_eq!(faces_b.len(), 1);

    let limits = sd_limits(MAX_CELLS, MAX_DOMAIN_CELLS);
    let subset =
        shell_distance::distance_between_face_sets(&a, &faces_a, &b, &faces_b, limits).unwrap();
    assert_eq!(subset.pairs, 1);
    assert_shell_gap(&subset, 2., MAX_CELLS, MAX_DOMAIN_CELLS, "selected caps");
    let faces = subset.faces.unwrap();
    assert!(faces_a.contains(&faces[0]) && faces_b.contains(&faces[1]));
    let backward =
        shell_distance::distance_between_face_sets(&b, &faces_b, &a, &faces_a, limits).unwrap();
    assert_symmetric_shell_results(&subset, &backward, 2., "selected caps");
    assert_eq!(backward.pairs, 1);

    // A subset of face pairs can only increase the distance relative to the
    // complete shells: the whole-shell minimum is a lower bound for it.
    let whole =
        shell_distance::distance(&a, &b, TOL_MM, TOL_UV, MAX_CELLS, MAX_DOMAIN_CELLS).unwrap();
    assert!(
        whole.lower_bound_mm <= subset.lower_bound_mm + 1e-12,
        "whole-shell lower bound {} must not exceed subset {}",
        whole.lower_bound_mm,
        subset.lower_bound_mm
    );
    assert!(
        whole.upper_bound_mm.unwrap() <= subset.upper_bound_mm.unwrap() + TOL_MM,
        "whole-shell upper bound must not exceed the selected-pair bound"
    );

    // Duplicate, empty, oversized and out-of-range face groups are refused
    // before any distance work starts.
    for group in [vec![], vec![0, 0], vec![a.faces.len()]] {
        let error = shell_distance::distance_between_face_sets(&a, &group, &b, &faces_b, limits)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(error.code, "BREP_INVALID_INPUT", "{group:?}");
    }
    for (tolerance, cells, domains) in [
        (0., MAX_CELLS, MAX_DOMAIN_CELLS),
        (-1., MAX_CELLS, MAX_DOMAIN_CELLS),
        (f64::NAN, MAX_CELLS, MAX_DOMAIN_CELLS),
        (f64::INFINITY, MAX_CELLS, MAX_DOMAIN_CELLS),
        (TOL_MM, 0, MAX_DOMAIN_CELLS),
        (TOL_MM, 1_000_001, MAX_DOMAIN_CELLS),
        (TOL_MM, MAX_CELLS, 0),
        (TOL_MM, MAX_CELLS, 8_000_001),
    ] {
        let error = shell_distance::distance(&a, &b, tolerance, TOL_UV, cells, domains)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            error.code, "BREP_INVALID_INPUT",
            "tolerance={tolerance} cells={cells} domains={domains}"
        );
    }
}

#[test]
fn shell_distance_budget_exhaustion_never_certifies_a_false_gap() {
    let a = cuboid([0.; 3], [1.; 3]).unwrap();
    let b = translated(&a, [3., 0., 0.]);
    // Both ledgers can reject the first subdivision: no witness, explicit reason.
    let dual = shell_distance::distance(&a, &b, TOL_MM, TOL_UV, 1, 1).unwrap();
    assert!(!dual.converged);
    assert!(dual.upper_bound_mm.is_none());
    assert_eq!(dual.reason, "domain-work-limit");
    assert!(dual.lower_bound_mm <= 2.);
    assert!(dual.cells <= 1 && dual.domain_cells <= 1);
    assert!(dual.faces.is_none() && dual.witness.is_none());

    // One cell is enough for these planes, their trim curves bound them exactly.
    let planes = shell_distance::distance(&a, &b, TOL_MM, TOL_UV, 1, 10_000).unwrap();
    assert_shell_gap(&planes, 2., 1, 10_000, "one cell");

    // A geometry-cell exhaustion keeps the interval conservative but bounded.
    let a = brep_core::sphere(3.).unwrap();
    let b = translated(&a, [4., 4., 4.]);
    let gap = 48f64.sqrt() - 6.;
    let partial = shell_distance::distance(&a, &b, TOL_MM, TOL_UV, 60, 100_000).unwrap();
    assert!(!partial.converged);
    assert_eq!(partial.reason, "work-limit");
    assert!(partial.cells <= 60 && partial.domain_cells <= 100_000);
    let upper = partial.upper_bound_mm.unwrap();
    assert!(
        partial.lower_bound_mm <= gap && gap <= upper,
        "budget exhaustion must keep the analytic gap inside [{}, {upper}]",
        partial.lower_bound_mm
    );
}

// ---------------------------------------------------------------------------
// solid_distance: filled-volume distance and containment resolution.
// ---------------------------------------------------------------------------

#[test]
fn solid_distance_disjoint_boxes_match_analytic_separation_and_witness() {
    let a = cuboid([0.; 3], [2.; 3]).unwrap();
    for offset in [[3., 0.5, 0.5], [3., 2., 1.]] {
        let b = translated(&cuboid([0.; 3], [1.; 3]).unwrap(), offset);
        let expected = box_gap(&a, &b);
        let label = format!("solid boxes at {offset:?}");
        let forward = solid_distance::distance(&a, &b, TOL_MM, TOL_UV, solid_limits()).unwrap();
        assert_solid_gap(&forward, expected, &label);
        assert_solid_witness(&a, &b, &forward, expected, &label);
        let backward = solid_distance::distance(&b, &a, TOL_MM, TOL_UV, solid_limits()).unwrap();
        assert_solid_gap(&backward, expected, &label);
        assert!(
            forward.distance_interval_mm.unwrap()[0] <= backward.distance_interval_mm.unwrap()[1]
                && backward.distance_interval_mm.unwrap()[0]
                    <= forward.distance_interval_mm.unwrap()[1],
            "{label}: symmetric intervals are disjoint"
        );
    }
}

#[test]
fn solid_distance_touching_boxes_are_never_reported_as_positive_separation() {
    let a = cuboid([0.; 3], [2.; 3]).unwrap();
    let touching = cuboid([2., 0., 0.], [3., 1., 1.]).unwrap();
    let report = solid_distance::distance(&a, &touching, TOL_MM, TOL_UV, solid_limits()).unwrap();
    // Two boxes that share a face may remain unresolved: a touch cannot become a
    // certified positive separation, and no boundary witness may be published.
    assert_ne!(report.material_overlap, Some(false));
    assert!(!report.converged);
    assert_eq!(report.reason, "containment-unproven");
    if let Some(interval) = report.distance_interval_mm {
        assert_eq!(interval[0], 0.);
        assert!(interval[1] <= TOL_MM, "{interval:?}");
    }
    assert!(report.separation_witness(&a, &touching).is_none());
    assert!(report.validity.iter().all(|validity| validity.proven));

    // Genuinely overlapping boxes cross boundaries; an admitted boundary
    // contact certifies zero distance in both argument orders.
    let overlapping = cuboid([1., 1., 1.], [3., 3., 3.]).unwrap();
    for (first, second) in [(&a, &overlapping), (&overlapping, &a)] {
        let report =
            solid_distance::distance(first, second, TOL_MM, TOL_UV, solid_limits()).unwrap();
        assert_eq!(report.distance_interval_mm, Some([0., 0.]));
        assert_eq!(report.material_overlap, Some(true));
        assert!(report.converged);
        assert_eq!(report.reason, "certified-boundary-contact");
        let (faces, _witness) = report
            .contact
            .as_ref()
            .unwrap_or_else(|| panic!("certified contact without a witness"));
        assert!(faces[0] < first.faces.len() && faces[1] < second.faces.len());
        assert!(report.cells <= MAX_CELLS && report.domain_cells <= MAX_DOMAIN_CELLS);
    }
}

#[test]
fn solid_distance_resolves_containment_and_cavity_clearance() {
    let outer = cuboid([0.; 3], [10.; 3]).unwrap();
    let island = cuboid([3.; 3], [4.; 3]).unwrap();
    for (first, second) in [(&outer, &island), (&island, &outer)] {
        let report =
            solid_distance::distance(first, second, TOL_MM, TOL_UV, solid_limits()).unwrap();
        assert!(report.validity.iter().all(|validity| validity.proven));
        assert_eq!(report.distance_interval_mm, Some([0., 0.]));
        assert_eq!(report.material_overlap, Some(true));
        assert!(report.converged);
        assert_eq!(report.reason, "material-containment");
        assert!(report.separation_witness(first, second).is_none());
    }

    // Material island inside a subtractive cavity keeps an analytic 1 mm gap to
    // every cavity wall; the witness must live on the cavity's inner shell.
    let cavity =
        operations::boolean(&outer, &cuboid([2.; 3], [8.; 3]).unwrap(), "difference").unwrap();
    for (first, second) in [(&cavity, &island), (&island, &cavity)] {
        let report =
            solid_distance::distance(first, second, TOL_MM, TOL_UV, solid_limits()).unwrap();
        assert_solid_gap(&report, 1., "cavity/island");
        assert_eq!(report.pairs.len(), report.total_pairs);
        assert_solid_witness(first, second, &report, 1., "cavity/island");
        let witness = report.separation_witness(first, second).unwrap();
        if first.shells.len() > 1 {
            assert!(
                first.bodies[0].inner_shells.iter().any(|&shell| {
                    first.shells[shell]
                        .faces
                        .iter()
                        .any(|use_| use_.face == witness.faces[0])
                }),
                "cavity witness must lie on the inner (cavity) shell"
            );
        }
    }
}

#[test]
fn solid_distance_refuses_invalid_limits_and_unproven_volumes() {
    let a = cuboid([0.; 3], [2.; 3]).unwrap();
    let b = cuboid([5., 0.5, 0.5], [6., 1.5, 1.5]).unwrap();
    for (tolerance, pairs, contact_pairs, cells, domains) in [
        (0., 100, 1_000, MAX_CELLS, MAX_DOMAIN_CELLS),
        (f64::NAN, 100, 1_000, MAX_CELLS, MAX_DOMAIN_CELLS),
        (TOL_MM, 0, 1_000, MAX_CELLS, MAX_DOMAIN_CELLS),
        (TOL_MM, 100_001, 1_000, MAX_CELLS, MAX_DOMAIN_CELLS),
        (TOL_MM, 100, 0, MAX_CELLS, MAX_DOMAIN_CELLS),
        (TOL_MM, 100, 100_001, MAX_CELLS, MAX_DOMAIN_CELLS),
        (TOL_MM, 100, 1_000, 1, MAX_DOMAIN_CELLS),
        (TOL_MM, 100, 1_000, 1_000_001, MAX_DOMAIN_CELLS),
        (TOL_MM, 100, 1_000, MAX_CELLS, 1),
        (TOL_MM, 100, 1_000, MAX_CELLS, 8_000_001),
    ] {
        let limits = solid_distance::Limits {
            validity: volume_limits(),
            pairs,
            contact_pairs,
            cells,
            domain_cells: domains,
        };
        let error = solid_distance::distance(&a, &b, tolerance, TOL_UV, limits)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            error.code, "BREP_INVALID_INPUT",
            "tolerance={tolerance} pairs={pairs} contact={contact_pairs} cells={cells} domains={domains}"
        );
    }

    // An inside-out shell is never silently accepted as a separated volume.
    let mut inverted = b.clone();
    for use_ in &mut inverted.shells[0].faces {
        use_.reversed = !use_.reversed;
    }
    let report = solid_distance::distance(&a, &inverted, TOL_MM, TOL_UV, solid_limits()).unwrap();
    assert_eq!(report.reason, "volume-validity-unproven");
    assert!(!report.converged);
    assert_eq!(report.distance_interval_mm, None);
    assert_eq!(report.material_overlap, None);
    assert!(report.validity[0].proven && !report.validity[1].proven);
}

// ---------------------------------------------------------------------------
// shell_nesting: whole-model parent/role assignment from separated shells.
// ---------------------------------------------------------------------------

#[test]
fn shell_nesting_cavity_parent_matches_body_ownership() {
    let outer = cuboid([0.; 3], [10.; 3]).unwrap();
    let cavity =
        operations::boolean(&outer, &cuboid([2.; 3], [8.; 3]).unwrap(), "difference").unwrap();
    assert_eq!(cavity.shells.len(), 2);
    assert_eq!(cavity.bodies.len(), 1);
    let body = &cavity.bodies[0];
    assert_eq!(body.inner_shells.len(), 1);
    let report =
        shell_nesting::inspect(&cavity, TOL_MM, TOL_UV, 10, MAX_CELLS, MAX_DOMAIN_CELLS).unwrap();
    assert_eq!(report.total_pairs, 1);
    assert_eq!(report.pairs.len(), 1);
    assert_eq!(report.roles_consistent, Some(true));
    let parents = report.parents.clone().unwrap();
    assert_eq!(parents[body.outer_shell], None);
    assert_eq!(parents[body.inner_shells[0]], Some(body.outer_shell));
    let pair = &report.pairs[0];
    assert_eq!(pair.shells, [body.outer_shell, body.inner_shells[0]]);
    assert!(pair.result.boundary_separation_certified);
    // The outer box wall is 2 mm thick, and the inner cavity box is 2 mm from
    // the outer faces on every side.
    let upper = pair.result.boundary.upper_bound_mm.unwrap();
    assert!(pair.result.boundary.lower_bound_mm <= 2. && 2. <= upper);
    assert!(report.cells <= MAX_CELLS && report.domain_cells <= MAX_DOMAIN_CELLS);
}

#[test]
fn shell_nesting_disjoint_bodies_are_roots_and_partial_budget_withholds_parents() {
    let first = cuboid([0.; 3], [1.; 3]).unwrap();
    let second = cuboid([3.; 3], [4.; 3]).unwrap();
    let two = operations::boolean(&first, &second, "union").unwrap();
    assert_eq!(two.shells.len(), 2);
    assert_eq!(two.bodies.len(), 2);
    let report =
        shell_nesting::inspect(&two, TOL_MM, TOL_UV, 10, MAX_CELLS, MAX_DOMAIN_CELLS).unwrap();
    assert_eq!(report.total_pairs, 1);
    assert_eq!(report.pairs.len(), 1);
    assert_eq!(report.roles_consistent, Some(true));
    assert_eq!(report.parents, Some(vec![None, None]));
    let pair = &report.pairs[0];
    let expected = box_gap(&first, &second);
    let upper = pair.result.boundary.upper_bound_mm.unwrap();
    assert!(pair.result.boundary.lower_bound_mm <= expected && expected <= upper);
    for witness in &pair.result.witness_parity {
        assert_eq!(
            witness.as_ref().and_then(|witness| witness.parity),
            Some(false),
            "disjoint material bodies must not be classified as contained"
        );
    }

    // Three nested shells: cavity + island. The island sits inside the cavity,
    // which in turn is inside the outer shell; role consistency requires exactly
    // that chain and the model's body ownership.
    let cavity = operations::boolean(
        &cuboid([0.; 3], [10.; 3]).unwrap(),
        &cuboid([2.; 3], [8.; 3]).unwrap(),
        "difference",
    )
    .unwrap();
    let three = operations::boolean(&cavity, &cuboid([3.; 3], [4.; 3]).unwrap(), "union").unwrap();
    assert_eq!(three.shells.len(), 3);
    assert_eq!(three.bodies.len(), 2);
    let report =
        shell_nesting::inspect(&three, TOL_MM, TOL_UV, 10, MAX_CELLS, MAX_DOMAIN_CELLS).unwrap();
    assert_eq!(report.total_pairs, 3);
    assert_eq!(report.pairs.len(), 3);
    assert_eq!(report.roles_consistent, Some(true));
    let parents = report.parents.clone().unwrap();
    let cavity_body = three
        .bodies
        .iter()
        .find(|body| !body.inner_shells.is_empty())
        .unwrap();
    let island_body = three
        .bodies
        .iter()
        .find(|body| body.inner_shells.is_empty())
        .unwrap();
    let cavity_shell = cavity_body.inner_shells[0];
    assert_eq!(parents[cavity_body.outer_shell], None);
    assert_eq!(parents[cavity_shell], Some(cavity_body.outer_shell));
    assert_eq!(parents[island_body.outer_shell], Some(cavity_shell));

    let partial =
        shell_nesting::inspect(&three, TOL_MM, TOL_UV, 1, MAX_CELLS, MAX_DOMAIN_CELLS).unwrap();
    assert_eq!(partial.total_pairs, 3);
    assert_eq!(partial.pairs.len(), 1);
    assert!(partial.parents.is_none() && partial.roles_consistent.is_none());
}

#[test]
fn shell_nesting_refuses_open_models_and_invalid_budgets() {
    let solid = cuboid([0.; 3], [1.; 3]).unwrap();
    let open = open_box();
    for (label, model, pairs, cells, domains, tolerance, tolerance_uv) in [
        (
            "open sheet",
            &open,
            10,
            MAX_CELLS,
            MAX_DOMAIN_CELLS,
            TOL_MM,
            TOL_UV,
        ),
        (
            "solid",
            &solid,
            0,
            MAX_CELLS,
            MAX_DOMAIN_CELLS,
            TOL_MM,
            TOL_UV,
        ),
        (
            "pair budget",
            &solid,
            100_001,
            MAX_CELLS,
            MAX_DOMAIN_CELLS,
            TOL_MM,
            TOL_UV,
        ),
        (
            "cell budget",
            &solid,
            10,
            1,
            MAX_DOMAIN_CELLS,
            TOL_MM,
            TOL_UV,
        ),
        ("domain budget", &solid, 10, MAX_CELLS, 1, TOL_MM, TOL_UV),
        (
            "zero tolerance",
            &solid,
            10,
            MAX_CELLS,
            MAX_DOMAIN_CELLS,
            0.,
            TOL_UV,
        ),
        (
            "nan tolerance",
            &solid,
            10,
            MAX_CELLS,
            MAX_DOMAIN_CELLS,
            f64::NAN,
            TOL_UV,
        ),
        (
            "zero uv",
            &solid,
            10,
            MAX_CELLS,
            MAX_DOMAIN_CELLS,
            TOL_MM,
            0.,
        ),
        (
            "nan uv",
            &solid,
            10,
            MAX_CELLS,
            MAX_DOMAIN_CELLS,
            TOL_MM,
            f64::NAN,
        ),
    ] {
        let error = shell_nesting::inspect(model, tolerance, tolerance_uv, pairs, cells, domains)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(error.code, "BREP_INVALID_INPUT", "{label}");
    }
    let empty = Model::empty(1e-7).unwrap();
    assert_eq!(
        shell_nesting::inspect(&empty, TOL_MM, TOL_UV, 10, MAX_CELLS, MAX_DOMAIN_CELLS)
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT"
    );
    // The refusal paths are diagnostic only: the source models stay valid.
    solid.validate().unwrap();
    assert!(solid.shells.len() == 1 && solid.shells[0].closed);
}

// ---------------------------------------------------------------------------
// shell_relation: separation + point-parity evidence for two closed shells.
// ---------------------------------------------------------------------------

#[test]
fn shell_relation_nested_boxes_keep_opposite_parities_and_swap_roles() {
    let outer = cuboid([0.; 3], [10.; 3]).unwrap();
    let inner = cuboid([2.; 3], [8.; 3]).unwrap();
    let (outer_bounds, inner_bounds) = (box_bounds(&outer), box_bounds(&inner));
    // Independent topological expectation: the inner shell is strictly inside
    // the outer one, so one witness is outside and the other is inside.
    for axis in 0..3 {
        assert!(outer_bounds.0[axis] < inner_bounds.0[axis]);
        assert!(inner_bounds.1[axis] < outer_bounds.1[axis]);
    }
    let report = shell_relation::inspect(&outer, &inner, TOL_MM, TOL_UV, 20_000, 200_000).unwrap();
    assert!(report.boundary_separation_certified);
    assert_eq!(report.reason, "separated-witness-parities");
    let upper = report.boundary.upper_bound_mm.unwrap();
    assert!(report.boundary.lower_bound_mm <= 2. && 2. <= upper);
    assert_eq!(
        report
            .witness_parity
            .iter()
            .map(|witness| witness.as_ref().and_then(|witness| witness.parity))
            .collect::<Vec<_>>(),
        vec![Some(false), Some(true)]
    );
    assert!(
        report.boundary.cells
            + report
                .witness_parity
                .iter()
                .flatten()
                .map(|witness| witness.cells)
                .sum::<usize>()
            <= 20_000
    );
    assert!(
        report.boundary.domain_cells
            + report
                .witness_parity
                .iter()
                .flatten()
                .map(|witness| witness.domain_cells)
                .sum::<usize>()
            <= 200_000
    );

    // Swapping the arguments swaps the witness roles and the containment sense.
    let backward =
        shell_relation::inspect(&inner, &outer, TOL_MM, TOL_UV, 20_000, 200_000).unwrap();
    assert_eq!(backward.reason, "separated-witness-parities");
    assert_eq!(
        backward
            .witness_parity
            .iter()
            .map(|witness| witness.as_ref().and_then(|witness| witness.parity))
            .collect::<Vec<_>>(),
        vec![Some(true), Some(false)]
    );
}

#[test]
fn shell_relation_disjoint_identical_touching_and_overlapping_supports_refuse_containment() {
    let outer = cuboid([0.; 3], [10.; 3]).unwrap();
    let disjoint = cuboid([12.; 3], [14.; 3]).unwrap();
    let report =
        shell_relation::inspect(&outer, &disjoint, TOL_MM, TOL_UV, 20_000, 200_000).unwrap();
    assert!(report.boundary_separation_certified);
    assert_eq!(report.reason, "separated-witness-parities");
    let expected = box_gap(&outer, &disjoint);
    let upper = report.boundary.upper_bound_mm.unwrap();
    assert!(report.boundary.lower_bound_mm <= expected && expected <= upper);
    assert_eq!(
        report
            .witness_parity
            .iter()
            .map(|witness| witness.as_ref().and_then(|witness| witness.parity))
            .collect::<Vec<_>>(),
        vec![Some(false), Some(false)]
    );
    let backward =
        shell_relation::inspect(&disjoint, &outer, TOL_MM, TOL_UV, 20_000, 200_000).unwrap();
    assert_eq!(
        backward
            .witness_parity
            .iter()
            .map(|witness| witness.as_ref().and_then(|witness| witness.parity))
            .collect::<Vec<_>>(),
        vec![Some(false), Some(false)]
    );

    // Identical supports, touching boxes and volume-overlapping boxes all fail
    // strict boundary separation, so no containment answer may be published.
    for other in [
        outer.clone(),
        cuboid([10., 0., 0.], [11., 1., 1.]).unwrap(),
        cuboid([5., 5., 5.], [15., 15., 15.]).unwrap(),
    ] {
        let report =
            shell_relation::inspect(&outer, &other, TOL_MM, TOL_UV, 20_000, 200_000).unwrap();
        assert!(!report.boundary_separation_certified);
        assert_eq!(report.reason, "boundary-separation-unproven");
        assert_eq!(report.boundary.lower_bound_mm, 0.);
        assert!(
            report
                .witness_parity
                .iter()
                .all(|witness| witness.is_none()),
            "an unproven separation cannot be classified by sample points"
        );
    }
}

#[test]
fn shell_relation_refuses_multishell_open_and_out_of_limits_inputs() {
    let solid = cuboid([0.; 3], [1.; 3]).unwrap();
    let cavity = operations::boolean(
        &cuboid([0.; 3], [10.; 3]).unwrap(),
        &cuboid([2.; 3], [8.; 3]).unwrap(),
        "difference",
    )
    .unwrap();
    assert_eq!(cavity.shells.len(), 2);
    assert_eq!(
        shell_relation::inspect(&cavity, &solid, TOL_MM, TOL_UV, 20_000, 200_000)
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT",
        "a multi-shell model is not one boundary"
    );
    assert_eq!(
        shell_relation::inspect(&open_box(), &solid, TOL_MM, TOL_UV, 20_000, 200_000)
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT",
        "an open sheet has no closed boundary"
    );
    assert_eq!(
        shell_relation::inspect(
            &Model::empty(1e-7).unwrap(),
            &solid,
            TOL_MM,
            TOL_UV,
            20_000,
            200_000
        )
        .map(|_| ())
        .unwrap_err()
        .code,
        "BREP_INVALID_INPUT"
    );
    for (cells, domains) in [
        (1, 200_000),
        (1_000_001, 200_000),
        (20_000, 1),
        (20_000, 8_000_001),
    ] {
        assert_eq!(
            shell_relation::inspect(&solid, &solid, TOL_MM, TOL_UV, cells, domains)
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_INVALID_INPUT",
            "cells={cells} domains={domains}"
        );
    }
    assert_eq!(
        shell_relation::inspect(&solid, &solid, 0., TOL_UV, 20_000, 200_000)
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT"
    );
}

// ---------------------------------------------------------------------------
// shell_orientation: outward evidence at the last certified ray crossing.
// ---------------------------------------------------------------------------

#[test]
fn shell_orientation_cuboid_and_cylinder_outward_evidence_matches_ray_geometry() {
    let budget = shell_orientation::RayBudget {
        max_cells: MAX_CELLS,
        max_domain_cells: MAX_DOMAIN_CELLS,
        max_spans: 100,
    };
    let direction = [1., 0.317, 0.173];
    for (label, model, interior) in [
        ("cuboid", cuboid([0.; 3], [1.; 3]).unwrap(), [0.3, 0.4, 0.5]),
        (
            "cylinder",
            analytic::cylinder(2., 4.).unwrap(),
            [0., 0., 2.],
        ),
    ] {
        let report =
            shell_orientation::inspect(&model, interior, direction, TOL_UV, budget).unwrap();
        assert_eq!(report.outward, Some(true), "{label}");
        // The interior point is parity-inside the closed shell.
        assert_eq!(report.ray.parity, Some(true), "{label}");
        assert!(!report.ray.crossings.is_empty(), "{label}");
        let face = report
            .face
            .unwrap_or_else(|| panic!("{label}: no crossing face"));
        assert!(face < model.faces.len(), "{label}");
        let bounds = report
            .normal_dot_direction
            .unwrap_or_else(|| panic!("{label}: no normal-direction enclosure"));
        assert!(
            bounds[0] > 0.,
            "{label}: an exiting crossing needs a positive normal-dot-direction enclosure"
        );
        assert!(
            report.ray.cells <= MAX_CELLS && report.ray.domain_cells <= MAX_DOMAIN_CELLS,
            "{label}"
        );
        assert_last_crossing_on_ray(&model, &report, interior, direction, label);
    }
}

#[test]
fn shell_orientation_cavity_shell_is_outward_of_the_void_and_global_reversal_flips_it() {
    let outer = cuboid([0.; 3], [10.; 3]).unwrap();
    let cavity =
        operations::boolean(&outer, &cuboid([2.; 3], [8.; 3]).unwrap(), "difference").unwrap();
    let body = &cavity.bodies[0];
    let cavity_shell = body.inner_shells[0];
    let budget = shell_orientation::RayBudget {
        max_cells: MAX_CELLS,
        max_domain_cells: MAX_DOMAIN_CELLS,
        max_spans: 100,
    };
    let direction = [1., 0.317, 0.173];

    // The canonical (cavity-role) inner shell points out of the material, i.e.
    // into the void; the authored cavity shell stores the opposite use sense.
    let canonical = solid_audit::isolated_outward_shell(&cavity, cavity_shell, true).unwrap();
    let authored = solid_audit::isolated_outward_shell(&cavity, cavity_shell, false).unwrap();
    let report =
        shell_orientation::inspect(&canonical, [5., 5., 5.], direction, TOL_UV, budget).unwrap();
    assert_eq!(report.outward, Some(true));
    assert_eq!(report.ray.parity, Some(true));
    assert!(report.normal_dot_direction.unwrap()[0] > 0.);
    let report =
        shell_orientation::inspect(&authored, [5., 5., 5.], direction, TOL_UV, budget).unwrap();
    assert_eq!(report.outward, Some(false));
    assert!(report.normal_dot_direction.unwrap()[1] < 0.);

    // The outer shell follows the same canonical-vs-authored relation.
    let canonical = solid_audit::isolated_outward_shell(&cavity, body.outer_shell, false).unwrap();
    let authored = solid_audit::isolated_outward_shell(&cavity, body.outer_shell, true).unwrap();
    let report =
        shell_orientation::inspect(&canonical, [1., 5., 5.], direction, TOL_UV, budget).unwrap();
    assert_eq!(report.outward, Some(true));
    let report =
        shell_orientation::inspect(&authored, [1., 5., 5.], direction, TOL_UV, budget).unwrap();
    assert_eq!(report.outward, Some(false));

    // A globally reversed solid shell is reported inward, never silently fixed.
    let mut reversed = cuboid([0.; 3], [1.; 3]).unwrap();
    for use_ in &mut reversed.shells[0].faces {
        use_.reversed = !use_.reversed;
    }
    let report =
        shell_orientation::inspect(&reversed, [0.3, 0.4, 0.5], direction, TOL_UV, budget).unwrap();
    assert_eq!(report.outward, Some(false));
    assert!(report.normal_dot_direction.unwrap()[1] < 0.);
}

#[test]
fn shell_orientation_refuses_open_and_multishell_models_and_withholds_claims() {
    let solid = cuboid([0.; 3], [1.; 3]).unwrap();
    let direction = [1., 0.317, 0.173];
    let budget = shell_orientation::RayBudget {
        max_cells: MAX_CELLS,
        max_domain_cells: MAX_DOMAIN_CELLS,
        max_spans: 100,
    };
    assert_eq!(
        shell_orientation::inspect(&open_box(), [0.3, 0.4, 0.5], direction, TOL_UV, budget)
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT"
    );
    let cavity = operations::boolean(
        &cuboid([0.; 3], [10.; 3]).unwrap(),
        &cuboid([2.; 3], [8.; 3]).unwrap(),
        "difference",
    )
    .unwrap();
    assert_eq!(
        shell_orientation::inspect(&cavity, [1., 5., 5.], direction, TOL_UV, budget)
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_INVALID_INPUT"
    );
    for spans in [0, 100_001] {
        let limited = shell_orientation::RayBudget {
            max_cells: MAX_CELLS,
            max_domain_cells: MAX_DOMAIN_CELLS,
            max_spans: spans,
        };
        assert_eq!(
            shell_orientation::inspect(&solid, [0.3, 0.4, 0.5], direction, TOL_UV, limited)
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_INVALID_INPUT"
        );
    }

    // A point outside the solid has no exit crossing: parity is outside but no
    // outward verdict may be manufactured.
    let outside =
        shell_orientation::inspect(&solid, [5., 5., 5.], direction, TOL_UV, budget).unwrap();
    assert_eq!(outside.ray.parity, Some(false));
    assert_eq!(outside.outward, None);
    assert_eq!(outside.face, None);
    assert!(outside.normal_dot_direction.is_none());

    // Exhausted budgets keep the verdict unresolved rather than guessing.
    let starved = shell_orientation::RayBudget {
        max_cells: 1,
        max_domain_cells: 1,
        max_spans: 10,
    };
    let report =
        shell_orientation::inspect(&solid, [0.3, 0.4, 0.5], direction, TOL_UV, starved).unwrap();
    assert_eq!(report.outward, None);
}

// ---------------------------------------------------------------------------
// watertight: tolerance-qualified seam closure, independent of outwardness.
// ---------------------------------------------------------------------------

#[test]
fn watertight_cuboid_cylinder_and_boolean_cavity_are_seam_closed() {
    let budget = MAX_CELLS;
    for (label, model) in [
        ("cuboid", cuboid([0.; 3], [1.; 3]).unwrap()),
        ("cylinder", analytic::cylinder(2., 4.).unwrap()),
    ] {
        let report = watertight::inspect(&model, budget).unwrap();
        assert_eq!(
            report.status,
            watertight::Closure::WithinTolerance,
            "{label}"
        );
        assert!(report.agreement.complete, "{label}");
        assert_eq!(
            report.agreement.uses.len(),
            total_coedges(&model),
            "{label}: every authored use must be checked"
        );
        assert!(
            report
                .agreement
                .uses
                .iter()
                .all(|use_| use_.status == Status::WithinTolerance),
            "{label}"
        );
        assert!(report.agreement.cells <= budget, "{label}");
        assert_eq!(report.shells.len(), 1, "{label}");
        assert!(
            report.shells[0].boundary_edges.is_empty()
                && report.shells[0].incompatible_edges.is_empty(),
            "{label}"
        );
        assert_eq!(report.edge_tolerance_mm, model.tolerance_mm, "{label}");
    }
    // A closed cuboid uses each non-degenerate edge exactly twice.
    let unit = cuboid([0.; 3], [1.; 3]).unwrap();
    assert!(edge_use_counts(&unit).values().all(|&count| count == 2));

    // Both shells of a subtractive cavity are seam-closed in the same audit.
    let cavity = operations::boolean(
        &cuboid([0.; 3], [10.; 3]).unwrap(),
        &cuboid([2.; 3], [8.; 3]).unwrap(),
        "difference",
    )
    .unwrap();
    let report = watertight::inspect(&cavity, budget).unwrap();
    assert_eq!(report.status, watertight::Closure::WithinTolerance);
    assert!(report.agreement.complete);
    assert_eq!(report.agreement.uses.len(), total_coedges(&cavity));
    assert_eq!(report.shells.len(), 2);
    assert!(
        report
            .shells
            .iter()
            .all(|shell| shell.boundary_edges.is_empty() && shell.incompatible_edges.is_empty())
    );
    assert!(edge_use_counts(&cavity).values().all(|&count| count == 2));
}

#[test]
fn watertight_open_shell_mismatch_and_reversed_use_have_distinct_verdicts() {
    let budget = MAX_CELLS;
    // A structurally valid open shell: tolerance agreement is complete, yet the
    // seam census exposes four edges used only once.
    let open = open_box();
    let report = watertight::inspect(&open, budget).unwrap();
    assert_eq!(report.status, watertight::Closure::OpenBoundary);
    assert!(
        report.agreement.complete,
        "an open shell can have complete edge/lift agreement"
    );
    let open_edges = edge_use_counts(&open)
        .into_iter()
        .filter(|&(_, count)| count == 1)
        .map(|(edge, _)| edge)
        .collect::<BTreeSet<_>>();
    assert_eq!(open_edges.len(), 4);
    assert_eq!(
        report.shells[0]
            .boundary_edges
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        open_edges
    );
    assert!(report.shells[0].incompatible_edges.is_empty());

    // Global reversal of every face use keeps the seam directions mutually
    // opposite: closure is orientation-agnostic and shell_orientation is the
    // only authority on outwardness.
    let mut reversed = cuboid([0.; 3], [1.; 3]).unwrap();
    for use_ in &mut reversed.shells[0].faces {
        use_.reversed = !use_.reversed;
    }
    let report = watertight::inspect(&reversed, budget).unwrap();
    assert_eq!(report.status, watertight::Closure::WithinTolerance);
    assert!(report.agreement.complete);
    let orientation = shell_orientation::inspect(
        &reversed,
        [0.3, 0.4, 0.5],
        [1., 0.317, 0.173],
        TOL_UV,
        shell_orientation::RayBudget {
            max_cells: MAX_CELLS,
            max_domain_cells: MAX_DOMAIN_CELLS,
            max_spans: 100,
        },
    )
    .unwrap();
    assert_eq!(orientation.outward, Some(false));

    // A bent edge keeps the topology but breaks tolerance agreement: the
    // closure verdict is a mismatch, not a closure.
    let mut bent = cuboid([0.; 3], [1.; 3]).unwrap();
    let mut curve = bent.edges[0].curve.elevate(3).unwrap();
    curve.control_points[1][2] += 0.1;
    curve.control_points[2][2] += 0.1;
    bent.edges[0].curve = curve;
    bent.rebuild_topology_ids();
    assert!(
        bent.validate().is_err(),
        "sampled validation must reject the bent lift"
    );
    let report = watertight::inspect(&bent, budget).unwrap();
    assert_eq!(report.status, watertight::Closure::Mismatch);
    assert!(!report.agreement.complete);
    assert_eq!(report.agreement.uses.len(), total_coedges(&bent));
    assert!(
        report
            .agreement
            .uses
            .iter()
            .any(|use_| use_.status == Status::Mismatch)
    );
    let boundary = boundary_agreement::verify(&bent, budget).unwrap();
    assert!(!boundary.complete);
    assert!(
        boundary
            .uses
            .iter()
            .any(|use_| use_.status == Status::Mismatch)
    );

    for cells in [0, 1_000_001] {
        assert_eq!(
            watertight::inspect(&cuboid([0.; 3], [1.; 3]).unwrap(), cells)
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_AGREEMENT_BUDGET",
            "cells={cells}"
        );
    }
}

#[test]
fn watertight_exact_identity_is_stricter_than_tolerance_agreement() {
    let budget = MAX_CELLS;
    let cuboid = cuboid([0.; 3], [1.; 3]).unwrap();
    let qualified = watertight::inspect_with_exact(&cuboid, budget, 1_000_000).unwrap();
    assert_eq!(
        qualified.closure.status,
        watertight::Closure::WithinTolerance
    );
    assert!(qualified.closure.agreement.complete);
    assert_eq!(qualified.exact.uses.len(), total_coedges(&cuboid));
    assert!(qualified.exact.all_joins_exact);
    assert!(qualified.exact.all_equal);
    assert!(!qualified.exact.has_exact_counterexample());
    assert!(qualified.exact.work > 0 && qualified.exact.work <= 1_000_000);

    // Exhaustion is inconclusive: it may not be reported as an exact refutation.
    let limited = watertight::inspect_with_exact(&cuboid, budget, 1).unwrap();
    assert_eq!(limited.closure.status, watertight::Closure::WithinTolerance);
    assert!(!limited.exact.all_equal);
    assert!(!limited.exact.has_exact_counterexample());
    assert!(limited.exact.work <= 1);

    // The hole plate is within tolerance everywhere yet exact whole-lift identity
    // is refuted for at least one use. The stronger oracle must win.
    let plate = hole_plate();
    assert_eq!(
        watertight::inspect(&plate, budget).unwrap().status,
        watertight::Closure::WithinTolerance
    );
    let qualified = watertight::inspect_with_exact(&plate, budget, 1_000_000).unwrap();
    assert_eq!(
        qualified.closure.status,
        watertight::Closure::WithinTolerance
    );
    assert!(qualified.closure.agreement.complete);
    assert!(qualified.exact.all_joins_exact);
    assert!(!qualified.exact.all_equal);
    assert!(qualified.exact.has_exact_counterexample());

    assert_eq!(
        watertight::inspect_with_exact(&cuboid, 0, 1_000_000)
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_AGREEMENT_BUDGET"
    );
    for work in [0, 1_000_001] {
        assert_eq!(
            watertight::inspect_with_exact(&cuboid, budget, work)
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_AGREEMENT_BUDGET",
            "work={work}"
        );
    }
}

// ---------------------------------------------------------------------------
// face_contacts: bounded enumeration of distinct face pairs.
// ---------------------------------------------------------------------------

fn report_pair_map(report: &face_contacts::Report) -> BTreeMap<[usize; 2], &face_contacts::Pair> {
    report.pairs.iter().map(|pair| (pair.faces, pair)).collect()
}

#[test]
fn face_contacts_cuboid_reports_exactly_the_topology_adjacent_contacts() {
    let model = cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let incidence = edge_face_incidence(&model);
    // A closed cuboid is Euler characteristic 2: 8 - 12 + 6 = 2, and every one
    // of its 12 edges is shared by exactly two faces.
    assert_eq!(shell_euler(&model, 0), 2);
    assert!(incidence.values().all(|faces| faces.len() == 2));
    let adjacent = adjacent_face_pairs(&model);
    assert_eq!(adjacent.len(), 12);

    let report = face_contacts::inspect(&model, 1e-8, contact_limits()).unwrap();
    assert_eq!(report.total_pairs, 15);
    assert_eq!(report.pairs.len(), 15);
    assert_eq!(report.grouped_pairs, 0);
    assert!(report.next_pair.is_none());
    assert!(report.all_pairs_classified);
    assert!(!report.all_pairs_disjoint);
    assert!(report.cells <= MAX_CELLS && report.domain_cells <= MAX_DOMAIN_CELLS);
    let by_pair = report_pair_map(&report);

    let mut non_adjacent = 0;
    for first in 0..model.faces.len() {
        for second in first + 1..model.faces.len() {
            let pair = [first, second];
            let entry = by_pair
                .get(&pair)
                .unwrap_or_else(|| panic!("pair {pair:?} was not visited"));
            if adjacent.contains(&pair) {
                assert_eq!(
                    entry.reason, "shared-boundary",
                    "topologically touching faces {pair:?} must report a contact"
                );
                assert!(entry.boundary.is_some(), "pair {pair:?}");
                assert!(entry.result.is_none(), "pair {pair:?}");
            } else {
                non_adjacent += 1;
                assert!(
                    entry.boundary.is_none(),
                    "opposite faces {pair:?} must not fabricate a contact"
                );
                assert!(
                    entry.hull_disjoint
                        || entry.radial_disjoint
                        || entry
                            .result
                            .as_ref()
                            .is_some_and(|result| result.absence_proven),
                    "opposite faces {pair:?} must be proven disjoint: {}",
                    entry.reason
                );
            }
        }
    }
    assert_eq!(non_adjacent, 3);
}

#[test]
fn face_contacts_plate_with_hole_visits_all_pairs_without_false_contacts() {
    let plate = hole_plate();
    assert_eq!(plate.faces.len(), 10);
    assert_eq!(plate.edges.len(), 24);
    // Through-hole plate: V - E + F - H = 16 - 24 + 10 - 2 = 0.
    assert_eq!(shell_euler(&plate, 0), 0);
    let incidence = edge_face_incidence(&plate);
    assert!(incidence.values().all(|faces| faces.len() == 2));
    let adjacent = adjacent_face_pairs(&plate);
    assert_eq!(adjacent.len(), 24);

    let report = face_contacts::inspect(&plate, 1e-8, contact_limits()).unwrap();
    assert_eq!(report.total_pairs, 45);
    assert_eq!(report.pairs.len(), 45);
    assert!(report.next_pair.is_none(), "every pair must be visited");
    assert!(report.cells <= MAX_CELLS && report.domain_cells <= MAX_DOMAIN_CELLS);

    let mut contacts = 0;
    let mut unresolved = 0;
    for pair in &report.pairs {
        let touching = adjacent.contains(&pair.faces);
        if pair.boundary.is_some() {
            contacts += 1;
            assert!(
                touching,
                "non-adjacent faces {:?} must not report a shared boundary",
                pair.faces
            );
        }
        if pair.reason == "pair-unresolved" {
            unresolved += 1;
            assert!(
                touching,
                "only touching candidates may stay unresolved here: {:?}",
                pair.faces
            );
        }
        if !touching {
            assert!(
                pair.boundary.is_none(),
                "non-adjacent faces {:?} must not report a contact",
                pair.faces
            );
            assert!(
                pair.hull_disjoint
                    || pair.radial_disjoint
                    || pair
                        .result
                        .as_ref()
                        .is_some_and(|result| result.absence_proven),
                "non-adjacent faces {:?} must be proven disjoint: {}",
                pair.faces,
                pair.reason
            );
        }
    }
    assert!(
        contacts + unresolved == adjacent.len(),
        "every touching pair is either an admitted contact or honestly unresolved"
    );
    assert!(contacts >= 16, "contacts={contacts}");
    assert!(
        unresolved > 0,
        "the hole-wall/cap couplings are expected to stay conservative"
    );
    assert!(!report.all_pairs_classified);
    assert!(!report.all_pairs_disjoint);
}

#[test]
fn face_contacts_incident_scope_matches_the_full_audit_and_refuses_bad_inputs() {
    let model = cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let full = face_contacts::inspect(&model, 1e-8, contact_limits()).unwrap();
    let full_by_pair = report_pair_map(&full);
    // The same pair classified from either endpoint must keep one reason.
    for face in 0..model.faces.len() {
        let incident =
            face_contacts::inspect_incident(&model, face, 1e-8, contact_limits()).unwrap();
        assert_eq!(incident.face, face);
        assert_eq!(incident.total_pairs, model.faces.len() - 1);
        assert_eq!(incident.pairs.len(), incident.total_pairs);
        assert!(incident.next_pair.is_none());
        for pair in &incident.pairs {
            assert!(
                pair.faces.contains(&face),
                "incident audit reported a foreign pair {:?}",
                pair.faces
            );
            let full_pair = full_by_pair
                .get(&pair.faces)
                .unwrap_or_else(|| panic!("pair {:?} missing from full audit", pair.faces));
            assert_eq!(pair.reason, full_pair.reason, "{:?}", pair.faces);
            assert_eq!(
                pair.boundary.is_some(),
                full_pair.boundary.is_some(),
                "{:?}",
                pair.faces
            );
        }
        assert!(incident.cells <= MAX_CELLS && incident.domain_cells <= MAX_DOMAIN_CELLS);
    }

    assert_eq!(
        face_contacts::inspect_incident(&model, model.faces.len(), 1e-8, contact_limits())
            .map(|_| ())
            .unwrap_err()
            .code,
        "BREP_CONTACT_FACE"
    );
    for limits in [
        face_contacts::Limits {
            pairs: 0,
            ..contact_limits()
        },
        face_contacts::Limits {
            pairs: 100_001,
            ..contact_limits()
        },
        face_contacts::Limits {
            cells: 0,
            ..contact_limits()
        },
        face_contacts::Limits {
            cells: 1_000_001,
            ..contact_limits()
        },
        face_contacts::Limits {
            domain_cells: 0,
            ..contact_limits()
        },
        face_contacts::Limits {
            domain_cells: 8_000_001,
            ..contact_limits()
        },
        face_contacts::Limits {
            cells_per_pair: 0,
            ..contact_limits()
        },
        face_contacts::Limits {
            domain_cells_per_pair: 0,
            ..contact_limits()
        },
    ] {
        assert_eq!(
            face_contacts::inspect(&model, 1e-8, limits)
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_CONTACT_BUDGET"
        );
    }
    for tolerance_uv in [0., f64::NAN] {
        assert_eq!(
            face_contacts::inspect(&model, tolerance_uv, contact_limits())
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_CONTACT_BUDGET"
        );
    }

    // Exhausting the pair budget records the first unvisited pair and never
    // upgrades the unvisited suffix to a disjointness claim.
    let exhausted = face_contacts::inspect(
        &model,
        1e-8,
        face_contacts::Limits {
            pairs: 1,
            ..contact_limits()
        },
    )
    .unwrap();
    assert_eq!(exhausted.pairs.len(), 1);
    assert_eq!(exhausted.pairs[0].faces, [0, 1]);
    assert_eq!(exhausted.next_pair, Some([0, 2]));
    assert!(!exhausted.all_pairs_classified);
    assert!(!exhausted.all_pairs_disjoint);
}

// ---------------------------------------------------------------------------
// boundary_agreement: full-interval edge/pcurve lift checks.
// ---------------------------------------------------------------------------

#[test]
fn boundary_agreement_cuboid_uses_are_complete_and_exactly_identical() {
    let budget = MAX_CELLS;
    let model = cuboid([0.; 3], [1.; 3]).unwrap();
    let report = boundary_agreement::verify(&model, budget).unwrap();
    assert!(report.complete);
    assert_eq!(report.uses.len(), total_coedges(&model));
    assert!(report.uses.iter().all(|use_| {
        use_.status == Status::WithinTolerance
            && use_.face < model.faces.len()
            && use_.wire < model.loops.len()
            && use_.edge < model.edges.len()
            && model.loops[use_.wire]
                .coedges
                .get(use_.coedge)
                .is_some_and(|coedge| coedge.edge == use_.edge)
    }));
    assert!(report.cells <= budget);

    let exact = boundary_agreement::verify_exact(&model, 1_000_000).unwrap();
    assert_eq!(exact.uses.len(), total_coedges(&model));
    assert!(exact.all_equal);
    assert!(exact.all_joins_exact, "every authored wire closes exactly");
    assert_eq!(exact.joins.len(), model.faces.len());
    assert!(
        exact
            .joins
            .iter()
            .all(|(_, _, closed)| *closed == Some(true))
    );
    assert!(!exact.has_exact_counterexample());
    assert!(exact.work > 0 && exact.work <= 1_000_000);

    // A one-cell budget resolves at most one use and reports the rest as
    // unresolved rather than silently succeeding.
    let exhausted = boundary_agreement::verify(&model, 1).unwrap();
    assert!(!exhausted.complete);
    assert!(exhausted.cells <= 1);
    assert!(
        exhausted
            .uses
            .iter()
            .any(|use_| use_.status == Status::Unresolved)
    );
    // Exact exhaustion is inconclusive, never a refutation.
    let exhausted_exact = boundary_agreement::verify_exact(&model, 1).unwrap();
    assert!(!exhausted_exact.all_equal);
    assert!(!exhausted_exact.has_exact_counterexample());
    assert!(exhausted_exact.work <= 1);

    for cells in [0, 1_000_001] {
        assert_eq!(
            boundary_agreement::verify(&model, cells)
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_AGREEMENT_BUDGET"
        );
    }
    for work in [0, 1_000_001] {
        assert_eq!(
            boundary_agreement::verify_exact(&model, work)
                .map(|_| ())
                .unwrap_err()
                .code,
            "BREP_AGREEMENT_BUDGET"
        );
    }
}

#[test]
fn boundary_agreement_plate_with_hole_is_tolerance_complete_but_not_exactly_identical() {
    let plate = hole_plate();
    let report = boundary_agreement::verify(&plate, MAX_CELLS).unwrap();
    // Independent count: each of the 10 faces contributes its authored coedges.
    assert_eq!(report.uses.len(), total_coedges(&plate));
    assert!(report.complete);
    assert!(
        report
            .uses
            .iter()
            .all(|use_| use_.status == Status::WithinTolerance)
    );
    assert!(report.cells <= MAX_CELLS);

    let exact = boundary_agreement::verify_exact(&plate, 1_000_000).unwrap();
    assert!(exact.all_joins_exact);
    assert!(!exact.all_equal);
    assert!(
        exact.has_exact_counterexample(),
        "a whole-curve or point exact difference must refute complete identity"
    );
    // The closure audit agrees: tolerance-qualified closure succeeds while the
    // stronger exact oracle refuses whole-lift identity.
    assert_eq!(
        watertight::inspect(&plate, MAX_CELLS).unwrap().status,
        watertight::Closure::WithinTolerance
    );
}
