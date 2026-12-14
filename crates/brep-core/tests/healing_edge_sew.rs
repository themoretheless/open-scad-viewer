//! Free-edge sewing with automatic T-junction splitting and the opt-in
//! `freeEdgeSew` stage of the edge-fix pipeline.
use brep_core::healing::edge_fix::{
    EDGE_FIX_BUDGET, EDGE_SEW_REFUSED, EdgeFixBudget, SewnChain, fix_edges, fix_edges_with_sewing,
    free_edges, sew_edge_chain, sew_free_edges, split_edge, verify_sewn_chain,
};
use brep_core::healing_report::{HealingReport, HealingRun, HealingStageReport, HealingStatus};
use brep_core::{Body, Model};
use brep_topology::{Coedge, CoedgeTrim};
use nurbs_core::curve::Curve;

const SIZE: [f64; 3] = [2., 3., 4.];

fn cuboid() -> Model {
    brep_core::cuboid([0.; 3], SIZE).unwrap()
}
fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f64>()
        .sqrt()
}
/// Volume of a sewn result whose single closed shell is promoted to a body.
/// Sewing certifies closure only; it does not author bodies.
fn volume(model: &Model) -> f64 {
    assert_eq!(model.shells.len(), 1);
    assert!(model.shells[0].closed);
    let mut solid = model.clone();
    if solid.bodies.is_empty() {
        solid.bodies.push(Body {
            outer_shell: 0,
            inner_shells: vec![],
        });
        solid.rebuild_topology_ids();
    }
    solid.validate().unwrap();
    brep_core::analysis::mass_properties(&solid, 1e-6, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}
fn uses(model: &Model, edge: usize) -> usize {
    model
        .loops
        .iter()
        .flat_map(|wire| &wire.coedges)
        .filter(|coedge| coedge.edge == edge)
        .count()
}
fn stage<'a>(run: &'a HealingRun, name: &str) -> &'a HealingStageReport {
    run.report
        .stages
        .iter()
        .find(|stage| stage.stage == name)
        .unwrap()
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
fn open(model: &mut Model) {
    for shell in &mut model.shells {
        shell.closed = false;
    }
    model.bodies.clear();
    model.rebuild_topology_ids();
    model.validate().unwrap();
}
/// (wire, slot) of the `nth` use of an edge.
fn nth_use(model: &Model, edge: usize, nth: usize) -> (usize, usize) {
    model
        .loops
        .iter()
        .enumerate()
        .flat_map(|(wire, loop_)| {
            loop_
                .coedges
                .iter()
                .enumerate()
                .filter(move |(_, coedge)| coedge.edge == edge)
                .map(move |(slot, _)| (wire, slot))
        })
        .nth(nth)
        .unwrap()
}

/// Box slit along edge 0: the second face keeps its own copy (edge 12) of the
/// edge between the two shared end vertices.
fn slit_box() -> Model {
    let mut model = cuboid();
    let copy = model.edges.len();
    let mut edge = model.edges[0].clone();
    edge.curve = elevated(&edge.curve);
    model.edges.push(edge);
    let (wire, slot) = nth_use(&model, 0, 1);
    model.loops[wire].coedges[slot].edge = copy;
    open(&mut model);
    model
}

/// Box whose face 1 is a separate one-face shell with its own four vertices
/// and edges, displaced by `offset` along its normal axis.
fn lid_box(offset: f64) -> Model {
    let mut model = cuboid();
    let wire = model.faces[1].outer;
    let rim: Vec<usize> = model.loops[wire].coedges.iter().map(|c| c.edge).collect();
    let mut corners: Vec<usize> = rim.iter().flat_map(|&e| model.edges[e].vertices).collect();
    corners.sort();
    corners.dedup();
    assert_eq!((rim.len(), corners.len()), (4, 4));
    let axis = (0..3)
        .find(|&axis| {
            corners
                .iter()
                .all(|&v| model.vertices[v].point[axis] == model.vertices[corners[0]].point[axis])
        })
        .unwrap();
    let first_vertex = model.vertices.len();
    for &corner in &corners {
        let mut vertex = model.vertices[corner].clone();
        vertex.point[axis] += offset;
        model.vertices.push(vertex);
    }
    let first_edge = model.edges.len();
    for &old in &rim {
        let mut edge = model.edges[old].clone();
        for vertex in &mut edge.vertices {
            *vertex = first_vertex + corners.iter().position(|corner| corner == vertex).unwrap();
        }
        for control in &mut edge.curve.control_points {
            control[axis] += offset;
        }
        model.edges.push(edge);
    }
    for coedge in &mut model.loops[wire].coedges {
        coedge.edge = first_edge + rim.iter().position(|&old| old == coedge.edge).unwrap();
    }
    for row in &mut model.faces[1].surface.control_points {
        for control in row {
            control[axis] += offset;
        }
    }
    let lid = model.shells[0]
        .faces
        .iter()
        .position(|face_use| face_use.face == 1)
        .unwrap();
    let face_use = model.shells[0].faces.remove(lid);
    model.shells.push(brep_core::Shell {
        faces: vec![face_use],
        closed: false,
    });
    open(&mut model);
    model
}

/// Box whose edge 0 is cut at a quarter on one face only: that face owns the
/// free children 0 and 12 around vertex 8, the other face still owns the
/// whole free edge 13 with the original pcurve.
fn t_box() -> Model {
    let source = cuboid();
    let [lo, hi] = source.edges[0].curve.domain();
    let (mut model, _) = split_edge(&source, 0, lo + 0.25 * (hi - lo)).unwrap();
    let child = source.edges.len();
    let whole = model.edges.len();
    model.edges.push(source.edges[0].clone());
    let (wire, slot) = nth_use(&source, 0, 0);
    let original = source.loops[wire].coedges[slot].clone();
    assert!(
        model.loops[wire].coedges[slot..slot + 2]
            .iter()
            .all(|coedge| coedge.edge == 0 || coedge.edge == child)
    );
    model.loops[wire].coedges.splice(
        slot..slot + 2,
        [Coedge::new(whole, original.reversed, original.pcurve)],
    );
    open(&mut model);
    model
}

/// Slit box whose copied edge bows into its face by a tenth: a valid free
/// boundary between the same two vertices that is not the same curve.
fn bowed_slit_box() -> Model {
    let mut model = slit_box();
    let copy = model.edges.len() - 1;
    let (wire, slot) = nth_use(&model, copy, 0);
    let face = model
        .faces
        .iter()
        .position(|face| face.outer == wire)
        .unwrap();
    let coedge = model.loops[wire].coedges[slot].clone();
    let [a, b] = [
        &coedge.pcurve.control_points[0],
        &coedge.pcurve.control_points[1],
    ];
    let count = model.loops[wire].coedges.len() as f64;
    let centre: Vec<f64> = (0..2)
        .map(|k| {
            model.loops[wire]
                .coedges
                .iter()
                .map(|c| c.pcurve.control_points[0][k])
                .sum::<f64>()
                / count
        })
        .collect();
    let middle: Vec<f64> = (0..2).map(|k| (a[k] + b[k]) * 0.5).collect();
    let inward = distance(&centre, &middle);
    let bowed: Vec<f64> = (0..2)
        .map(|k| middle[k] + 0.1 * (centre[k] - middle[k]) / inward)
        .collect();
    let [p0, p1] = coedge.pcurve.domain();
    let pcurve = Curve {
        degree: 2,
        knots: vec![p0, p0, p0, p1, p1, p1],
        control_points: vec![a.clone(), bowed.clone(), b.clone()],
        weights: vec![1.; 3],
        periodic: false,
    };
    let apex = model.faces[face]
        .surface
        .evaluate(bowed[0], bowed[1])
        .unwrap()
        .point;
    model.edges[copy].curve.control_points[1] = apex.to_vec();
    model.loops[wire].coedges[slot] = Coedge::new(copy, coedge.reversed, pcurve);
    model.rebuild_topology_ids();
    model.validate().unwrap();
    model
}

fn assert_box(model: &Model) {
    let reference = cuboid();
    model.validate().unwrap();
    assert!(free_edges(model).unwrap().is_empty());
    assert_eq!(model.edges.len(), reference.edges.len());
    assert_eq!(model.vertices.len(), reference.vertices.len());
    for (vertex, expected) in model.vertices.iter().zip(&reference.vertices) {
        assert!(distance(&vertex.point, &expected.point) <= 1e-12);
    }
    assert!((0..model.edges.len()).all(|edge| uses(model, edge) == 2));
    assert!((volume(model) - 24.).abs() <= 1e-6);
}

#[test]
fn slit_pair_is_sewn_into_one_shared_edge_and_the_box_closes() {
    let slit = slit_box();
    let before = slit.clone();
    assert_eq!(free_edges(&slit).unwrap(), vec![0, 12]);
    assert_eq!((uses(&slit, 0), uses(&slit, 12)), (1, 1));

    // The existing pipelines are untouched by the new stage.
    let plain = fix_edges(&slit, EdgeFixBudget::default()).unwrap();
    assert_eq!(plain.model, slit);
    let names: Vec<&str> = plain
        .report
        .stages
        .iter()
        .map(|s| s.stage.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "snap",
            "sameParameter",
            "degenerateAndWireRebuild",
            "edgeSplit"
        ]
    );

    let run = fix_edges_with_sewing(&slit, EdgeFixBudget::default(), &[]).unwrap();
    assert_eq!(run.report.status, HealingStatus::Complete);
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!((sew.fixed, sew.skipped, sew.remaining), (1, 0, 0));
    assert_box(&run.model);
    // The lower-index edge keeps its curve and identity; the copy is gone.
    assert_eq!(run.model.edges[0], slit.edges[0]);
    assert_eq!(run.model.1.edges[0], slit.1.edges[0]);
    assert!(!run.model.1.edges.contains(&slit.1.edges[12]));
    assert_eq!(run.report.sewn_edges, vec![slit.1.edges[0]]);
    assert!(run.model.1.sewed_edges.contains(&slit.1.edges[0]));
    assert!(run.model.persistent_naming_complete());
    // Both uses now traverse the shared edge in opposite directions.
    let senses: Vec<bool> = run
        .model
        .loops
        .iter()
        .flat_map(|wire| &wire.coedges)
        .filter(|coedge| coedge.edge == 0)
        .map(|coedge| coedge.reversed)
        .collect();
    assert_eq!(senses.len(), 2);
    assert_ne!(senses[0], senses[1]);
    run.report.validate().unwrap();
    let json = run.report.to_json().unwrap();
    assert!(json.contains("\"stage\":\"freeEdgeSew\""));
    assert_eq!(HealingReport::from_json(&json).unwrap(), run.report);
    assert_eq!(slit, before);

    let replay = fix_edges_with_sewing(&run.model, EdgeFixBudget::default(), &[]).unwrap();
    assert_eq!(stage(&replay, "freeEdgeSew").fixed, 0);
    assert_eq!(replay.model, run.model);

    let (direct, report) = sew_free_edges(&slit, EdgeFixBudget::default()).unwrap();
    assert_eq!(direct, run.model);
    assert_eq!(report.fixed, 1);
}

#[test]
fn detached_face_with_its_own_vertices_is_sewn_shell_to_shell() {
    let lid = lid_box(0.);
    assert_eq!(
        (lid.shells.len(), lid.vertices.len(), lid.edges.len()),
        (2, 12, 16)
    );
    assert_eq!(free_edges(&lid).unwrap().len(), 8);
    let run = fix_edges_with_sewing(&lid, EdgeFixBudget::default(), &[]).unwrap();
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!((sew.fixed, sew.skipped, sew.remaining), (4, 0, 0));
    assert_eq!(run.model.shells.len(), 1);
    assert_eq!(run.model.shells[0].faces.len(), 6);
    assert_box(&run.model);
    // The rim keeps its identities; every duplicated lid entity is merged away.
    assert_eq!(run.model.1.vertices, lid.1.vertices[..8]);
    assert_eq!(run.model.1.edges, lid.1.edges[..12]);
    assert_eq!(run.report.sewn_edges.len(), 4);
    assert!(run.model.persistent_naming_complete());
}

#[test]
fn gap_inside_the_authorized_tolerance_is_sewn_without_moving_a_vertex() {
    let tolerance = cuboid().tolerance_mm;
    let lid = lid_box(0.5 * tolerance);
    let run = fix_edges_with_sewing(&lid, EdgeFixBudget::default(), &[]).unwrap();
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!(
        (sew.fixed, sew.skipped, sew.remaining),
        (4, 0, 0),
        "{sew:#?}"
    );
    assert_eq!(run.model.vertices.len(), 8);
    for (vertex, expected) in run.model.vertices.iter().zip(&lid.vertices) {
        assert_eq!(vertex.point, expected.point);
    }
    run.model.validate().unwrap();
    assert!((volume(&run.model) - 24.).abs() <= 1e-4);
}

#[test]
fn gap_beyond_the_authorized_tolerance_is_a_typed_skipped_residual() {
    let tolerance = cuboid().tolerance_mm;
    let lid = lid_box(2. * tolerance);
    let run = fix_edges_with_sewing(&lid, EdgeFixBudget::default(), &[]).unwrap();
    assert_eq!(run.model, lid);
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!((sew.fixed, sew.skipped, sew.remaining), (0, 4, 8));
    for skip in &sew.skipped_details {
        assert_eq!(skip.code, EDGE_SEW_REFUSED);
        assert!(
            skip.message
                .contains("exceeds the authorized sewing tolerance"),
            "{skip:?}"
        );
        assert!((skip.measured_mm.unwrap() - 2. * tolerance).abs() <= 1e-12);
        assert!(lid.1.edges[12..].contains(&skip.entity));
    }
    assert_eq!(run.report.unresolved_defects.len(), 4);
    assert_eq!(run.report.input_hash, run.report.output_hash);
    assert!(run.report.sewn_edges.is_empty());
    run.report.validate().unwrap();
    let error = sew_edge_chain(&lid, 12, &[4]).unwrap_err();
    assert_eq!(error.code, EDGE_SEW_REFUSED);

    // Outside the clearance window the edges are not even proposed.
    let far = lid_box(100. * tolerance);
    let run = fix_edges_with_sewing(&far, EdgeFixBudget::default(), &[]).unwrap();
    assert_eq!(run.model, far);
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!((sew.fixed, sew.skipped, sew.remaining), (0, 0, 8));
}

#[test]
fn t_junction_is_split_and_sewn_in_one_step() {
    let model = t_box();
    let before = model.clone();
    assert_eq!((model.edges.len(), model.vertices.len()), (14, 9));
    assert_eq!(free_edges(&model).unwrap(), vec![0, 12, 13]);
    let middle = model.vertices[8].point;
    let expected = cuboid().edges[0].curve.evaluate(0.25).unwrap().point;
    assert!(distance(&middle, &expected) <= 1e-12);

    let run = fix_edges_with_sewing(&model, EdgeFixBudget::default(), &[]).unwrap();
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!(
        (sew.fixed, sew.skipped, sew.remaining),
        (1, 0, 0),
        "{sew:#?}"
    );
    let sewn = &run.model;
    sewn.validate().unwrap();
    assert!(free_edges(sewn).unwrap().is_empty());
    assert_eq!((sewn.edges.len(), sewn.vertices.len()), (13, 9));
    assert_eq!(sewn.vertices, model.vertices);
    assert_eq!(sewn.edges[..13], model.edges[..13]);
    assert_eq!((uses(sewn, 0), uses(sewn, 12)), (2, 2));
    assert!((volume(sewn) - 24.).abs() <= 1e-6);
    assert_eq!(run.report.sewn_edges.len(), 2);
    assert!(sewn.persistent_naming_complete());
    // The whole use became two pieces of the original pcurve that meet at the
    // image of the existing vertex.
    let (wire, slot) = nth_use(&model, 13, 0);
    let old = &model.loops[wire].coedges[slot];
    let pieces = &sewn.loops[wire].coedges[slot..slot + 2];
    assert_eq!(
        sewn.loops[wire].coedges.len(),
        model.loops[wire].coedges.len() + 1
    );
    let [p0, p1] = old.pcurve.domain();
    assert_eq!(pieces[0].pcurve.domain()[0], p0);
    assert_eq!(pieces[1].pcurve.domain()[1], p1);
    let cut = pieces[0].pcurve.domain()[1];
    assert_eq!(pieces[1].pcurve.domain()[0], cut);
    let fraction = if old.reversed { 0.75 } else { 0.25 };
    assert!((cut - (p0 + fraction * (p1 - p0))).abs() <= 1e-9);
    let uv = old.pcurve.evaluate(cut).unwrap().point;
    for (piece, end) in [(&pieces[0], 1), (&pieces[1], 0)] {
        let at = piece
            .pcurve
            .evaluate(piece.pcurve.domain()[end])
            .unwrap()
            .point;
        assert!(distance(&at, &uv) <= 1e-12);
    }
    let face = sewn
        .faces
        .iter()
        .position(|face| face.outer == wire)
        .unwrap();
    let lifted = sewn.faces[face]
        .surface
        .evaluate(uv[0], uv[1])
        .unwrap()
        .point;
    assert!(distance(&lifted, &middle) <= 1e-9);
    assert_eq!(model, before);

    // The chain is given along the dropped curve; any other order is refused.
    let (direct, chain) = sew_edge_chain(&model, 13, &[0, 12]).unwrap();
    assert_eq!(direct, *sewn);
    assert_eq!(chain.cuts.len(), 1);
    assert!((chain.cuts[0] - 0.25).abs() <= 1e-9);
    for links in [&[12, 0][..], &[0][..], &[12][..]] {
        assert_eq!(
            sew_edge_chain(&model, 13, links).unwrap_err().code,
            EDGE_SEW_REFUSED
        );
    }
    assert_eq!(
        sew_edge_chain(&model, 0, &[13]).unwrap_err().code,
        EDGE_SEW_REFUSED
    );
}

#[test]
fn coincident_ends_with_a_different_curve_are_not_sewn() {
    let model = bowed_slit_box();
    assert_eq!(free_edges(&model).unwrap(), vec![0, 12]);
    let run = fix_edges_with_sewing(&model, EdgeFixBudget::default(), &[]).unwrap();
    assert_eq!(run.model, model);
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!((sew.fixed, sew.skipped, sew.remaining), (0, 1, 2));
    let skip = &sew.skipped_details[0];
    assert_eq!(skip.code, EDGE_SEW_REFUSED);
    assert_eq!(skip.entity, model.1.edges[12]);
    assert!(skip.message.contains("does not lift"), "{skip:?}");
    assert_eq!(skip.measured_mm, Some(0.));
    // Neither direction of the pair is provable.
    for (dropped, kept) in [(12, 0), (0, 12)] {
        let error = sew_edge_chain(&model, dropped, &[kept]).unwrap_err();
        assert_eq!(error.code, EDGE_SEW_REFUSED);
    }
}

#[test]
fn faces_oriented_against_each_other_are_not_sewn() {
    let mut lid = lid_box(0.);
    lid.shells[1].faces[0].reversed = true;
    lid.rebuild_topology_ids();
    lid.validate().unwrap();
    let run = fix_edges_with_sewing(&lid, EdgeFixBudget::default(), &[]).unwrap();
    assert_eq!(run.model, lid);
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!((sew.fixed, sew.skipped, sew.remaining), (0, 4, 8));
    for skip in &sew.skipped_details {
        assert_eq!(skip.code, EDGE_SEW_REFUSED);
        assert!(
            skip.message.contains("oriented against each other"),
            "{skip:?}"
        );
    }
}

#[test]
fn stage_budget_overflow_is_a_typed_error_and_changes_nothing() {
    let lid = lid_box(0.);
    let before = lid.clone();
    let budget = EdgeFixBudget {
        max_candidates_per_stage: 3,
        ..EdgeFixBudget::default()
    };
    let error = fix_edges_with_sewing(&lid, budget, &[]).unwrap_err();
    assert_eq!(error.code, EDGE_FIX_BUDGET);
    assert_eq!(
        sew_free_edges(&lid, budget).unwrap_err().code,
        EDGE_FIX_BUDGET
    );
    assert_eq!(lid, before);
    let enough = EdgeFixBudget {
        max_candidates_per_stage: 4,
        ..EdgeFixBudget::default()
    };
    assert_box(&fix_edges_with_sewing(&lid, enough, &[]).unwrap().model);
}

#[test]
fn unsupported_and_malformed_requests_are_refused_without_a_model() {
    let closed = cuboid();
    // Two-use edges, repeated edges and unknown indices.
    for (dropped, links) in [
        (0, &[1][..]),
        (0, &[0][..]),
        (0, &[][..]),
        (99, &[0][..]),
        (0, &[99][..]),
    ] {
        assert_eq!(
            sew_edge_chain(&closed, dropped, links).unwrap_err().code,
            EDGE_SEW_REFUSED
        );
    }
    let (staged, report) = sew_free_edges(&closed, EdgeFixBudget::default()).unwrap();
    assert_eq!(staged, closed);
    assert_eq!((report.fixed, report.skipped, report.remaining), (0, 0, 0));

    // A trimmed use of the dropped edge is outside this pass, whichever of
    // the two edges carries it; the other order still sews.
    let mut trimmed = slit_box();
    let (wire, slot) = nth_use(&trimmed, 12, 0);
    let coedge = trimmed.loops[wire].coedges[slot].clone();
    let mut curve = trimmed.edges[12].curve.domain();
    let mut pcurve = coedge.pcurve.domain();
    if coedge.reversed {
        curve.reverse();
        pcurve.reverse();
    }
    trimmed.loops[wire].coedges[slot] = coedge
        .with_trim(CoedgeTrim {
            curve_parameter: curve,
            pcurve_parameter: pcurve,
            periodic_lift: [[0; 2]; 2],
        })
        .unwrap();
    trimmed.validate().unwrap();
    let error = sew_edge_chain(&trimmed, 12, &[0]).unwrap_err();
    assert_eq!(error.code, EDGE_SEW_REFUSED);
    assert!(
        error.message.contains("trimmed or periodic use"),
        "{error:?}"
    );
    let run = fix_edges_with_sewing(&trimmed, EdgeFixBudget::default(), &[]).unwrap();
    assert_eq!(run.model, trimmed);
    let sew = stage(&run, "freeEdgeSew");
    assert_eq!((sew.fixed, sew.skipped, sew.remaining), (0, 1, 2));
    assert_eq!(sew.skipped_details[0].code, EDGE_SEW_REFUSED);
}

fn refused(source: &Model, chain: &SewnChain, candidate: &Model, name: &str) {
    let error = verify_sewn_chain(source, chain, candidate).expect_err(name);
    assert_eq!(error.code, EDGE_SEW_REFUSED, "{name}: {error:?}");
}

#[test]
fn reproof_accepts_the_authored_pair_and_refuses_every_tampered_candidate() {
    let source = slit_box();
    let (candidate, chain) = sew_edge_chain(&source, 12, &[0]).unwrap();
    verify_sewn_chain(&source, &chain, &candidate).unwrap();
    let (wire, slot) = nth_use(&source, 12, 0);
    let sewn = candidate.loops[wire].coedges[slot].clone();
    assert_eq!(sewn.edge, 0);

    let mut moved = candidate.clone();
    moved.vertices[0].point[2] += 1e-9;
    let mut unrelated = candidate.clone();
    unrelated.edges[3].curve.control_points[0][0] += 1e-9;
    let mut bent = candidate.clone();
    bent.edges[0].curve = elevated(&bent.edges[0].curve);
    let mut flipped = candidate.clone();
    flipped.loops[wire].coedges[slot] = Coedge::new(0, !sewn.reversed, sewn.pcurve.clone());
    let mut drifted = candidate.clone();
    let mut pcurve = sewn.pcurve.clone();
    for point in &mut pcurve.control_points {
        point[0] += 1e-3;
        point[1] += 1e-3;
    }
    drifted.loops[wire].coedges[slot] = Coedge::new(0, sewn.reversed, pcurve);
    let mut windowed = candidate.clone();
    windowed.loops[wire].coedges[slot] = sewn
        .clone()
        .with_trim(CoedgeTrim {
            curve_parameter: candidate.edges[0].curve.domain(),
            pcurve_parameter: sewn.pcurve.domain(),
            periodic_lift: [[0; 2]; 2],
        })
        .unwrap();
    let mut rewired = candidate.clone();
    rewired.loops[wire].coedges[slot] = Coedge::new(1, sewn.reversed, sewn.pcurve.clone());
    let mut reopened = candidate.clone();
    reopened.shells[0].faces.swap(0, 1);
    let mut loosened = candidate.clone();
    loosened
        .1
        .local_tolerances_mm
        .insert(candidate.1.edges[0], source.tolerance_mm);
    let mut unmarked = candidate.clone();
    unmarked.1.sewed_edges.clear();
    let mut coarser = candidate.clone();
    coarser.tolerance_mm *= 10.;
    for (name, tampered) in [
        ("moved vertex", moved),
        ("unrelated edge", unrelated),
        ("replaced kept curve", bent),
        ("flipped sense", flipped),
        ("drifted pcurve", drifted),
        ("invented window", windowed),
        ("rewired use", rewired),
        ("reordered shell", reopened),
        ("invented local tolerance", loosened),
        ("missing sewed marker", unmarked),
        ("coarser model tolerance", coarser),
        ("unsewn source", source.clone()),
    ] {
        refused(&source, &chain, &tampered, name);
    }
    // The record itself is part of the proof.
    let swapped = SewnChain {
        dropped: 0,
        links: vec![12],
        cuts: vec![],
    };
    refused(&source, &swapped, &candidate, "swapped roles");
    let invented = SewnChain {
        cuts: vec![0.5],
        ..chain.clone()
    };
    refused(&source, &invented, &candidate, "invented cut");

    // A shell may be flagged closed only when no boundary edge is left.
    let lid = lid_box(0.);
    let (partial, chain) = sew_edge_chain(&lid, 12, &[4]).unwrap();
    assert_eq!(partial.shells.len(), 1);
    assert!(!partial.shells[0].closed);
    assert_eq!(free_edges(&partial).unwrap().len(), 6);
    let mut sealed = partial.clone();
    sealed.shells[0].closed = true;
    refused(&lid, &chain, &sealed, "closed with boundary edges");
    let mut split_shell = partial.clone();
    split_shell.shells = lid.shells.clone();
    refused(&lid, &chain, &split_shell, "unmerged shells");
}

#[test]
fn reproof_refuses_tampered_t_junction_candidates() {
    let source = t_box();
    let (candidate, chain) = sew_edge_chain(&source, 13, &[0, 12]).unwrap();
    verify_sewn_chain(&source, &chain, &candidate).unwrap();
    let (wire, slot) = nth_use(&source, 13, 0);
    let first = candidate.loops[wire].coedges[slot].clone();
    let second = candidate.loops[wire].coedges[slot + 1].clone();

    let mut swapped = candidate.clone();
    swapped.loops[wire].coedges.swap(slot, slot + 1);
    let mut exchanged = candidate.clone();
    exchanged.loops[wire].coedges[slot] =
        Coedge::new(second.edge, first.reversed, first.pcurve.clone());
    exchanged.loops[wire].coedges[slot + 1] =
        Coedge::new(first.edge, second.reversed, second.pcurve.clone());
    let mut drifted = candidate.clone();
    let mut pcurve = second.pcurve.clone();
    let last = pcurve.control_points.len() - 1;
    pcurve.control_points[last][0] += 1e-6;
    pcurve.control_points[last][1] += 1e-6;
    drifted.loops[wire].coedges[slot + 1] = Coedge::new(second.edge, second.reversed, pcurve);
    let mut merged = candidate.clone();
    merged.loops[wire].coedges.splice(
        slot..slot + 2,
        [Coedge::new(
            first.edge,
            first.reversed,
            source.loops[wire].coedges[slot].pcurve.clone(),
        )],
    );
    let mut moved = candidate.clone();
    moved.vertices[8].point[0] += 1e-9;
    for (name, tampered) in [
        ("swapped pieces", swapped),
        ("exchanged edges", exchanged),
        ("drifted piece", drifted),
        ("dropped piece", merged),
        ("moved junction vertex", moved),
    ] {
        refused(&source, &chain, &tampered, name);
    }
    // A cut that does not bound the existing vertex to the dropped curve.
    let shifted = SewnChain {
        cuts: vec![chain.cuts[0] + 1e-3],
        ..chain.clone()
    };
    refused(&source, &shifted, &candidate, "shifted cut");
    let reordered = SewnChain {
        links: vec![12, 0],
        ..chain.clone()
    };
    refused(&source, &reordered, &candidate, "reordered links");
}

#[path = "healing_edge_sew/bounded.rs"]
mod bounded;
