use nurbs_core::{ss_intersection as ss,surface::Surface};
use num_rational::BigRational as Q;
use std::sync::Arc;
#[path="support/ss_root_circle.rs"] mod circle;
fn sheet(x:f64,y:f64)->Surface {
    Surface {degree_u:1,degree_v:1,knots_u:vec![0.,0.,1.,1.],knots_v:vec![0.,0.,1.,1.],
        control_points:vec![vec![vec![x,y,-1.],vec![x,y,1.]],vec![vec![x,y+1.,-1.],vec![x,y+1.,1.]]],
        weights:vec![vec![1.;2];2],periodic_u:false,periodic_v:false}
}
fn q(n:i64,d:i64)->Q {Q::new(n.into(),d.into())}
fn candidate(curve:&Arc<ss::OriginalSsRootCurve>,third:&Surface)->Arc<ss::QualifiedSsThirdSurfaceCandidates> {
    Arc::new(curve.third_surface_candidates(third,[1,1],Default::default()).unwrap())
}
fn point(curve:Arc<ss::OriginalSsRootCurve>,candidate:&ss::QualifiedSsThirdSurfaceCandidates)->Arc<ss::OriginalSsRootPoint> {
    let clock=Arc::new(candidate.qualify_candidate_clock([Q::from_float(0.688).unwrap(),Q::from_float(0.6894).unwrap()],Default::default()).unwrap());
    Arc::new(ss::OriginalSsRootPoint::from_algebraic(ss::OriginalSsAlgebraicPoint::new(curve,clock).unwrap(),Default::default()).unwrap())
}
#[test]
fn native_chart_transfers_to_an_exact_third_surface_census() {
    let wire = circle::wire();
    let curve = wire.edges()[2].curve();
    let source = curve.source();
    let domain = [[0.24, 0.27], [0.675, 0.705], [0.24, 0.27], [0.68, 0.70]];
    let result = source.certify_contracted(domain, curve.free_axis(), 100_000).unwrap();
    let native = ss::OriginalSsRootCurve::from_native(result.into_fiber().unwrap());
    let ideal = ss::qualify_original_ss_ideal(source, [1, 1, 2, 2], Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let window = native.qualify_deflated_graph_window(&system, Default::default()).unwrap();
    window.reverify().unwrap();
    assert_eq!(window.original_window(), &native.original_graph_domain().unwrap());
    let chart = Arc::new(native.clone())
        .qualify_third_surface_chart(Default::default(), Default::default()).unwrap();
    assert_eq!(chart.original_graph_domain().unwrap(), native.original_graph_domain().unwrap());
    let third = candidate(&chart, &sheet(257. / 1024., 0.));
    let census = ss::QualifiedSsThirdSurfaceBranchCensus::qualify(
        third, chart.clone(), Default::default(),
    ).unwrap();
    let mut contacts = census.entries().iter().filter_map(|entry| match entry {
        ss::SsThirdSurfaceBranchEntry::Inside(contact) => Some(contact),
        _ => None,
    });
    let contact = contacts.next().unwrap();
    assert!(contacts.next().is_none());
    let port = ss::bind_original_ss_port(
        contact.point().clone(), Arc::new(native.clone()), [0; 4], Default::default(),
    ).unwrap();
    assert!(Arc::ptr_eq(port.point(), contact.point()));
    port.reverify().unwrap();
    let native_curve = Arc::new(native.clone());
    let port_at = |parameter| {
        let point = ss::OriginalSsRootPoint::new(native_curve.clone(), parameter).unwrap();
        ss::bind_original_ss_port(
            Arc::new(point), native_curve.clone(), [0; 4], Default::default(),
        ).unwrap()
    };
    let start = port_at(0.681);
    let end = port_at(0.699);
    for (a, b) in [(start.clone(), end.clone()), (end.clone(), start.clone())] {
        let edge = ss::OriginalSsRootEdge::new(a, b).unwrap();
        let (partition, contacts) = census.partition_original_edge(edge, Default::default()).unwrap();
        assert_eq!(partition.cut_vertices(), &[1]);
        let [before, after] = partition.pieces() else { panic!("expected two fragments") };
        assert!(Arc::ptr_eq(before.end().point(), after.start().point()));
        assert!(before.end().point().same_selector(contacts[0].point()));
        partition.reverify().unwrap();
    }
    let other = target_pair(contact, [0, 2]);
    let other_port = |parameter| {
        let point = ss::OriginalSsRootPoint::new(other.clone(), parameter).unwrap();
        ss::bind_original_ss_port(
            Arc::new(point), other.clone(), [0; 4], Default::default(),
        ).unwrap()
    };
    let other_edge = ss::OriginalSsRootEdge::new(other_port(0.681), other_port(0.699)).unwrap();
    let crossing = ss::bind_original_ss_third_port(
        contact.clone(), other, [0, 2], Default::default(),
    ).unwrap();
    let partition = ss::QualifiedOriginalSsEdgePartition::qualify(
        other_edge, vec![crossing], Default::default(),
    ).unwrap();
    assert_eq!(partition.cut_vertices(), &[1]);
    assert!(partition.pieces()[0].end().point().same_selector(contact.point()));
    partition.reverify().unwrap();
    let after_contact = ss::OriginalSsRootEdge::new(port_at(0.693), end).unwrap();
    let (partition, contacts) = census.partition_original_edge(after_contact, Default::default()).unwrap();
    assert!(contacts.is_empty());
    assert_eq!(partition.pieces().len(), 1);
    assert!(native.qualify_deflated_graph_window(&system, ss::DeflatedSsFiberLimits {
        max_interval_operations: 1, ..Default::default()
    }).is_err());
}

#[test]
fn irrational_original_point_has_proved_real_finite_third_uv_and_replays() {
    let wire=circle::wire();let curve=wire.edges()[2].curve().clone();
    let third=sheet(257./1024.,0.);let source=candidate(&curve,&third);let selected=point(curve,&source);
    let proof=ss::QualifiedSsThirdSurfacePoint::qualify(source.clone(),selected.clone(),Default::default()).unwrap();
    assert!(Arc::ptr_eq(proof.point(),&selected));assert!(Arc::ptr_eq(proof.source(),&source));
    assert_eq!(proof.local_bounds()[0],[q(257,1024),q(257,1024)]);
    assert_eq!(proof.local_bounds()[3],proof.local_bounds()[4]);
    assert_eq!(proof.local_bounds()[5],[q(1,2),q(1,2)]);
    assert!(proof.work()>0 && proof.clock_work()>0);proof.reverify().unwrap();
}
#[test]
fn rational_surface_weights_and_nonunit_third_knots_preserve_exact_native_uv() {
    let wire=circle::wire();let curve=wire.edges()[2].curve().clone();
    let mut third=sheet(0.25,0.);third.weights=vec![vec![1.,2.];2];
    third.knots_u=vec![-4.,-4.,6.,6.];third.knots_v=vec![10.,10.,14.,14.];
    let source=candidate(&curve,&third);
    let selected=Arc::new(ss::OriginalSsRootPoint::new(curve,0.6875).unwrap());
    let proof=ss::QualifiedSsThirdSurfacePoint::qualify(source,selected,Default::default()).unwrap();
    assert_eq!(proof.local_bounds()[5],[q(1,3),q(1,3)]);
    assert_eq!(proof.third_uv_bounds(),&[[q(23,8),q(23,8)],[q(34,3),q(34,3)]]);
    proof.reverify().unwrap();
}
#[test]
fn real_elimination_candidates_outside_third_patch_or_wrong_ss_branch_are_refused() {
    let wire=circle::wire();let curve=wire.edges()[2].curve().clone();
    let far=candidate(&curve,&sheet(257./1024.,2.));let p=point(curve.clone(),&far);
    assert!(ss::QualifiedSsThirdSurfacePoint::qualify(far,p,Default::default()).is_err());
    let near=candidate(&curve,&sheet(257./1024.,0.));
    let not_a_root=Arc::new(ss::OriginalSsRootPoint::new(curve.clone(),0.688).unwrap());
    assert!(ss::QualifiedSsThirdSurfacePoint::qualify(near.clone(),not_a_root,Default::default()).is_err());
    let wrong=point(wire.edges()[6].curve().clone(),&near);
    assert!(ss::QualifiedSsThirdSurfacePoint::qualify(near,wrong,Default::default()).is_err());
}
#[test]
fn unavailable_lifts_and_exhausted_policies_never_authorize_membership() {
    let wire=circle::wire();let curve=wire.edges()[2].curve().clone();
    let source=candidate(&curve,&sheet(257./1024.,0.));let selected=point(curve.clone(),&source);
    assert!(ss::QualifiedSsThirdSurfacePoint::qualify(source.clone(),selected.clone(),ss::SsThirdSurfaceMembershipLimits {
        algebra:ss::ExactSsAlgebraLimits {max_work:1,..Default::default()},..Default::default()
    }).is_err());
    assert!(ss::QualifiedSsThirdSurfacePoint::qualify(source,selected,ss::SsThirdSurfaceMembershipLimits {
        clock:ss::SsAlgebraicClockLimits {max_operations:1,..Default::default()},..Default::default()
    }).is_err());
    let mut nonlinear=sheet(257./1024.,0.);nonlinear.weights=vec![vec![1.,2.],vec![3.,4.]];
    let source=candidate(&curve,&nonlinear);let selected=point(curve,&source);
    assert!(ss::QualifiedSsThirdSurfacePoint::qualify(source,selected,Default::default()).is_err());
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
fn triple_vertex_binds_other_ordered_pairs_without_replacing_its_clock() {
    let wire=circle::wire(); let curve=wire.edges()[2].curve().clone();
    let source=candidate(&curve,&sheet(257./1024.,0.)); let selected=point(curve,&source);
    let witness=Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(source,selected.clone(),Default::default()).unwrap());
    for roles in [[0,2],[1,2],[2,0],[2,1]] {
        let target=target_pair(&witness,roles);
        assert!(ss::bind_original_ss_port(selected.clone(),target.clone(),[0;4],Default::default()).is_err());
        let port=ss::bind_original_ss_third_port(witness.clone(),target.clone(),roles,Default::default()).unwrap();
        assert!(Arc::ptr_eq(port.point(),&selected)); assert!(Arc::ptr_eq(port.target(),&target));
        assert_eq!(port.kind(),ss::OriginalSsPortKind::OriginalThirdSurface);
        assert_eq!(port.parameter_bounds(),&witness.local_bounds()[3]);
        assert_eq!(port.third_target_local_uv_bounds().unwrap()[if roles[0]==2 {0} else {1}],*port.parameter_bounds());
        port.reverify().unwrap();
        let policy=Arc::new(selected.with_query_policy(Default::default()).unwrap());
        assert!(port.rebind_equivalent(policy,Default::default()).is_ok());
        assert!(ss::bind_original_ss_third_port(witness.clone(),target.clone(),[0,1],Default::default()).is_err());
        assert!(ss::bind_original_ss_third_port(witness.clone(),target,roles,ss::OriginalSsCurveLimits {
            projection:ss::ExactSsAlgebraLimits {max_work:1,..Default::default()},..Default::default()
        }).is_err());
    }
}

#[test]
fn common_surface_uv_identity_uses_witness_roles_not_world_incidence() {
    let wire=circle::wire();let curve=wire.edges()[2].curve().clone();
    let source=candidate(&curve,&sheet(257./1024.,0.));let selected=point(curve,&source);
    let witness=Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(source.clone(),selected.clone(),Default::default()).unwrap());
    let ac=ss::bind_original_ss_third_port(witness.clone(),target_pair(&witness,[0,2]),[0,2],Default::default()).unwrap();
    let cb=ss::bind_original_ss_third_port(witness.clone(),target_pair(&witness,[2,1]),[2,1],Default::default()).unwrap();
    assert!(ac.same_third_surface_uv(&cb,1,0).unwrap());
    assert!(!ac.same_third_surface_uv(&cb,0,1).unwrap());
    assert!(ac.same_third_surface_uv(&cb,2,0).is_err());
    let independent=Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(source,selected,Default::default()).unwrap());
    let other=ss::bind_original_ss_third_port(independent.clone(),target_pair(&independent,[2,1]),[2,1],Default::default()).unwrap();
    assert!(!ac.same_third_surface_uv(&other,1,0).unwrap());
    // Its global AB UV slots differ from its target AC UV slots.
    assert_eq!(ac.third_target_local_uv_bounds().unwrap()[3],[q(1,2),q(1,2)]);
    assert_ne!(ac.third_target_local_uv_bounds().unwrap()[3],witness.local_bounds()[3]);
}

#[test]
fn triple_port_transports_an_exact_periodic_seam() {
    let original = circle::wire();
    let mut plane = original.edges()[2].curve().source().first().clone();
    for point in plane.control_points.iter_mut().flatten() {
        point[2] = -1.;
    }
    let wire = circle::wire_on(plane);
    let ab = wire.edges()[2].curve().clone();
    let mut third = sheet(0.25, 0.);
    third.periodic_v = true;
    third.knots_v = vec![-0.5, 0., 0.5, 1., 1.5];
    for row in &mut third.control_points {
        row[0][2] = -1. + row[0][1] - 0.6875;
        row[1][2] = row[0][2] + 0.125;
        row.push(row[0].clone());
    }
    third.weights = vec![vec![1.; 3]; 2];
    let point = Arc::new(ss::OriginalSsRootPoint::new(ab.clone(), 0.6875).unwrap());
    let witness = Arc::new(ss::QualifiedSsThirdSurfacePoint::qualify(
        candidate(&ab, &third), point.clone(), Default::default(),
    ).unwrap());
    assert_eq!(witness.third_uv_bounds()[1], [q(0, 1), q(0, 1)]);

    let sources = ss::FiberSources::new(ab.source().first(), &third).unwrap();
    let ideal = ss::qualify_original_ss_ideal(&sources, [1, 1, 1, 2], Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let fiber = ss::qualify_deflated_ss_fiber(
        &system, [[0.24, 0.27], [0.67, 0.70], [0.66, 0.71], [0.95, 1.]],
        ss::FiberAxis::SecondV, Default::default(),
    ).unwrap();
    let report = format!("{:?}", fiber.report());
    let target = Arc::new(ss::OriginalSsRootCurve::from_deflated(
        fiber.into_fiber().unwrap_or_else(|| panic!("{report}")),
    ));
    let bind = |phase| ss::bind_original_ss_third_port_with_phase(
        witness.clone(), target.clone(), [0, 2], phase, Default::default(),
    );
    let port = bind([0, 0, 0, 1]).unwrap();
    assert!(Arc::ptr_eq(port.point(), &point));
    assert_eq!(port.third_target_local_uv_bounds().unwrap()[3], [q(1, 1), q(1, 1)]);
    port.reverify().unwrap();
    let cloned = Arc::new(point.with_query_policy(Default::default()).unwrap());
    assert_eq!(port.rebind_equivalent(cloned, Default::default()).unwrap().phase(), [0, 0, 0, 1]);
    assert!(port.same_third_surface_uv(&port, 1, 1).unwrap());
    let start_ideal = ss::qualify_original_ss_ideal(&sources, [1; 4], Default::default()).unwrap();
    let start_basis = ss::qualify_ss_groebner_basis(&start_ideal, Default::default()).unwrap();
    let start_system = ss::qualify_ss_deflated_system(&start_basis, Default::default()).unwrap();
    let start_fiber = ss::qualify_deflated_ss_fiber(
        &start_system, [[0.24, 0.27], [0.67, 0.70], [0.66, 0.71], [0., 0.05]],
        ss::FiberAxis::SecondV, Default::default(),
    ).unwrap().into_fiber().unwrap();
    let start = ss::bind_original_ss_third_port(
        witness.clone(), Arc::new(ss::OriginalSsRootCurve::from_deflated(start_fiber)),
        [0, 2], Default::default(),
    ).unwrap();
    assert!(start.same_third_surface_uv(&port, 0, 0).unwrap());
    assert!(!start.same_third_surface_uv(&port, 1, 1).unwrap());
    assert_eq!(start.third_surface_uv_period_delta(&port, 1, 1).unwrap(), Some([0, 1]));
    assert_eq!(port.third_surface_uv_period_delta(&start, 1, 1).unwrap(), Some([0, -1]));
    assert_eq!(start.third_surface_uv_period_delta(&port, 0, 1).unwrap(), None);
    assert!(bind([0; 4]).is_err());
    assert!(bind([1, 0, 0, 1]).is_err());
    assert!(bind([0, 0, 0, 2]).is_err());
}

#[test]
fn assembles_a_closed_boundary_from_two_original_ss_pairs() {
    let wire = circle::wire();
    let circle = wire.edges()[2].curve();
    let plane = circle.source().first();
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
            candidates.clone(), point.clone(), Default::default(),
        ).unwrap());
        let arc_port = ss::bind_original_ss_port(
            point, circle.clone(), [0; 4], Default::default(),
        ).unwrap();
        let chord_port = ss::bind_original_ss_third_port(
            witness, chord.clone(), [0, 2], Default::default(),
        ).unwrap();
        [arc_port, chord_port]
    };
    let [arc_start, chord_end] = ports(0.6875);
    let [arc_end, chord_start] = ports(0.3125);
    let arc = ss::OriginalSsRootEdge::new(arc_start, arc_end).unwrap();
    let line = ss::OriginalSsRootEdge::new(chord_start, chord_end).unwrap();
    let cycles = ss::OriginalSsRootWire::assemble_selected_cycles(vec![line.clone(), arc.clone()])
        .unwrap();
    assert_eq!(cycles.len(), 1);
    let [first, second] = cycles[0].edges() else { panic!("expected two fragments") };
    assert!(Arc::ptr_eq(first.curve(), &chord));
    assert!(Arc::ptr_eq(second.curve(), circle));
    assert!(Arc::ptr_eq(first.end().point(), second.start().point()));
    assert!(Arc::ptr_eq(second.end().point(), first.start().point()));
    assert!(ss::OriginalSsRootWire::assemble_selected_cycles(vec![arc.clone()]).is_err());
    assert!(ss::OriginalSsRootWire::assemble_selected_cycles(vec![arc.clone(), line, arc]).is_err());
}
