use brep_core::{boundary_agreement, cuboid};

#[test]
fn active_edge_uses_carrier_subinterval_for_endpoints_and_face_lifts() {
    let mut model = cuboid([0.; 3], [1.; 3]).unwrap();
    let edge = &mut model.0.edges[0];
    let [a, b] = edge.vertices.map(|vertex| model.0.vertices[vertex].point);
    edge.curve.control_points = vec![
        std::array::from_fn::<_, 3, _>(|i| a[i] - (b[i] - a[i]) / 4.).to_vec(),
        std::array::from_fn::<_, 3, _>(|i| b[i] + (b[i] - a[i]) * 0.75).to_vec(),
    ];
    for use_ in model.0.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
        if use_.edge == 0 {
            let mut extended = use_.clone();
            let pcurve = &mut extended.pcurve;
            let trim = pcurve.domain();
            let first = pcurve.control_points[0].clone();
            let last = pcurve.control_points[1].clone();
            let extrapolate =
                |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| 2. * x - y).collect();
            let middle = first.iter().zip(&last).map(|(a, b)| (a + b) / 2.).collect();
            let before = extrapolate(&first, &last);
            let after = extrapolate(&last, &first);
            pcurve.control_points = vec![before, first, middle, last, after];
            let weight = pcurve.weights[0];
            assert!(pcurve.weights.iter().all(|&w| w == weight));
            pcurve.weights = vec![weight; 5];
            pcurve.knots = vec![
                trim[0] - 1.,
                trim[0] - 1.,
                trim[0],
                (trim[0] + trim[1]) / 2.,
                trim[1],
                trim[1] + 2.,
                trim[1] + 2.,
            ];
            *use_ = extended
                .with_edge_interval(brep_topology::CoedgeTrim {
                    curve_parameter: [0.125, 0.625],
                    pcurve_parameter: trim,
                    periodic_lift: [[0; 2]; 2],
                })
                .unwrap();
        }
    }
    model.validate_active_edge_geometry().unwrap();
    let exact = boundary_agreement::verify_exact_active_edges(&model, 1_000_000).unwrap();
    assert!(exact.all_joins_exact, "{:?}", exact.joins);
    assert!(
        exact.all_equal,
        "{:?}",
        exact
            .uses
            .iter()
            .filter(|use_| !use_
                .decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal))
            .collect::<Vec<_>>()
    );
    assert!(exact.trimmed_join_issues.is_empty());
    assert!(model.validate().is_err());

    let mut drifted = model.clone();
    let face = 0;
    let wire = drifted.faces[face].outer;
    let coedges = &mut drifted.0.loops[wire].coedges;
    let i = coedges.iter().position(|c| c.edge == 0).unwrap();
    let next_edge = coedges[(i + 1) % coedges.len()].edge;
    let vertex = drifted.0.edges[0].vertices[usize::from(!coedges[i].reversed)];
    let mut trim = coedges[i].trim().unwrap();
    trim.pcurve_parameter[1] -= 2_f64.powi(-36);
    coedges[i] = coedges[i].clone().with_edge_interval(trim).unwrap();
    drifted.validate_active_edge_geometry().unwrap();
    let diagnostic = boundary_agreement::verify_exact_active_edges(&drifted, 1_000_000).unwrap();
    assert!(!diagnostic.all_joins_exact);
    assert_eq!(diagnostic.trimmed_join_issues.len(), 1);
    let issue = &diagnostic.trimmed_join_issues[0];
    assert_eq!((issue.face, issue.wire, issue.vertex), (face, wire, vertex));
    assert_eq!(issue.edges, [0, next_edge]);
    assert_eq!(issue.uv_parameters[0], trim.pcurve_parameter[1]);
    assert_eq!(issue.equal, Some(false));

    model.0.edges[0].curve.control_points[0][0] += 0.01;
    assert!(model.validate_active_edge_geometry().is_err());
}
