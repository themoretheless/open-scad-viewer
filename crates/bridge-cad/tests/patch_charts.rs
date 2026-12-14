use bridge_cad::request;
use bridge_codec::{Value, field, json};
use nurbs_core::{NurbsSurface as Surface, bellows, catenoid, optical_shapes};
use std::f64::consts::PI;

fn sample(s: &[Surface], resolution: Value) -> Value {
    let source = s.to_vec();
    let value = request(json!({
      "op":"nurbs_patches_tessellate",
      "patches":{"patches":source,"faceIds":vec![17;s.len()]},
      "segments":resolution,"charts":true
    }))
    .unwrap();
    let p: Vec<f64> = field(&value, "positions").unwrap();
    let ids: Vec<usize> = field(&value, "faceIds").unwrap();
    let global: Vec<usize> = field(&value, "indices").unwrap();
    assert_eq!(ids, vec![17; global.len() / 3]);
    assert!(!ids.is_empty() && ids.len() <= 20_000);
    let mut offset = 0;
    let charts = value["charts"].as_array().unwrap();
    assert_eq!(charts.len(), s.len());
    for (surface, chart) in s.iter().zip(charts) {
        let local: Vec<usize> = field(chart, "indices").unwrap();
        let uv: Vec<f64> = field(chart, "uv").unwrap();
        let evaluator = nurbs_core::surface::SurfaceSampler::new(surface).unwrap();
        let points = uv
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[u, v]| evaluator.evaluate(u, v).unwrap().point)
            .collect::<Vec<_>>();
        for i in local {
            let g = global[offset] * 3;
            for k in 0..3 {
                assert!((points[i][k] - p[g + k]).abs() < 1e-9);
            }
            offset += 1;
        }
    }
    assert_eq!(offset, global.len());
    value
}

#[test]
fn lens_with_and_without_barrel_closes_after_reversing_the_display_only() {
    for sags in [[1., 2.], [0., 2.], [1., 0.], [0., 0.]] {
        for rim in [0., 1.] {
            let h = sags[0] + sags[1] + rim;
            if h == 0. {
                continue;
            }
            let lens = optical_shapes::lens([2., -4., 9.], [4., 3.], sags, h).unwrap();
            let mut s = vec![lens.upper, lens.lower];
            s.extend(lens.barrel);
            let mesh = sample(&s, json!("auto"));
            let r = &mesh["report"];
            assert_eq!(r["closed"], json!(true), "{r:?}");
            assert!(
                mesh["charts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c["flippedForClosure"] == json!(true))
            );
            let exact =
                PI * (12. * rim + 0.75 * sags.iter().map(|a| a * (48. + a * a) / 6.).sum::<f64>());
            let volume: f64 = field(r, "signedVolumeMm3").unwrap();
            eprintln!("sags {sags:?} rim {rim} volume {volume} exact {exact}");
            assert!((volume - exact).abs() < 0.001 * exact);
            // The legacy scalar contract preserves the authored UV winding.
            let legacy = sample(&s, json!(6));
            assert_eq!(legacy["report"]["closed"], json!(false));
            let explicit = sample(&s, json!([6, 24]));
            assert_eq!(explicit["report"]["closed"], json!(true));
            assert!(explicit["report"]["signedVolumeMm3"].as_f64().unwrap() > 0.);
        }
    }
}

#[test]
fn high_aspect_rings_share_one_round_grid_across_profile_splits_and_rims() {
    let s = catenoid::approximate_patches([0.; 3], 1., -5., 5., 0.0001).unwrap();
    let c = sample(&s.patches, json!("auto"));
    assert_eq!(c["report"]["closed"], json!(false));
    assert_eq!(c["report"]["nonManifoldEdges"], json!(0));
    let [u, v]: [usize; 2] = field(&c["charts"][0], "segments").unwrap();
    assert!(u <= 3 && v >= 64, "{u} {v}");
    assert_eq!(
        field::<usize>(&c["report"], "boundaryEdges").unwrap(),
        2 * v
    );
    let shell = bellows::cubic(bellows::Request {
        center: [0.; 3],
        mean_radius: 8.,
        amplitude: 2.,
        height: 24.,
        radial_thickness: 1.,
        periods: 6,
    })
    .unwrap();
    let mut surfaces = shell.outer;
    surfaces.extend(shell.inner);
    surfaces.extend([shell.bottom, shell.top]);
    let b = sample(&surfaces, json!("auto"));
    assert_eq!(b["report"]["closed"], json!(true), "{:?}", b["report"]);
    let volume: f64 = field(&b["report"], "signedVolumeMm3").unwrap();
    // Each cubic half-period has mean outer radius 8 and wall thickness 1.
    let exact = PI * 24. * 15.;
    assert!((volume - exact).abs() < 0.006 * exact, "{volume} {exact}");
    let [u, v]: [usize; 2] = field(&b["charts"][0], "segments").unwrap();
    assert!(u >= 50 && v >= 48, "{u} {v}");
    assert_eq!(b["charts"][4]["segments"], json!([1, v]));
}
