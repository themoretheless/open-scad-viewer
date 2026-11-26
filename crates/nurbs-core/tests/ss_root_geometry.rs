use nurbs_core::ss_intersection as ss;
use std::sync::Arc;
#[allow(dead_code)]
#[path = "support/ss_original_ideal.rs"]
mod fixture;
#[path = "common/periodic_extrusion.rs"]
mod periodic;
fn contact_curve(nonunit: bool) -> ss::OriginalSsRootCurve {
    let mut a = fixture::plane(0.);
    let mut b = fixture::tangent(false);
    if nonunit {
        a.knots_u = vec![-2., -2., 6., 6.];
        a.knots_v = vec![3., 3., 5., 5.];
        b.knots_u = vec![-5., -5., -5., 3., 3., 3.];
        b.knots_v = vec![10., 10., 10., 14., 14., 14.];
    }
    let source = ss::FiberSources::new(&a, &b).unwrap();
    let ideal = ss::qualify_original_ss_ideal(&source, [1, 1, 2, 2], Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let equations = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let f = ss::qualify_deflated_ss_fiber(
        &equations,
        [[0.4, 0.6], [0.1, 0.9], [0.4, 0.6], [0.25, 0.75]],
        ss::FiberAxis::SecondV,
        Default::default(),
    )
    .unwrap()
    .into_fiber()
    .unwrap();
    ss::OriginalSsRootCurve::from_deflated(f)
}
fn contains(bounds: &[[f64; 2]], p: &[f64]) {
    for (d, x) in bounds.iter().zip(p) {
        assert!(d[0] <= *x && *x <= d[1], "{d:?} misses {x}");
    }
}
#[test]
fn root_valued_world_and_uv_geometry_retains_original_nonunit_span_clocks() {
    let curve = contact_curve(true);
    curve.reverify().unwrap();
    let coarse = curve
        .enclose(
            [0.5; 2],
            ss::OriginalSsCurveLimits {
                max_refinements: 0,
                ..Default::default()
            },
        )
        .unwrap();
    let fine = curve.enclose([0.5; 2], Default::default()).unwrap();
    contains(&fine.world, &[0.5, 0.5, 0.]);
    contains(&fine.uv, &[2., 4., -1., 12.]);
    assert!(fine.world[1][1] - fine.world[1][0] < coarse.world[1][1] - coarse.world[1][0]);
    assert!(fine.world.iter().all(|d| d[1] - d[0] < 1e-10));
    assert!(fine.interval_operations <= 1000000);
    assert!(fine.projection_work <= 1000000);
    assert!(curve.enclose([-1., 0.], Default::default()).is_err());
}
#[test]
fn root_point_identity_is_shared_without_nearest_point_welding() {
    let curve = Arc::new(contact_curve(false));
    let a = ss::OriginalSsRootPoint::new(curve.clone(), 0.5).unwrap();
    let b = a.clone();
    assert!(a.same_selector(&b));
    let other = ss::OriginalSsRootPoint::new(Arc::new((*curve).clone()), 0.5).unwrap();
    assert!(!a.same_selector(&other));
    contains(
        &a.enclose(Default::default()).unwrap().world,
        &[0.5, 0.5, 0.],
    );
    assert!(ss::OriginalSsRootPoint::new(curve, 0.9).is_err());
}
#[test]
fn periodic_root_carrier_keeps_lifted_uv_and_encloses_one_world_seam_point() {
    let source =
        ss::FiberSources::new(&periodic::source(1), &fixture::curved_periodic_cutter()).unwrap();
    let f = source
        .certify_quotient(
            [[-0.03125, 0.03125], [0.4, 0.6], [0.4, 0.6], [0.35, 0.65]],
            ss::FiberAxis::FirstU,
            Default::default(),
        )
        .unwrap()
        .into_fiber()
        .unwrap();
    let curve = ss::OriginalSsRootCurve::from_quotient(f);
    let b = curve.enclose([0.; 2], Default::default()).unwrap();
    contains(&b.world, &[1., 0., 1.]);
    assert_eq!(b.uv[0], [0., 0.]);
    assert!(curve.source().first().periodic_u);
    assert!(b.world.iter().all(|d| d[1] - d[0] < 1e-10),"{b:?}");
}
#[test]
fn exact_pole_carrier_retains_a_nonartificial_world_endpoint() {
    let source = ss::FiberSources::new(&fixture::cone(), &fixture::pole_plane(true)).unwrap();
    let ideal = ss::qualify_original_ss_ideal(&source, [1; 4], Default::default()).unwrap();
    let pole = ss::qualify_ss_pole_stratum(&ideal, 0, 1, 0, Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let deflated = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let saturated = ss::qualify_ss_pole_saturation(&deflated, &pole, Default::default()).unwrap();
    let arc = ss::qualify_pole_ss_root_arc(
        &saturated,
        [[0.4, 0.6], [0., 0.25], [0.4, 0.8], [0.2, 0.5]],
        Default::default(),
    )
    .unwrap();
    let curve = ss::OriginalSsRootCurve::from_pole(arc);
    assert_eq!(curve.pole_endpoint().unwrap().0, 0.);
    let at = curve.enclose([0.; 2], Default::default()).unwrap();
    contains(&at.world, &[0.; 3]);
    let inside = curve.enclose([0.125; 2], Default::default()).unwrap();
    contains(&inside.world, &[0., 0.125, 0.25]);
    let target=Arc::new(ss::OriginalSsRootCurve::from_pole(ss::qualify_pole_ss_root_arc(
        &saturated, [[0.4,0.6],[0.,0.125],[0.4,0.8],[0.2,0.5]], Default::default(),
    ).unwrap()));
    let source=Arc::new(curve);
    let clock=Arc::new(ss::QualifiedSsAlgebraicClock::from_binary(&[0.,0.,1.],[0.,0.],Default::default()).unwrap());
    let point=Arc::new(ss::OriginalSsRootPoint::from_algebraic(
        ss::OriginalSsAlgebraicPoint::new(source.clone(),clock).unwrap(),Default::default(),
    ).unwrap());
    let port=ss::bind_original_ss_port(point,target.clone(),[0;4],Default::default()).unwrap();
    assert_eq!(port.kind(),ss::OriginalSsPortKind::CollapsedPole);
    port.reverify().unwrap();
    let independent = Arc::new(ss::OriginalSsRootPoint::new(target.clone(), 0.).unwrap());
    let rebound = port.rebind_equivalent(independent.clone(), Default::default()).unwrap();
    assert!(Arc::ptr_eq(rebound.point(), &independent));
    assert_eq!(rebound.parameter_bounds(), port.parameter_bounds());
    rebound.reverify().unwrap();
    // An arbitrarily close, nonzero exact clock is not a collapsed endpoint.
    let near=Arc::new(ss::QualifiedSsAlgebraicClock::from_binary(&[-0.000001,1.],[0.000001;2],Default::default()).unwrap());
    let away=Arc::new(ss::OriginalSsRootPoint::from_algebraic(
        ss::OriginalSsAlgebraicPoint::new(source,near).unwrap(),Default::default(),
    ).unwrap());
    assert!(!away.equals_binary_parameter(0.).unwrap());
    assert!(port.rebind_equivalent(away.clone(), Default::default()).is_err());
    if let Ok(port)=ss::bind_original_ss_port(away,target,[0;4],Default::default()) {
        assert_ne!(port.kind(),ss::OriginalSsPortKind::CollapsedPole);
    }

}

#[test]
fn different_uv_branches_share_only_the_collapsed_endpoint() {
    let mut cone = fixture::cone();
    cone.knots_u = vec![0., 0., 0.5, 1., 1.];
    cone.weights = vec![vec![1.; 2]; 3];
    cone.control_points = [1., -1., 1.].into_iter().enumerate()
        .map(|(i, x)| vec![vec![0.; 3], vec![x, i as f64 - 1., 2.]]).collect();
    let source = ss::FiberSources::new(&cone, &fixture::pole_plane(true)).unwrap();
    // The two original knot spans meet the cutting plane at u=1/4 and 3/4.
    let owners = [1, 2].map(|span| {
        let ideal = ss::qualify_original_ss_ideal(&source, [span, 1, 1, 1], Default::default()).unwrap();
        let pole = ss::qualify_ss_pole_stratum(&ideal, 0, 1, 0, Default::default()).unwrap();
        let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
        let deflated = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
        let saturated = ss::qualify_ss_pole_saturation(&deflated, &pole, Default::default()).unwrap();
        let arc = ss::qualify_pole_ss_root_arc(&saturated,
            [[0.45, 0.55], [0., 0.125], [0.375, 0.625], [0.2, 0.4]],
            Default::default()).unwrap();
        Arc::new(ss::OriginalSsRootCurve::from_pole(arc))
    });
    let [a,b] = owners.each_ref().map(|c| Arc::new(ss::OriginalSsRootPoint::new(c.clone(), 0.).unwrap()));
    let port = ss::bind_original_ss_port(a, owners[0].clone(), [0;4], Default::default()).unwrap();
    let joined = port.rebind_equivalent(b, Default::default()).unwrap();
    assert_eq!(joined.kind(), ss::OriginalSsPortKind::CollapsedPole);
    joined.reverify().unwrap();
    let away = Arc::new(ss::OriginalSsRootPoint::new(owners[1].clone(), 1./65536.).unwrap());
    assert!(port.rebind_equivalent(away, Default::default()).is_err());
}

#[test]
fn one_quadratic_span_carries_both_pole_branches() {
    let mut cone = fixture::cone();
    cone.degree_u = 2;
    cone.knots_u = vec![0., 0., 0., 1., 1., 1.];
    cone.weights = vec![vec![1.; 2]; 3];
    cone.control_points = [0.1875, -0.3125, 0.1875].into_iter().enumerate()
        .map(|(i, x)| vec![vec![0.; 3], vec![x, i as f64 - 1., 2.]]).collect();
    let source = ss::FiberSources::new(&cone, &fixture::pole_plane(true)).unwrap();
    let ideal = ss::qualify_original_ss_ideal(&source, [2, 1, 1, 1], Default::default()).unwrap();
    let pole = ss::qualify_ss_pole_stratum(&ideal, 0, 1, 0, Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let deflated = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let saturated = ss::qualify_ss_pole_saturation(&deflated, &pole, Default::default()).unwrap();
    assert!(saturated.equations().len() > 3);
    let box_for = |u: f64| [[u - 0.03125, u + 0.03125], [0., 0.125], [0.375, 0.625], [0.2, 0.4]];
    let mut tiny = ss::DeflatedSsFiberLimits::default();
    tiny.projection.max_work = 1;
    assert!(ss::qualify_pole_ss_root_arc(&saturated, box_for(0.25), tiny).is_err());
    assert!(ss::qualify_pole_ss_root_arc(&saturated, box_for(0.5), Default::default()).is_err());
    let points = saturated.rational_shore_points(Default::default()).unwrap().unwrap();
    let expected = [0.25, 0.75].map(|u| [u, 0., 0.5, 0.25].map(|v| num_rational::BigRational::from_float(v).unwrap()));
    assert_eq!(points, expected);
    assert!(saturated.rational_shore_points(tiny.projection).is_err());
    let owners: Vec<_> = saturated.discover_shore_arcs(Default::default()).unwrap().into_iter()
        .map(|arc| Arc::new(ss::OriginalSsRootCurve::from_pole(arc))).collect();
    assert_eq!(owners.len(), 2);
    for (owner, y) in owners.iter().zip([-0.0078125, 0.0078125]) {
        owner.reverify().unwrap();
        let middle = owner.enclose([0.015625; 2], Default::default()).unwrap();
        contains(&middle.world, &[0., y, 0.03125]);
        assert!(middle.world[1][1] < 0. || middle.world[1][0] > 0.);
    }
    let point = Arc::new(ss::OriginalSsRootPoint::new(owners[1].clone(), 0.).unwrap());
    let join = ss::bind_original_ss_port(point, owners[0].clone(), [0; 4], Default::default()).unwrap();
    assert_eq!(join.kind(), ss::OriginalSsPortKind::CollapsedPole);
    join.reverify().unwrap();
    // Exchange the operands and put the collapsed boundary at the upper shore.
    for row in &mut cone.control_points { row.reverse(); }
    for row in &mut cone.weights { row.reverse(); }
    let reversed = ss::FiberSources::new(&fixture::pole_plane(true), &cone).unwrap();
    let ideal = ss::qualify_original_ss_ideal(&reversed, [1, 1, 2, 1], Default::default()).unwrap();
    let pole = ss::qualify_ss_pole_stratum(&ideal, 1, 1, 1, Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let saturated = ss::qualify_ss_pole_saturation(&system, &pole, Default::default()).unwrap();
    let arcs = saturated.discover_shore_arcs(Default::default()).unwrap();
    assert_eq!(arcs.len(), 2);
    for (arc, y) in arcs.into_iter().zip([-0.0078125, 0.0078125]) {
        let curve = ss::OriginalSsRootCurve::from_pole(arc);
        assert_eq!(curve.pole_endpoint().unwrap().0, 1.);
        let middle = curve.enclose([1. - 0.015625; 2], Default::default()).unwrap();
        contains(&middle.world, &[0., y, 0.03125]);
    }

}

#[test]
fn irrational_pole_angles_are_isolated_before_radial_continuation() {
    let mut cone = fixture::cone();
    cone.degree_u = 2;
    cone.knots_u = vec![0., 0., 0., 1., 1., 1.];
    cone.weights = vec![vec![1.; 2]; 3];
    cone.control_points = [0.125, -0.375, 0.125].into_iter().enumerate()
        .map(|(i, x)| vec![vec![0.; 3], vec![x, i as f64 - 1., 2.]]).collect();
    let source = ss::FiberSources::new(&cone, &fixture::pole_plane(true)).unwrap();
    let ideal = ss::qualify_original_ss_ideal(&source, [2, 1, 1, 1], Default::default()).unwrap();
    let pole = ss::qualify_ss_pole_stratum(&ideal, 0, 1, 0, Default::default()).unwrap();
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
    let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
    let saturated = ss::qualify_ss_pole_saturation(&system, &pole, Default::default()).unwrap();
    assert!(saturated.rational_shore_points(Default::default()).unwrap().is_none());
    let mut arcs = saturated.discover_shore_arcs(Default::default()).unwrap();
    assert_eq!(arcs.len(), 2);
    arcs.sort_by(|a, b| a.domain()[0][0].total_cmp(&b.domain()[0][0]));
    for (arc, sign) in arcs.into_iter().zip([-1., 1.]) {
        arc.reverify().unwrap();
        let u = 0.5 + sign * 0.125_f64.sqrt();
        let bounds = arc.domain()[0];
        assert!(bounds[0] < u && u < bounds[1]);
        let curve = ss::OriginalSsRootCurve::from_pole(arc);
        let radial = 1./64.;
        let sample = curve.enclose([radial; 2], Default::default()).unwrap();
        contains(&sample.world, &[0., (2.*u-1.)*radial, 2.*radial]);
    }
}

#[test]
fn two_collapsed_surfaces_keep_opposite_irrational_angles_paired() {
    let mut first = fixture::cone();
    first.degree_u = 2;
    first.knots_u = vec![0.,0.,0.,1.,1.,1.];
    first.weights = vec![vec![1.;2];3];
    first.control_points = [0.125,-0.375,0.125].into_iter().enumerate().map(|(i,y)|
        vec![vec![0.;3], vec![i as f64 / 2., y, 1.]]).collect();
    let mut second = fixture::cone();
    second.control_points = vec![
        vec![vec![-1.,0.,-1.],vec![1.,0.,1.]], vec![vec![0.,0.,-1.],vec![0.,0.,1.]],
    ];
    let mut boundary = second.clone();
    for row in &mut boundary.control_points { row[0] = vec![0.; 3]; }
    let mut weighted = boundary.clone();
    weighted.weights[1] = vec![2.; 2];
    let mut outward = boundary.clone();
    for row in &mut outward.control_points {
        for coordinate in &mut row[1] { *coordinate = -*coordinate; }
    }
    let mut squared = first.clone();
    squared.degree_v = 2;
    squared.knots_v = vec![0.,0.,0.,1.,1.,1.];
    squared.weights = vec![vec![1.;3];3];
    for row in &mut squared.control_points { row.insert(1, vec![0.;3]); }
    for (first, second, inside) in [
        (&first, &second, true), (&first, &boundary, true),
        (&first, &outward, false), (&squared, &boundary, true), (&first, &weighted, true),
    ] {
        let source = ss::FiberSources::new(first, second).unwrap();
        let ideal = ss::qualify_original_ss_ideal(&source, [2,first.degree_v,1,1], Default::default()).unwrap();
        let pole = ss::qualify_ss_pole_stratum(&ideal, 0,1,0, Default::default()).unwrap();
        let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
        let system = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
        let sat = ss::qualify_ss_pole_saturation(&system, &pole, Default::default()).unwrap();
        if !inside {
            assert!(sat.discover_shore_arcs(Default::default()).is_err());
            continue;
        }
        let mut arcs = sat.discover_shore_arcs(Default::default()).unwrap();
        arcs.sort_by(|a,b| a.domain()[0][0].total_cmp(&b.domain()[0][0]));
        assert_eq!(arcs.len(), 2);
        for (arc, sign) in arcs.into_iter().zip([-1.,1.]) {
            arc.reverify().unwrap();
            let u = 0.5 + sign * 0.125_f64.sqrt();
            let uv = arc.domain();
            assert!(uv[0][0] < u && u < uv[0][1]);
            let s = (1. - u) / (1. + (second.weights[1][0] - 1.) * u);
            assert!(uv[2][0] < s && s < uv[2][1]);
            let curve = ss::OriginalSsRootCurve::from_pole(arc);
            let r = 1./64.;
            let z = if first.degree_v == 2 { r*r } else { r };
            contains(&curve.enclose([r;2],Default::default()).unwrap().world, &[z*u,0.,z]);
        }
    }
}
