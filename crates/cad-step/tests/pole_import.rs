//! Whole-edge use through a collapsed chart boundary. The spatial edge has
//! two quadratic branches while its UV path is linear on each half.
use brep_core::{Coedge, Edge, Face, FaceUse, Loop, Model, Shell, Vertex};
use nurbs_core::{curve::Curve, surface::Surface};

fn crossing(reversed: bool, swap: bool) -> Model {
    let mut m = Model::empty(1e-7).unwrap();
    let xyz = [[0., 1., 0.], [1., 1., 0.], [0.5, 1., 0.]];
    let chart = |u: f64, v: f64| if swap { vec![v, 1. - u] } else { vec![u, v] };
    let uv = [chart(0., 1.), chart(1., 1.), chart(0.5, 1.)];
    let tip = vec![0.; 3];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: if swap {
            vec![
                vec![tip.clone(), tip.clone()],
                vec![xyz[1].to_vec(), xyz[0].to_vec()],
            ]
        } else {
            vec![
                vec![tip.clone(), xyz[0].to_vec()],
                vec![tip.clone(), xyz[1].to_vec()],
            ]
        },
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let mut controls = vec![
        xyz[0].to_vec(),
        vec![0.25, 0.5, 0.],
        tip,
        vec![0.25, 0.5, 0.],
        xyz[1].to_vec(),
    ];
    if reversed {
        controls.reverse();
    }
    m.vertices = xyz.map(|point| Vertex { point }).to_vec();
    m.edges.push(Edge {
        degenerate: false,
        vertices: if reversed { [1, 0] } else { [0, 1] },
        curve: Curve {
            degree: 2,
            knots: vec![0., 0., 0., 0.5, 0.5, 1., 1., 1.],
            weights: vec![1.; 5],
            periodic: false,
            control_points: controls,
        },
    });
    let path = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        weights: vec![1.; 3],
        periodic: false,
        control_points: vec![uv[0].clone(), chart(0.5, 0.), uv[1].clone()],
    };
    let mut coedges = vec![Coedge::new(0, reversed, path)];
    for i in 1..3 {
        let j = (i + 1) % 3;
        let curve = Curve::from_polyline(vec![xyz[i].to_vec(), xyz[j].to_vec()]).unwrap();
        m.edges.push(Edge {
            degenerate: false,
            vertices: [i, j],
            curve,
        });
        let pc = Curve::from_polyline(vec![uv[i].clone(), uv[j].clone()]).unwrap();
        coedges.push(Coedge::new(i, false, pc));
    }
    m.loops.push(Loop { coedges });
    m.faces.push(Face {
        surface,
        outer: 0,
        holes: vec![],
    });
    m.shells.push(Shell {
        faces: vec![FaceUse {
            face: 0,
            reversed: swap,
        }],
        closed: false,
    });
    m.rebuild_topology_ids();
    m.validate_continuous(100_000).unwrap();
    m
}

fn round_trip(
    source: &Model,
    step: bool,
) -> (
    Model,
    Vec<cad_step::TrimRepair>,
    cad_step::StepIdentityReport,
) {
    if step {
        let (text, _, _) = cad_step::export_step_v9(source).unwrap();
        let (model, _, report) = cad_step::import_step_v9(&text).unwrap();
        (model, report.trim_repairs, report.identity)
    } else {
        let (text, _, _) = cad_step::export_iges_v2(source).unwrap();
        let (model, _, report) = cad_step::import_iges_v2(&text).unwrap();
        (model, report.trim_repairs, report.identity)
    }
}

#[test]
fn step_and_iges_split_every_pole_branch_once_and_recheck_both_clocks() {
    for step in [false, true] {
        for reversed in [false, true] {
            for swap in [false, true] {
                let input = crossing(reversed, swap);
                let (model, repairs, ids) = round_trip(&input, step);
                assert_eq!(repairs.len(), 1);
                let r = &repairs[0];
                assert_eq!(r.action, "splitDegeneratePole");
                assert!(r.entity > 0 && r.curve.is_some() && r.agreement_cells >= 2);
                assert_eq!(model.vertices[3].point, [0.; 3]);
                assert_eq!(model.edges.len(), 4);
                assert_eq!(model.loops[0].coedges.len(), 4);
                assert_eq!(model.edges[0].curve.domain(), [0., 0.5]);
                assert_eq!(model.edges[3].curve.domain(), [0.5, 1.]);
                assert!(!ids.preserved);
                assert_eq!(ids.preserved_count + ids.lost_count, 9);
                assert_eq!(ids.preserved_count + ids.created_count, 11);
                model.validate_continuous(100_000).unwrap();
                let (again, repairs, ids) = round_trip(&model, step);
                assert!(repairs.is_empty());
                assert!(ids.preserved);
                assert_eq!(again.1.edges, model.1.edges);
                assert_eq!(again.1.vertices, model.1.vertices);
            }
        }
    }
}

#[test]
fn split_tangent_with_no_knot_at_the_pole_and_a_control_outside_the_chart() {
    // (u,v) = (t, (2t-1)^2), S(u,v) = (uv, v, 0).
    for reversed in [false, true] {
        let mut input = crossing(reversed, false);
        let mut controls = vec![
            vec![0., 1., 0.],
            vec![1. / 3., -1. / 3., 0.],
            vec![-2. / 3., -1. / 3., 0.],
            vec![1., 1., 0.],
        ];
        if reversed {
            controls.reverse();
        }
        input.edges[0].curve = Curve {
            degree: 3,
            knots: [vec![0.; 4], vec![1.; 4]].concat(),
            control_points: controls,
            weights: vec![1.; 4],
            periodic: false,
        };
        input.loops[0].coedges[0].pcurve = Curve {
            degree: 2,
            knots: [vec![0.; 3], vec![1.; 3]].concat(),
            control_points: vec![vec![0., 1.], vec![0.5, -1.], vec![1., 1.]],
            weights: vec![1.; 3],
            periodic: false,
        };
        input.validate_continuous(128).unwrap();
        for step in [true, false] {
            let (model, repairs, _) = round_trip(&input, step);
            assert_eq!(repairs.len(), 1);
            assert_eq!(repairs[0].action, "splitDegeneratePole");
            assert_eq!(model.edges[0].curve.domain(), [0., 0.5]);
            assert_eq!(model.edges[3].curve.domain(), [0.5, 1.]);
            assert!(model.vertices[3].point.iter().all(|x| x.abs() < 1e-12));
            model.validate_continuous(128).unwrap();
            let (again, repairs, ids) = round_trip(&model, step);
            assert!(repairs.is_empty());
            assert!(ids.preserved);
            assert_eq!(again.edges.len(), 4);
        }
    }
}
