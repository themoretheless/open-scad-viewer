//! Healing edge split on trimmed, periodic and seam uses, and the requested
//! split stage of `fix_edges`.
use brep_core::Model;
use brep_core::healing::edge_fix::{
    EDGE_SPLIT_REFUSED, EdgeFixBudget, EdgeSplitRequest, fix_edges, fix_edges_with_splits,
    split_edge,
};
use brep_core::healing_report::HealingStageReport;
use brep_topology::{Coedge, CoedgeTrim};
use nurbs_core::curve::Curve;
#[path = "common/closed_periodic_source.rs"]
mod closed_rim;
#[path = "common/full_periodic_cylinder.rs"]
mod seam_cylinder;

const PI: f64 = std::f64::consts::PI;

fn volume(model: &Model) -> f64 {
    brep_core::analysis::mass_properties(model, 1e-6, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}
fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f64>()
        .sqrt()
}
fn uses(model: &Model, edge: usize) -> Vec<&Coedge<Curve>> {
    model
        .loops
        .iter()
        .flat_map(|wire| &wire.coedges)
        .filter(|coedge| coedge.edge == edge)
        .collect()
}
/// The same straight segment on the same clock as a degree-2 curve: a
/// coincident but distinct representation, as two unsewn faces author it.
fn elevated(line: &Curve) -> Curve {
    let [a, b] = [&line.control_points[0], &line.control_points[1]];
    let [lo, hi] = line.domain();
    let curve = Curve {
        degree: 2,
        knots: vec![lo, lo, lo, hi, hi, hi],
        control_points: vec![
            a.clone(),
            a.iter().zip(b).map(|(a, b)| (a + b) * 0.5).collect(),
            b.clone(),
        ],
        weights: vec![1.; 3],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}
fn refused(model: &Model, edge: usize, parameter: f64) {
    let before = model.clone();
    let error = split_edge(model, edge, parameter).unwrap_err();
    assert_eq!(error.code, EDGE_SPLIT_REFUSED, "{error:?}");
    assert_eq!(*model, before);
}

/// Box whose edge 0 runs on the clock `g` with pcurves on the clock `p`; both
/// uses carry the partial window `curve`/`pcurve` (fractions of those clocks).
fn windowed_box(g: [f64; 2], p: [f64; 2], curve: [f64; 2], pcurve: [f64; 2]) -> Model {
    let mut s = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    for e in &mut s.edges {
        for k in &mut e.curve.knots {
            *k = g[0] + (g[1] - g[0]) * *k;
        }
    }
    for w in &mut s.loops {
        for c in &mut w.coedges {
            for k in &mut c.pcurve.knots {
                *k = p[0] + (p[1] - p[0]) * *k;
            }
            if c.edge == 0 {
                let mut curve = curve.map(|t| g[0] + (g[1] - g[0]) * t);
                let mut pc = pcurve.map(|t| p[0] + (p[1] - p[0]) * t);
                if c.reversed {
                    curve.reverse();
                    pc.reverse();
                }
                *c = c
                    .clone()
                    .with_trim(CoedgeTrim {
                        curve_parameter: curve,
                        pcurve_parameter: pc,
                        periodic_lift: [[0; 2]; 2],
                    })
                    .unwrap();
            }
        }
    }
    s.validate().unwrap();
    s
}

#[test]
fn trimmed_uses_split_with_windows_transferred_from_the_authored_relation() {
    let s = windowed_box([-3., 7.], [-11., 29.], [0.1, 0.8], [0.1, 0.8]);
    let before = s.clone();
    let (split, stage) = split_edge(&s, 0, 1.).unwrap();
    assert_eq!((stage.stage.as_str(), stage.fixed), ("edgeSplit", 1));
    assert_eq!(split.edges.len(), s.edges.len() + 1);
    assert_eq!(split.vertices.len(), s.vertices.len() + 1);
    let children = [0, s.edges.len()];
    assert_eq!(split.edges[children[0]].curve.domain(), [-3., 1.]);
    assert_eq!(split.edges[children[1]].curve.domain(), [1., 7.]);
    let expected = s.edges[0].curve.evaluate(1.).unwrap().point;
    assert!(distance(&split.vertices[s.vertices.len()].point, &expected) <= 1e-12);
    // Each authored window of length 7 is covered exactly once. A forward use
    // owns [-2, 5]; a reversed use reads its window on the reflected clock, so
    // it owns [-1, 6] of the stored curve. The cut at 1 divides them 3 + 4 and
    // 2 + 5.
    let mut windows = 0;
    for (index, child) in children.into_iter().enumerate() {
        let child_uses = uses(&split, child);
        assert_eq!(child_uses.len(), 2);
        for coedge in child_uses {
            let length = if coedge.reversed { [2., 5.] } else { [3., 4.] }[index];
            let trim = coedge.trim().unwrap();
            let clock = (trim.curve_parameter[1] - trim.curve_parameter[0]).abs();
            let uv = (trim.pcurve_parameter[1] - trim.pcurve_parameter[0]).abs();
            assert!((clock - length).abs() <= 1e-12, "{trim:?}");
            assert!((uv - 4. * length).abs() <= 1e-11, "{trim:?}");
            assert_eq!(trim.periodic_lift, [[0; 2]; 2]);
            windows += 1;
        }
    }
    assert_eq!(windows, 4);
    split.validate().unwrap();
    assert!((volume(&split) - 24.).abs() <= 1e-6);
    assert_eq!(s, before);

    // A window that the cut does not touch stays whole on one child per face
    // and is not copied onto the other child.
    let narrow = windowed_box([0., 1.], [0., 1.], [0.26, 0.31], [0.26, 0.31]);
    let (split, _) = split_edge(&narrow, 0, 0.5).unwrap();
    let kept: Vec<_> = [0, narrow.edges.len()]
        .into_iter()
        .flat_map(|child| uses(&split, child))
        .filter_map(|c| c.trim())
        .collect();
    assert_eq!(kept.len(), 2);
    for trim in kept {
        let clock = (trim.curve_parameter[1] - trim.curve_parameter[0]).abs();
        assert!((clock - 0.05).abs() <= 1e-12, "{trim:?}");
    }
}

#[test]
fn trimmed_split_refuses_a_mismatching_window_a_free_edge_and_boundary_parameters() {
    let s = windowed_box([-3., 7.], [-11., 29.], [0.1, 0.8], [0.1, 0.8]);
    for parameter in [-3., 7., 7.5, f64::NAN, f64::INFINITY] {
        refused(&s, 0, parameter);
    }
    // The pcurve window no longer corresponds to the curve window: the
    // authored relation is off by 0.1 * 3 mm, far outside the 1e-7 tolerance.
    let shifted = windowed_box([-3., 7.], [-11., 29.], [0.1, 0.8], [0.2, 0.9]);
    refused(&shifted, 0, 1.);
    // A trimmed use on a free (single-use) edge has no shared-edge proof.
    let mut open = s.clone();
    let duplicate = open.edges.len();
    let mut copy = open.edges[0].clone();
    copy.curve = elevated(&copy.curve);
    open.edges.push(copy);
    let (wire, slot) = open
        .loops
        .iter()
        .enumerate()
        .flat_map(|(wire, l)| (0..l.coedges.len()).map(move |slot| (wire, slot)))
        .filter(|&(wire, slot)| open.loops[wire].coedges[slot].edge == 0)
        .last()
        .unwrap();
    let old = open.loops[wire].coedges[slot].clone();
    open.loops[wire].coedges[slot] = Coedge::new(duplicate, old.reversed, old.pcurve.clone())
        .with_trim(old.trim().unwrap())
        .unwrap();
    open.shells[0].closed = false;
    open.bodies.clear();
    open.rebuild_topology_ids();
    open.validate().unwrap();
    refused(&open, 0, 1.);
    refused(&open, duplicate, 1.);
}

#[test]
fn closed_periodic_edge_splits_into_two_arcs_sharing_the_seam_vertex() {
    let s = closed_rim::source();
    assert!(s.edges[0].curve.periodic);
    assert_eq!(s.edges[0].vertices, [0, 0]);
    let before = s.clone();
    let (split, stage) = split_edge(&s, 0, 0.37).unwrap();
    assert_eq!(stage.fixed, 1);
    assert_eq!((split.edges.len(), split.vertices.len()), (2, 2));
    assert_eq!(split.edges[0].vertices, [0, 1]);
    assert_eq!(split.edges[1].vertices, [1, 0]);
    assert_eq!(split.edges[0].curve.domain(), [0., 0.37]);
    assert_eq!(split.edges[1].curve.domain(), [0.37, 4.]);
    let point = split.vertices[1].point;
    assert!((point[0] * point[0] + point[1] * point[1] - 1.).abs() <= 1e-12);
    assert_eq!(point[2], 0.);
    assert!(distance(&point, &s.edges[0].curve.evaluate(0.37).unwrap().point) <= 1e-12);
    for wire in &split.loops {
        assert_eq!(wire.coedges.len(), 2);
    }
    assert_eq!(split.faces, s.faces);
    split.validate().unwrap();
    assert!((volume(&split) - PI).abs() <= 1e-6);
    assert_eq!(s, before);
    for parameter in [0., 4., -0.5, 4.25] {
        refused(&s, 0, parameter);
    }
}

#[test]
fn seam_edge_used_twice_by_one_periodic_face_splits_both_uses_in_place() {
    let s = seam_cylinder::source();
    let seam = 2;
    assert_eq!(
        s.loops[0].coedges.iter().filter(|c| c.edge == seam).count(),
        2
    );
    assert!(s.faces[0].surface.periodic_u);
    let before = s.clone();
    let (split, _) = split_edge(&s, seam, 0.375).unwrap();
    let child = s.edges.len();
    let order: Vec<_> = split.loops[0]
        .coedges
        .iter()
        .map(|c| (c.edge, c.reversed))
        .collect();
    assert_eq!(
        order,
        vec![
            (0, false),
            (seam, false),
            (child, false),
            (1, true),
            (child, true),
            (seam, true)
        ]
    );
    let vertex = split.vertices[s.vertices.len()].point;
    assert!(distance(&vertex, &[1., 0., 0.75]) <= 1e-12);
    // Both seam charts (u = 0 and u = 4) are cut at the same height.
    for coedge in uses(&split, child) {
        let [a, b] = coedge.pcurve.domain();
        let ends = [a, b].map(|t| coedge.pcurve.evaluate(t).unwrap().point);
        assert!(ends[0][0] == ends[1][0] && (ends[0][0] == 0. || ends[0][0] == 4.));
        let low = ends[0][1].min(ends[1][1]);
        assert!((low - 0.375).abs() <= 1e-12 && ends[0][1].max(ends[1][1]) == 1.);
    }
    assert_eq!(split.faces, s.faces);
    split.validate().unwrap();
    assert!((volume(&split) - 2. * PI).abs() <= 1e-5);
    assert_eq!(s, before);
    // The closed rim of the same body is periodic and shared with the cap.
    let (rim, _) = split_edge(&s, 0, 2.25).unwrap();
    assert!((volume(&rim) - 2. * PI).abs() <= 1e-5);
}

/// One planar box face re-authored on a periodic carrier so that its first
/// coedge crosses the carrier seam inside an authored window.
fn seam_crossing_box() -> (Model, usize) {
    let mut s = brep_core::cuboid([0.; 3], [1.; 3]).unwrap();
    let f = 5;
    let wire = s.faces[f].outer;
    let edge = s.loops[wire].coedges[0].edge;
    let profile = [[0., 0.5], [0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.5]];
    let carrier = nurbs_core::surface::Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5., 6.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: profile
            .iter()
            .map(|p| vec![vec![p[0], p[1], 0.], vec![p[0], p[1], 1.]])
            .collect(),
        weights: vec![vec![1., 1.]; 6],
        periodic_u: true,
        periodic_v: false,
    };
    carrier.validate().unwrap();
    s.faces[f].surface = carrier;
    for c in &mut s.loops[wire].coedges {
        for p in &mut c.pcurve.control_points {
            p[0] = 4. + 2. * p[0];
        }
        if c.edge == edge {
            *c = c
                .clone()
                .with_trim(CoedgeTrim {
                    curve_parameter: [0.1, 0.9],
                    pcurve_parameter: [0.1, 0.9],
                    periodic_lift: [[0, 0], [1, 0]],
                })
                .unwrap();
        }
    }
    s.validate().unwrap();
    (s, edge)
}

#[test]
fn window_crossing_a_periodic_seam_keeps_its_lifts_and_a_wrong_lift_is_refused() {
    let (s, edge) = seam_crossing_box();
    let (split, _) = split_edge(&s, edge, 0.75).unwrap();
    let windows: Vec<_> = [edge, s.edges.len()]
        .into_iter()
        .flat_map(|child| uses(&split, child))
        .filter_map(|c| c.trim())
        .collect();
    assert_eq!(windows.len(), 2);
    let covered: f64 = windows
        .iter()
        .map(|t| (t.curve_parameter[1] - t.curve_parameter[0]).abs())
        .sum();
    assert!((covered - 0.8).abs() <= 1e-12);
    // Every stored lift is the period index of its own window end on the
    // carrier (period 5), and the two children still span both periods.
    let mut periods = std::collections::BTreeSet::new();
    for child in [edge, s.edges.len()] {
        for coedge in uses(&split, child) {
            let Some(trim) = coedge.trim() else { continue };
            for end in 0..2 {
                let u = coedge
                    .pcurve
                    .evaluate(trim.pcurve_parameter[end])
                    .unwrap()
                    .point[0];
                assert_eq!(
                    trim.periodic_lift[end],
                    [(u / 5.).floor() as i32, 0],
                    "{trim:?}"
                );
                periods.insert(trim.periodic_lift[end][0]);
            }
        }
    }
    assert_eq!(periods.into_iter().collect::<Vec<_>>(), vec![0, 1]);
    assert!((volume(&split) - 1.).abs() <= 1e-6);

    let mut wrong = s.clone();
    for wire in &mut wrong.loops {
        for coedge in &mut wire.coedges {
            if let (true, Some(mut trim)) = (coedge.edge == edge, coedge.trim()) {
                trim.periodic_lift[0][0] += 1;
                *coedge = coedge.clone().with_trim(trim).unwrap();
            }
        }
    }
    refused(&wrong, edge, 0.75);
}

fn stage<'a>(stages: &'a [HealingStageReport], name: &str) -> &'a HealingStageReport {
    stages.iter().find(|stage| stage.stage == name).unwrap()
}
fn request(model: &Model, edge: usize, parameter: f64) -> EdgeSplitRequest {
    EdgeSplitRequest {
        edge: model.1.edges[edge],
        parameter,
    }
}

#[test]
fn fix_edges_applies_requested_splits_on_trimmed_and_plain_edges_atomically() {
    let model = windowed_box([-3., 7.], [-11., 29.], [0.1, 0.8], [0.1, 0.8]);
    let before = model.clone();
    // Two cuts on the trimmed edge (given low first) and one on a plain edge.
    let requests = [
        request(&model, 0, -1.),
        request(&model, 5, 2.),
        request(&model, 0, 4.),
    ];
    let run = fix_edges_with_splits(&model, EdgeFixBudget::default(), &requests).unwrap();
    let split = stage(&run.report.stages, "edgeSplit");
    assert_eq!((split.fixed, split.skipped, split.remaining), (3, 0, 0));
    assert_eq!(run.model.edges.len(), model.edges.len() + 3);
    assert_eq!(run.model.vertices.len(), model.vertices.len() + 3);
    // Edge 0 keeps its index for the lowest piece on the original clock.
    assert_eq!(run.model.edges[0].curve.domain(), [-3., -1.]);
    let mut pieces: Vec<[f64; 2]> = run
        .model
        .edges
        .iter()
        .map(|edge| edge.curve.domain())
        .filter(|domain| *domain == [-1., 4.] || *domain == [4., 7.])
        .collect();
    pieces.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(pieces, vec![[-1., 4.], [4., 7.]]);
    for parameter in [-1., 4.] {
        let expected = model.edges[0].curve.evaluate(parameter).unwrap().point;
        assert!(
            run.model.vertices[model.vertices.len()..]
                .iter()
                .any(|vertex| distance(&vertex.point, &expected) <= 1e-12)
        );
    }
    // Both authored windows of length 7 survive the two cuts exactly once.
    let covered: f64 = run
        .model
        .loops
        .iter()
        .flat_map(|wire| &wire.coedges)
        .filter_map(|coedge| coedge.trim())
        .map(|trim| (trim.curve_parameter[1] - trim.curve_parameter[0]).abs())
        .sum();
    assert!((covered - 14.).abs() <= 1e-11, "{covered}");
    run.model.validate().unwrap();
    run.report.validate().unwrap();
    assert_ne!(run.report.input_hash, run.report.output_hash);
    assert!((volume(&run.model) - 24.).abs() <= 1e-6);
    assert_eq!(model, before);

    // The plain pass neither repeats nor undoes anything.
    let replay = fix_edges(&run.model, EdgeFixBudget::default()).unwrap();
    assert!(replay.report.stages.iter().all(|stage| stage.fixed == 0));
    assert_eq!(replay.model, run.model);
    // The consumed identity is gone: replaying its request is a refusal.
    let stale =
        fix_edges_with_splits(&run.model, EdgeFixBudget::default(), &requests[..1]).unwrap();
    let split = stage(&stale.report.stages, "edgeSplit");
    assert_eq!((split.fixed, split.skipped, split.remaining), (0, 1, 1));
    assert_eq!(split.skipped_details[0].code, EDGE_SPLIT_REFUSED);
    assert_eq!(stale.model, run.model);
}

#[test]
fn fix_edges_applies_requested_splits_on_a_seam_and_a_periodic_rim() {
    let model = seam_cylinder::source();
    let requests = [request(&model, 2, 0.375), request(&model, 0, 2.25)];
    let run = fix_edges_with_splits(&model, EdgeFixBudget::default(), &requests).unwrap();
    let split = stage(&run.report.stages, "edgeSplit");
    assert_eq!((split.fixed, split.skipped, split.remaining), (2, 0, 0));
    assert_eq!(run.model.edges.len(), model.edges.len() + 2);
    assert_eq!(run.model.loops[0].coedges.len(), 7);
    assert_eq!(run.model.faces, model.faces);
    run.model.validate().unwrap();
    run.report.validate().unwrap();
    assert!((volume(&run.model) - 2. * PI).abs() <= 1e-5);
}

#[test]
fn fix_edges_reports_refused_requests_as_typed_residuals_without_partial_edits() {
    let (model, edge) = seam_crossing_box();
    // Boundary and non-finite parameters, and an identity of another model.
    let foreign = seam_cylinder::source().1.edges[2];
    let requests = [
        request(&model, edge, 0.),
        request(&model, edge, 1.),
        request(&model, edge, f64::NAN),
        EdgeSplitRequest {
            edge: foreign,
            parameter: 0.5,
        },
    ];
    let run = fix_edges_with_splits(&model, EdgeFixBudget::default(), &requests).unwrap();
    let split = stage(&run.report.stages, "edgeSplit");
    assert_eq!((split.fixed, split.skipped, split.remaining), (0, 4, 4));
    assert!(
        split
            .skipped_details
            .iter()
            .all(|skip| skip.code == EDGE_SPLIT_REFUSED)
    );
    assert_eq!(split.skipped_details[3].entity, foreign);
    assert_eq!(run.model, model);
    assert_eq!(run.report.input_hash, run.report.output_hash);
    assert_eq!(
        run.report
            .unresolved_defects
            .iter()
            .filter(|refusal| refusal.code == EDGE_SPLIT_REFUSED)
            .count(),
        4
    );
    run.report.validate().unwrap();

    // One refused request does not block a provable one on another edge.
    let other = (0..model.edges.len()).find(|&other| other != edge).unwrap();
    let mixed = [request(&model, edge, 0.), request(&model, other, 0.5)];
    let run = fix_edges_with_splits(&model, EdgeFixBudget::default(), &mixed).unwrap();
    let split = stage(&run.report.stages, "edgeSplit");
    assert_eq!((split.fixed, split.skipped, split.remaining), (1, 1, 1));
    assert_eq!(run.model.edges.len(), model.edges.len() + 1);
    run.model.validate().unwrap();

    // Requests share the per-stage candidate budget.
    let tight = EdgeFixBudget {
        max_candidates_per_stage: 1,
        ..EdgeFixBudget::default()
    };
    let error = match fix_edges_with_splits(&model, tight, &mixed) {
        Ok(_) => panic!("two requests must exceed a one-candidate stage budget"),
        Err(error) => error,
    };
    assert_eq!(error.code, "BREP_EDGE_FIX_BUDGET_EXCEEDED");
}
