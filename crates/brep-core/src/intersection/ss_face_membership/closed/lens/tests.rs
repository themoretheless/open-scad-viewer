use super::*;
use crate::graph_body::{
    self,
    tests::{column, limits as body_limits},
};
use nurbs_core::ss_intersection as ss;
fn limits() -> GraphLensLimits {
    GraphLensLimits {
        operations: 1000000,
        tolerance_uv: 1e-8,
        face: face::Limits {
            pairs: 10000,
            region_cells: 100000,
            domain_cells: 100000,
            agreement_cells: 100000,
        },
    }
}
use crate::ss_face_membership::closed::boolean::volume_limits;
#[test]
fn actual_inner_difference_sews_original_ss_edges_into_a_closed_lens() {
    let models: [Model; 2] = std::array::from_fn(|side| {
        let mut roof = crate::ss_face_membership::tests::surface(side == 0, 0.0625);
        for p in roof.control_points.iter_mut().flatten() {
            p[2] += 2.;
        }
        column(roof)
    });
    let saved = models.clone();
    let budget = body_limits();
    let bodies = [
        graph_body::qualify(&models[0], 0, 1, &budget).unwrap(),
        graph_body::qualify(&models[1], 0, 1, &budget).unwrap(),
    ];
    let sources =
        ss::FiberSources::new(&models[0].faces[0].surface, &models[1].faces[0].surface).unwrap();
    let intersection = ss::qualify_quadratic_graph_ss(&sources, Default::default()).unwrap();
    let curves = intersection
        .construct_graph_curves_with_dyadic_proposals(
            ss::GraphCurveTolerances {
                world: 1e-7,
                uv: 1e-9,
            },
            Default::default(),
        )
        .unwrap();
    let member = qualify(
        &curves,
        [(&models[0], 0), (&models[1], 0)],
        1e-8,
        Default::default(),
    )
    .unwrap();
    let closed = partition_closed_branches(&member, Default::default()).unwrap();
    let sides = qualify_closed_graph_sides(&closed, Default::default()).unwrap();
    let material =
        qualify_closed_graph_material(&sides, [&bodies[0], &bodies[1]], Default::default())
            .unwrap();
    let lens = assemble_closed_graph_lens(&material, 1, limits()).unwrap();
    assert_eq!(lens.model().faces.len(), 2);
    assert_eq!(
        lens.model().edges.len(),
        intersection.branches()[0].edges.len()
    );
    assert_eq!(
        lens.original_edges(),
        intersection.branches()[0].edges.as_slice()
    );
    assert_eq!(lens.model().vertices.len(), lens.model().edges.len());
    assert_eq!(lens.minuend(), 1);
    let mut tight = limits();
    tight.operations = lens.operations();
    assert!(assemble_closed_graph_lens(&material, 1, tight).is_ok());
    tight.operations -= 1;
    assert!(assemble_closed_graph_lens(&material, 1, tight).is_err());
    assert!(assemble_closed_graph_lens(&material, 0, limits()).is_err());
    let audit = crate::solid_audit::audit_solid(lens.model()).unwrap();
    assert!(audit.ok && audit.sew.complete);
    assert_eq!(models, saved);
    let (contact, work) = crate::shared_boundary::closed_graph::certify(lens.model(), [0, 1], 1000);
    let contact = contact.expect("original coefficient census admits the complete shared cycle");
    assert_eq!(contact.operations(), work);
    assert_eq!(contact.faces(), [0, 1]);
    assert_eq!(contact.edges().len(), lens.model().edges.len());
    assert!(
        crate::shared_boundary::closed_graph::certify(lens.model(), [0, 1], work)
            .0
            .is_some()
    );
    let exhausted = crate::shared_boundary::closed_graph::certify(lens.model(), [0, 1], work - 1);
    assert!(exhausted.0.is_none());
    assert_eq!(exhausted.1, work - 1);
    for (point, inside) in [
        ([0.5, 0.5, 1.96875], true),
        ([0.5, 0.5, 1.875], false),
        ([0.5, 0.5, 2.125], false),
        ([0.125, 0.125, 1.96875], false),
    ] {
        let parity = crate::ray_parity::classify_point(
            lens.model(),
            point,
            &[[0., 0., 1.]],
            1e-8,
            10000,
            100000,
        )
        .unwrap();
        assert_eq!(parity.parity, Some(inside), "{point:?}: {parity:?}");
    }
    let mut damaged = lens.model().clone();
    let pole = &mut damaged.0.loops[0].coedges[0].pcurve.control_points[1][0];
    *pole = pole.next_up();
    damaged.rebuild_topology_ids();
    damaged.validate().unwrap();
    let invalid =
        crate::boundary_embedding::inspect(&damaged, 1e-8, volume_limits().boundary).unwrap();
    assert!(!invalid.proven && !invalid.agreement.all_equal);
    assert!(invalid.intersections.pairs.pairs.iter().all(|p| !matches!(
        p.boundary,
        Some(crate::face_contacts::SharedBoundary::ClosedGraph(_))
    )));
    let report = lens.audit_volume(1e-8, volume_limits()).unwrap();
    assert!(
        report.report().proven,
        "boundary={}, agreement={}, intersections={}, detail={:?}",
        report.report().boundary.proven,
        report.report().boundary.agreement.all_equal,
        report.report().boundary.intersections.absence_proven,
        report.report().boundary.intersections
    );
    let admitted = report
        .into_qualified()
        .unwrap_or_else(|_| panic!("unproven result acquired volume authority"));
    assert_eq!(admitted.model().faces.len(), 2);
}

#[cfg(feature = "codec")]
#[test]
fn standard_difference_sews_oppositely_curved_caps_inside_a_cell_after_json() {
    let make_body = |factor: f64| {
        let mut roof = crate::ss_face_membership::tests::surface(true, 0.0625);
        for point in roof.control_points.iter_mut().flatten() {
            point[2] = 2. + factor * point[2];
        }
        column(roof)
    };
    let vertical = |m: &Model| {
        crate::transform::affine(
            m,
            [
                [0., 0., 1., 0.],
                [1., 0., 0., 0.],
                [0., 1., 0., 0.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    let source = make_body(-1.);
    let cutter = make_body(1.);
    super::super::boolean::closed_difference(&source, &cutter, [0, 1], [0, 1]).unwrap();
    let a = vertical(&source);
    let b = vertical(&cutter);
    let cut = |a, b| crate::boolean(a, b, "difference").unwrap();
    let reload = |model: &Model| {
        value_codec::from_str::<Model>(&value_codec::to_string(model).unwrap()).unwrap()
    };
    let direct = cut(&a, &b);
    assert_eq!(direct, cut(&reload(&a), &reload(&b)));
    assert_eq!(direct.bodies.len(), 1);
    assert_eq!(direct.shells.len(), 1);
    assert!(direct.shells[0].closed);
    assert_eq!(direct.faces.len(), 2);
    assert_eq!(direct.validate().unwrap().boundary_edge_count, 0);
    for vertex in &direct.vertices {
        let [z, x, y] = vertex.point;
        assert!((0. < x && x < 1.) && (0. < y && y < 1.));
        assert!(
            ((x - 0.5).powi(2) + (y - 0.5).powi(2) - 0.0625).abs() < 1e-12
                && (z - 2.).abs() < 1e-12
        );
    }
}

#[cfg(feature = "codec")]
#[test]
fn standard_difference_closed_loop_inside_essential_knot_cell_after_json() {
    use nurbs_core::{editing::exact_surface_knot_insertion, surface::Axis};
    let make = |factor: f64, delta: f64| {
        let mut roof = crate::ss_face_membership::tests::surface(true, 0.0625);
        let q = [0.0625, -0.1875, 0.5625];
        for (i, row) in roof.control_points.iter_mut().enumerate() {
            for (j, p) in row.iter_mut().enumerate() {
                p[2] = 2. + factor * (q[i] + q[j] - 0.015625);
            }
        }
        let mut m = column(roof);
        for axis in [Axis::U, Axis::V] {
            let r =
                exact_surface_knot_insertion::insert(&m.faces[0].surface, axis, 0.5, 2, 1_000_000)
                    .unwrap();
            assert_eq!(r.inserted, 2);
            m.faces[0].surface = r.surface;
        }
        // This pole has support only on the far quarter, away from the perimeter.
        m.faces[0].surface.control_points[3][3][2] += delta;
        m.rebuild_topology_ids();
        crate::transform::affine(
            &m,
            [
                [0., 0., 1., 0.],
                [1., 0., 0., 0.],
                [0., 1., 0., 0.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    let a = make(-0.5, 0.03125);
    let b = make(1., -0.015625);
    let reload =
        |m: &Model| value_codec::from_str::<Model>(&value_codec::to_string(m).unwrap()).unwrap();
    let local = |m: &Model| {
        crate::transform::affine(
            m,
            [
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [1., 0., 0., 0.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    super::super::boolean::difference_in_frame(&local(&a), &local(&b), [0, 1], [0, 1]).unwrap();
    let direct = crate::boolean(&a, &b, "difference").unwrap();
    assert_eq!(
        direct,
        crate::boolean(&reload(&a), &reload(&b), "difference").unwrap()
    );
    assert_eq!(
        (direct.bodies.len(), direct.shells.len(), direct.faces.len()),
        (1, 1, 2)
    );
    assert_eq!(direct, reload(&direct));
    assert!(direct.shells[0].closed);
    assert_eq!(direct.validate().unwrap().boundary_edge_count, 0);
    assert!(!direct.vertices.is_empty());
    for v in &direct.vertices {
        let [h, x, y] = v.point;
        assert!(0. < x && x < 0.5 && 0. < y && y < 0.5);
        assert!(
            ((x - 0.25).powi(2) + (y - 0.25).powi(2) - 0.015625).abs() < 1e-12
                && (h - 2.).abs() < 1e-12
        );
    }
    // At U=V=.75 the middle pole of the far biquadratic cell has basis
    // weight 1/4. This edit reverses the height ordering there, while all
    // four edges of that cell remain in their previous order.
    let mut extra_loop = a.clone();
    extra_loop.faces[0].surface.control_points[3][3][0] += 8.;
    assert!(crate::ss_face_membership::try_closed_difference(&extra_loop, &b).is_none());
}
