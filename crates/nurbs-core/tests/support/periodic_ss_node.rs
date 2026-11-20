use nurbs_core::{curve::Curve, ss_intersection as ss, surface};
use std::sync::Arc;

pub fn curves() -> [Arc<ss::OriginalSsRootCurve>; 2] {
    let q = |x| num_rational::BigRational::from_float(x).unwrap();
    let profile = Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3., 4., 5.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 0., 0.],
            vec![1., 1., 0.],
            vec![0., 1., 0.],
            vec![0., 0., 0.],
        ],
        weights: vec![1.; 5],
        periodic: true,
    };
    let wall = surface::extrude(&profile, [0., 0., 2.]).unwrap();
    let plane = surface::Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-2., -2., 1.], vec![-2., 2., 1.]],
            vec![vec![2., -2., 1.], vec![2., 2., 1.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let source = ss::FiberSources::new(&wall, &plane).unwrap();
    let curve = |span, seam_u, domain| {
        let original =
            ss::qualify_original_ss_ideal(&source, [span, 1, 1, 1], Default::default()).unwrap();
        let basis = ss::qualify_ss_groebner_basis(&original, Default::default()).unwrap();
        let reduced = ss::qualify_ss_deflated_system(&basis, Default::default()).unwrap();
        let node =
            ss::qualify_ss_root_node(&reduced, [seam_u, 0.5, 0.5, 0.5].map(q), Default::default())
                .unwrap();
        let chart = ss::qualify_ss_blowup_chart(&node, q(0.125), 0, Default::default()).unwrap();
        let arc = ss::qualify_ss_blowup_root_arc(
            &chart,
            domain,
            ss::FiberAxis::FirstU,
            Default::default(),
        )
        .unwrap();
        Arc::new(ss::OriginalSsRootCurve::from_blowup(arc))
    };
    let start = curve(
        1,
        0.,
        [[0.5, 0.625], [0.49, 0.51], [0.55, 0.575], [0.49, 0.51]],
    );
    let end = curve(
        4,
        1.,
        [[0.375, 0.5], [0.49, 0.51], [0.49, 0.51], [0.425, 0.45]],
    );
    [start, end]
}
