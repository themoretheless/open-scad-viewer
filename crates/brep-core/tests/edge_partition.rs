use brep_core::{
    Model,
    edge_partition::{self, PcurveCut},
};
fn cuts(model: &Model, edge: usize, fraction: f64) -> Vec<PcurveCut> {
    model
        .loops
        .iter()
        .enumerate()
        .flat_map(|(wire, l)| {
            l.coedges
                .iter()
                .enumerate()
                .filter(move |(_, c)| c.edge == edge)
                .map(move |(coedge, c)| {
                    let [a, b] = c.pcurve.domain();
                    let t = if c.reversed { 1. - fraction } else { fraction };
                    PcurveCut {
                        wire,
                        coedge,
                        parameter: a + (b - a) * t,
                    }
                })
        })
        .collect()
}
fn check_shared(model: &Model, edge: usize, fraction: f64) {
    let before = model.clone();
    let [a, b] = model.edges[edge].curve.domain();
    let out = edge_partition::partition(
        model,
        edge,
        a + (b - a) * fraction,
        &cuts(model, edge, fraction),
        10000,
    )
    .unwrap();
    assert_eq!(model, &before);
    assert_eq!(out.model.edges.len(), model.edges.len() + 1);
    assert_eq!(out.model.vertices.len(), model.vertices.len() + 1);
    assert_eq!(out.model.edges[out.child_edges[0]].vertices[1], out.vertex);
    assert_eq!(out.model.edges[out.child_edges[1]].vertices[0], out.vertex);
    assert_eq!(out.source_identity, model.1.edges[edge]);
    assert!(
        out.child_identities
            .iter()
            .all(|id| *id != out.source_identity)
    );
    assert!(out.model.1.lineage.iter().any(|r| r.operation == "split"
        && r.parents == [out.source_identity]
        && r.children == out.child_identities));
    for i in 0..model.edges.len() {
        if i != edge {
            assert_eq!(model.1.edges[i], out.model.1.edges[i]);
        }
    }
    for id in out.child_edges {
        assert_eq!(
            out.model
                .loops
                .iter()
                .flat_map(|l| &l.coedges)
                .filter(|c| c.edge == id)
                .count(),
            2
        );
    }
    assert!(out.cells <= 10000);
    out.model.validate().unwrap();
    let closure = brep_core::watertight::inspect(&out.model, 100000).unwrap();
    assert_eq!(
        closure.status,
        brep_core::watertight::Closure::WithinTolerance
    );
}
#[test]
fn shared_partition_updates_both_faces_and_persistent_lineage_at_point_one() {
    let model = brep_core::cuboid([0.; 3], [10., 8., 12.]).unwrap();
    check_shared(&model, 0, 0.1);
}
#[test]
fn shared_partition_retains_rational_edge_and_nonunit_original_domain() {
    let mut model = brep_core::cylinder(4., 12.).unwrap();
    let edge = model
        .edges
        .iter()
        .position(|e| e.curve.degree == 2)
        .unwrap();
    // Reparameterize without changing any original pole or weight.
    for t in &mut model.edges[edge].curve.knots {
        *t = 0.3 + *t * 1.4;
    }
    model.rebuild_topology_ids();
    check_shared(&model, edge, 0.1);
}
#[test]
fn shared_partition_rejects_missing_duplicate_or_wrong_pcurve_cuts_and_budget() {
    let model = brep_core::cuboid([0.; 3], [10., 8., 12.]).unwrap();
    let before = model.clone();
    let selected = cuts(&model, 0, 0.1);
    assert_eq!(selected.len(), 2);
    for (cut, work) in [
        (vec![selected[0]], 10000),
        (vec![selected[0], selected[0]], 10000),
        (
            {
                let mut c = selected.clone();
                c[1].parameter = 0.5;
                c
            },
            10000,
        ),
        (selected.clone(), 1),
    ] {
        assert!(edge_partition::partition(&model, 0, 0.1, &cut, work).is_err());
        assert_eq!(model, before);
    }
}

#[test]
fn repeated_shared_partition_preserves_closed_incidence_for_twenty_cuts() {
    let initial = brep_core::cuboid([0.; 3], [10., 8., 12.]).unwrap();
    let mut current = initial.clone();
    for _ in 0..20 {
        let [a, b] = current.edges[0].curve.domain();
        let use_cuts = cuts(&current, 0, 0.5);
        let next =
            edge_partition::partition(&current, 0, a + (b - a) * 0.5, &use_cuts, 10000).unwrap();
        assert!(next.model.persistent_naming_complete());
        current = next.model;
    }
    assert_eq!(current.edges.len(), initial.edges.len() + 20);
    assert_eq!(current.vertices.len(), initial.vertices.len() + 20);
    assert_eq!(current.faces.len(), initial.faces.len());
    assert_eq!(current.bodies.len(), initial.bodies.len());
    let closure = brep_core::watertight::inspect(&current, 100000).unwrap();
    assert_eq!(
        closure.status,
        brep_core::watertight::Closure::WithinTolerance
    );
}

#[test]
fn shared_partition_qualifies_quintic_nurbs_transition_on_deformed_patch_network() {
    let mut model = brep_core::analytic::g2_annular::cylinder(8., 4., 16., 0.1, 1e-6)
        .unwrap()
        .model;
    for vertex in &mut model.vertices {
        vertex.point[0] *= 2.;
        vertex.point[1] *= 0.5;
    }
    for edge in &mut model.edges {
        for p in &mut edge.curve.control_points {
            p[0] *= 2.;
            p[1] *= 0.5;
        }
    }
    for face in &mut model.faces {
        for row in &mut face.surface.control_points {
            for p in row {
                p[0] *= 2.;
                p[1] *= 0.5;
            }
        }
    }
    model.rebuild_topology_ids();
    let edge = model
        .edges
        .iter()
        .position(|e| e.curve.degree == 5)
        .expect("quintic transition edge");
    check_shared(&model, edge, 0.1);
}

fn yz_plane(x: f64) -> nurbs_core::surface::Surface {
    nurbs_core::surface::Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![x, -20., -20.], vec![x, -20., 20.]],
            vec![vec![x, 20., -20.], vec![x, 20., 20.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    }
}
#[test]
fn automatic_plane_root_partitions_one_shared_vertex_on_both_faces() {
    let model = brep_core::cuboid([0.; 3], [10., 8., 12.]).unwrap();
    let edge = model
        .edges
        .iter()
        .position(|e| {
            let a = model.vertices[e.vertices[0]].point;
            let b = model.vertices[e.vertices[1]].point;
            a[1] == 0. && b[1] == 0. && a[2] == 0. && b[2] == 0. && a[0] != b[0]
        })
        .unwrap();
    let before = model.clone();
    let out = edge_partition::partition_at_plane(&model, edge, &yz_plane(1.), 0, 10000).unwrap();
    assert_eq!(model, before);
    assert!(
        out.root_parameter[0] <= out.partition.source_parameter
            && out.partition.source_parameter <= out.root_parameter[1]
    );
    assert!(out.root_position_error_upper <= model.tolerance_mm);
    assert!(
        (out.partition.model.vertices[out.partition.vertex].point[0] - 1.).abs()
            <= model.tolerance_mm
    );
    assert!(out.partition.cells <= 10000);
    let exact = brep_core::boundary_agreement::verify_exact(&out.partition.model, 1000000).unwrap();
    assert!(
        exact.all_equal && exact.all_joins_exact,
        "root representative must retain exact authored face lifts"
    );
    let half = edge_partition::partition_at_plane(&model, edge, &yz_plane(5.), 0, 10000).unwrap();
    let exact_half =
        brep_core::boundary_agreement::verify_exact(&half.partition.model, 1000000).unwrap();
    assert!(exact_half.all_equal && exact_half.all_joins_exact);
    for id in out.partition.child_edges {
        assert_eq!(
            out.partition
                .model
                .loops
                .iter()
                .flat_map(|l| &l.coedges)
                .filter(|c| c.edge == id)
                .count(),
            2
        );
    }
    assert!(edge_partition::partition_at_plane(&model, edge, &yz_plane(100.), 0, 10000).is_err());
    assert!(edge_partition::partition_at_plane(&model, edge, &yz_plane(1.), 0, 1).is_err());
}
#[test]
fn automatic_plane_root_retains_original_rational_curve_root_band() {
    let model = brep_core::cylinder(4., 12.).unwrap();
    let edge = model
        .edges
        .iter()
        .position(|e| {
            if e.curve.degree != 2 {
                return false;
            }
            let a = model.vertices[e.vertices[0]].point;
            let b = model.vertices[e.vertices[1]].point;
            a[0].min(b[0]) < 2. && a[0].max(b[0]) > 2.
        })
        .unwrap();
    let out = edge_partition::partition_at_plane(&model, edge, &yz_plane(2.), 0, 10000).unwrap();
    assert!(out.root_position_error_upper <= model.tolerance_mm);
    assert!(
        (out.partition.model.vertices[out.partition.vertex].point[0] - 2.).abs()
            <= model.tolerance_mm
    );
    assert!(out.root_cells > 0);
    out.partition.model.validate().unwrap();
    assert_eq!(
        brep_core::watertight::inspect(&out.partition.model, 100000)
            .unwrap()
            .status,
        brep_core::watertight::Closure::WithinTolerance
    );
}

#[test]
fn automatic_curved_surface_root_partitions_both_incident_faces() {
    let model = brep_core::cuboid([0.; 3], [10., 8., 12.]).unwrap();
    let edge = model
        .edges
        .iter()
        .position(|e| {
            let a = model.vertices[e.vertices[0]].point;
            let b = model.vertices[e.vertices[1]].point;
            a[1] == 0. && b[1] == 0. && a[2] == 0. && b[2] == 0. && a[0] != b[0]
        })
        .unwrap();
    let mut support = yz_plane(1.);
    support.control_points[1][1][0] = 1.2;
    let before = model.clone();
    let result = edge_partition::partition_at_surface(&model, edge, &support, 0, 10000).unwrap();
    assert_eq!(model, before);
    assert!(result.root_position_error_upper <= model.tolerance_mm);
    assert!(
        (result.partition.model.vertices[result.partition.vertex].point[0] - 1.05).abs()
            <= model.tolerance_mm
    );
    for uv in result.support_uv_bounds {
        assert!(uv[0] <= 0.5 && 0.5 <= uv[1]);
    }
    for child in result.partition.child_edges {
        assert_eq!(
            result
                .partition
                .model
                .loops
                .iter()
                .flat_map(|l| &l.coedges)
                .filter(|c| c.edge == child)
                .count(),
            2
        );
    }
    assert_eq!(
        brep_core::watertight::inspect(&result.partition.model, 100000)
            .unwrap()
            .status,
        brep_core::watertight::Closure::WithinTolerance
    );
    assert!(edge_partition::partition_at_surface(&model, edge, &support, 0, 1).is_err());
    assert!(edge_partition::partition_at_surface(&model, edge, &support, 1, 10000).is_err());
}
#[test]
fn shared_vertex_proposal_requires_both_complete_original_face_lifts() {
    let model = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let before = model.clone();
    let edge = 0;
    let [a, b] = model.edges[edge].curve.domain();
    let parameter = a + (b - a) * 0.5;
    let p = model.edges[edge].curve.evaluate(parameter).unwrap().point;
    let mut vertex = [p[0], p[1], p[2]];
    vertex[0] += model.tolerance_mm * 0.25;
    let cuts = cuts(&model, edge, 0.5);
    assert_eq!(cuts.len(), 2);
    let out = edge_partition::partition_to_vertex(&model, edge, parameter, &cuts, vertex, 100000)
        .unwrap();
    assert_eq!(out.model.vertices[out.vertex].point, vertex);
    assert!(
        brep_core::boundary_agreement::verify(&out.model, 100000)
            .unwrap()
            .complete
    );
    assert_eq!(out.model.bodies.len(), model.bodies.len());
    let mut far = vertex;
    far[0] += model.tolerance_mm * 8.;
    assert!(
        edge_partition::partition_to_vertex(&model, edge, parameter, &cuts, far, 100000).is_err()
    );
    let mut wrong = cuts.clone();
    let c = &model.loops[wrong[0].wire].coedges[wrong[0].coedge];
    let d = c.pcurve.domain();
    wrong[0].parameter = d[0] + (d[1] - d[0]) * 0.25;
    assert!(
        edge_partition::partition_to_vertex(&model, edge, parameter, &wrong, vertex, 100000)
            .is_err()
    );
    assert_eq!(model, before);
}

#[test]
fn shared_world_and_uv_vertex_proposals_require_every_complete_face_lift() {
    let model = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let before = model.clone();
    let edge = 0;
    let [a, b] = model.edges[edge].curve.domain();
    let parameter = a + (b - a) * 0.5;
    let p = model.edges[edge].curve.evaluate(parameter).unwrap().point;
    let mut vertex = [p[0], p[1], p[2]];
    vertex[0] += model.tolerance_mm * 0.25;
    let mut cuts = cuts(&model, edge, 0.5);
    cuts.reverse();
    assert!(cuts.iter().any(|cut| {
        let c = &model.loops[cut.wire].coedges[cut.coedge];
        c.reversed
    }));
    assert!(cuts.iter().any(|cut| {
        let c = &model.loops[cut.wire].coedges[cut.coedge];
        !c.reversed
    }));
    let uv: Vec<[f64; 2]> = cuts
        .iter()
        .map(|cut| {
            model.loops[cut.wire].coedges[cut.coedge]
                .pcurve
                .evaluate(cut.parameter)
                .unwrap()
                .point
                .try_into()
                .unwrap()
        })
        .collect();
    let out = edge_partition::partition_to_vertex_and_uv(
        &model, edge, parameter, &cuts, vertex, &uv, 100000,
    )
    .unwrap();
    out.model.validate().unwrap();
    assert!(out.model.persistent_naming_complete());
    assert!(
        brep_core::boundary_agreement::verify(&out.model, 100000)
            .unwrap()
            .complete
    );
    for (cut, uv) in cuts.iter().zip(&uv) {
        let children = &out.model.loops[cut.wire].coedges[cut.coedge..=cut.coedge + 1];
        assert_eq!(
            children[0].pcurve.control_points.last().unwrap(),
            &uv.to_vec()
        );
        assert_eq!(children[1].pcurve.control_points[0], uv.to_vec());
    }

    let mut far_world = vertex;
    far_world[0] += model.tolerance_mm * 8.;
    assert!(
        edge_partition::partition_to_vertex_and_uv(
            &model, edge, parameter, &cuts, far_world, &uv, 100000,
        )
        .is_err()
    );
    let mut far_uv = uv.clone();
    far_uv[0][0] += 1.;
    assert!(
        edge_partition::partition_to_vertex_and_uv(
            &model, edge, parameter, &cuts, vertex, &far_uv, 100000,
        )
        .is_err()
    );
    assert!(
        edge_partition::partition_to_vertex_and_uv(
            &model,
            edge,
            parameter,
            &cuts,
            vertex,
            &uv[..1],
            100000,
        )
        .is_err()
    );
    let mut nonfinite = uv.clone();
    nonfinite[0][0] = f64::NAN;
    assert!(
        edge_partition::partition_to_vertex_and_uv(
            &model, edge, parameter, &cuts, vertex, &nonfinite, 100000,
        )
        .is_err()
    );
    assert!(
        edge_partition::partition_to_vertex_and_uv(&model, edge, parameter, &cuts, vertex, &uv, 0,)
            .is_err()
    );
    assert_eq!(model, before);
}

fn partially_trimmed_cuboid() -> (Model, usize) {
    let mut model = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let edge = 0;
    for knot in &mut model.edges[edge].curve.knots {
        *knot = 2. + *knot * 3.;
    }
    let curve = model.edges[edge].curve.domain();
    for wire in &mut model.loops {
        for c in &mut wire.coedges {
            if c.edge != edge {
                continue;
            }
            for knot in &mut c.pcurve.knots {
                *knot = -1. + *knot * 2.;
            }
            let pcurve = c.pcurve.domain();
            let window = |domain: [f64; 2]| {
                [
                    domain[0] + (domain[1] - domain[0]) * 0.2,
                    domain[0] + (domain[1] - domain[0]) * 0.8,
                ]
            };
            *c = c
                .clone()
                .with_trim(brep_topology::CoedgeTrim {
                    curve_parameter: window(curve),
                    pcurve_parameter: window(pcurve),
                    periodic_lift: [[0; 2]; 2],
                })
                .unwrap();
        }
    }
    model.rebuild_topology_ids();
    model.validate().unwrap();
    assert!(
        brep_core::boundary_agreement::verify(&model, 100000)
            .unwrap()
            .complete
    );
    (model, edge)
}

#[test]
fn shared_vertex_proposal_preserves_partial_trim_windows_on_both_children() {
    let (model, edge) = partially_trimmed_cuboid();
    let before = model.clone();
    let fraction = 0.4;
    let [a, b] = model.edges[edge].curve.domain();
    let parameter = a + (b - a) * fraction;
    let vertex = model.edges[edge]
        .curve
        .evaluate(parameter)
        .unwrap()
        .point
        .try_into()
        .unwrap();
    let cuts = cuts(&model, edge, fraction);
    assert!(
        cuts.iter()
            .any(|cut| { model.loops[cut.wire].coedges[cut.coedge].reversed })
    );
    assert!(
        cuts.iter()
            .any(|cut| { !model.loops[cut.wire].coedges[cut.coedge].reversed })
    );
    let uv: Vec<[f64; 2]> = cuts
        .iter()
        .map(|cut| {
            model.loops[cut.wire].coedges[cut.coedge]
                .pcurve
                .evaluate(cut.parameter)
                .unwrap()
                .point
                .try_into()
                .unwrap()
        })
        .collect();
    let out = edge_partition::partition_to_vertex_and_uv(
        &model, edge, parameter, &cuts, vertex, &uv, 100000,
    )
    .unwrap();
    out.model.validate().unwrap();
    assert!(
        brep_core::boundary_agreement::verify(&out.model, 100000)
            .unwrap()
            .complete
    );
    for cut in &cuts {
        let original = &model.loops[cut.wire].coedges[cut.coedge];
        let trim = original.trim().unwrap();
        let authored_curve_cut = if original.reversed {
            a + b - parameter
        } else {
            parameter
        };
        let children = &out.model.loops[cut.wire].coedges[cut.coedge..=cut.coedge + 1];
        for (fragment, child) in children.iter().enumerate() {
            let transferred = child.trim().expect("trim must survive edge partition");
            let curve = if fragment == 0 {
                [trim.curve_parameter[0], authored_curve_cut]
            } else {
                [authored_curve_cut, trim.curve_parameter[1]]
            };
            let domain = out.model.edges[child.edge].curve.domain();
            let shift = if original.reversed {
                domain[0] + domain[1] - a - b
            } else {
                0.
            };
            assert_eq!(transferred.curve_parameter, curve.map(|v| v + shift));
            assert_eq!(
                transferred.pcurve_parameter,
                if fragment == 0 {
                    [trim.pcurve_parameter[0], cut.parameter]
                } else {
                    [cut.parameter, trim.pcurve_parameter[1]]
                }
            );
            assert_eq!(transferred.periodic_lift, [[0; 2]; 2]);
        }
    }
    assert_eq!(model, before);

    for fraction in [0.1, 0.2, 0.8, 0.9] {
        let parameter = a + (b - a) * fraction;
        let cuts = crate::cuts(&model, edge, fraction);
        let vertex = model.edges[edge]
            .curve
            .evaluate(parameter)
            .unwrap()
            .point
            .try_into()
            .unwrap();
        let uv: Vec<[f64; 2]> = cuts
            .iter()
            .map(|cut| {
                model.loops[cut.wire].coedges[cut.coedge]
                    .pcurve
                    .evaluate(cut.parameter)
                    .unwrap()
                    .point
                    .try_into()
                    .unwrap()
            })
            .collect();
        assert!(
            edge_partition::partition_to_vertex_and_uv(
                &model, edge, parameter, &cuts, vertex, &uv, 100000,
            )
            .is_err(),
            "cut fraction {fraction} must not escape or collapse an authored trim"
        );
        assert_eq!(model, before);
    }
}
