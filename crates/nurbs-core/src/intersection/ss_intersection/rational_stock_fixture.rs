use super::*;

pub(super) fn sources() -> FiberSources {
    let z = [
        [-1854, -702, -318, -702, -1854],
        [225, 801, 993, 801, 225],
        [0; 5],
        [-225, -801, -993, -801, -225],
        [1854, 702, 318, 702, 1854],
    ];
    let mut graph = Surface {
        degree_u: 4,
        degree_v: 4,
        knots_u: [vec![0.; 5], vec![1.; 5]].concat(),
        knots_v: [vec![0.; 5], vec![1.; 5]].concat(),
        periodic_u: false,
        periodic_v: false,
        control_points: (0..5)
            .map(|i| {
                (0..5)
                    .map(|j| {
                        vec![
                            i as f64 / 4.,
                            j as f64 / 4.,
                            z[i][j] as f64 / 256. + (i * j) as f64 / 128.,
                        ]
                    })
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 5]; 5],
    };
    graph.weights[2][2] = 1.25;
    graph.control_points[2][2][0] += 1. / 32.;
    let cap = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        periodic_u: false,
        periodic_v: false,
        weights: vec![vec![1.; 2]; 2],
        control_points: [-1., 3.]
            .map(|x| [-1., 2.].map(|y| vec![x, y, x * y / 8.]).to_vec())
            .to_vec(),
    };
    FiberSources::new(&graph, &cap).unwrap()
}

#[test]
fn rational_stock_boundary_ports_belong_to_one_parameter_component() {
    let owner = discover_regular_ss_components(&sources(), ClosedSSBuildLimits {
        max_charts: 192,
        max_repairs: 128,
        seed_steps: 32,
        proposal_rectangles: 250000,
        coverage: CoverageLimits { max_cells: 65536, max_rectangles: 100000, max_depth: 32 },
        components: MixedComponentDiscoveryLimits { max_bridges: 191, ..Default::default() },
        ..Default::default()
    }).unwrap();
    let components = owner.proof();
    assert_eq!(components.simple_boundary_root_counts(), Some([[0, 0], [1, 1], [0, 0], [0, 0]]));
    let low = components.components_reaching_boundary(FiberAxis::FirstV, false);
    let high = components.components_reaching_boundary(FiberAxis::FirstV, true);
    assert_eq!(low.len(), 1, "lower boundary components {low:?}");
    assert_eq!(low, high, "upper boundary components {high:?}");
    let ports = components.complete_simple_boundary_ports().expect("complete simple shore census");
    assert_eq!(ports[low[0]].len(), 2);
    assert_eq!(ports.iter().map(Vec::len).sum::<usize>(), 2);
    use num_rational::BigRational as Q;
    for upper in [false, true] {
        let exact = [
            Q::new(1.into(), 2.into()),
            Q::from_integer(i32::from(upper).into()),
            Q::new(3.into(), 8.into()),
            Q::new((if upper { 2 } else { 1 }).into(), 3.into()),
        ];
        for witness in components.boundary_witnesses(FiberAxis::FirstV, upper) {
            let point = components.qualify_boundary_point(&witness, FiberLimits::default()).unwrap();
            point.reverify().unwrap();
            for ([a, b], value) in witness.parameters.into_iter().zip(&exact) {
                assert!(Q::from_float(a).unwrap() <= *value && *value <= Q::from_float(b).unwrap());
            }
        }
    }
    let path = components.oriented_open_path(low[0], FiberLimits::default()).unwrap();
    assert_eq!(path.spans().len()+1, path.ports().len());
    let edges = path.root_edges(OriginalSsCurveLimits::default()).unwrap();
    assert_eq!(edges.len(), path.spans().len());
    assert!(edges.windows(2).all(|pair| pair[0].end().point().same_selector(pair[1].start().point())));
    for span in 0..path.spans().len() {
        let world = path.world_station(span, 0.5, FiberLimits::default()).unwrap();
        assert!(world.iter().all(|r| r[0].is_finite() && r[0] <= r[1]));
    }
    owner.reverify().unwrap();
}
