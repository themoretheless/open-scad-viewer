#[path = "support/closed_solid_policy.rs"]
mod solid_policy;
use brep_core::root_model::{RootBrep,QualifiedRootUvClosure,qualify_root_uv_joint};
use std::sync::Arc;
#[path="../../nurbs-core/tests/support/ss_root_circle.rs"] mod fixture;
#[path = "../../nurbs-core/tests/common/periodic_ss_wire.rs"]
mod periodic_wire;

#[test]
fn quotient_trim_audit_accepts_separated_winding_loops_and_refuses_overlap() {
    use brep_core::root_model::RootFaceContour;
    use nurbs_core::ss_intersection as ss;

    let lower = periodic_wire::wire();
    let surface = lower.edges()[0].curve().source().first().clone();
    let contour = |wire: ss::OriginalSsRootWire| RootFaceContour {
        supports: vec![0; wire.edges().len()], wire,
    };
    let reversed = |wire: &ss::OriginalSsRootWire| ss::OriginalSsRootWire::new(
        wire.edges().iter().rev().map(|edge| {
            ss::OriginalSsRootEdge::new(edge.end().clone(), edge.start().clone()).unwrap()
        }).collect(),
    ).unwrap();
    let strip = RootBrep::periodic_face_contours(
        surface.clone(), contour(lower.clone()),
        vec![contour(reversed(&periodic_wire::wire_at_height(1.5)))], 1e-7,
    ).unwrap();
    strip.audit_face_trim_arc_separation(0, Default::default()).unwrap();
    let overlapping = RootBrep::periodic_face_contours(
        surface, contour(lower), vec![contour(reversed(&periodic_wire::wire()))], 1e-7,
    ).unwrap();
    assert!(overlapping.audit_face_trim_arc_separation(0, Default::default()).is_err());
}

#[test]
fn opposite_periodic_boundary_windings_classify_strip_across_the_seam() {
    use brep_core::root_model::RootFaceContour;
    use nurbs_core::ss_intersection as ss;

    let a = periodic_wire::wire();
    let b = periodic_wire::wire_at_height(1.5);
    let surface = a.edges()[0].curve().source().first().clone();
    let opposite = ss::OriginalSsRootWire::new(b.edges().iter().rev().map(|edge| {
        ss::OriginalSsRootEdge::new(edge.end().clone(), edge.start().clone()).unwrap()
    }).collect()).unwrap();
    let contour = |wire: ss::OriginalSsRootWire| RootFaceContour {
        supports: vec![0; wire.edges().len()], wire,
    };
    let unmatched = Arc::new(RootBrep::periodic_face_contours(
        surface.clone(), contour(a.clone()), vec![], 1e-7,
    ).unwrap());
    assert!(unmatched.qualify_periodic_face_path(0, [3.95, 0.25], [4.05, 0.625], Default::default()).is_err());
    let face = Arc::new(RootBrep::periodic_face_contours(
        surface, contour(a.clone()), vec![contour(opposite)], 1e-7,
    ).unwrap());
    for (to, inside) in [([4.05, 0.625], true), ([4.05, 0.875], false)] {
        let proof = face.qualify_periodic_face_path(0, [3.95, 0.25], to, Default::default()).unwrap();
        assert_eq!(proof.material_at_end(false), inside);
        proof.reverify().unwrap();
    }
    for (point, inside) in [
        ([3.95, 0.625], true),
        ([4., 0.625], true),
        ([4.05, 0.625], true),
        ([8.05, 0.625], true),
        ([4.05, 0.25], false),
        ([4.05, 0.875], false),
    ] {
        let proof = face.qualify_periodic_face_membership(0, point, Default::default()).unwrap();
        assert_eq!(proof.inside(), inside, "{point:?}");
        proof.reverify().unwrap();
    }
    assert!(face.qualify_periodic_face_membership(0, [4.05, 0.5], Default::default()).is_err());

    for (query, inside) in [
        ([[3.95, 4.05], [0.6, 0.65]], true),
        ([[7.95, 8.05], [0.6, 0.65]], true),
        ([[3.95, 4.05], [0.2, 0.3]], false),
    ] {
        let proof = face.qualify_periodic_face_membership_box(0, query, Default::default()).unwrap();
        assert_eq!(proof.inside(), inside);
        proof.reverify().unwrap();
        let path = face.qualify_periodic_face_path_box(0, [3.95, 0.25], query, Default::default()).unwrap();
        assert_eq!(path.material_at_end(false), inside);
        path.reverify().unwrap();
    }
    for query in [
        [[3.95, 4.05], [0.49, 0.65]],
        [[3.95, 4.05], [0.2, 0.99]],
        [[3.95, 4.05], [0.5, 0.65]],
    ] {
        assert!(face.qualify_periodic_face_membership_box(0, query, Default::default()).is_err());
        assert!(face.qualify_periodic_face_path_box(0, [3.95, 0.25], query, Default::default()).is_err());
    }

    use brep_core::closed_solid::{self, BooleanFaceDisposition, BooleanMaterialOp, BooleanSourceSide};
    use brep_core::root_model::QualifiedRootPeriodicFaceMaterial;
    let solid = closed_solid::qualify(
        brep_core::cuboid([-10., -10., 0.75], [10., 10., 1.75]).unwrap(),
        solid_policy::policy(),
    ).unwrap().into_solid().unwrap();
    let directions = [[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]];
    let material = QualifiedRootPeriodicFaceMaterial::qualify(
        face.clone(), 0, [[3.95, 4.05], [0.6, 0.65]], &solid, &directions,
        Default::default(), Default::default(), 4096,
    ).unwrap();
    assert!(material.inside());
    let keep = material.boolean_contribution(BooleanMaterialOp::Intersection, BooleanSourceSide::First).unwrap();
    assert_eq!(keep.disposition(), BooleanFaceDisposition::Keep);
    let reverse = material.boolean_contribution(BooleanMaterialOp::Difference, BooleanSourceSide::Second).unwrap();
    assert_eq!(reverse.disposition(), BooleanFaceDisposition::Reverse);
    assert!(!keep.patch().unwrap().topology().shells[0].faces[0].reversed);
    assert!(reverse.patch().unwrap().topology().shells[0].faces[0].reversed);
    material.reverify().unwrap();

    use brep_core::root_model::{QualifiedRootShellPositiveFlux, RootPeriodicBandLimits, RootShellFluxLimits};
    let lower = periodic_wire::section_at_height(1.);
    let upper = periodic_wire::section_at_height(1.5);
    let mut plane = upper.source().second().clone();
    plane.control_points.swap(0, 1);
    let reversed_pair = ss::FiberSources::new(&plane, upper.source().first()).unwrap();
    let upper = ss::qualify_periodic_plane_ss(&reversed_pair, Default::default()).unwrap();
    let limits = RootPeriodicBandLimits {
        max_chart_attempts: 64,
        max_orientation_probes: 128,
        max_chart_spans: 8192,
        max_contact_cells: 4096,
        flux: RootShellFluxLimits {
            axis: 2, origin: 1., max_cells: 2048, max_spans: 8192, max_depth: 16,
            winding: Default::default(),
        },
    };
    assert!(QualifiedRootShellPositiveFlux::qualify_periodic_band([&lower, &lower], 1e-7, limits).is_err());
    let body = QualifiedRootShellPositiveFlux::qualify_periodic_band([&upper, &lower], 1e-7, limits).unwrap();
    let model = body.to_body().unwrap();
    assert_eq!(model.topology().faces.len(), 3);
    assert_eq!(model.topology().edges.len(), 8);
    assert!(model.topology().shells[0].closed);
    assert!(model.topology().boundary_edges().is_empty());
    assert_eq!(model.topology().bodies.len(), 1);
    let flux = body.report();
    let [lo, hi] = flux.signed_bounds;
    let expected = std::f64::consts::PI * 0.5;
    assert!(lo > 0. && lo <= expected && expected <= hi && hi - lo < 0.5, "{flux:?}");


}

#[test]
fn inferred_phase_closes_original_ss_ports_on_the_periodic_face() {
    use brep_core::root_model::{
        QualifiedRootLoopWinding, QualifiedRootPeriodicUvClosure, RootFaceContour,
        qualify_root_uv_joint_period_delta,
    };
    let wire = periodic_wire::wire();
    let edges = wire.edges();
    let end = edges.last().unwrap().end();
    let start = edges[0].start();
    assert_eq!(qualify_root_uv_joint_period_delta(end, 0, start, 0).unwrap(), [-1, 0]);
    assert_eq!(qualify_root_uv_joint_period_delta(start, 0, end, 0).unwrap(), [1, 0]);
    assert_eq!(qualify_root_uv_joint_period_delta(end, 1, start, 1).unwrap(), [0, 0]);
    assert!(qualify_root_uv_joint(end, 0, start, 0).is_err());
    let support = edges[0].curve().source().first().clone();
    let supports = vec![0; edges.len()];
    let face = Arc::new(RootBrep::periodic_face_contours(
        support, RootFaceContour { wire, supports }, vec![], 1e-7,
    ).unwrap());
    let closure = QualifiedRootPeriodicUvClosure::qualify(face.clone(), 4).unwrap();
    assert_eq!(closure.loops()[0].coedge_offsets, vec![[0, 0]; 4]);
    assert_eq!(closure.loops()[0].winding, [1, 0]);
    closure.reverify().unwrap();
    assert!(QualifiedRootUvClosure::qualify(face.clone(), 4).is_err());
    assert!(QualifiedRootLoopWinding::qualify_lifted(
        face, 0, 0, [[0.25; 2]; 2], Default::default(),
    ).is_err());
}

#[test]
fn both_face_projections_have_exact_uv_closed_incidence() {
    let wire=fixture::wire();
    let source=Arc::new(RootBrep::paired_contours(&wire,&[],1e-7).unwrap());
    let proof=QualifiedRootUvClosure::qualify(source.clone(),16).unwrap();
    assert_eq!(proof.joints(),16);assert!(Arc::ptr_eq(proof.source(),&source));proof.reverify().unwrap();
    use brep_core::root_model::QualifiedRootPeriodicUvClosure;
    let lifted = QualifiedRootPeriodicUvClosure::qualify(source.clone(), 16).unwrap();
    assert_eq!(lifted.loops().len(), 2);
    for (face, lift) in lifted.loops().iter().enumerate() {
        assert_eq!(lift.face, face);
        assert_eq!(lift.coedge_offsets, vec![[0, 0]; 8]);
        assert_eq!(lift.winding, [0, 0]);
    }
    lifted.reverify().unwrap();
    use brep_core::root_model::QualifiedRootLoopWinding;
    let winding = QualifiedRootLoopWinding::qualify_lifted(
        source.clone(), 0, 0, [[0.5; 2]; 2], Default::default(),
    ).unwrap();
    assert_eq!(winding.winding().abs(), 1);
    winding.reverify().unwrap();
    assert!(QualifiedRootPeriodicUvClosure::qualify(source.clone(), 15).is_err());
    assert!(QualifiedRootUvClosure::qualify(source.clone(),15).is_err());
    assert!(QualifiedRootUvClosure::qualify(source,0).is_err());
    let a=wire.edges()[0].end();let b=wire.edges()[1].start();
    qualify_root_uv_joint(a,0,b,0).unwrap();
    assert!(qualify_root_uv_joint(a,0,b,1).is_err());
    assert!(qualify_root_uv_joint(a,2,b,0).is_err());
    assert!(qualify_root_uv_joint(a,0,wire.edges()[2].start(),0).is_err());
}
#[test]
fn reversed_coedge_traversal_checks_its_actual_endpoints() {
    let original=RootBrep::paired_contours(&fixture::wire(),&[],1e-7).unwrap();
    let mut t=original.topology().clone();
    for l in &mut t.loops {
        l.coedges.reverse();
        for c in &mut l.coedges {c.reversed=!c.reversed;c.pcurve.reversed=c.reversed;}
    }
    let model=Arc::new(RootBrep::from_topology(t).unwrap());
    let proof=QualifiedRootUvClosure::qualify(model,16).unwrap();
    assert_eq!(proof.joints(),16);proof.reverify().unwrap();
}

use nurbs_core::{ss_intersection as ss,surface::Surface};
use num_rational::BigRational as Q;
fn sheet(x:f64,y:f64)->Surface {
    Surface {degree_u:1,degree_v:1,knots_u:vec![0.,0.,1.,1.],knots_v:vec![0.,0.,1.,1.],
        control_points:vec![vec![vec![x,y,-1.],vec![x,y,1.]],vec![vec![x,y+1.,-1.],vec![x,y+1.,1.]]],
        weights:vec![vec![1.;2];2],periodic_u:false,periodic_v:false}
}
fn candidate(curve:&Arc<ss::OriginalSsRootCurve>,third:&Surface)->Arc<ss::QualifiedSsThirdSurfaceCandidates> {
    Arc::new(curve.third_surface_candidates(third,[1,1],Default::default()).unwrap())
}
fn point(curve:Arc<ss::OriginalSsRootCurve>,candidate:&ss::QualifiedSsThirdSurfaceCandidates)->Arc<ss::OriginalSsRootPoint> {
    let clock=Arc::new(candidate.qualify_candidate_clock([Q::from_float(0.688).unwrap(),Q::from_float(0.6894).unwrap()],Default::default()).unwrap());
    Arc::new(ss::OriginalSsRootPoint::from_algebraic(ss::OriginalSsAlgebraicPoint::new(curve,clock).unwrap(),Default::default()).unwrap())
}
fn target_pair(w:&ss::QualifiedSsThirdSurfacePoint, roles:[usize;2])->Arc<ss::OriginalSsRootCurve> {
    let surfaces=[w.source().original().source().first(),w.source().original().source().second(),w.source().third()];
    let src=ss::FiberSources::new(surfaces[roles[0]],surfaces[roles[1]]).unwrap();
    let spans=roles.map(|r| if r==1 {[2,2]} else {[1,1]});
    let ideal=ss::qualify_original_ss_ideal(&src,[spans[0][0],spans[0][1],spans[1][0],spans[1][1]],Default::default()).unwrap();
    let gb=ss::qualify_ss_groebner_basis(&ideal,Default::default()).unwrap();
    let sys=ss::qualify_ss_deflated_system(&gb,Default::default()).unwrap();
    let mut domain=roles.map(|r| if r==2 {[[0.67,0.70],[0.45,0.55]]} else {[[0.24,0.27],[0.67,0.70]]});
    domain[1][if roles[1]==2 {0} else {1}]=[0.66,0.71];
    let axis=if roles[0]==2 {ss::FiberAxis::FirstU} else {ss::FiberAxis::FirstV};
    let f=ss::qualify_deflated_ss_fiber(&sys,[domain[0][0],domain[0][1],domain[1][0],domain[1][1]],axis,Default::default()).unwrap();
    let report=format!("{:?}",f.report());
    Arc::new(ss::OriginalSsRootCurve::from_deflated(f.into_fiber().unwrap_or_else(||panic!("{report}"))))
}

#[test]
fn mixed_pair_uv_joint_uses_the_common_surface_role() {
    let wire=fixture::wire();let curve=wire.edges()[2].curve().clone();
    let source=candidate(&curve,&sheet(257./1024.,0.));let selected=point(curve,&source);
    let witness=Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(source,selected,Default::default()).unwrap());
    let ac=ss::bind_original_ss_third_port(witness.clone(),target_pair(&witness,[0,2]),[0,2],Default::default()).unwrap();
    let cb=ss::bind_original_ss_third_port(witness.clone(),target_pair(&witness,[2,1]),[2,1],Default::default()).unwrap();
    qualify_root_uv_joint(&ac,1,&cb,0).unwrap();
    assert!(qualify_root_uv_joint(&ac,0,&cb,1).is_err());
    ac.reverify().unwrap();cb.reverify().unwrap();
}
#[test]
fn actual_mixed_pair_face_preserves_world_and_uv_curves() {
    use brep_core::root_model::RootFaceContour;
    let wire=fixture::wire();let ab=wire.edges()[2].curve().clone();
    let third=sheet(13./64.,0.);let source=candidate(&ab,&third);
    let mut witnesses=Vec::new();
    for d in [[0.402,0.403],[0.597,0.598]] {
        let clock=Arc::new(source.qualify_candidate_clock(d.map(|x|Q::from_float(x).unwrap()),Default::default()).unwrap());
        let point=Arc::new(ss::OriginalSsRootPoint::from_algebraic(ss::OriginalSsAlgebraicPoint::new(ab.clone(),clock).unwrap(),Default::default()).unwrap());
        witnesses.push(Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(source.clone(),point,Default::default()).unwrap()));
    }
    let s=ss::FiberSources::new(ab.source().first(),&third).unwrap();
    let ideal=ss::qualify_original_ss_ideal(&s,[1;4],Default::default()).unwrap();
    let gb=ss::qualify_ss_groebner_basis(&ideal,Default::default()).unwrap();
    let sys=ss::qualify_ss_deflated_system(&gb,Default::default()).unwrap();
    let f=ss::qualify_deflated_ss_fiber(&sys,[[0.19,0.22],[0.39,0.61],[0.38,0.62],[0.4,0.6]],ss::FiberAxis::FirstV,Default::default()).unwrap();
    let ac=Arc::new(ss::OriginalSsRootCurve::from_deflated(f.into_fiber().unwrap()));
    let s_bc=ss::FiberSources::new(&third,ab.source().second()).unwrap();
    let ideal_bc=ss::qualify_original_ss_ideal(&s_bc,[1,1,2,2],Default::default()).unwrap();
    let gb_bc=ss::qualify_ss_groebner_basis(&ideal_bc,Default::default()).unwrap();
    let sys_bc=ss::qualify_ss_deflated_system(&gb_bc,Default::default()).unwrap();
    let f_bc=ss::qualify_deflated_ss_fiber(&sys_bc,[[0.38,0.62],[0.35,0.65],[0.19,0.22],[0.39,0.61]],ss::FiberAxis::SecondV,Default::default()).unwrap();
    let cb=Arc::new(ss::OriginalSsRootCurve::from_deflated(f_bc.into_fiber().unwrap()));
    let plain=|i:usize| ss::bind_original_ss_port(witnesses[i].point().clone(),ab.clone(),[0;4],Default::default()).unwrap();
    let cross=|i:usize| ss::bind_original_ss_third_port(witnesses[i].clone(),ac.clone(),[0,2],Default::default()).unwrap();
    let cross_b=|i:usize| ss::bind_original_ss_third_port(witnesses[i].clone(),cb.clone(),[2,1],Default::default()).unwrap();
    // Split a complete existing face, sharing one inserted chord between children.
    let mut boundary=wire.edges()[..2].to_vec();
    boundary.push(ss::OriginalSsRootEdge::new(wire.edges()[2].start().clone(),plain(1)).unwrap());
    boundary.push(ss::OriginalSsRootEdge::new(plain(1),plain(0)).unwrap());
    boundary.push(ss::OriginalSsRootEdge::new(plain(0),wire.edges()[2].end().clone()).unwrap());
    boundary.extend_from_slice(&wire.edges()[3..]);
    let full=ss::OriginalSsRootWire::new(boundary).unwrap();
    let full_wire=full.clone();
    let full_b=Arc::new(RootBrep::face_contours(ab.source().second().clone(),RootFaceContour {supports:vec![1;10],wire:full.clone()},vec![],1e-7).unwrap());
    let full=Arc::new(RootBrep::face_contours(ab.source().first().clone(),RootFaceContour {supports:vec![0;10],wire:full},vec![],1e-7).unwrap());
    let chord=ss::OriginalSsRootEdge::new(cross(0),cross(1)).unwrap();
    let chord_b=ss::OriginalSsRootEdge::new(cross_b(0),cross_b(1)).unwrap();
    let paired=brep_core::root_model::QualifiedRootPairedChordSplit::qualify([full.clone(),full_b.clone()],[chord.clone(),chord_b.clone()],[0,1],Default::default()).unwrap();
    assert_eq!(paired.paired_children(false),[0,0]);
    assert_eq!(paired.paired_children(true),[1,1]);
    for side in [false,true] {
        let [ra,rb]=paired.retain_pair(side).unwrap();
        assert_eq!(ra.output().topology().faces.len(),1);
        assert_eq!(rb.output().topology().faces.len(),1);
    }
    paired.reverify().unwrap();
    assert!(brep_core::root_model::QualifiedRootPairedChordSplit::qualify([full.clone(),full_b],[chord.clone(),ss::OriginalSsRootEdge::new(cross_b(1),cross_b(0)).unwrap()],[0,1],Default::default()).is_err());
    let split=brep_core::root_model::RootFaceChordSplit::split(full.clone(),0,chord.clone(),0,vec![]).unwrap();
    assert_eq!(split.face_children(),[0,1]);assert_eq!(split.inserted_edge(),10);
    let midpoint = Arc::new(ss::OriginalSsRootPoint::new(ac.clone(), 0.5).unwrap());
    let joint = ss::bind_original_ss_port(midpoint, ac.clone(), [0; 4], Default::default()).unwrap();
    let chain = [
        ss::OriginalSsRootEdge::new(chord.start().clone(), joint.clone()).unwrap(),
        ss::OriginalSsRootEdge::new(joint, chord.end().clone()).unwrap(),
    ];
    let mut graph_domain = ab.coordinate_domain();
    graph_domain[0] = [0.05, 0.29];
    graph_domain[2] = graph_domain[0];
    let graph = ab.source().certify_quotient(graph_domain, ab.free_axis(), Default::default())
        .unwrap().into_fiber().unwrap();
    let graph = Arc::new(ss::OriginalSsRootCurve::from_quotient(graph));
    let mut original_edges = wire.edges().to_vec();
    let rebind = |port: &ss::QualifiedOriginalSsPort| ss::bind_original_ss_port(
        port.point().clone(), graph.clone(), [0; 4], Default::default(),
    ).unwrap();
    original_edges[2] = ss::OriginalSsRootEdge::new(
        rebind(wire.edges()[2].start()), rebind(wire.edges()[2].end()),
    ).unwrap();
    let original_wire = ss::OriginalSsRootWire::new(original_edges).unwrap();
    let original = Arc::new(RootBrep::face_contours(
        ab.source().first().clone(),
        RootFaceContour { supports: vec![0; original_wire.edges().len()], wire: original_wire },
        vec![],
        1e-7,
    ).unwrap());
    use brep_core::root_model::{RootFacePathBoundaryCut as Cut, RootFacePathSplit};
    let cuts = [Cut { edge: 2, port: rebind(&plain(0)) }, Cut { edge: 2, port: rebind(&plain(1)) }];
    let direct = RootFacePathSplit::split_at_boundary_cuts(
        original.clone(), 0, &chain, 0, &[], cuts.clone(),
    ).unwrap();
    assert_eq!(direct.inserted_edges(), 10..12);
    QualifiedRootUvClosure::qualify(direct.output().clone(), 14).unwrap();
    use brep_core::root_model::qualify_root_face_path_boundary;
    qualify_root_face_path_boundary(&original, 0, &chain, 0, Default::default()).unwrap();
    // The other outer contour crossing exists on the same carrier but is
    // beyond this finite half of the SS path.
    qualify_root_face_path_boundary(&original, 0, &chain[..1], 0, Default::default()).unwrap();
    let discovered = RootFacePathSplit::split_with_discovered_boundary_cuts(
        original.clone(), 0, &chain, 0, &[],
    ).unwrap();
    assert_eq!(discovered.inserted_edges(), direct.inserted_edges());
    QualifiedRootUvClosure::qualify(discovered.output().clone(), 14).unwrap();
    let [first_cut, second_cut] = cuts;
    assert!(RootFacePathSplit::split_at_boundary_cuts(
        original, 0, &chain, 0, &[], [second_cut, first_cut],
    ).is_err());
    let path = brep_core::root_model::RootFacePathSplit::split(&full, 0, &chain, 0, &[]).unwrap();
    assert_eq!(path.face_children(), [0, 1]);
    assert_eq!(path.inserted_edges(), 10..12);
    let topology = path.output().topology();
    assert_eq!(topology.vertices.len(), 11);
    assert_eq!(topology.edges[10].vertices[1], topology.edges[11].vertices[0]);
    let uses = |face: usize| {
        topology.loops[topology.faces[face].outer].coedges.iter()
            .filter(|coedge| path.inserted_edges().contains(&coedge.edge))
            .map(|coedge| (coedge.edge, coedge.reversed))
            .collect::<Vec<_>>()
    };
    assert_eq!(uses(0), vec![(11, true), (10, true)]);
    assert_eq!(uses(1), vec![(10, false), (11, false)]);
    QualifiedRootUvClosure::qualify(path.output().clone(), 14).unwrap().reverify().unwrap();
    assert!(brep_core::root_model::RootFacePathSplit::split(
        &full, 0, &[chain[1].clone(), chain[0].clone()], 0, &[],
    ).is_err());
    let boundary=brep_core::root_model::QualifiedRootChordBoundary::qualify(split.clone(),Default::default()).unwrap();
    assert_eq!(boundary.censuses().len(),10);assert!(boundary.entries()>0 && boundary.identity_queries()>0);
    boundary.reverify().unwrap();
    assert!(brep_core::root_model::QualifiedRootChordBoundary::qualify(split.clone(),brep_core::root_model::RootChordBoundaryLimits {max_censuses:1,..Default::default()}).is_err());
    let out=split.output();assert_eq!(out.topology().faces.len(),2);assert_eq!(out.topology().edges.len(),11);
    assert_eq!(out.topology().vertices.len(),10);assert_eq!(out.topology().shells[0].faces.len(),2);
    let uses:Vec<_>=out.topology().loops.iter().flat_map(|l|&l.coedges).filter(|c|c.edge==10).collect();
    assert_eq!(uses.len(),2);assert_ne!(uses[0].reversed,uses[1].reversed);
    QualifiedRootUvClosure::qualify(out.clone(),12).unwrap().reverify().unwrap();split.reverify().unwrap();
    let mixed = brep_core::mixed_root_model::MixedBrep::from_root(out).unwrap();
    let flux = [0, 1].map(|face| mixed.signed_trim_face_flux(
        face, 1e-8, brep_core::mixed_root_model::RootBoundaryVolumeLimits {
            axis: 2, origin: -1., absolute_error: 0.02, arc_subdivisions: 32,
            winding_queries: 4096, ..Default::default()
        },
    ).unwrap());
    assert!(flux.iter().all(|proof| proof.accuracy_proven), "{flux:?}");
    let [a, b] = flux.map(|proof| proof.signed_bounds.unwrap());
    let expected = std::f64::consts::PI * 0.3125_f64.powi(2);
    assert!(a[0] + b[0] <= expected && expected <= a[1] + b[1], "{a:?} + {b:?}");
    for (face,small,large) in [(0,0,1),(1,1,0)] {
        use brep_core::root_model::QualifiedRootLoopWinding as W;
        assert_eq!(W::qualify(out.clone(),face,0,[[0.195;2],[0.5;2]],Default::default()).unwrap().winding(),small);
        assert_eq!(W::qualify(out.clone(),face,0,[[0.5;2],[0.5;2]],Default::default()).unwrap().winding(),large);
    }
    use brep_core::root_model::{QualifiedRootHoleAssignment as H,RootFaceChordSplit as S};
    let holes=vec![[0.5,0.5],[0.1953125,0.5]].into_iter().zip([0.1,0.0078125]).map(|(center,scale)| {
        RootFaceContour {wire:fixture::wire_circle_on(ab.source().first().clone(),center,scale),supports:vec![0;8]}
    }).collect();
    let crossing_hole=RootFaceContour {wire:fixture::wire_circle_on(ab.source().first().clone(),[13./64.,0.5],0.1),supports:vec![0;8]};
    let crossing=Arc::new(RootBrep::face_contours(ab.source().first().clone(),RootFaceContour {wire:full_wire.clone(),supports:vec![0;10]},vec![crossing_hole],1e-7).unwrap());
    assert!(qualify_root_face_path_boundary(&crossing, 0, &chain, 0, Default::default()).is_err());
    assert!(RootFacePathSplit::trim(crossing.clone(), 0, &chain, 0, Default::default()).is_err());
    let crossing=S::split(crossing,0,chord.clone(),0,vec![false]).unwrap();
    assert!(brep_core::root_model::QualifiedRootChordBoundary::qualify(crossing,Default::default()).is_err());
    let with_holes=Arc::new(RootBrep::face_contours(ab.source().first().clone(),RootFaceContour {wire:full_wire,supports:vec![0;10]},holes,1e-7).unwrap());
    let routed_path = RootFacePathSplit::trim(
        with_holes.clone(), 0, &chain, 0, Default::default(),
    ).unwrap();
    let split_topology = routed_path.output().topology();
    assert_eq!(split_topology.faces[0].holes, vec![1]);
    assert_eq!(split_topology.faces[1].holes, vec![2]);
    use brep_core::closed_solid::{BooleanFaceDisposition as D, BooleanMaterialOp as Op, BooleanSourceSide as Side};
    let distant = brep_core::closed_solid::qualify(
        brep_core::cuboid([2.; 3], [3.; 3]).unwrap(), solid_policy::policy(),
    ).unwrap().into_solid().unwrap();
    let directions = [[1., 0.317, 0.173], [0.239, 1., 0.419], [0.137, 0.283, 1.]];
    for (operation, disposition) in [(Op::Union, D::Keep), (Op::Intersection, D::Discard)] {
        let contributions = routed_path.boolean_contributions(
            &distant, &directions, Default::default(), Default::default(), operation, Side::First,
        ).unwrap();
        assert!(contributions.iter().all(|part| part.disposition() == disposition));
        if disposition == D::Keep {
            for (child, part) in contributions.iter().enumerate() {
                let lineage = part.lineage().unwrap();
                assert!(lineage.face_map()[child].is_some());
                assert!(routed_path.inserted_edges().all(|edge| lineage.edge_map()[edge].is_some()));
            }
        } else {
            assert!(contributions.iter().all(|part| part.patch().is_none()));
        }
    }
    let enclosing = brep_core::closed_solid::qualify(
        brep_core::cuboid([-2.; 3], [2.; 3]).unwrap(), solid_policy::policy(),
    ).unwrap().into_solid().unwrap();
    let reverse = routed_path.boolean_contributions(
        &enclosing, &directions, Default::default(), Default::default(), Op::Difference, Side::Second,
    ).unwrap();
    assert!(reverse.iter().all(|part| part.disposition() == D::Reverse
        && part.patch().unwrap().topology().shells[0].faces[0].reversed));
    assert!(RootFacePathSplit::split_with_automatic_holes(
        with_holes.clone(), 0, &chain, 0,
        brep_core::root_model::RootHoleAssignmentLimits { max_cells: 1, ..Default::default() },
    ).is_err());
    let candidate_split=S::split(with_holes,0,chord.clone(),0,vec![false,false]).unwrap();
    let routed=H::qualify(candidate_split.clone(),Default::default()).unwrap();
    assert_eq!(routed.sides(),&[false,true]);assert!(routed.cells()>=16 && routed.queries()>=32);
    let routed_topology=routed.output().output().topology();
    assert_eq!(routed_topology.faces[0].holes,vec![1]);assert_eq!(routed_topology.faces[1].holes,vec![2]);
    routed.reverify().unwrap();
    use brep_core::root_model::{QualifiedRootFaceRegion as R,RootFaceRegion as Region};
    let region_source=routed.output().output().clone();
    let hole=R::qualify(region_source.clone(),0,[[0.5;2],[0.5;2]],Default::default()).unwrap();
    assert_eq!(hole.region(),&Region::ExcludedByHoles(vec![0]));hole.reverify().unwrap();
    assert_eq!(R::qualify(region_source.clone(),0,[[0.6;2],[0.5;2]],Default::default()).unwrap().region(),&Region::InsideSupport);
    assert_eq!(R::qualify(region_source.clone(),1,[[0.5;2],[0.5;2]],Default::default()).unwrap().region(),&Region::OutsideOuter);
    assert_eq!(R::qualify(region_source.clone(),1,[[0.1953125;2],[0.5;2]],Default::default()).unwrap().region(),&Region::ExcludedByHoles(vec![0]));
    let retained=brep_core::root_model::RootFaceRetention::retain(region_source.clone(),vec![1]).unwrap();
    assert_eq!(retained.face_map(),&[None,Some(0)]);
    assert_eq!(retained.output().topology().faces.len(),1);
    assert_eq!(retained.output().topology().edges.len(),10);
    assert!(retained.output().topology().bodies.is_empty());
    assert!(!retained.output().topology().shells[0].closed);
    QualifiedRootUvClosure::qualify(retained.output().clone(),10).unwrap().reverify().unwrap();
    retained.reverify().unwrap();
    let mixed=brep_core::mixed_root_model::MixedBrep::from_root(retained.output()).unwrap();
    let roundtrip=Arc::new(mixed.to_root().unwrap());
    QualifiedRootUvClosure::qualify(roundtrip.clone(),10).unwrap().reverify().unwrap();
    assert_eq!(R::qualify(roundtrip,0,[[0.1953125;2],[0.5;2]],Default::default()).unwrap().region(),&Region::ExcludedByHoles(vec![0]));
    assert!(brep_core::root_model::RootFaceRetention::retain(region_source.clone(),vec![1,1]).is_err());
    let empty=brep_core::root_model::RootFaceRetention::retain(region_source.clone(),vec![]).unwrap();
    assert!(empty.output().topology().vertices.is_empty() && empty.output().topology().faces.is_empty());
    assert!(R::qualify(region_source,0,[[0.6;2],[0.5;2]],ss::OriginalSsWindingLimits {max_segments:1,..Default::default()}).is_err());
    assert!(H::qualify(candidate_split,brep_core::root_model::RootHoleAssignmentLimits {max_queries:1,..Default::default()}).is_err());
    assert!(brep_core::root_model::RootFaceChordSplit::split(full,0,chord,1,vec![]).is_err());
    let contour=ss::OriginalSsRootWire::new(vec![ss::OriginalSsRootEdge::new(plain(0),plain(1)).unwrap(),ss::OriginalSsRootEdge::new(cross(1),cross(0)).unwrap()]).unwrap();
    let face=RootBrep::face_contours(ab.source().first().clone(),RootFaceContour {wire:contour.clone(),supports:vec![0,0]},vec![],1e-7).unwrap();
    assert_eq!(face.topology().edges.len(),2);assert_eq!(face.topology().vertices.len(),2);
    assert!(!face.topology().shells[0].closed);assert!(face.topology().bodies.is_empty());
    assert!(Arc::ptr_eq(face.topology().edges[0].curve.curve(),&ab));
    assert!(Arc::ptr_eq(face.topology().edges[1].curve.curve(),&ac));
    for i in 0..2 {assert!(face.pcurve_bounds(0,0,i,Default::default()).is_ok());}
    let face=Arc::new(face);
    QualifiedRootUvClosure::qualify(face.clone(),2).unwrap().reverify().unwrap();
    use brep_core::root_model::QualifiedRootLoopWinding as W;
    let inside=W::qualify(face.clone(),0,0,[[0.195;2],[0.5;2]],Default::default()).unwrap();
    assert_eq!(inside.winding(),-1);inside.reverify().unwrap();
    assert_eq!(W::qualify(face.clone(),0,0,[[0.194,0.196],[0.49,0.51]],Default::default()).unwrap().winding(),-1);
    let mut reversed=face.topology().clone();
    reversed.loops[0].coedges.reverse();
    for c in &mut reversed.loops[0].coedges {c.reversed=true;c.pcurve.reversed=true;}
    let reversed=Arc::new(RootBrep::from_topology(reversed).unwrap());
    assert_eq!(W::qualify(reversed,0,0,[[0.195;2],[0.5;2]],Default::default()).unwrap().winding(),1);
    assert_eq!(W::qualify(face.clone(),0,0,[[0.21;2],[0.5;2]],Default::default()).unwrap().winding(),0);
    assert!(W::qualify(face.clone(),0,0,[[13./64.;2],[0.5;2]],ss::OriginalSsWindingLimits {max_segments:16,..Default::default()}).is_err());
    assert!(W::qualify(face,0,0,[[0.195;2],[0.5;2]],ss::OriginalSsWindingLimits {max_segments:1,..Default::default()}).is_err());
    assert!(RootBrep::face_contours(ab.source().first().clone(),RootFaceContour {wire:contour,supports:vec![0,1]},vec![],1e-7).is_err());
}

#[test]
fn periodic_face_contour_reports_signed_winding_on_original_ss_arcs() {
    use brep_core::root_model::{
        QualifiedRootLoopWinding, QualifiedRootPeriodicUvClosure, RootFaceContour,
    };

    let original = fixture::wire();
    let mut plane = original.edges()[2].curve().source().first().clone();
    for point in plane.control_points.iter_mut().flatten() {
        point[2] = -1.;
    }
    let wire = fixture::wire_on(plane);
    let ab = wire.edges()[2].curve().clone();
    let mut third = sheet(0.25, 0.);
    third.periodic_v = true;
    third.knots_v = vec![-0.5, 0., 0.5, 1., 1.5];
    for row in &mut third.control_points {
        row[0][2] = -1. + row[0][1] - 0.6875;
        row[1][2] = row[0][2] + 0.375;
        row.push(row[0].clone());
    }
    third.weights = vec![vec![1.; 3]; 2];

    let candidates = candidate(&ab, &third);
    let witness = |v| {
        let point = Arc::new(ss::OriginalSsRootPoint::new(ab.clone(), v).unwrap());
        Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(
            candidates.clone(), point, Default::default(),
        ).unwrap())
    };
    let seam = witness(0.6875);
    let middle = witness(0.3125);
    let sources = ss::FiberSources::new(ab.source().first(), &third).unwrap();
    let graph = |span| {
        let ideal = ss::qualify_original_ss_ideal(&sources, [1, 1, 1, span], Default::default()).unwrap();
        let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
        let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
        let fiber = ss::qualify_deflated_ss_fiber(
            &system, [[0.24, 0.27], [0.25, 0.75], [0.25, 0.75], [0., 1.]],
            ss::FiberAxis::SecondV, Default::default(),
        ).unwrap();
        let report = format!("{:?}", fiber.report());
        Arc::new(ss::OriginalSsRootCurve::from_deflated(
            fiber.into_fiber().unwrap_or_else(|| panic!("{report}")),
        ))
    };
    let first = graph(1);
    let second = graph(2);
    let port = |witness: &Arc<ss::QualifiedSsThirdSurfacePoint>, graph: &Arc<ss::OriginalSsRootCurve>, phase| {
        ss::bind_original_ss_third_port_with_phase(
            witness.clone(), graph.clone(), [0, 2], [0, 0, 0, phase], Default::default(),
        ).unwrap()
    };
    let a = ss::OriginalSsRootEdge::new(port(&seam, &first, 0), port(&middle, &first, 0)).unwrap();
    let b = ss::OriginalSsRootEdge::new(port(&middle, &second, 0), port(&seam, &second, 1)).unwrap();
    let contour = RootFaceContour {
        wire: ss::OriginalSsRootWire::new(vec![a, b]).unwrap(),
        supports: vec![1, 1],
    };
    assert!(RootBrep::face_contours(third.clone(), contour.clone(), vec![], 1e-7).is_err());
    let face = Arc::new(RootBrep::periodic_face_contours(third, contour, vec![], 1e-7).unwrap());
    let closure = QualifiedRootPeriodicUvClosure::qualify(face.clone(), 2).unwrap();
    assert_eq!(closure.loops()[0].coedge_offsets, [[0, 0]; 2]);
    assert_eq!(closure.loops()[0].winding, [0, 1]);
    closure.reverify().unwrap();
    assert!(QualifiedRootLoopWinding::qualify_lifted(
        face.clone(), 0, 0, [[0.5; 2]; 2], Default::default(),
    ).is_err());

    let mut topology = face.topology().clone();
    for coedge in &mut topology.loops[0].coedges {
        coedge.reversed = true;
        coedge.pcurve.reversed = true;
    }
    let reversed = Arc::new(RootBrep::from_topology(topology).unwrap());
    let closure = QualifiedRootPeriodicUvClosure::qualify(reversed, 2).unwrap();
    assert_eq!(closure.loops()[0].coedge_offsets, [[0, 0], [0, -1]]);
    assert_eq!(closure.loops()[0].winding, [0, -1]);
}

#[path = "common/full_periodic_cylinder.rs"]
mod full_periodic_cylinder;

fn periodic_square_wall() -> Surface {
    let ring = [[0., 0.], [1., 1.], [2., 0.], [1., -1.], [0., 0.]];
    let mut tube = sheet(0., 0.);
    tube.periodic_v = true;
    tube.knots_v = vec![-0.25, 0., 0.25, 0.5, 0.75, 1., 1.25];
    tube.control_points = [0., 1.].map(|y| ring.map(|[x, z]| vec![x, y, z]).to_vec()).to_vec();
    tube.weights = vec![vec![1.; 5]; 2];
    tube
}

fn square_tube(tube: &Surface) -> brep_core::Model {
    use nurbs_core::curve::Curve;

    let mut model = full_periodic_cylinder::source();
    let ring = |y| Curve {
        degree: tube.degree_v,
        knots: tube.knots_v.clone(),
        control_points: tube.control_points[0].iter().map(|p| vec![p[0], y, p[2]]).collect(),
        weights: tube.weights[0].clone(),
        periodic: true,
    };
    let line = |a, b| Curve::from_polyline(vec![a, b]).unwrap();
    for (index, y) in [(0, 0.), (1, 1.)] {
        let rim = ring(y);
        let start = rim.evaluate(rim.domain()[0]).unwrap().point;
        model.vertices[index].point = [start[0], start[1], start[2]];
        model.edges[index].curve = rim;
    }
    model.edges[2].curve = line(model.vertices[0].point.to_vec(), model.vertices[1].point.to_vec());
    model.faces[0].surface = tube.clone();
    let square = [[0., 0.], [0., 1.], [1., 1.], [1., 0.]];
    for (index, coedge) in model.loops[0].coedges.iter_mut().enumerate() {
        coedge.pcurve = line(square[(index + 1) % 4].to_vec(), square[index].to_vec());
        coedge.reversed = !coedge.reversed;
    }
    model.loops[0].coedges.reverse();
    model.shells[0].faces[0].reversed = true;
    for (face, y) in [(1, 0.), (2, 1.)] {
        let cap = &mut model.faces[face].surface;
        cap.knots_u = vec![0., 0., 2., 2.];
        cap.control_points = [0., 2.].map(|x| [-1., 1.].map(|v| vec![x, y, -v]).to_vec()).to_vec();
        let rim = ring(y);
        model.loops[face].coedges[0].pcurve = Curve {
            control_points: rim.control_points.iter().map(|p| vec![p[0], -p[2]]).collect(),
            ..rim
        };
    }
    model.rebuild_topology_ids();
    model
}

fn add_square_tube_pocket(model: &mut brep_core::Model, axial: [f64; 2]) {
    use brep_core::FaceUse;
    use nurbs_core::curve::Curve;

    let pocket = brep_core::cuboid([axial[0], 0.03125, 0.], [axial[1], 0.09375, 0.0625]).unwrap();
    let opening = pocket.faces.iter().position(|face| {
        face.surface.control_points.iter().flatten().all(|p| p[2] == 0.)
    }).unwrap();
    let opening_loop = pocket.faces[opening].outer;
    let pocket = brep_core::transform::affine(&pocket, [
        [0., 4., 1., 0.],
        [1., 0., 0., 0.],
        [0., 4., -1., 0.],
        [0., 0., 0., 1.],
    ]).unwrap();
    let vertex_offset = model.vertices.len();
    let edge_offset = model.edges.len();
    let loop_offset = model.loops.len();
    model.vertices.extend(pocket.vertices.iter().cloned());
    model.edges.extend(pocket.edges.iter().cloned().map(|mut edge| {
        edge.vertices = edge.vertices.map(|id| id + vertex_offset);
        edge
    }));
    for (id, source) in pocket.loops.iter().enumerate() {
        let mut wire = source.clone();
        for coedge in &mut wire.coedges {
            coedge.edge += edge_offset;
        }
        if id == opening_loop {
            // The wall face uses the opposite shell orientation from its UV chart.
            // Along this diagonal wall, v advances by (dx + dz) / 8.
            // Keep a continuous lift through the actual seam of this fixture.
            let [seam_x, _, seam_z] = model.vertices[0].point;
            let uv = |id: usize| {
                let [x, y, z] = model.vertices[id].point;
                vec![y, ((x - seam_x) + (z - seam_z)) / 8.]
            };
            for coedge in &mut wire.coedges {
                let [a, b] = model.edges[coedge.edge].vertices;
                let (a, b) = if coedge.reversed { (b, a) } else { (a, b) };
                coedge.pcurve = Curve::from_polyline(vec![uv(a), uv(b)]).unwrap();
            }
        }
        model.loops.push(wire);
    }
    model.faces[0].holes.push(loop_offset + opening_loop);
    for use_ in &pocket.shells[0].faces {
        if use_.face == opening {
            continue;
        }
        let mut face = pocket.faces[use_.face].clone();
        face.outer += loop_offset;
        let id = model.faces.len();
        model.faces.push(face);
        model.shells[0].faces.push(FaceUse { face: id, reversed: !use_.reversed });
    }
    model.rebuild_topology_ids();
}

#[test]
fn lifted_winding_classifies_a_face_crossing_the_periodic_seam_twice() {
    use brep_core::root_model::{
        QualifiedRootLoopWinding as W, QualifiedRootPeriodicUvClosure, RootFaceContour,
    };

    // A square tube with its seam at x=z=0. The patch runs from native
    // v=7/8 through v=0 to v=1/8, between u=1/4 and u=3/4.
    let tube = periodic_square_wall();
    let plane = |axis: usize, value| {
        let mut surface = sheet(0., 0.);
        for (i, row) in surface.control_points.iter_mut().enumerate() {
            for (j, p) in row.iter_mut().enumerate() {
                p[axis] = value;
                p[1 - axis] = -1. + 4. * i as f64;
                p[2] = -2. + 4. * j as f64;
                if axis == 1 {
                    p[1] += 0.375 * p[2];
                }
            }
        }
        surface
    };
    let make_contour = |bounds: [f64; 2], width: f64, rotation: usize, cut: bool| {
        let sides = bounds.map(|u| plane(1, u));
        let cap = plane(0, width);
        let seam = plane(0, 0.);
        let graph = |other: &Surface, span, axis, domain| {
            let sources = ss::FiberSources::new(&tube, other).unwrap();
            let ideal = ss::qualify_original_ss_ideal(&sources, [1, span, 1, 1], Default::default()).unwrap();
            let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
            let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
            let fiber = ss::qualify_deflated_ss_fiber(&system, domain, axis, Default::default()).unwrap();
            let report = format!("{:?}", fiber.report());
            Arc::new(ss::OriginalSsRootCurve::from_deflated(
                fiber.into_fiber().unwrap_or_else(|| panic!("{report}")),
            ))
        };
        let horizontal = sides.each_ref().map(|side| [1, 4].map(|span| {
            graph(side, span, ss::FiberAxis::FirstV, [[0.02, 0.98], if span == 1 { [0., 0.5] } else { [0.5, 1.] }, [0.2, 0.6], [0.2, 0.8]])
        }));
        let vertical = [1, 4].map(|span| {
            graph(&cap, span, ss::FiberAxis::FirstU, [[0.02, 0.98], [0.1, 0.9], [0.2, 0.6], [0.2, 0.8]])
        });
        let witness = |curve: &Arc<ss::OriginalSsRootCurve>, parameter, other: &Surface| {
            Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(
                candidate(curve, other),
                Arc::new(ss::OriginalSsRootPoint::new(curve.clone(), parameter).unwrap()),
                Default::default(),
            ).unwrap())
        };
        let port = |witness: &Arc<ss::QualifiedSsThirdSurfacePoint>,
                    graph: &Arc<ss::OriginalSsRootCurve>, role, phase| {
            ss::bind_original_ss_third_port_with_phase(
                witness.clone(), graph.clone(), [0, role], [0, phase, 0, 0], Default::default(),
            ).unwrap()
        };

        let seams = horizontal.each_ref().map(|graphs| witness(&graphs[0], 0., &seam));
        let corners = horizontal.each_ref().map(|graphs| [witness(&graphs[0], width, &cap), witness(&graphs[1], 1. - width, &cap)]);
        let edge = |start, end| ss::OriginalSsRootEdge::new(start, end).unwrap();
        let [low, high] = &horizontal;
        let [bottom, top] = &corners;
        let mut edges = vec![
            edge(port(&seams[0], &low[0], 1, 0), port(&bottom[0], &low[0], 1, 0)),
            edge(port(&bottom[0], &vertical[0], 2, 0), port(&top[0], &vertical[0], 2, 0)),
            edge(port(&top[0], &high[0], 1, 0), port(&seams[1], &high[0], 1, 0)),
            edge(port(&seams[1], &high[1], 1, 1), port(&top[1], &high[1], 1, 0)),
            edge(port(&top[1], &vertical[1], 2, 0), port(&bottom[1], &vertical[1], 2, 0)),
            edge(port(&bottom[1], &low[1], 1, 0), port(&seams[0], &low[1], 1, 1)),
        ];
        let chord = if cut {
            let cut_plane = plane(0, width * 0.5);
            let graph = graph(&cut_plane, 1, ss::FiberAxis::FirstU,
                [[0.02, 0.98], [0.1, 0.9], [0.2, 0.6], [0.2, 0.8]]);
            let lower = witness(&low[0], width * 0.5, &cut_plane);
            let upper = witness(&high[0], width * 0.5, &cut_plane);
            let a = port(&lower, &low[0], 1, 0);
            let b = port(&upper, &high[0], 1, 0);
            edges.splice(2..3, [
                edge(edges[2].start().clone(), b.clone()),
                edge(b, edges[2].end().clone()),
            ]);
            edges.splice(0..1, [
                edge(edges[0].start().clone(), a.clone()),
                edge(a, edges[0].end().clone()),
            ]);
            Some(edge(port(&lower, &graph, 2, 0), port(&upper, &graph, 2, 0)))
        } else {
            None
        };
        edges.rotate_left(rotation);
        let supports = vec![0; edges.len()];
        (RootFaceContour { wire: ss::OriginalSsRootWire::new(edges).unwrap(), supports }, chord)
    };
    let (cut_contour, chord) = make_contour([0.25, 0.75], 0.5, 0, true);
    let cut_hole = make_contour([0.375, 0.625], 0.1875, 3, false).0;
    let cut_source = Arc::new(RootBrep::periodic_face_contours(
        tube.clone(), cut_contour, vec![cut_hole], 1e-7,
    ).unwrap());
    let qualified = brep_core::root_model::QualifiedRootPeriodicChordSplit::qualify(
        cut_source, 0, chord.unwrap(), 0, Default::default(), Default::default(),
    ).unwrap();
    assert!(qualified.boundary().entries() > 0);
    assert_eq!(qualified.hole_assignment().sides(), &[true]);
    qualified.reverify().unwrap();
    let split = qualified.split();
    assert!(split.output().topology().faces[0].holes.is_empty());
    assert_eq!(split.output().topology().faces[1].holes.len(), 1);
    let cut_closure = QualifiedRootPeriodicUvClosure::qualify(split.output().clone(), 16).unwrap();
    assert_eq!(cut_closure.loops().len(), 3);
    assert!(cut_closure.loops().iter().all(|lift| lift.winding == [0, 0]));
    assert!(cut_closure.loops().iter().any(|lift| lift.coedge_offsets.iter().any(|&offset| offset != [0, 0])));
    let mixed = brep_core::mixed_root_model::MixedBrep::from_root(split.output()).unwrap();
    let flux = [0, 1].map(|face| mixed.signed_trim_face_flux(
        face, 1e-8, brep_core::mixed_root_model::RootBoundaryVolumeLimits {
            axis: 2, origin: 0., absolute_error: 0.02, arc_subdivisions: 32,
            winding_queries: 4096, ..Default::default()
        },
    ).unwrap());
    assert!(flux.iter().all(|proof| proof.accuracy_proven), "{flux:?}");
    let [a, b] = flux.map(|proof| proof.signed_bounds.unwrap());
    let expected = -0.5 * 0.5_f64.powi(2) + 0.25 * 0.1875_f64.powi(2);
    assert!(a[0] + b[0] <= expected && expected <= a[1] + b[1], "{a:?} + {b:?}");

    // Two disjoint implicit holes share a rational periodic outer contour.
    use brep_core::mixed_root_model::{MixedBrep, MixedEdge, MixedPcurve, MixedVertex};
    use nurbs_core::{curve::Curve, surface::Axis};
    let holes = RootBrep::periodic_face_contours(
        tube.clone(),
        make_contour([0.25, 0.375], 0.5, 0, false).0,
        vec![make_contour([0.625, 0.75], 0.5, 3, false).0],
        1e-7,
    ).unwrap();
    let mut topology = MixedBrep::from_root(&holes).unwrap().topology().clone();
    let vertex = topology.vertices.len();
    topology.vertices.extend([0., 1.].map(|y| brep_topology::Vertex {
        point: MixedVertex::Rational([0., y, 0.]),
    }));
    let edge = topology.edges.len();
    let line = |a, b| Curve::from_polyline(vec![a, b]).unwrap();
    topology.edges.extend([
        (line(vec![0., 0., 0.], vec![0., 1., 0.]), [vertex, vertex + 1]),
        (tube.iso(Axis::U, 1.).unwrap(), [vertex + 1; 2]),
        (tube.iso(Axis::U, 0.).unwrap(), [vertex; 2]),
    ].map(|(curve, vertices)| brep_topology::Edge {
        curve: MixedEdge::Rational(curve), vertices, degenerate: false,
    }));
    let outer = topology.loops.len();
    topology.loops.push(brep_topology::Loop {
        coedges: [
            (edge, false, [0., 0.], [1., 0.]),
            (edge + 1, false, [1., 0.], [1., 1.]),
            (edge, true, [1., 1.], [0., 1.]),
            (edge + 2, true, [0., 1.], [0., 0.]),
        ].map(|(id, reversed, a, b)| brep_topology::Coedge::new(
            id, reversed, MixedPcurve::Rational(line(a.to_vec(), b.to_vec())),
        )).to_vec(),
    });
    let old_outer = std::mem::replace(&mut topology.faces[0].outer, outer);
    topology.faces[0].holes.insert(0, old_outer);
    let face = MixedBrep::from_topology(topology).unwrap();
    let proof = face.signed_trim_face_flux(0, 1e-8, brep_core::mixed_root_model::RootBoundaryVolumeLimits {
        axis: 2, origin: 0., absolute_error: 0.02, arc_subdivisions: 32,
        winding_queries: 4096, cells: 32768, spans: 131072, ..Default::default()
    }).unwrap();
    let [lo, hi] = proof.signed_bounds.unwrap();
    let one_cutout = -2. + 0.125 * 0.5_f64.powi(2);
    let expected = -2. + 2. * 0.125 * 0.5_f64.powi(2);
    assert!(proof.accuracy_proven && lo <= expected && expected <= hi, "{proof:?}");
    assert!(lo > one_cutout, "{proof:?}");
    for (child, u, v) in [(0, 0.5, 0.09375), (1, 0.5, 0.90625)] {
        let proof = brep_core::root_model::QualifiedRootPeriodicFacePoint::qualify(
            split.output().clone(), child, [u, v], Default::default(),
        ).unwrap();
        assert_eq!(proof.region(), &brep_core::root_model::RootFaceRegion::InsideSupport);
    }
    let selection = qualified.select_child(
        [[0.49, 0.51], [0.90, 0.91]], Default::default(),
    ).unwrap();
    let solid = brep_core::closed_solid::qualify(
        brep_core::cuboid([0.25, 0.25, -0.5], [0.5, 0.75, -0.25]).unwrap(),
        solid_policy::policy(),
    ).unwrap().into_solid().unwrap();
    let directions = [[1., 0.317, 0.173], [0.239, 1., 0.419], [0.137, 0.283, 1.]];
    use brep_core::root_model::QualifiedRootPeriodicChildMaterial;
    let whole = QualifiedRootPeriodicChildMaterial::qualify(
        qualified.clone(), 0, &solid, &directions, Default::default(), Default::default(),
    ).unwrap();
    assert!(!whole.inside());
    use brep_core::closed_solid::{BooleanFaceDisposition as D, BooleanMaterialOp as Op, BooleanSourceSide as Side};
    assert_eq!(whole.boolean_disposition(Op::Union, Side::First), D::Keep);
    assert_eq!(whole.boolean_disposition(Op::Intersection, Side::First), D::Discard);
    let contribution = whole.boolean_contribution(Op::Union, Side::First).unwrap();
    assert_eq!(contribution.disposition(), D::Keep);
    assert_eq!(contribution.lineage().unwrap().face_map(), &[Some(0), None]);
    assert!(!contribution.patch().unwrap().topology().shells[0].faces[0].reversed);
    let discarded = whole.boolean_contribution(Op::Intersection, Side::First).unwrap();
    assert!(discarded.patch().is_none());
    use brep_core::root_model::{QualifiedRootShellPositiveFlux, RootShellFluxLimits};
    let flux = RootShellFluxLimits {
        axis: 2,
        origin: 0.,
        max_cells: 32,
        max_spans: 32,
        max_depth: 2,
        winding: Default::default(),
    };
    let empty = QualifiedRootShellPositiveFlux::from_boolean_contributions(
        &[discarded.clone()], 1e-7, 32, vec![], 128, flux,
    ).unwrap_err();
    assert!(empty.to_string().contains("no retained shell faces"));
    assert!(QualifiedRootShellPositiveFlux::assemble_boolean_selection(
        std::slice::from_ref(&discarded), 1e-7, 32, vec![], 128, flux,
    ).unwrap().is_none());
    assert!(QualifiedRootShellPositiveFlux::assemble_boolean_selection(
        &[], 1e-7, 32, vec![], 128, flux,
    ).is_err());
    // A retained patch from a real Boolean classification still has open
    // edges. Discarding its sibling must not turn it into a closed shell.
    assert!(QualifiedRootShellPositiveFlux::assemble_boolean_selection(
        &[discarded, contribution], 1e-7, 32, vec![], 128, flux,
    ).is_err());

    let enclosing = brep_core::closed_solid::qualify(
        brep_core::cuboid([-1.; 3], [3.; 3]).unwrap(), solid_policy::policy(),
    ).unwrap().into_solid().unwrap();
    let enclosed = QualifiedRootPeriodicChildMaterial::qualify(
        qualified.clone(), 0, &enclosing, &directions, Default::default(), Default::default(),
    ).unwrap();
    let reversed = enclosed.boolean_contribution(Op::Difference, Side::Second).unwrap();
    assert_eq!(reversed.disposition(), D::Reverse);
    assert!(reversed.patch().unwrap().topology().shells[0].faces[0].reversed);
    assert_eq!(Op::Difference.face_disposition(Side::Second, true), D::Reverse);
    assert_eq!(Op::Xor.face_disposition(Side::First, true), D::Reverse);
    let both = qualified.boolean_contributions(
        &enclosing, &directions, Default::default(), Default::default(),
        Op::Difference, Side::Second,
    ).unwrap();
    for (child, contribution) in both.iter().enumerate() {
        assert_eq!(contribution.disposition(), D::Reverse);
        let lineage = contribution.lineage().unwrap();
        assert_eq!(lineage.face_map()[child], Some(0));
        let topology = contribution.patch().unwrap().topology();
        assert!(topology.shells[0].faces[0].reversed);
        assert_eq!(topology.faces[0].holes.len(), child);
    }

    assert!(!whole.boxes().is_empty());
    assert!(QualifiedRootPeriodicChildMaterial::qualify(
        qualified.clone(), 1, &solid, &directions, Default::default(), Default::default(),
    ).is_err());
    assert!(qualified.boolean_contributions(
        &solid, &directions, Default::default(), Default::default(),
        Op::Union, Side::First,
    ).is_err());
    let corner_body = brep_core::closed_solid::qualify(
        brep_core::cuboid([0.46, 0.35, 0.46], [0.51, 0.37, 0.51]).unwrap(),
        solid_policy::policy(),
    ).unwrap().into_solid().unwrap();
    let refined = QualifiedRootPeriodicChildMaterial::qualify(
        qualified.clone(), 0, &corner_body, &directions, Default::default(), Default::default(),
    ).unwrap();
    assert!(!refined.inside());
    assert!(refined.excluded_cells() > 0);
    let seed = selection.qualify_material_seed(&solid, &directions, Default::default()).unwrap();
    assert_eq!(seed.child(), 1);
    assert!(seed.material().inside());
    let opposite = qualified.select_child(
        [[0.49, 0.51], [0.09, 0.10]], Default::default(),
    ).unwrap();
    assert!(!opposite.qualify_material_seed(&solid, &directions, Default::default())
        .unwrap().material().inside());
    assert_eq!(selection.child(), 1);
    let retained = selection.retention();
    assert_eq!(retained.face_map(), &[None, Some(0)]);
    assert_eq!(retained.output().topology().faces[0].holes.len(), 1);
    selection.reverify().unwrap();
    assert_eq!(selection.trim().unwrap().face_map(), retained.face_map());
    assert!(qualified.retain_child_containing(
        [[0.49, 0.51], [0.06, 0.07]], Default::default(),
    ).is_err());
    let (contour, _) = make_contour([0.25, 0.75], 0.5, 0, false);
    let stock = brep_core::closed_solid::qualify(square_tube(&tube), solid_policy::policy())
        .unwrap().into_solid().expect("closed periodic square tube");
    let cut = brep_core::mixed_root_model::split_closed_contour_candidate(
        &stock, 0, &contour.wire, 0, [0.5, 0.], Default::default(),
    ).unwrap();
    cut.reverify().unwrap();
    assert!(cut.model().topology().boundary_edges().is_empty());
    use nurbs_core::trim_domain::Location;
    for v in [[0.03125; 2], [0.96875; 2], [0.99, 1.01]] {
        let region = cut.classify_rectangle([[0.49, 0.51], v], Default::default()).unwrap();
        assert_eq!(region.inside_piece(), Location::Inside);
        assert_eq!(region.outside_piece(), Location::Outside);
        region.reverify().unwrap();
    }
    let mut pocket_stock = square_tube(&tube);
    add_square_tube_pocket(&mut pocket_stock, [0.4375, 0.625]);
    let mut policy = solid_policy::policy();
    policy.geometry.boundary.contacts.cells_per_pair = 128;
    let admission = brep_core::closed_solid::qualify(pocket_stock, policy).unwrap();
    let boundary = &admission.geometry().boundary;
    let stock = admission.solid().unwrap_or_else(|| panic!("Pocket contact proof: {:?}",
        boundary.intersections.pairs.pairs.iter().map(|pair| (pair.faces, pair.reason)).collect::<Vec<_>>()));
    let inherited = stock.model().faces[0].holes[0];
    let cut = brep_core::mixed_root_model::split_closed_contour_candidate(
        stock, 0, &contour.wire, 0, [0.5, 0.], Default::default(),
    ).unwrap();
    assert_eq!(cut.inside_inherited_holes(), &[inherited]);
    assert!(cut.model().topology().boundary_edges().is_empty());
    cut.reverify().unwrap();
    let in_pocket = cut.classify_rectangle(
        [[0.45, 0.55], [0.046875, 0.078125]], Default::default(),
    ).unwrap();
    assert_eq!(in_pocket.source_location(), Location::Outside);
    assert_eq!(in_pocket.inside_piece(), Location::Outside);
    let crossing = cut.classify_rectangle(
        [[0.49, 0.51], [0.99, 1.01]], Default::default(),
    ).unwrap();
    assert_eq!(crossing.inside_piece(), Location::Inside);
    crossing.reverify().unwrap();
    let (crossed, _) = make_contour([0.375, 0.75], 0.5, 0, false);
    let events = brep_core::mixed_root_model::discover_iso_rim_events(
        stock, 0, &crossed.wire, 0, Default::default(),
    ).unwrap();
    assert_eq!(events.len(), 2);
    assert_ne!(events[0].rim_edge, events[1].rim_edge);
    assert_eq!(events[0].contour_edge, events[1].contour_edge);
    let branch = &crossed.wire.edges()[events[0].contour_edge];
    if branch.forward() {
        assert!(events[0].contour_clock()[1] < events[1].contour_clock()[0]);
    } else {
        assert!(events[1].contour_clock()[1] < events[0].contour_clock()[0]);
    }
    for event in &events {
        assert!(stock.model().loops[inherited].coedges.iter().any(|c| c.edge == event.rim_edge));
        event.witness.reverify().unwrap();
    }
    let (split, lineage) = brep_core::mixed_root_model::split_ss_wire_at_iso_rims(
        stock, 0, &crossed.wire, 0, Default::default(),
    ).unwrap();
    assert_eq!(split.edges().len(), crossed.wire.edges().len() + 2);
    assert_eq!(lineage.len(), 2);
    for (index, event) in lineage {
        let incoming = &split.edges()[index];
        let outgoing = &split.edges()[index + 1];
        assert!(incoming.end().point().same_selector(event.witness.point()));
        assert!(outgoing.start().point().same_selector(event.witness.point()));
        assert_eq!(incoming.end().parameter_bounds(), event.contour_clock());
        let [lo, hi] = event.rim_pcurve_clock();
        let q = |x| num_rational::BigRational::from_float(x).unwrap();
        assert!(q(0.) < *lo && lo <= hi && *hi < q(1.));
    }
    let phases = |wire: &ss::OriginalSsRootWire| wire.edges().iter()
        .flat_map(|edge| [edge.start().phase(), edge.end().phase()])
        .filter(|&phase| phase != [0; 4]).collect::<Vec<_>>();
    assert_eq!(phases(&split), phases(&crossed.wire));
    let seam_edge = crossed.wire.edges().iter().find(|edge|
        edge.start().phase() != [0; 4] || edge.end().phase() != [0; 4]
    ).unwrap();
    let [lo, hi] = seam_edge.parameter_bounds();
    use num_traits::ToPrimitive;
    let clock = (lo.to_f64().unwrap() + hi.to_f64().unwrap()) * 0.5;
    let point = Arc::new(ss::OriginalSsRootPoint::new(seam_edge.curve().clone(), clock).unwrap());
    let port = ss::bind_original_ss_port(point, seam_edge.curve().clone(), [0; 4], Default::default()).unwrap();
    let seam_partition = ss::QualifiedOriginalSsEdgePartition::qualify(
        seam_edge.clone(), vec![port], Default::default(),
    ).unwrap();
    assert_eq!(seam_partition.pieces()[0].start().phase(), seam_edge.start().phase());
    assert_eq!(seam_partition.pieces()[1].end().phase(), seam_edge.end().phase());
    seam_partition.reverify().unwrap();
    split.reverify().unwrap();
    let paired = brep_core::mixed_root_model::split_iso_rims_and_ss_wire(
        stock, 0, &crossed.wire, 0, Default::default(),
    ).unwrap();
    let rims = paired.rims;
    for (index, event) in &paired.contour_events {
        let rim = rims.iter().find(|rim| rim.edge == event.rim_edge).unwrap();
        assert!(Arc::ptr_eq(&rim.events[0].witness, &event.witness));
        assert!(paired.wire.edges()[*index].end().point().same_selector(event.witness.point()));
    }
    assert_eq!(rims.len(), 2);
    for rim in rims {
        assert_eq!(rim.events.len(), 1);
        let [a, b] = rim.fragments.as_slice() else { panic!("Expected two rim fragments") };
        assert_eq!(a.events, [None, Some(0)]);
        assert_eq!(b.events, [Some(0), None]);
        assert_eq!(a.world_clocks[1], b.world_clocks[0]);
        assert_eq!(a.uses.len(), 2);
        for (left, right) in a.uses.iter().zip(&b.uses) {
            assert_eq!(left.pcurve_clocks[1], right.pcurve_clocks[0]);
            if stock.model().faces[0].holes.contains(&left.wire) {
                assert_eq!(&left.pcurve_clocks[1], rim.events[0].rim_pcurve_clock());
            }
        }
    }
    let inserted = brep_core::mixed_root_model::insert_iso_rim_fragments(
        stock, 0, &crossed.wire, 0, Default::default(),
    ).unwrap();
    let topology = inserted.model.topology();
    assert_eq!(topology.vertices.len(), stock.model().vertices.len() + 2);
    assert_eq!(topology.edges.len(), stock.model().edges.len() + 2);
    assert_eq!(topology.euler_characteristic(), stock.model().euler_characteristic());
    assert!(topology.boundary_edges().is_empty());
    for (&vertex, (_, event)) in inserted.event_vertices.iter().zip(&inserted.split.contour_events) {
        let MixedVertex::Root(selector) = &topology.vertices[vertex].point else { panic!("Missing exact rim vertex") };
        assert!(selector.same_selector(event.witness.point()));
    }
    for (id, edge) in topology.edges.iter().enumerate() {
        let MixedEdge::RestrictedRim(rim) = &edge.curve else { continue };
        assert_eq!(rim.carrier(), &stock.model().edges[rim.source_edge()].curve);
        let uses = topology.loops.iter().flat_map(|wire| &wire.coedges)
            .filter(|coedge| coedge.edge == id).collect::<Vec<_>>();
        assert_eq!(uses.len(), 2);
        assert!(uses.iter().all(|use_| matches!(use_.pcurve, MixedPcurve::RestrictedRim(_))));
    }
    let split_hole = brep_core::mixed_root_model::split_contour_crossing_iso_hole(
        stock, 0, &crossed.wire, 0, [0.5, 0.], Default::default(),
    ).unwrap();
    let cut_topology = split_hole.model.topology();
    assert!(cut_topology.boundary_edges().is_empty());
    assert_eq!(cut_topology.euler_characteristic(), stock.model().euler_characteristic());
    assert_eq!(cut_topology.faces.len(), stock.model().faces.len() + 1);
    let inner = &cut_topology.loops[cut_topology.faces[split_hole.inside_face].outer];
    let outer = &cut_topology.loops[inherited];
    let is_rim = |coedge: &brep_topology::Coedge<MixedPcurve>| matches!(coedge.pcurve, MixedPcurve::RestrictedRim(_));
    assert!(inner.coedges.iter().any(is_rim) && outer.coedges.iter().any(is_rim));
    let root_edges = |wire: &brep_topology::Loop<MixedPcurve>| {
        wire.coedges.iter().filter_map(|c| matches!(c.pcurve, MixedPcurve::Root(_))
            .then_some((c.edge, c.reversed))).collect::<std::collections::BTreeMap<_, _>>()
    };
    let inside_edges = root_edges(inner);
    let outside_edges = root_edges(outer);
    assert_eq!(inside_edges.len(), crossed.wire.edges().len() + 1);
    assert_eq!(inside_edges.len(), outside_edges.len());
    for (id, reversed) in inside_edges {
        assert_eq!(outside_edges[&id], !reversed);
    }
    let mut two_pocket_stock = stock.model().clone();
    add_square_tube_pocket(&mut two_pocket_stock, [0.8125, 0.9375]);
    let two_pocket_stock = brep_core::closed_solid::qualify(two_pocket_stock, policy)
        .unwrap().into_solid().expect("Two disjoint pockets should qualify");
    let both = brep_core::mixed_root_model::split_closed_contour_candidate(
        &two_pocket_stock, 0, &crossed.wire, 0, [0.5, 0.], Default::default(),
    ).unwrap();
    both.reverify().unwrap();
    let across = both.classify_rectangle([[0.49, 0.51], [0.99, 1.01]], Default::default()).unwrap();
    assert_eq!(across.inside_piece(), Location::Inside);
    across.reverify().unwrap();
    let pocket = both.classify_rectangle([[0.5; 2], [0.0625; 2]], Default::default()).unwrap();
    assert_eq!(pocket.source_location(), Location::Outside);
    assert_eq!(pocket.inside_piece(), Location::Outside);
    assert_eq!(pocket.outside_piece(), Location::Outside);
    let exterior = both.classify_rectangle([[0.125; 2], [0.5; 2]], Default::default()).unwrap();
    assert_eq!(exterior.outside_piece(), Location::Inside);
    let flux_limits = brep_core::mixed_root_model::RootBoundaryVolumeLimits {
        axis: 0, absolute_error: 0.12, cells: 24000, spans: 48000,
        winding_queries: 24000, ..Default::default()
    };
    let inside_flux = both.signed_child_flux(both.inside_face(), flux_limits).unwrap();
    let outside_flux = both.signed_child_flux(0, flux_limits).unwrap();
    for (report, expected) in [(inside_flux, 21. / 256.), (outside_flux, -538. / 256.)] {
        assert!(report.accuracy_proven, "{report:?}");
        let [lo, hi] = report.signed_bounds.unwrap();
        assert!((lo..=hi).contains(&expected), "{report:?} misses {expected}");
    }
    let shell = both.signed_refined_shell_volume(
        brep_core::mixed_root_model::RootBoundaryVolumeLimits {
            axis: 1, absolute_error: 0.06, cells: 24000, spans: 48000,
            winding_queries: 24000, ..Default::default()
        },
    ).unwrap();
    assert!(shell.accuracy_proven, "{shell:?}");
    let [lo, hi] = shell.signed_bounds.unwrap();
    assert!(lo > 0. && (lo..=hi).contains(&(1019. / 512.)), "{shell:?}");
    for (point, expected, crossing_face) in [
        ([1., 0.6875, 0.25], true, Some(both.inside_face())),
        ([1., 0.125, 0.25], true, Some(both.source_face())),
        ([0.28125, 0.5, 0.21875], false, None),
        ([-0.125, 0.6875, 0.25], false, None),
    ] {
        let proof = both.classify_refined_shell_point(
            point, &[[-1., 0., 0.]], Default::default(),
        ).unwrap();
        assert_eq!(proof.parity, Some(expected), "{point:?}: {proof:?}");
        if let Some(face) = crossing_face {
            assert!(proof.winding_queries > 0);
            let shell = &both.model().topology().shells[0];
            let crossing = &proof.attempts.last().unwrap().crossings;
            assert_eq!(crossing.len(), 1);
            assert_eq!(shell.faces[crossing[0].face].face, face);
        }
    }
    let other = brep_core::closed_solid::qualify(
        brep_core::cuboid([4.; 3], [5.; 3]).unwrap(), solid_policy::policy(),
    ).unwrap().into_solid().unwrap();
    let other = MixedBrep::from_closed_solid(&other).unwrap();
    let transfer = other.concatenate(both.model()).unwrap();
    let mapped = both.bind_refined_shell(transfer.model(), transfer.sources()[1]).unwrap();
    assert_eq!(mapped.shell(), 1);
    let proof = mapped.classify_point([1., 0.6875, 0.25], &[[-1., 0., 0.]], Default::default()).unwrap();
    assert_eq!(proof.parity, Some(true));
    let crossing = &proof.attempts.last().unwrap().crossings[0];
    assert_eq!(
        transfer.model().topology().shells[mapped.shell()].faces[crossing.face].face,
        transfer.sources()[1].face(both.inside_face()).unwrap(),
    );
    assert!(both.bind_refined_shell(transfer.model(), transfer.sources()[0]).is_err());
    assert!(both.bind_refined_shell(both.model(), transfer.sources()[1]).is_err());
    let mapped_volume = mapped.signed_volume(
        brep_core::mixed_root_model::RootBoundaryVolumeLimits {
            axis: 1, absolute_error: 0.06, cells: 24000, spans: 48000,
            winding_queries: 24000, ..Default::default()
        },
    ).unwrap();
    assert_eq!(mapped_volume, shell);
    let both_topology = both.model().topology();
    assert!(both_topology.boundary_edges().is_empty());
    assert_eq!(both_topology.euler_characteristic(), two_pocket_stock.model().euler_characteristic());
    assert_eq!(both_topology.faces[0].holes.len(), 1);
    let inner = &both_topology.loops[both_topology.faces[both.inside_face()].outer];
    let outer = &both_topology.loops[both_topology.faces[0].holes[0]];
    let inside_edges = root_edges(inner);
    assert_eq!(inside_edges.len(), crossed.wire.edges().len() + 2);
    let outside_edges = root_edges(outer);
    assert_eq!(outside_edges.len(), inside_edges.len());
    for (id, reversed) in inside_edges {
        assert_eq!(outside_edges[&id], !reversed);
    }
    let hole = make_contour([0.375, 0.625], 0.25, 3, false).0;
    let nested = make_contour([0.4375, 0.5625], 0.1875, 0, false).0;
    let sample_edge = nested.wire.edges()[0].clone();
    let invalid = Arc::new(RootBrep::periodic_face_contours(
        tube.clone(), contour.clone(), vec![hole.clone(), nested], 1e-7,
    ).unwrap());
    let error = brep_core::root_model::QualifiedRootFaceRegion::qualify_lifted_auto(
        invalid, 0, [[0.5; 2], [0.; 2]], Default::default(),
    ).unwrap_err();
    assert!(error.to_string().contains("inside another hole"), "{error}");
    // The wider hole begins inside the first hole's axial interval and
    // ends beyond it. Its lower boundary intersects both periodic shores
    // of the first hole, whose lift starts from the opposite direction.
    let crossing = make_contour([0.5, 0.6875], 0.375, 0, false).0;
    let crossing_face = Arc::new(RootBrep::periodic_face_contours(
        tube.clone(), contour.clone(), vec![hole.clone(), crossing], 1e-7,
    ).unwrap());
    let error = brep_core::root_model::QualifiedRootPeriodicFace::qualify(
        crossing_face, 0, Default::default(),
    ).unwrap_err();
    assert!(error.to_string().contains("Lifted hole"), "{error}");
    let face = Arc::new(RootBrep::periodic_face_contours(tube, contour, vec![hole], 1e-7).unwrap());
    face.audit_face_trim_arc_separation(0, Default::default()).unwrap();
    assert!(face.audit_face_trim_arc_separation(
        0, ss::OriginalSsCurveLimits { interval_operations: 0, ..Default::default() },
    ).is_err());
    let closure = QualifiedRootPeriodicUvClosure::qualify(face.clone(), 12).unwrap();
    assert_eq!(closure.loops()[0].winding, [0, 0]);
    assert_eq!(closure.loops()[0].coedge_offsets, [[0, 0], [0, 0], [0, 0], [0, -1], [0, -1], [0, -1]]);
    let inside = W::qualify_lifted(face.clone(), 0, 0, [[0.49, 0.51], [-0.02, 0.02]], Default::default()).unwrap();
    assert_eq!(inside.winding(), -1);
    inside.reverify().unwrap();
    assert_eq!(W::qualify_lifted(face.clone(), 0, 0, [[0.1; 2], [0.; 2]], Default::default()).unwrap().winding(), 0);
    use brep_core::root_model::{QualifiedRootFaceRegion, RootFaceRegion};
    let classify = |u, offsets| QualifiedRootFaceRegion::qualify_lifted(
        face.clone(), 0, [[u; 2], [0.; 2]], offsets, Default::default(),
    );
    let excluded = classify(0.5, vec![[0, -1]]).unwrap();
    assert_eq!(excluded.region(), &RootFaceRegion::ExcludedByHoles(vec![0]));
    excluded.reverify().unwrap();
    assert!(W::qualify_lifted(
        face.clone(), 0, 0, [[0.28125, 0.71875], [-0.0625, 0.0625]],
        ss::OriginalSsWindingLimits { max_segments: 64, ..Default::default() },
    ).is_err());
    let automatic = QualifiedRootFaceRegion::qualify_lifted_auto(
        face.clone(), 0, [[0.5; 2], [0.; 2]], Default::default(),
    ).unwrap();
    assert_eq!(automatic.hole_offsets(), Some([[0, -1]].as_slice()));
    assert_eq!(automatic.region(), excluded.region());
    automatic.reverify().unwrap();
    use brep_core::root_model::QualifiedRootPeriodicFacePoint as PeriodicPoint;
    let native = PeriodicPoint::qualify(face.clone(), 0, [0.5, 0.96875], Default::default()).unwrap();
    assert_eq!(native.image_offset(), Some([0, -1]));
    assert_eq!(native.region(), &RootFaceRegion::ExcludedByHoles(vec![0]));
    native.reverify().unwrap();
    let domain = Arc::new(brep_core::root_model::QualifiedRootPeriodicFace::qualify(
        face.clone(), 0, Default::default(),
    ).unwrap());
    use brep_core::root_model::QualifiedRootPeriodicFaceEdge;
    let classified = QualifiedRootPeriodicFaceEdge::qualify(domain.clone(), sample_edge.clone(), 0, 32).unwrap();
    assert_eq!(classified.region(), &RootFaceRegion::ExcludedByHoles(vec![0]));
    assert!(QualifiedRootPeriodicFaceEdge::qualify(domain.clone(), sample_edge, 1, 32).is_err());
    let across_seam = domain.classify_box([[0.49, 0.51], [0.99, 1.01]]).unwrap();
    assert_eq!(across_seam.region(), &RootFaceRegion::ExcludedByHoles(vec![0]));
    assert_eq!(across_seam.image_offset(), Some([0, -1]));
    assert!(domain.classify_box([[0.3, 0.5], [0.99, 1.01]]).is_err());
    assert!(domain.classify_box([[0.5; 2], [1., 0.]]).is_err());
    let support = domain.classify_point([0.28125, 0.96875]).unwrap();
    assert_eq!(support.region(), &RootFaceRegion::InsideSupport);
    let outside = domain.classify_point([0.5, 0.5]).unwrap();
    assert_eq!(outside.region(), &RootFaceRegion::OutsideOuter);
    assert_eq!(outside.image_offset(), None);

    assert_eq!(classify(0.3125, vec![[0, -1]]).unwrap().region(), &RootFaceRegion::InsideSupport);
    assert_eq!(classify(0.1, vec![[0, -1]]).unwrap().region(), &RootFaceRegion::OutsideOuter);
    assert!(classify(0.5, vec![[1, -1]]).is_err());
    assert!(classify(0.5, vec![]).is_err());
    assert!(W::qualify(face, 0, 0, [[0.5; 2], [0.; 2]], Default::default()).is_err());
}

#[test]
fn periodic_band_trims_away_a_proved_collapsed_shore() {
    use brep_core::root_model::{QualifiedRootShellPositiveFlux, RootPeriodicBandLimits, RootShellFluxLimits};
    use nurbs_core::ss_intersection as ss;

    let section = |height, rational_cap| {
        let seed = periodic_wire::section_at_height(height);
        let mut side = seed.source().first().clone();
        for row in &mut side.control_points {
            row[1][0] = 0.;
            row[1][1] = 0.;
        }
        let mut cap = seed.source().second().clone();
        if rational_cap {
            let first = cap.control_points[0].clone();
            let last = cap.control_points[1].clone();
            let middle = first.iter().zip(&last).map(|(a, b)| {
                a.iter().zip(b).map(|(a, b)| 0.75 * a + 0.25 * b).collect()
            }).collect();
            cap.degree_u = 2;
            let [lo, hi] = [cap.knots_u[1], cap.knots_u[2]];
            cap.knots_u = vec![lo, lo, lo, hi, hi, hi];
            cap.control_points = vec![first, middle, last];
            cap.weights = vec![vec![1.; 2], vec![2.; 2], vec![3.; 2]];
        }
        let pair = ss::FiberSources::new(&side, &cap).unwrap();
        ss::qualify_periodic_plane_ss(&pair, Default::default()).unwrap()
    };
    let lower = section(1., false);
    let upper = section(1.5, true);
    assert_eq!(upper.support_proof().collapsed_end, Some(1));

    let limits = RootPeriodicBandLimits {
        max_chart_attempts: 64,
        max_orientation_probes: 128,
        max_chart_spans: 8192,
        max_contact_cells: 4096,
        flux: RootShellFluxLimits {
            axis: 2, origin: 1., max_cells: 2048, max_spans: 8192, max_depth: 16,
            winding: Default::default(),
        },
    };
    let body = QualifiedRootShellPositiveFlux::qualify_periodic_band(
        [&lower, &upper], 1e-7, limits,
    ).unwrap();
    body.reverify().unwrap();
    assert!(body.report().cells < 64);
    let [lo, hi] = body.report().signed_bounds;
    let expected = 7. * std::f64::consts::PI / 96.;
    assert!(lo > 0. && lo <= expected && expected <= hi && hi - lo < 0.001, "[{lo}, {hi}]");
    let model = body.to_body().unwrap();
    assert_eq!(model.topology().bodies.len(), 1);
    assert_eq!(model.topology().faces.len(), 3);
    assert!(model.topology().boundary_edges().is_empty());
    assert!(model.topology().faces.iter().any(|face| &face.surface == upper.source().second()));
}

#[test]
fn periodic_stock_with_a_pocket_proves_exact_rim_agreement() {
    use cad_predicates::BezierIdentity;
    use nurbs_core::curve_surface_agreement;

    let tube = periodic_square_wall();
    let mut stock = square_tube(&tube);
    add_square_tube_pocket(&mut stock, [0.4375, 0.625]);
    let admission = brep_core::closed_solid::qualify(stock, solid_policy::policy()).unwrap();
    let boundary = &admission.geometry().boundary;
    assert!(boundary.agreement.all_equal);
    assert!(boundary.agreement.all_joins_exact);
    assert!(boundary.trim.all_valid);
    assert!(boundary.intersections.faces.all_faces_injective);
    let stock = admission.candidate();
    let wall = &stock.faces[0];
    let rim = &stock.loops[wall.holes[0]];
    let coedge = rim.coedges.iter().find(|c| c.pcurve.control_points[0][1] == c.pcurve.control_points[1][1]).unwrap();
    let edge = &stock.edges[coedge.edge].curve;
    let mut pcurve = coedge.pcurve.clone();
    for point in &mut pcurve.control_points {
        point[1] += 1.;
    }
    let check = |pcurve: &nurbs_core::curve::Curve| curve_surface_agreement::verify_exact(
        edge, pcurve, &wall.surface, coedge.reversed, 100_000,
    ).unwrap().unwrap().outcome;
    assert_eq!(check(&pcurve), BezierIdentity::Equal);
    for point in &mut pcurve.control_points {
        point[1] += 0.0078125;
    }
    assert_eq!(check(&pcurve), BezierIdentity::Different);
}

#[test]
fn an_original_pocket_rim_crosses_the_same_seam_as_the_ss_contour() {
    let ring = [[0.25, 0.25], [1., 1.], [2., 0.], [1., -1.], [0., 0.], [0.25, 0.25]];
    let mut tube = sheet(0., 0.);
    tube.periodic_v = true;
    tube.knots_v = vec![-0.0625, 0., 0.1875, 0.4375, 0.6875, 0.9375, 1., 1.1875];
    tube.control_points = [0., 1.].map(|y| ring.map(|[x, z]| vec![x, y, z]).to_vec()).to_vec();
    tube.weights = vec![vec![1.; 6]; 2];
    let mut stock = square_tube(&tube);
    add_square_tube_pocket(&mut stock, [0.4375, 0.625]);
    let mut policy = solid_policy::policy();
    policy.geometry.boundary.contacts.cells_per_pair = 128;
    let audit = brep_core::closed_solid::qualify(stock, policy).unwrap();
    let stock = audit.solid().unwrap_or_else(|| {
        let boundary = &audit.geometry().boundary;
        panic!("Seam pocket admission: agreement={} trim={} injectivity={} contacts={:?}",
            boundary.agreement.all_equal, boundary.trim.all_valid,
            boundary.intersections.faces.all_faces_injective,
            boundary.intersections.pairs.pairs.iter().filter(|pair| pair.boundary.is_none() && !pair.hull_disjoint && pair.reason != "pair-disjoint")
                .map(|pair| (pair.faces, pair.reason)).collect::<Vec<_>>());
    });

    let plane = |axis: usize, station: f64| {
        let mut carrier = sheet(0., 0.);
        for (i, row) in carrier.control_points.iter_mut().enumerate() {
            for (j, point) in row.iter_mut().enumerate() {
                point[axis] = station;
                point[1 - axis] = -1. + 4. * i as f64;
                point[2] = -2. + 4. * j as f64;
                if axis == 1 {
                    point[1] += 0.375 * point[2];
                }
            }
        }
        carrier
    };
    let graph = |other: &Surface, span, axis, range| {
        let sources = ss::FiberSources::new(&tube, other).unwrap();
        let ideal = ss::qualify_original_ss_ideal(&sources, [1, span, 1, 1], Default::default()).unwrap();
        let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
        let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
        let fiber = ss::qualify_deflated_ss_fiber(
            &system, [[0.01, 0.99], range, [0.2, 0.6], [0.2, 0.8]], axis, Default::default(),
        ).unwrap();
        let report = format!("{:?}", fiber.report());
        Arc::new(ss::OriginalSsRootCurve::from_deflated(fiber.into_fiber().unwrap_or_else(|| panic!("{report}"))))
    };
    let sides = [plane(1, 0.375), plane(1, 0.75)];
    let left = plane(0, 0.0625);
    let right = plane(0, 0.625);
    let seam = plane(0, 0.25);
    let traces = sides.each_ref().map(|side| [
        graph(side, 1, ss::FiberAxis::FirstV, [0., 0.5]),
        graph(side, 5, ss::FiberAxis::FirstV, [0.25, 1.]),
    ]);
    let ends = [
        graph(&right, 1, ss::FiberAxis::FirstU, [0.4, 0.6]),
        graph(&left, 5, ss::FiberAxis::FirstU, [0.15, 0.35]),
    ];
    let witness = |curve: &Arc<ss::OriginalSsRootCurve>, clock, support: &Surface| {
        Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(
            candidate(curve, support), Arc::new(ss::OriginalSsRootPoint::new(curve.clone(), clock).unwrap()),
            Default::default(),
        ).unwrap())
    };
    let port = |point: &Arc<ss::QualifiedSsThirdSurfacePoint>, target: &Arc<ss::OriginalSsRootCurve>, role, phase| {
        ss::bind_original_ss_third_port_with_phase(
            point.clone(), target.clone(), [0, role], [0, phase, 0, 0], Default::default(),
        ).unwrap()
    };
    let seam_points = traces.each_ref().map(|row| witness(&row[0], 0., &seam));
    let corners = traces.each_ref().map(|row| [witness(&row[0], 0.5, &right), witness(&row[1], 0.25, &left)]);
    let [low, high] = &traces;
    let [bottom, top] = &corners;
    let edge = |a, b| ss::OriginalSsRootEdge::new(a, b).unwrap();
    let wire = ss::OriginalSsRootWire::new(vec![
        edge(port(&seam_points[0], &low[0], 1, 0), port(&bottom[0], &low[0], 1, 0)),
        edge(port(&bottom[0], &ends[0], 2, 0), port(&top[0], &ends[0], 2, 0)),
        edge(port(&top[0], &high[0], 1, 0), port(&seam_points[1], &high[0], 1, 0)),
        edge(port(&seam_points[1], &high[1], 1, 1), port(&top[1], &high[1], 1, 0)),
        edge(port(&top[1], &ends[1], 2, 0), port(&bottom[1], &ends[1], 2, 0)),
        edge(port(&bottom[1], &low[1], 1, 0), port(&seam_points[0], &low[1], 1, 1)),
    ]).unwrap();
    let events = brep_core::mixed_root_model::discover_iso_rim_events(stock, 0, &wire, 0, Default::default()).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events.iter().map(|e| e.rim_phase()).collect::<std::collections::BTreeSet<_>>(),
        [[0, -1], [0, 0]].into_iter().collect());
    let cut = brep_core::mixed_root_model::split_closed_contour_candidate(
        stock, 0, &wire, 0, [0.7, 0.], Default::default(),
    ).unwrap();
    assert!(cut.model().topology().boundary_edges().is_empty());
    assert_eq!(cut.model().topology().euler_characteristic(), stock.model().euler_characteristic());
    cut.reverify().unwrap();
}

#[test]
fn mixed_contour_material_is_bound_to_the_original_finite_face() {
    use brep_core::{closed_solid as solid, mixed_root_model as mixed};

    let qualify = |lo, hi| {
        solid::qualify(brep_core::cuboid(lo, hi).unwrap(), solid_policy::policy())
            .unwrap().into_solid().unwrap()
    };
    let stock = qualify([0., 0., -1.], [1., 1., 0.]);
    let opposing = qualify([0., 0., -0.5], [0.25, 1., 0.5]);
    let face = 1;
    let plane = &stock.model().faces[face].surface;
    let wire = fixture::wire_on(plane.clone());
    let circle = wire.edges()[2].curve();
    let third = sheet(0.25, 0.);
    let candidates = candidate(circle, &third);
    let source = ss::FiberSources::new(plane, &third).unwrap();
    let ideal = ss::qualify_original_ss_ideal(&source, [1; 4], Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let chord = ss::qualify_deflated_ss_fiber(
        &system, [[0.2, 0.3], [0.3, 0.7], [0.29, 0.71], [0.4, 0.6]],
        ss::FiberAxis::FirstV, Default::default(),
    ).unwrap().into_fiber().unwrap();
    let chord = Arc::new(ss::OriginalSsRootCurve::from_deflated(chord));
    let ports = |parameter| {
        let point = Arc::new(ss::OriginalSsRootPoint::new(circle.clone(), parameter).unwrap());
        let witness = Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(
            candidates.clone(), point, Default::default(),
        ).unwrap());
        [
            ss::bind_original_ss_third_port(witness.clone(), circle.clone(), [0, 1], Default::default()).unwrap(),
            ss::bind_original_ss_third_port(witness, chord.clone(), [0, 2], Default::default()).unwrap(),
        ]
    };
    let [arc_start, chord_end] = ports(0.6875);
    let [arc_end, chord_start] = ports(0.3125);
    let contour = ss::OriginalSsRootWire::new(vec![
        ss::OriginalSsRootEdge::new(chord_start, chord_end).unwrap(),
        ss::OriginalSsRootEdge::new(arc_start, arc_end).unwrap(),
    ]).unwrap();
    let select = |operation, face, rectangle| mixed::qualify_mixed_contour_boolean_rectangle(
        solid::BooleanFace {
            solids: [&stock, &opposing], operation, side: solid::BooleanSourceSide::First, face,
        },
        &contour, &[0, 0], rectangle,
        &[[1., 0.317, 0.173], [0.239, 1., 0.419], [0.137, 0.283, 1.]],
        Default::default(), Default::default(),
    );
    let inside = [[0.215, 0.225], [0.495, 0.505]];
    let kept = select(solid::BooleanMaterialOp::Intersection, face, inside).unwrap();
    assert!(kept.material().retain());
    kept.reverify().unwrap();
    let discarded = select(solid::BooleanMaterialOp::Difference, face, inside).unwrap();
    assert!(!discarded.material().retain());
    assert!(select(solid::BooleanMaterialOp::Intersection, 0, inside).is_err());
    assert!(select(solid::BooleanMaterialOp::Intersection, face, [[0.27, 0.28], inside[1]]).is_err());
    assert!(select(solid::BooleanMaterialOp::Intersection, face, [[0.245, 0.255], inside[1]]).is_err());
}

#[test]
fn native_ss_contour_splits_a_planar_hole_rim() {
    use brep_core::{closed_solid as solid, mixed_root_model as mixed};

    let stock = brep_core::extrude_polygon_with_holes(
        &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        &[vec![[0.1, 0.25], [0.1, 0.75], [0.22, 0.75], [0.22, 0.25]]],
        -1., 0.,
    ).unwrap();
    let stock = solid::qualify(stock, solid_policy::policy()).unwrap().into_solid().unwrap();
    let face = stock.model().faces.iter().position(|face| {
        face.surface.control_points.iter().flatten().all(|point| point[2] == 0.)
    }).unwrap();
    let original = fixture::wire_on(stock.model().faces[face].surface.clone());
    let edge = &original.edges()[2];
    let source = edge.curve().source();
    let mut domain = edge.curve().coordinate_domain();
    domain[0] = [0.05, 0.29];
    domain[2] = domain[0];
    let native = source.certify_quotient(domain, edge.curve().free_axis(), Default::default())
        .unwrap().into_fiber().unwrap();
    let native = Arc::new(ss::OriginalSsRootCurve::from_quotient(native));
    let bind = |port: &ss::QualifiedOriginalSsPort| {
        ss::bind_original_ss_port(port.point().clone(), native.clone(), [0; 4], Default::default()).unwrap()
    };
    let mut edges = original.edges().to_vec();
    edges[2] = ss::OriginalSsRootEdge::new(bind(edge.start()), bind(edge.end())).unwrap();
    let contour = ss::OriginalSsRootWire::new(edges).unwrap();
    let (split, events) = mixed::split_ss_wire_at_iso_rims(
        &stock, face, &contour, 0, Default::default(),
    ).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(split.edges().len(), original.edges().len() + 2);
    for (index, event) in events {
        assert_eq!(event.contour_edge, 2);
        assert!(Arc::ptr_eq(split.edges()[index].curve(), &native));
        assert!(split.edges()[index].end().point().same_selector(event.witness.point()));
        assert_eq!(split.edges()[index].end().parameter_bounds(), event.contour_clock());
    }
    split.reverify().unwrap();
}

#[test]
fn four_crossings_on_one_rim_create_two_inner_faces() {
    use brep_core::{closed_solid as solid, mixed_root_model as mixed};

    let stock = brep_core::extrude_polygon_with_holes(
        &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        &[vec![[0.4, 0.1], [0.4, 0.9], [0.6, 0.9], [0.6, 0.1]]],
        -1., 0.,
    ).unwrap();
    let stock = solid::qualify(stock, solid_policy::policy()).unwrap().into_solid().unwrap();
    let face = stock.model().faces.iter().position(|face| {
        face.surface.control_points.iter().flatten().all(|point| point[2] == 0.)
    }).unwrap();
    let contour = fixture::wire_on(stock.model().faces[face].surface.clone());
    let events = mixed::discover_iso_rim_events(
        &stock, face, &contour, 0, Default::default(),
    ).unwrap();
    assert_eq!(events.len(), 4);
    let cut = mixed::split_contour_crossing_iso_hole(
        &stock, face, &contour, 0, [0.3, 0.5], Default::default(),
    ).unwrap();
    assert_eq!(cut.inside_faces().len(), 2);
    let topology = cut.model.topology();
    assert_eq!(topology.faces.len(), stock.model().faces.len() + 2);
    assert_eq!(topology.euler_characteristic(), stock.model().euler_characteristic());
    assert!(topology.boundary_edges().is_empty());
    let limits = mixed::RootBoundaryVolumeLimits {
        axis: 2, origin: -1., absolute_error: 0.02, arc_subdivisions: 32,
        winding_queries: 4096, ..Default::default()
    };
    let r = 0.3125_f64;
    let x = 0.1_f64;
    let expected = r * r * (x / r).acos() - x * (r * r - x * x).sqrt();
    for &face in cut.inside_faces() {
        let flux = cut.model.signed_trim_face_flux(face, 1e-8, limits).unwrap();
        let [lo, hi] = flux.signed_bounds.expect("inner component flux");
        assert!(flux.accuracy_proven && lo <= expected && expected <= hi, "{flux:?}");
    }
    assert!(mixed::split_closed_contour_candidate(
        &stock, face, &contour, 0, [0.3, 0.5], Default::default(),
    ).err().expect("crossed hole must reject single inner face").message.contains("requires one inner face"));
}

#[test]
fn closed_contour_finds_both_crossings_on_an_open_ss_rim() {
    use brep_core::{mixed_root_model as mixed, ss_face_membership as trim};
    #[path = "support/open_ss_operands.rs"]
    mod open_ss_operands;

    let [stock, cutter] = open_ss_operands::open_ss_intersection_operands();
    let cutter = brep_core::transform::affine(&cutter, [
        [1., 0., 0., 0.], [0., 1., 0., 0.],
        [0., 0., 1., 0.28125], [0., 0., 0., 1.],
    ]).unwrap();
    let source = ss::FiberSources::new(&stock.faces[1].surface, &cutter.faces[1].surface).unwrap();
    let graph = ss::qualify_quadratic_graph_ss(&source, Default::default()).unwrap();
    let roots = trim::qualify_coedge_roots(
        &graph, [(&stock, 1), (&cutter, 1)], 1e-8, Default::default(),
    ).unwrap();
    let reps = trim::qualify_cut_representatives(&roots, Default::default()).unwrap();
    let input = trim::partition_cut_representatives(&reps, Default::default()).unwrap();
    let network = trim::discover_open_ss_network(&input, 0, Default::default(), Default::default())
        .unwrap().unwrap();
    let wire = fixture::wire_on(stock.faces[1].surface.clone());
    for &face in &network.faces()[0] {
        let events = mixed::discover_open_ss_rim_events(
            &network, 0, face, &wire, 0, Default::default(),
        ).unwrap();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| event.contour_edge == 2));
    }
}

#[test]
fn subdivided_material_cover_proves_a_diagonal_face_is_outside() {
    use brep_core::closed_solid as solid;

    let model = brep_core::cuboid([0.; 3], [1.; 3]).unwrap();
    let mut surface = model.faces[1].surface.clone();
    for (u, row) in surface.control_points.iter_mut().enumerate() {
        for (v, point) in row.iter_mut().enumerate() {
            *point = vec![u as f64, u as f64, v as f64];
        }
    }
    let obstacle = brep_core::cuboid([0.125, 0.75, 0.125], [0.25, 0.875, 0.875]).unwrap();
    let obstacle = solid::qualify(obstacle, solid_policy::policy()).unwrap().into_solid().unwrap();
    let directions = [[0., 0., 1.], [1., 0.317, 0.173]];
    let rectangle = [[0., 1.]; 2];
    assert!(solid::qualify_surface_material_box(
        &obstacle, &surface, rectangle, &directions, Default::default(),
    ).is_err());
    let (inside, cover) = solid::qualify_surface_material_cover(
        &obstacle, &surface, rectangle, &directions, Default::default(), 1,
    ).unwrap();
    assert!(!inside);
    assert_eq!(cover.iter().map(|tile| tile.rectangle()).collect::<Vec<_>>(),
        [[[0., 0.5], [0., 1.]], [[0.5, 1.], [0., 1.]]]);
    for tile in cover { tile.reverify().unwrap(); }
}
