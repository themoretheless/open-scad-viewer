use brep_core::{AlgebraicModel, ExactBooleanOptions, ExactModel, minkowski3d::curved, operations};
use num_rational::BigRational as Q;
use num_traits::{One, ToPrimitive, Zero};
use nurbs_core::surface::Surface;
#[cfg(feature = "codec")]
use value_codec::{Deserialize, Serialize};
fn q(n: i64, d: i64) -> Q {
    Q::new(n.into(), d.into())
}
fn choose(n: usize, k: usize) -> Q {
    (0..k).fold(Q::one(), |v, j| {
        v * Q::from_integer((n - j).into()) / Q::from_integer((j + 1).into())
    })
}
fn surface(p: &[Vec<Q>]) -> Surface {
    surface_degree(p, 2)
}
fn surface_degree(p: &[Vec<Q>], d: usize) -> Surface {
    let mut net = vec![vec![vec![0.; 3]; d + 1]; d + 1];
    for i in 0..=d {
        for j in 0..=d {
            let mut z = Q::zero();
            for (y, row) in p.iter().enumerate() {
                for (x, c) in row.iter().enumerate() {
                    if x <= i && y <= j {
                        z += c * choose(i, x) / choose(d, x) * choose(j, y) / choose(d, y);
                    }
                }
            }
            let f = z.to_f64().unwrap();
            assert_eq!(Q::from_float(f).unwrap(), z);
            net[i][j] = vec![i as f64 / d as f64, j as f64 / d as f64, f];
        }
    }
    Surface {
        degree_u: d,
        degree_v: d,
        knots_u: [vec![0.; d + 1], vec![1.; d + 1]].concat(),
        knots_v: [vec![0.; d + 1], vec![1.; d + 1]].concat(),
        control_points: net,
        weights: vec![vec![1.; d + 1]; d + 1],
        periodic_u: false,
        periodic_v: false,
    }
}
fn caps() -> (Surface, Surface) {
    let lower = vec![vec![Q::zero(), Q::zero(), q(1, 8)], vec![], vec![q(1, 4)]];
    // Difference 1/64 - (u-1/4)^2 - (v-1/4)^2.
    let upper = vec![
        vec![q(-7, 64), q(1, 2), q(-7, 8)],
        vec![q(1, 2)],
        vec![q(-3, 4)],
    ];
    (surface(&upper), surface(&lower))
}
fn witness() -> Vec<Vec<[String; 2]>> {
    vec![vec![["4".into(), "1".into()]]]
}
#[test]
fn exact_model_owns_algebraic_edges_without_rational_curve_proxies() {
    let (upper, lower) = caps();
    let region = curved::certify_graph_region_brep(&upper, &lower, &witness(), None).unwrap();
    let model = AlgebraicModel::from_region(region, 1e-6).unwrap();
    model.reverify().unwrap();
    let t = model.topology();
    assert_eq!(t.faces.len(), 2);
    assert_eq!(t.bodies.len(), 1);
    assert_eq!(t.genus(), 0);
    assert!(!t.edges.is_empty());
    for i in 0..t.edges.len() {
        let b = model
            .edge_parameter_enclosure(i, &["1".into(), "4".into()])
            .unwrap();
        assert_eq!(b[0][0], ["1".to_string(), "4".to_string()]);
    }
    #[cfg(feature = "codec")]
    {
        let value = model.to_value();
        let decoded = AlgebraicModel::from_value(value.clone()).unwrap();
        assert_eq!(decoded.topology(), model.topology());
        let mut forged = value;
        forged["topology"]["edges"][0]["curve"]["domainEdge"] = value_codec::json!(999999);
        assert!(AlgebraicModel::from_value(forged).is_err());
    }
}
#[test]
fn typed_boolean_of_independent_graph_slabs_returns_new_algebraic_model() {
    let (upper, lower) = caps();
    let a = curved::GraphSlab::new(surface(&[vec![q(-2, 1)]]), upper).unwrap();
    let b = curved::GraphSlab::new(lower, surface(&[vec![q(2, 1)]])).unwrap();
    let result = operations::boolean_exact(
        &ExactModel::GraphSlab(a.clone()),
        &ExactModel::GraphSlab(b.clone()),
        "intersection",
        &ExactBooleanOptions::default(),
    )
    .unwrap();
    let ExactModel::Algebraic(model) = result else {
        panic!("An exact algebraic result must not be downgraded to rational curves");
    };
    model.reverify().unwrap();
    assert_eq!(model.topology().bodies.len(), 1);
    assert!(
        operations::boolean_exact(
            &ExactModel::GraphSlab(a),
            &ExactModel::GraphSlab(b),
            "union",
            &ExactBooleanOptions::default()
        )
        .is_err()
    );
}

#[test]
fn surface_source_branch_graph_and_boolean_receipts_are_not_interchangeable() {
    let (upper, lower) = caps();
    let g = curved::certify_surface_algebraic_branches(&upper, &lower).unwrap();
    g.reverify().unwrap();
    assert!(g.branches().certificate().edges.len() >= 2);
    let a = curved::GraphSlab::new(surface(&[vec![q(-2, 1)]]), upper.clone()).unwrap();
    let b = curved::GraphSlab::new(lower, surface(&[vec![q(2, 1)]])).unwrap();
    let op =
        brep_core::algebraic_model::certify_graph_slab_boolean(&a, &b, &witness(), 1e-6).unwrap();
    brep_core::algebraic_model::verify_graph_slab_boolean(&a, &b, op.model(), op.certificate())
        .unwrap();
    let mut bad = op.certificate().clone();
    bad.input_sources[0][0] = String::new();
    assert!(
        brep_core::algebraic_model::verify_graph_slab_boolean(&a, &b, op.model(), &bad).is_err()
    );
    let mut changed = upper;
    changed.control_points[1][1][2] += 0.125;
    assert!(
        curved::verify_surface_algebraic_branches(
            &changed,
            g.carriers().last().unwrap(),
            g.certificate()
        )
        .is_err()
    );
}

#[test]
fn nonrational_quartic_boundary_is_stored_as_an_algebraic_edge() {
    let lower = surface_degree(&[vec![q(0, 1), q(0, 1), q(3, 8)], vec![], vec![q(3, 8)]], 4);
    let upper = surface_degree(
        &[
            vec![q(-93, 4096), q(3, 16), q(-3, 4), q(3, 1), q(-3, 1)],
            vec![q(3, 16)],
            vec![q(-3, 4)],
            vec![q(3, 1)],
            vec![q(-3, 1)],
        ],
        4,
    );
    let a = curved::GraphSlab::new(surface(&[vec![q(-2, 1)]]), upper).unwrap();
    let b = curved::GraphSlab::new(lower, surface(&[vec![q(2, 1)]])).unwrap();
    let m = vec![vec![["1".into(), "64".into()]]];
    let result = brep_core::algebraic_model::certify_graph_slab_boolean(&a, &b, &m, 1e-6).unwrap();
    result.model().reverify().unwrap();
    let point = result
        .model()
        .edge_parameter_enclosure(0, &["3".into(), "16".into()])
        .unwrap();
    assert_ne!(point[1][0], point[1][1]);
    assert!(result.model().carriers().iter().all(|s| s.degree_u == 4));
}

#[test]
fn exact_intersection_is_commutative_and_algebraic_identity_remains_edit_safe() {
    let (upper, lower) = caps();
    let a = curved::GraphSlab::new(surface(&[vec![q(-2, 1)]]), upper).unwrap();
    let b = curved::GraphSlab::new(lower, surface(&[vec![q(2, 1)]])).unwrap();
    let first =
        brep_core::algebraic_model::certify_graph_slab_boolean(&a, &b, &witness(), 1e-6).unwrap();
    let reverse =
        brep_core::algebraic_model::certify_graph_slab_boolean(&b, &a, &witness(), 1e-6).unwrap();
    assert!(reverse.certificate().envelope_reversed);
    assert_eq!(first.model().topology(), reverse.model().topology());
    brep_core::algebraic_model::verify_graph_slab_boolean(
        &b,
        &a,
        reverse.model(),
        reverse.certificate(),
    )
    .unwrap();
    let model = ExactModel::Algebraic(first.into_model());
    let result = operations::boolean_exact(
        &model,
        &model,
        "difference",
        &ExactBooleanOptions::default(),
    )
    .unwrap();
    let ExactModel::Nurbs(empty) = result else {
        panic!("Expected empty exact identity result");
    };
    assert!(empty.is_empty());
}

#[test]
fn rational_nurbs_carriers_keep_source_weights_in_the_branch_certificate() {
    // W=1+12u-12u² has degree-four Bernstein controls [1,4,5,4,1].
    // The authored poles below represent affine X=u exactly, despite weights.
    let height = vec![
        vec![q(-105, 64), q(15, 2), q(-105, 8)],
        vec![q(15, 2)],
        vec![q(-59, 4)],
    ];
    let w = [q(1, 1), q(12, 1), q(-12, 1)];
    let weights = [1., 4., 5., 4., 1.];
    let x = [0., 0.0625, 0.5, 0.9375, 1.];
    let mut numerator = vec![vec![Q::zero(); 5]; 3];
    for (j, row) in height.iter().enumerate() {
        for (i, c) in row.iter().enumerate() {
            for (k, w) in w.iter().enumerate() {
                numerator[j][i + k] += c * w;
            }
        }
    }
    let mut s = surface_degree(&[vec![q(0, 1)]], 4);
    s.degree_v = 2;
    s.knots_v = vec![0., 0., 0., 1., 1., 1.];
    s.control_points = vec![vec![vec![0.; 3]; 3]; 5];
    s.weights = weights.iter().map(|&v| vec![v; 3]).collect();
    for i in 0..5 {
        for j in 0..3 {
            let mut z = Q::zero();
            for b in 0..=j {
                for a in 0..=i {
                    z += &numerator[b][a] * choose(i, a) / choose(4, a) * choose(j, b)
                        / choose(2, b);
                }
            }
            z /= Q::from_float(weights[i]).unwrap();
            let f = z.to_f64().unwrap();
            assert_eq!(Q::from_float(f).unwrap(), z);
            s.control_points[i][j] = vec![x[i], j as f64 / 2., f];
        }
    }
    let lower = surface(&[vec![q(0, 1), q(0, 1), q(15, 8)], vec![], vec![q(1, 4)]]);
    let proof = curved::certify_surface_algebraic_branches(&s, &lower).unwrap();
    proof.reverify().unwrap();
    assert_eq!(proof.carriers()[0].weights, s.weights);
    assert!(!proof.branches().certificate().edges.is_empty());
}

#[cfg(feature = "codec")]
#[test]
fn tagged_exact_geometry_roundtrips_and_unknown_geometry_does_not_fall_back() {
    let (upper, lower) = caps();
    let a =
        ExactModel::GraphSlab(curved::GraphSlab::new(surface(&[vec![q(-2, 1)]]), upper).unwrap());
    let b =
        ExactModel::GraphSlab(curved::GraphSlab::new(lower, surface(&[vec![q(2, 1)]])).unwrap());
    let a = ExactModel::from_value(a.to_value()).unwrap();
    let b = ExactModel::from_value(b.to_value()).unwrap();
    let result = operations::boolean(&a, &b, "intersection").unwrap();
    let value = result.to_value();
    let json = value_codec::to_string(&value).unwrap();
    let restored: ExactModel = value_codec::from_str(&json).unwrap();
    let ExactModel::Algebraic(model) = &restored else {
        panic!("Algebraic geometry was lost on persistence");
    };
    model.reverify().unwrap();

    let containing_slab = ExactModel::GraphSlab(
        curved::GraphSlab::new(surface(&[vec![q(-2, 1)]]), surface(&[vec![q(2, 1)]])).unwrap(),
    );
    let repeated = operations::boolean(&restored, &containing_slab, "intersection").unwrap();
    assert_eq!(repeated.to_value(), value);
    let removed = operations::boolean(&restored, &containing_slab, "difference").unwrap();
    assert!(matches!(removed, ExactModel::Nurbs(model) if model.is_empty()));

    let mut bad = value;
    bad["kind"] = value_codec::json!("nurbs");
    assert!(ExactModel::from_value(bad).is_err());
}

#[test]
fn standard_boolean_keeps_ruled_closure_for_full_graph_overlap() {
    let flat = |z| surface(&[vec![q(z, 1)]]);
    let first = ExactModel::GraphSlab(curved::GraphSlab::new(flat(0), flat(2)).unwrap());
    let second = ExactModel::GraphSlab(curved::GraphSlab::new(flat(1), flat(3)).unwrap());
    let third =
        ExactModel::GraphSlab(curved::GraphSlab::new(flat(1), surface(&[vec![q(3, 2)]])).unwrap());
    let overlap = operations::boolean(&first, &second, "intersection").unwrap();
    let reverse = operations::boolean(&second, &first, "intersection").unwrap();
    let (ExactModel::GraphSlab(slab), ExactModel::GraphSlab(reverse)) = (&overlap, reverse) else {
        panic!("Full overlap must retain all ruled sides");
    };
    assert_eq!(slab.lower(), &flat(1));
    assert_eq!(slab.upper(), &flat(2));
    assert_eq!(slab.lower(), reverse.lower());
    assert_eq!(slab.upper(), reverse.upper());

    let zero = ["0".into(), "1".into()];
    let one = ["1".into(), "1".into()];
    let half = ["1".into(), "2".into()];
    let middle = ["3".into(), "2".into()];
    assert_eq!(
        slab.evaluate_side_rational(0, &half, &half).unwrap(),
        [half.clone(), zero.clone(), middle,]
    );
    for side in 0..3 {
        assert_eq!(
            slab.evaluate_side_rational(side, &one, &half).unwrap(),
            slab.evaluate_side_rational((side + 1) % 3, &zero, &half)
                .unwrap()
        );
    }
    assert!(slab.evaluate_side_rational(3, &half, &half).is_err());

    let second_overlap = operations::boolean(&overlap, &third, "intersection").unwrap();
    let ExactModel::GraphSlab(second_overlap) = second_overlap else {
        panic!("A subsequent intersection must keep the common cap and the closure");
    };
    assert_eq!(second_overlap.lower(), &flat(1));
    assert_eq!(second_overlap.upper(), &surface(&[vec![q(3, 2)]]));

    let empty = operations::boolean(&overlap, &overlap, "difference").unwrap();
    assert!(matches!(
        operations::boolean(&empty, &third, "union").unwrap(),
        ExactModel::GraphSlab(_)
    ));
}

#[test]
fn standard_boolean_replays_algebraic_cell_selection() {
    let (upper, lower) = caps();
    let ratio = |n: i64, d: i64| [n.to_string(), d.to_string()];
    let height = vec![
        vec![ratio(-7, 64), ratio(1, 2), ratio(-1, 1)],
        vec![ratio(1, 2)],
        vec![ratio(-1, 1)],
    ];
    let make = |selection| {
        let region = curved::certify_graph_region_brep_factored(
            &upper,
            &lower,
            &witness(),
            std::slice::from_ref(&height),
            selection,
        )
        .unwrap();
        ExactModel::Algebraic(AlgebraicModel::from_region(region, 1e-6).unwrap())
    };
    let full = make(None);
    let slab = ExactModel::GraphSlab(
        curved::GraphSlab::new(surface(&[vec![q(-2, 1)]]), surface(&[vec![q(2, 1)]])).unwrap(),
    );
    let clipped = operations::boolean(&slab, &full, "intersection").unwrap();
    let (ExactModel::Algebraic(clipped), ExactModel::Algebraic(source)) = (clipped, &full) else {
        panic!("A containing slab must preserve the algebraic result");
    };
    assert_eq!(clipped.topology(), source.topology());
    assert!(operations::boolean(&slab, &full, "difference").is_err());

    let empty_cells = make(Some(&[]));
    for operation in ["union", "difference", "xor"] {
        let result = operations::boolean(&full, &empty_cells, operation).unwrap();
        let (ExactModel::Algebraic(result), ExactModel::Algebraic(source)) = (result, &full) else {
            panic!("The selected material must retain its algebraic topology");
        };
        assert_eq!(result.topology(), source.topology());
        result.reverify().unwrap();
    }
    let empty = operations::boolean(&full, &empty_cells, "intersection").unwrap();
    assert!(matches!(&empty, ExactModel::Nurbs(model) if model.is_empty()));
    assert!(matches!(
        operations::boolean(&full, &empty, "union").unwrap(),
        ExactModel::Algebraic(_)
    ));
}

#[cfg(feature = "codec")]
#[test]
fn clipped_graph_wall_difference_survives_json() {
    let slab = |dx: f64| {
        let cap = |z| {
            let mut s = surface(&[vec![q(z, 1)]]);
            for p in s.control_points.iter_mut().flatten() {
                p[0] += dx;
            }
            s
        };
        ExactModel::GraphSlab(curved::GraphSlab::new(cap(0), cap(1)).unwrap())
    };
    let overlap = operations::boolean(&slab(0.), &slab(0.25), "intersection").unwrap();
    let ExactModel::Nurbs(body) = &overlap else {
        panic!("Expected a sewn horizontal prism")
    };
    assert_eq!(body.faces.len(), 5);
    assert!(body.shells.iter().all(|s| s.closed));
    let restored: ExactModel =
        value_codec::from_str(&value_codec::to_string(&overlap).unwrap()).unwrap();
    let cutter = ExactModel::Nurbs(brep_core::cuboid([0., -1., -1.], [0.5, 2., 2.]).unwrap());
    let cut = |m: &ExactModel| operations::boolean(m, &cutter, "difference").unwrap();
    let first = cut(&overlap);
    let second = cut(&restored);
    assert_eq!(first.to_value(), second.to_value());
    let ExactModel::Nurbs(body) = first else {
        panic!("Expected a cut solid")
    };
    assert!(!body.vertices.is_empty());
    assert!(body.vertices.iter().all(|v| v.point[0] >= 0.5));
}

#[cfg(feature = "codec")]
#[test]
fn affine_caps_meet_on_seam_and_partial_walls_survive_json_cut() {
    let a = ExactModel::GraphSlab(
        curved::GraphSlab::new(
            surface(&[vec![q(-2, 1)]]),
            surface(&[vec![q(-1, 4), q(1, 1)]]),
        )
        .unwrap(),
    );
    let b = ExactModel::GraphSlab(
        curved::GraphSlab::new(surface(&[vec![q(0, 1)]]), surface(&[vec![q(2, 1)]])).unwrap(),
    );
    let overlap = operations::boolean(&a, &b, "intersection").unwrap();
    let ExactModel::Nurbs(wedge) = &overlap else {
        panic!("Expected closed wedge")
    };
    assert_eq!((wedge.vertices.len(), wedge.faces.len()), (4, 4));
    assert_eq!(wedge.shells.len(), 1);
    assert!(wedge.shells[0].closed);
    let restored: ExactModel =
        value_codec::from_str(&value_codec::to_string(&overlap).unwrap()).unwrap();
    let cutter = ExactModel::Nurbs(brep_core::cuboid([-1., -1., -1.], [2., 0.125, 2.]).unwrap());
    let cut = |model: &ExactModel| operations::boolean(model, &cutter, "difference").unwrap();
    let result = cut(&overlap);
    assert_eq!(result.to_value(), cut(&restored).to_value());
    let ExactModel::Nurbs(body) = result else {
        panic!("Expected retained wedge")
    };
    assert!(!body.vertices.is_empty());
    assert!(body.vertices.iter().all(|v| v.point[1] >= 0.125));
}

#[test]
fn curved_cap_partial_wall_has_two_algebraic_endpoints() {
    // Lower height v² and upper height v² + 1/8 - (u-1/2)² - v.
    let upper = surface(&[
        vec![q(-1, 8), q(1, 1), q(-1, 1)],
        vec![q(-1, 1)],
        vec![q(1, 1)],
    ]);
    let lower = surface(&[vec![], vec![], vec![q(1, 1)]]);
    let a = curved::GraphSlab::new(surface(&[vec![q(-3, 1)]]), upper).unwrap();
    let b = curved::GraphSlab::new(lower, surface(&[vec![q(3, 1)]])).unwrap();
    let walls = a.intersection_wall_intervals(&b).unwrap();
    assert_eq!(walls.len(), 1);
    let wall = &walls[0];
    assert_eq!(wall.side, 0);
    assert_eq!(
        wall.polynomial,
        vec![
            ["-1".into(), "8".into()],
            ["1".into(), "1".into()],
            ["-1".into(), "1".into()]
        ] as Vec<[String; 2]>
    );
    let half = ["1".into(), "2".into()];
    let point = a
        .evaluate_intersection_wall(&b, wall, &half, &half)
        .unwrap();
    assert_eq!(
        point,
        [
            half.clone(),
            ["0".into(), "1".into()],
            ["1".into(), "16".into()]
        ]
    );
    assert!(
        a.evaluate_intersection_wall(&b, wall, &["0".into(), "1".into()], &half)
            .is_err()
    );
    for isolator in &wall.endpoints {
        assert_ne!(isolator[0], isolator[1]);
    }
}

#[cfg(feature = "codec")]
#[test]
fn closed_curved_wall_difference_replays_after_json() {
    let cap = |offset| {
        surface(&[
            vec![offset + q(1, 8), q(1, 2), q(-1, 2)],
            vec![q(-1, 1)],
            vec![q(1, 1)],
        ])
    };
    let floor = surface(&[vec![q(1, 8), q(-1, 2), q(1, 2)], vec![], vec![q(1, 1)]]);
    let flat = |z| surface(&[vec![q(z, 1)]]);
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let body = operations::boolean(
        &slab(flat(-3), cap(q(-1, 8))),
        &slab(floor, flat(3)),
        "intersection",
    )
    .unwrap();
    let restore = |m: &ExactModel| {
        value_codec::from_str::<ExactModel>(&value_codec::to_string(m).unwrap()).unwrap()
    };
    let cutter = slab(cap(q(-7, 32)), flat(3));
    let check = |m: &ExactModel, den: &str| {
        let ExactModel::Algebraic(m) = m else {
            panic!("Expected an algebraic shell")
        };
        let t = m.topology();
        assert_eq!(
            (
                t.vertices.len(),
                t.edges.len(),
                t.faces.len(),
                t.bodies.len()
            ),
            (2, 3, 3, 1)
        );
        assert!(t.shells[0].closed);
        for vertex in &t.vertices {
            let cut = &m.certificate().partition.arrangement.cuts[vertex.point.selector.cut];
            assert_ne!(cut.parameter[0], cut.parameter[1]);
        }
        for edge in 0..t.edges.len() {
            let mut uses = Vec::new();
            for face_use in &t.shells[0].faces {
                for coedge in &t.loops[t.faces[face_use.face].outer].coedges {
                    if coedge.edge == edge {
                        uses.push(coedge.reversed ^ face_use.reversed);
                    }
                }
            }
            uses.sort();
            assert_eq!(uses, [false, true]);
        }
        assert_eq!(
            m.evaluate_face_rational(2, &["1".into(), "2".into()], &["1".into(), "1".into()])
                .unwrap()[2],
            ["1".to_string(), den.to_string()]
        );
        m.reverify().unwrap();
    };
    check(&body, "8");
    let mut forged = body.to_value();
    forged["model"]["topology"]["edges"][0]["railCarrier"] = value_codec::json!(99);
    assert!(ExactModel::from_value(forged).is_err());
    let cut = |m: &ExactModel| operations::boolean(m, &cutter, "difference").unwrap();
    let a = cut(&body);
    let b = cut(&restore(&body));
    check(&a, "32");
    check(&b, "32");
    assert_eq!(a.to_value(), b.to_value());
}

#[cfg(feature = "codec")]
#[test]
fn curved_wall_cut_from_below_replays_after_json() {
    let floor = |offset| {
        surface(&[
            vec![offset + q(1, 8), q(-1, 2), q(1, 2)],
            vec![],
            vec![q(1, 1)],
        ])
    };
    let top = surface(&[
        vec![q(0, 1), q(1, 2), q(-1, 2)],
        vec![q(-1, 1)],
        vec![q(1, 2)],
    ]);
    let flat = |z| surface(&[vec![q(z, 1)]]);
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let body = operations::boolean(
        &slab(flat(-3), top),
        &slab(floor(Q::zero()), flat(3)),
        "intersection",
    )
    .unwrap();
    let tool = slab(flat(-4), floor(q(1, 16)));
    let restored =
        value_codec::from_str::<ExactModel>(&value_codec::to_string(&body).unwrap()).unwrap();
    let cut = |m| operations::boolean(m, &tool, "difference").unwrap();
    let direct = cut(&body);
    let replay = cut(&restored);
    assert_eq!(direct.to_value(), replay.to_value());
    assert_ne!(direct.to_value(), body.to_value());
    for model in [direct, replay] {
        let ExactModel::Algebraic(m) = model else {
            panic!("expected a trimmed shell")
        };
        m.reverify().unwrap();
        assert_eq!(m.topology().shells.len(), 1);
        assert!(m.topology().shells[0].closed);
        assert_eq!(
            m.evaluate_face_rational(2, &["1".into(), "2".into()], &["0".into(), "1".into()])
                .unwrap()[2],
            ["1", "16"]
        );
    }
}

#[cfg(feature = "codec")]
#[test]
fn three_curved_walls_share_pillars_after_standard_difference_and_reload() {
    let cap = |c| surface(&[vec![c, q(0, 1), q(1, 1)], vec![q(-1, 1)], vec![q(-1, 2)]]);
    let floor = surface(&[vec![], vec![], vec![q(1, 2)]]);
    let flat = |z| surface(&[vec![q(z, 1)]]);
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let source = operations::boolean(
        &slab(flat(-4), cap(q(1, 4))),
        &slab(floor, flat(4)),
        "intersection",
    )
    .unwrap();
    let tool_floor = surface(&[
        vec![q(1, 8), q(0, 1), q(1, 2)],
        vec![q(-1, 1)],
        vec![q(-3, 4)],
    ]);
    let tool = slab(tool_floor, flat(5));
    let restored =
        value_codec::from_str::<ExactModel>(&value_codec::to_string(&source).unwrap()).unwrap();
    let cut = |m| operations::boolean(m, &tool, "difference").unwrap();
    let direct = cut(&source);
    let replay = cut(&restored);
    assert_eq!(direct.to_value(), replay.to_value());
    assert_ne!(direct.to_value(), source.to_value());
    for m in [source, direct, replay] {
        let ExactModel::Algebraic(m) = m else {
            panic!("Expected trimmed shell")
        };
        let sides = m
            .certificate()
            .wall_sides
            .values()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(sides, [0, 1, 2].into());
        assert!(m.certificate().lifted_vertices.len() >= 2);
        let t = m.topology();
        assert_eq!(t.shells.len(), 1);
        assert!(t.shells[0].closed);
        for i in 0..t.edges.len() {
            let mut directions = vec![];
            for f in &t.shells[0].faces {
                for e in &t.loops[t.faces[f.face].outer].coedges {
                    if e.edge == i {
                        directions.push(e.reversed ^ f.reversed);
                    }
                }
            }
            directions.sort();
            assert_eq!(directions, [false, true]);
        }
        m.reverify().unwrap();
    }
}

#[cfg(feature = "codec")]
#[test]
fn side_entering_graph_tool_crosses_stock_roof_after_json() {
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let stock = slab(surface(&[vec![q(0, 1)]]), surface(&[vec![q(1, 1)]]));
    let shifted = |p: &[Vec<Q>]| {
        let mut s = surface(p);
        for v in s.control_points.iter_mut().flatten() {
            v[0] += 0.25;
            v[1] -= 0.125;
        }
        s
    };
    let tool = slab(
        shifted(&[vec![q(1, 4)]]),
        shifted(&[vec![q(3, 4), q(1, 1)]]),
    );
    let restore = |m: &ExactModel| {
        value_codec::from_str::<ExactModel>(&value_codec::to_string(m).unwrap()).unwrap()
    };
    let cut = |a, b| operations::boolean(a, b, "difference").unwrap();
    let a = cut(&stock, &tool);
    let b = cut(&restore(&stock), &restore(&tool));
    assert_eq!(a.to_value(), b.to_value());
    let ExactModel::Nurbs(body) = a else {
        panic!("expected planar shell")
    };
    body.validate().unwrap();
    assert_eq!(body.bodies.len(), 1);
    assert_eq!(body.shells.len(), 1);
    assert!(body.shells[0].closed);
    assert!(body.faces.len() > 5);
}

#[cfg(feature = "codec")]
#[test]
fn trimmed_curved_stock_side_difference_survives_json() {
    let cap = |c, linear| surface(&[vec![c, linear, q(1, 1)]]);
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let stock = operations::boolean(
        &slab(cap(q(-2, 1), Q::zero()), cap(q(3, 4), q(-1, 1))),
        &slab(cap(Q::zero(), Q::zero()), cap(q(3, 1), Q::zero())),
        "intersection",
    )
    .unwrap();
    assert!(matches!(stock, ExactModel::Algebraic(_)));
    let shifted = |offset| {
        // x = u+1/4; pull x² back to the independent tool chart.
        let mut s = cap(offset + q(1, 16), q(1, 2));
        for p in s.control_points.iter_mut().flatten() {
            p[0] += 0.25;
            p[1] -= 0.125;
        }
        s
    };
    let tool = slab(shifted(q(1, 8)), shifted(q(1, 4)));
    let restore = |m: &ExactModel| {
        value_codec::from_str::<ExactModel>(&value_codec::to_string(m).unwrap()).unwrap()
    };
    let cut = |a, b| operations::boolean(a, b, "difference").unwrap();
    let direct = cut(&stock, &tool);
    let replay = cut(&restore(&stock), &restore(&tool));
    assert_eq!(direct.to_value(), replay.to_value());
    let ExactModel::Nurbs(body) = direct else {
        panic!("expected trimmed curved B-rep")
    };
    body.validate().unwrap();
    assert_eq!(body.bodies.len(), 1);
    assert_eq!(body.shells.len(), 1);
    assert!(body.shells[0].closed);
    assert!(body.faces.len() > 5);
    // Relative heights below and above the tool, in its removed interval,
    // beyond the crossing roof, and outside its projected footprint.
    for (x, height, material) in [
        (0.375, 0.0625, true),
        (0.375, 0.1875, false),
        (0.375, 0.3125, true),
        (0.5625, 0.15625, false),
        (0.5625, 0.3125, false),
        (0.125, 0.1875, true),
    ] {
        let probe = [x, 0.09375, x * x + height];
        let parity = brep_core::ray_parity::classify_point(
            &body,
            probe,
            &[[0.03125, 0.015625, 1.0], [0.0625, -0.03125, 1.0]],
            1e-7,
            100000,
            200000,
        )
        .unwrap();
        assert_eq!(parity.parity, Some(material), "point {probe:?}");
    }
}

#[cfg(feature = "codec")]
#[test]
fn independent_curvature_side_cut_sews_and_replays() {
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let stock = slab(
        surface(&[vec![q(-1, 1), Q::zero(), q(1, 8)]]),
        surface(&[vec![q(1, 1), Q::zero(), q(1, 4)]]),
    );
    let shift = |mut s: Surface| {
        for p in s.control_points.iter_mut().flatten() {
            p[0] += 0.25;
        }
        s
    };
    // Exact rational floor 1/2 + v² + (3/2)u²/(1+2u).
    // Homogeneous X is u(1+2u), so the projected source chart stays affine.
    let mut floor = surface(&[vec![q(1, 2)], vec![], vec![q(1, 1)]]);
    for (i, row) in floor.control_points.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            floor.weights[i][j] = [1., 2., 3.][i];
            p[0] = [0., 0.25, 1.][i];
            if i == 2 {
                p[2] += 0.5;
            }
        }
    }
    let tool = slab(
        shift(floor),
        shift(surface(&[vec![q(4, 1)], vec![], vec![q(-1, 2)]])),
    );
    let restore = |m: &ExactModel| {
        value_codec::from_str::<ExactModel>(&value_codec::to_string(m).unwrap()).unwrap()
    };
    let cut = |a, b| operations::boolean(a, b, "difference").unwrap();
    let before = cut(&stock, &tool);
    let after = cut(&restore(&stock), &restore(&tool));
    let result = restore(&before);
    for other in [&after, &result] {
        assert_eq!(before.to_value(), other.to_value());
        let (ExactModel::Envelope(a), ExactModel::Envelope(b)) = (&before, other) else {
            panic!("expected original curved carriers")
        };
        assert_eq!(a.topology(), b.topology());
        assert_eq!(a.partition(), b.partition());
        assert_eq!(b.topology().shells.len(), 1);
        assert_eq!(b.topology().bodies.len(), 1);
        assert!(b.topology().shells[0].closed);
        let ratio = |n: i64, d: i64| [n.to_string(), d.to_string()];
        for (u, v, roof) in [
            (ratio(1, 8), ratio(1, 8), ratio(257, 256)), // outside footprint
            (ratio(1, 2), ratio(1, 4), ratio(5, 8)),     // tool floor
            (ratio(1, 4), ratio(1, 4), ratio(65, 64)),   // step includes retained wall
            (ratio(1, 4), ratio(3, 4), ratio(65, 64)),   // untouched corner
        ] {
            assert_eq!(b.columns(&u, &v).unwrap()[0][1], roof);
        }
    }
}

#[cfg(feature = "codec")]
#[test]
fn independent_curved_cutter_retains_material_above_and_below() {
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let stock = slab(
        surface(&[vec![q(-1, 1), Q::zero(), q(1, 8)]]),
        surface(&[vec![q(1, 1), Q::zero(), q(1, 4)]]),
    );
    let shift = |mut s: Surface| {
        for p in s.control_points.iter_mut().flatten() {
            p[0] += 0.25;
        }
        s
    };
    let tool = slab(
        shift(surface(&[vec![], vec![], vec![q(1, 8)]])),
        shift(surface(&[vec![q(1, 2), Q::zero(), q(1, 8)], vec![q(1, 1)]])),
    );
    let restore = |m: &ExactModel| {
        value_codec::from_str::<ExactModel>(&value_codec::to_string(m).unwrap()).unwrap()
    };
    let cut = |a, b| operations::boolean(a, b, "difference").unwrap();
    let before = cut(&stock, &tool);
    let after = cut(&restore(&stock), &restore(&tool));
    let (ExactModel::Envelope(a), ExactModel::Envelope(b)) = (&before, &after) else {
        panic!("expected algebraic trim curves")
    };
    assert_eq!(a.topology(), b.topology());
    assert_eq!(a.partition(), b.partition());
    assert!(b.topology().shells[0].closed);
    assert_eq!(b.topology().bodies.len(), 1);
    let r = |n: i64, d: i64| [n.to_string(), d.to_string()];
    assert_eq!(
        b.columns(&r(1, 2), &r(1, 4)).unwrap(),
        vec![[r(-31, 32), r(1, 128)], [r(97, 128), r(17, 16)]]
    );
}

#[cfg(feature = "codec")]
#[test]
fn independent_graph_difference_owns_an_enclosed_cavity() {
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let stock = slab(
        surface(&[vec![q(-2, 1), Q::zero(), q(1, 8)]]),
        surface(&[vec![q(2, 1)], vec![], vec![q(1, 4)]]),
    );
    let inset = |z| {
        let mut s = surface(&[vec![q(z, 1)]]);
        for p in s.control_points.iter_mut().flatten() {
            p[0] = 0.25 + p[0] * 0.25;
            p[1] = 0.25 + p[1] * 0.25;
        }
        s
    };
    let tool = slab(inset(-1), inset(1));
    let restore = |m: &ExactModel| {
        value_codec::from_str::<ExactModel>(&value_codec::to_string(m).unwrap()).unwrap()
    };
    let cut = |a, b| operations::boolean(a, b, "difference").unwrap();
    let (ExactModel::Envelope(a), ExactModel::Envelope(b)) =
        (cut(&stock, &tool), cut(&restore(&stock), &restore(&tool)))
    else {
        panic!("expected graph overlay")
    };
    assert_eq!(a.topology(), b.topology());
    let t = b.topology();
    assert_eq!(t.bodies.len(), 1);
    assert_eq!(t.bodies[0].inner_shells.len(), 1);
    assert_eq!(t.shells.len(), 2);
    assert!(t.shells.iter().all(|s| s.closed));
}

#[cfg(feature = "codec")]
#[test]
fn independent_cutter_preserves_original_algebraic_stock_trim() {
    let slab = |lo, hi| ExactModel::GraphSlab(curved::GraphSlab::new(lo, hi).unwrap());
    let cap = |z, slope| surface(&[vec![z, slope, q(1, 1)]]);
    let stock = operations::boolean(
        &slab(cap(q(-2, 1), Q::zero()), cap(q(3, 4), q(-1, 1))),
        &slab(cap(Q::zero(), Q::zero()), cap(q(3, 1), Q::zero())),
        "intersection",
    )
    .unwrap();
    assert!(matches!(stock, ExactModel::Algebraic(_)));
    let shift = |mut s: Surface| {
        for p in s.control_points.iter_mut().flatten() {
            p[0] += 0.25;
        }
        s
    };
    let tool = slab(
        shift(surface(&[
            vec![q(5, 16), q(1, 2), q(1, 1)],
            vec![],
            vec![q(1, 1)],
        ])),
        shift(surface(&[vec![q(4, 1)], vec![], vec![q(-1, 2)]])),
    );
    let restore = |m: &ExactModel| {
        value_codec::from_str::<ExactModel>(&value_codec::to_string(m).unwrap()).unwrap()
    };
    let cut = |a, b| operations::boolean(a, b, "difference").unwrap();
    let (ExactModel::Envelope(a), ExactModel::Envelope(b)) =
        (cut(&stock, &tool), cut(&restore(&stock), &restore(&tool)))
    else {
        panic!("expected algebraic overlay")
    };
    assert_eq!(a.topology(), b.topology());
    assert_eq!(a.partition(), b.partition());
    assert_eq!(b.topology().shells.len(), 1);
    assert!(b.topology().shells[0].closed);
    let r = |n: i64, d: i64| [n.to_string(), d.to_string()];
    assert_eq!(
        b.columns(&r(3, 8), &r(1, 8)).unwrap(),
        vec![[r(9, 64), r(13, 32)]]
    );
    assert!(b.columns(&r(7, 8), &r(1, 16)).unwrap().is_empty());
}
