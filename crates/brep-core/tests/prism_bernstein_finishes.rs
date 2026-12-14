use brep_core::{
    Model,
    analysis::mass_properties,
    analytic_features::{
        PrismFinish::{self, Round, Setbacks},
        finish_prism_edges,
    },
    cuboid, extrude_polygon,
    transform::affine,
};

fn spine(m: &Model, x: f64, y: f64) -> usize {
    m.edges
        .iter()
        .position(|e| {
            e.vertices.iter().all(|&v| {
                let p = m.vertices[v].point;
                (x - p[0]).hypot(y - p[1]) < 1e-8
            })
        })
        .unwrap()
}
fn face(m: &Model, edge: usize) -> usize {
    m.faces
        .iter()
        .position(|f| m.loops[f.outer].coedges.iter().any(|c| c.edge == edge))
        .unwrap()
}
fn bevel(m: &Model, edge: usize, order: usize) -> PrismFinish {
    Setbacks {
        edge,
        order,
        face: face(m, edge),
        first_mm: vec![1., 0.8, 1.5],
        other_mm: vec![2., 1.],
    }
}
fn vol(m: &Model) -> f64 {
    mass_properties(m, 1e-7, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}
fn block() -> Model {
    cuboid([0.; 3], [10., 8., 6.]).unwrap()
}

#[test]
fn round_follows_stored_edge_direction_and_integrates_the_actual_law() {
    let m = block();
    for q in [[0., 0.], [10., 0.], [0., 8.], [10., 8.]] {
        let edge = spine(&m, q[0], q[1]);
        let out = finish_prism_edges(
            &m,
            &[Round {
                edge,
                radii_mm: vec![0.5, 2., 1.25],
            }],
        )
        .unwrap();
        let a = &out.result.model;
        let rail = &out.rails[0];
        let s = &a.faces[a
            .1
            .faces
            .iter()
            .position(|id| *id == rail.transition)
            .unwrap()]
        .surface;
        let [start, end] = m.edges[edge].vertices.map(|v| m.vertices[v].point[2]);
        let mut integral = 0.;
        for i in 0..=64 {
            let v = i as f64 / 64.;
            let r = 0.5 * (1. - v).powi(2) + 4. * v * (1. - v) + 1.25 * v * v;
            let center = [
                if q[0] == 0. { r } else { 10. - r },
                if q[1] == 0. { r } else { 8. - r },
            ];
            for u in [0., 0.15, 0.5, 0.8, 1.] {
                let p = s.evaluate(u, v).unwrap().point;
                assert!(((p[0] - center[0]).hypot(p[1] - center[1]) - r).abs() < 1e-9);
                assert!((p[2] - start * (1. - v) - end * v).abs() < 1e-10);
            }
            // Composite Boole quadrature integrates quartics exactly.
            let wt = if i == 0 || i == 64 {
                7.
            } else {
                [14., 32., 12., 32.][i % 4]
            };
            integral += wt * r * r * 2. / (45. * 64.);
        }
        let loss = 6. * (1. - std::f64::consts::FRAC_PI_4) * integral;
        assert!((rail.removed_mm3 - loss).abs() < 1e-10);
        assert!((480. - vol(a) - loss).abs() < 1e-6);
    }
}

#[test]
fn high_order_contacts_are_planar_through_the_specified_derivative() {
    let m = block();
    for order in [0, 2, 3] {
        let i = spine(&m, 0., 0.);
        let out = finish_prism_edges(&m, &[bevel(&m, i, order)]).unwrap();
        let a = &out.result.model;
        let rail = &out.rails[0];
        let s = &a.faces[a
            .1
            .faces
            .iter()
            .position(|id| *id == rail.transition)
            .unwrap()]
        .surface;
        assert_eq!(s.degree_u, order + 1);
        assert_eq!(s.degree_v, 2);
        let mut supports = vec![];
        for end in 0..2 {
            let u = end as f64;
            let p = s.evaluate(u, 0.2).unwrap().point;
            let k = if p[0].abs() < 1e-9 { 0 } else { 1 };
            supports.push(k);
            // Complete Bernstein control rows on the plane imply all
            // mixed contact derivatives vanish in its normal direction.
            for j in 0..=order {
                let row = if end == 0 { j } else { order + 1 - j };
                assert!(s.control_points[row].iter().all(|c| c[k].abs() < 1e-11));
            }
            if order >= 2 {
                for j in 0..=16 {
                    let p = s.evaluate(u, j as f64 / 16.).unwrap();
                    let (a, b) = p.first_derivatives().unwrap();
                    let (c, d, e) = p.second_derivatives().unwrap();
                    assert!([a, b, c, d, e].into_iter().all(|x| x[k].abs() < 1e-10));
                }
            }
        }
        assert_ne!(supports[0], supports[1]);
        assert!((480. - vol(a) - out.removed_mm3).abs() < 1e-6);
    }
}

#[test]
fn mixed_set_on_oblique_prism_is_invariant_under_input_permutation() {
    let corners = [[0., 0.], [12., 0.], [16., 9.], [8., 13.], [-2., 11.]];
    let m = extrude_polygon(&corners, -2., 8.).unwrap();
    let e = corners.map(|p| spine(&m, p[0], p[1]));
    let mut edits = vec![
        bevel(&m, e[2], 2),
        bevel(&m, e[1], 0),
        bevel(&m, e[3], 3),
        Round {
            edge: e[0],
            radii_mm: vec![0.5, 1.1, 1.5, 0.8],
        },
        Round {
            edge: e[4],
            radii_mm: vec![0.45],
        },
    ];
    let placed = affine(
        &m,
        [
            [0.8, 0., 0.6, -9.],
            [0., 1., 0., -4.],
            [-0.6, 0., 0.8, 6.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    for stock in [&m, &placed] {
        let out = finish_prism_edges(stock, &edits).unwrap();
        assert_eq!(out.rails.len(), 5);
        assert_eq!(out.degree, 3);
        assert!(out.min_remaining_mm > 2.);
        assert_eq!(out.result.model.faces.len(), 12);
        assert!(out.result.feature.permits_topology_change() && out.result.audit.ok);
        assert!(out.result.naming_complete);
        assert!((vol(stock) - vol(&out.result.model) - out.removed_mm3).abs() < 1e-6);
        edits.reverse();
        assert_eq!(
            finish_prism_edges(stock, &edits).unwrap().result.model,
            out.result.model
        );
    }
}

#[test]
fn refuses_shared_edge_overflow_interior_coefficients_bad_support_and_nonprisms() {
    let m = block();
    let a = spine(&m, 0., 0.);
    let b = spine(&m, 0., 8.);
    let ok = Round {
        edge: a,
        radii_mm: vec![1., 5., 1.],
    };
    let before = m.clone();
    for other in [
        Round {
            edge: b,
            radii_mm: vec![1., 3., 1.],
        },
        Round {
            edge: b,
            radii_mm: vec![-1.],
        },
        Round {
            edge: b,
            radii_mm: vec![f64::NAN],
        },
        Round {
            edge: b,
            radii_mm: vec![],
        },
        Round {
            edge: b,
            radii_mm: vec![0.5; 9],
        },
        ok.clone(),
        bevel(&m, 0, 3),
        bevel(&m, b, 1),
        Setbacks {
            edge: b,
            face: 0,
            first_mm: vec![2.],
            other_mm: vec![1.],
            order: 0,
        },
    ] {
        assert!(finish_prism_edges(&m, &[ok.clone(), other]).is_err());
    }
    let mut taper = m.clone();
    taper.vertices[7].point[2] += 0.01;
    assert!(finish_prism_edges(&taper, &[ok]).is_err());
    assert_eq!(before, m);
}
