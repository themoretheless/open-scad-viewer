use nurbs_core::ss_intersection::{
    self as ss, CoverageLimits, FiberAxis, FiberBridgeSpec, FiberLimits, FiberSources,
};
#[path = "support/ss_mixed_fiber.rs"]
mod fixture;
fn connected() -> (ss::QualifiedMixedFiberCoverage, Vec<FiberBridgeSpec>) {
    let fs = fixture::family();
    let cover = ss::cover_mixed_fiber_surfaces(&fs, CoverageLimits::default())
        .unwrap()
        .into_coverage()
        .unwrap();
    let specs = vec![
        FiberBridgeSpec {
            charts: [0, 2],
            domain: [
                [0.28125, 0.34375],
                [0.375, 0.625],
                [0.3125, 0.4375],
                [0.3, 0.7],
            ],
        },
        FiberBridgeSpec {
            charts: [1, 2],
            domain: [
                [0.65625, 0.71875],
                [0.375, 0.625],
                [0.3125, 0.4375],
                [0.3, 0.7],
            ],
        },
    ];
    (cover, specs)
}
#[test]
fn complete_curved_mixed_cover_has_one_owned_parameter_component() {
    let (cover, specs) = connected();
    let r = ss::connect_mixed_fiber_cover(&cover, &specs, 100000).unwrap();
    let owned = r.components().expect(r.reason());
    owned.reverify().unwrap();
    assert_eq!(owned.components(), &[vec![0, 1, 2]]);
    assert_eq!(owned.transitions().len(), 2);
    assert!(owned.separations().is_empty());
    // Omitting a genuine bridge cannot manufacture two disjoint components.
    let missing = ss::connect_mixed_fiber_cover(&cover, &specs[..1], 100000).unwrap();
    assert!(missing.components().is_none());
    assert_eq!(missing.reason(), "cross-component-root-contact-unproven");
    let mut reverse = specs.clone();
    reverse.reverse();
    let permuted = ss::connect_mixed_fiber_cover(&cover, &reverse, 100000).unwrap();
    assert_eq!(
        permuted.components().unwrap().components(),
        owned.components()
    );
}
#[test]
fn actual_distinct_root_components_have_complete_cross_component_separation() {
    let originals = fixture::sources();
    let mut a = originals.first().clone();
    let mut b = originals.second().clone();
    for row in &mut a.control_points {
        for (j, p) in row.iter_mut().enumerate() {
            p[2] = [0.1875, -0.3125, 0.1875][j];
        }
    }
    for row in &mut b.control_points {
        for p in row {
            p[2] = 0.;
        }
    }
    let source = FiberSources::new(&a, &b).unwrap();
    let fibers = [([0.2, 0.3], [0.1, 0.4]), ([0.7, 0.8], [0.6, 0.9])]
        .into_iter()
        .map(|(v, t)| {
            source
                .certify(
                    [[0., 1.], v, [0.2, 0.55], t],
                    FiberAxis::FirstU,
                    FiberLimits::default(),
                )
                .unwrap()
                .into_fiber()
                .unwrap()
        })
        .collect::<Vec<_>>();
    let cover = ss::cover_mixed_fiber_surfaces(&fibers, CoverageLimits::default())
        .unwrap()
        .into_coverage()
        .unwrap();
    let r = ss::connect_mixed_fiber_cover(&cover, &[], 100000).unwrap();
    let owned = r.components().expect(r.reason());
    owned.reverify().unwrap();
    assert_eq!(owned.components(), &[vec![0], vec![1]]);
    for upper in [false, true] {
        assert_eq!(owned.components_reaching_boundary(FiberAxis::FirstU, upper), [0, 1]);
        assert!(owned.components_reaching_boundary(FiberAxis::FirstV, upper).is_empty());
        let witnesses = owned.boundary_witnesses(FiberAxis::FirstU, upper);
        for (i, witness) in witnesses.iter().enumerate() {
            assert_eq!((witness.component, witness.chart), (i, i));
            assert_eq!(witness.parameters[0], [if upper { 1. } else { 0. }; 2]);
            let point = owned.qualify_boundary_point(witness, FiberLimits::default()).unwrap();
            point.reverify().unwrap();
            let mut changed = witness.clone();
            changed.component = 1 - i;
            assert!(owned.qualify_boundary_point(&changed, FiberLimits::default()).is_err());
            let v = [0.25, 0.75][i];
            assert!(witness.parameters[1][0] <= v && v <= witness.parameters[1][1]);
        }
    }
    assert_eq!(owned.separations().len(), 1);
    let proof = &owned.separations()[0];
    assert_eq!(proof.charts, [0, 1]);
    assert!(proof.intervals[0][1] < proof.intervals[1][0]);
}
#[test]
fn coverage_and_bridges_share_one_original_work_budget() {
    let (cover, specs) = connected();
    let r = ss::connect_mixed_fiber_cover(&cover, &specs, 100000).unwrap();
    let exact = r.rectangles();
    assert!(exact > cover.report().rectangles);
    ss::connect_mixed_fiber_cover(&cover, &specs, exact)
        .unwrap()
        .components()
        .unwrap()
        .reverify()
        .unwrap();
    for budget in [1, cover.report().rectangles, exact - 1] {
        let short = ss::connect_mixed_fiber_cover(&cover, &specs, budget).unwrap();
        assert!(short.components().is_none());
        assert!(short.rectangles() <= budget);
    }
    let mut wrong = specs;
    wrong[0].charts = [0, 99];
    assert!(ss::connect_mixed_fiber_cover(&cover, &wrong, 100000).is_err());
}

#[test]
fn oriented_open_path_joins_two_original_charts_at_one_shared_root() {
    let mut saddle = fixture::sources().first().clone();
    saddle.degree_u = 1;
    saddle.degree_v = 1;
    saddle.knots_u = vec![0.,0.,1.,1.];
    saddle.knots_v = saddle.knots_u.clone();
    saddle.weights = vec![vec![1.;2];2];
    saddle.control_points = [0.,1.].map(|u| [0.,1.].map(|v| vec![u,v,u*v]).to_vec()).to_vec();
    let mut crossing = saddle.clone();
    crossing.control_points = [0.,1.].map(|u| [0.,1.].map(|v| {
        let x = (1.+u)/4.;
        let y = (1.+v)/4.;
        vec![x,y,x*y+u-0.5]
    }).to_vec()).to_vec();
    let source = FiberSources::new(&crossing, &saddle).unwrap();
    let charts = [[0.,0.625],[0.375,1.]].map(|v| {
        source.certify([[0.3,0.7],v,[0.2,0.55],[0.19,0.57]], FiberAxis::FirstV,
            FiberLimits::default()).unwrap().into_fiber().unwrap()
    });
    let coverage = ss::cover_mixed_fiber_surfaces(&charts, Default::default()).unwrap().into_coverage().unwrap();
    let spec = FiberBridgeSpec { charts: [0,1], domain: [[0.3,0.7],[0.4,0.6],[0.2,0.55],[0.19,0.57]] };
    let owner = ss::connect_mixed_fiber_cover(&coverage, &[spec], 100000).unwrap().into_components().unwrap();
    let path = owner.oriented_open_path(0, FiberLimits::default()).unwrap();
    assert_eq!(path.ports().len(), 3);
    assert!(path.spans().iter().map(|s| (s.chart,s.forward)).eq([(0,true),(1,true)]));
    let edges = path.root_edges(Default::default()).unwrap();
    assert_eq!(edges.len(), 2);
    assert!(edges[0].end().point().same_selector(edges[1].start().point()));
    let join = path.parameter_station(0, 1., FiberLimits::default()).unwrap();
    assert_eq!(join, path.parameter_station(1, 0., FiberLimits::default()).unwrap());
    for (span, v) in [(0, 0.25), (1, 0.75)] {
        let uv = path.parameter_station(span, 0.5, FiberLimits::default()).unwrap();
        let world = path.world_station(span, 0.5, FiberLimits::default()).unwrap();
        for (range, exact) in world.iter().zip([0.375, (1.+v)/4., 0.375*(1.+v)/4.]) {
            assert!(range[0] <= exact && exact <= range[1]);
        }
        for (range, exact) in uv.iter().zip([0.5, v, 0.375, (1.+v)/4.]) {
            assert!(range[0] <= exact && exact <= range[1]);
        }
    }
    assert_eq!(path.ports()[1].domain()[1], [0.5;2]);
}
