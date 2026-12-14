use brep_core::{Model, analysis::mass_properties, cuboid, transform::affine};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_4};
use value_codec::{Value, json};

fn edit(m: &Model, e: Value) -> (Model, Value) {
    let out = bridge_cad::request(json!({"op":"brep_direct_edit","model":m,"edit":e})).unwrap();
    (
        value_codec::from_value(out["model"].clone()).unwrap(),
        out["report"].clone(),
    )
}

fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-6, 1_000_000)
        .unwrap()
        .signed_volume_mm3
}

#[test]
fn all_box_edges_preserve_authority_for_both_finishes() {
    let m = cuboid([0.; 3], [10., 8., 6.]).unwrap();
    let t = FRAC_1_SQRT_2;
    let other = affine(
        &m,
        [
            [t, -t, 0., -12.],
            [0.8 * t, 0.8 * t, -0.6, 4.],
            [0.6 * t, 0.6 * t, 0.8, 9.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    for stock in [&m, &other] {
        for (i, edge) in stock.edges.iter().enumerate() {
            let [a, b] = edge.vertices.map(|v| stock.vertices[v].point);
            let length = a
                .into_iter()
                .zip(b)
                .map(|(x, y)| (x - y).powi(2))
                .sum::<f64>()
                .sqrt();
            let name = stock.1.edges[i].to_string();
            for (op, area) in [
                (
                    json!({"kind":"fillet","edge":name,"radiusMm":1.}),
                    1. - FRAC_PI_4,
                ),
                (json!({"kind":"chamfer","edge":name,"distanceMm":1.}), 0.5),
            ] {
                let (result, report) = edit(stock, op);
                assert_eq!(report["edgeId"], name);
                assert_eq!(result.faces.len(), 7);
                assert_eq!(report["closed"], true);
                assert!(
                    (volume(&result) - (480. - area * length)).abs() < 1e-6,
                    "edge {i} {report:?}"
                );
                assert!(result.persistent_naming_complete());
                if area == 0.5 && report["capability"] != "analytic-chamfer/1" {
                    let split = result
                        .1
                        .lineage
                        .iter()
                        .find(|rec| {
                            rec.entity_kind == "edge"
                                && rec.parents == [stock.1.edges[i]]
                                && rec.operation == "split"
                        })
                        .unwrap();
                    assert_eq!(split.children.len(), 2);
                }
                if area != 0.5 {
                    let (_, scan) = edit(&result, json!({"kind":"recognize"}));
                    let f = &scan["features"][0];
                    assert_eq!(f["kind"], "fillet");
                    let (restored, _) = edit(
                        &result,
                        json!({"kind":"remove","feature":"fillet","faceIds":f["faceIds"]}),
                    );
                    assert_eq!(restored.faces.len(), 6);
                    assert!((volume(&restored) - 480.).abs() < 1e-6);
                }
            }
        }
    }
}

#[test]
fn finish_an_open_circular_spine_between_two_ends() {
    let m = brep_core::revolve_angle(&[[1., 0.], [4., 0.], [4., 3.], [1., 3.]], 90.).unwrap();
    let i = m
        .edges
        .iter()
        .position(|e| {
            let p = m.vertices[e.vertices[0]].point;
            e.curve.degree > 1 && p[2].abs() < 1e-7 && (p[0].hypot(p[1]) - 4.).abs() < 1e-7
        })
        .unwrap();
    for e in [
        json!({"kind":"fillet","edge":i,"radiusMm":0.4}),
        json!({"kind":"chamfer","edge":i,"distanceMm":0.4}),
    ] {
        let (out, r) = edit(&m, e);
        assert!(
            r["capability"]
                .as_str()
                .unwrap()
                .starts_with("retained-circular")
        );
        assert!(volume(&out) < volume(&m));
    }
}
