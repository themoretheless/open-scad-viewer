//! The two sides of a lens share an entire four-edge contour. A shared
//! diagonal across adjacent arcs would have four incident triangles.
use brep_core::ruled::{Rule::*, Side::Below, build_regions};
use geometry_bridge::brep::nurbs;
use nurbs_core::{patches::bezier, surface::Surface};

fn surface(z: f64, curved: bool) -> Surface {
    let q = [0.25, -0.25, 0.25];
    bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        let dz = if curved { q[i] + q[j] - 1. / 16. } else { 0. };
                        vec![4. * i as f64, 4. * j as f64, z + (i * j) as f64 / 16. + dz]
                    })
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}

#[test]
fn closed_lens_and_pocket_keep_seam_ownership() {
    let (a, b, c) = (surface(0., false), surface(3., false), surface(3., true));
    let lens = Between(1, 2, Some(Below));
    let v = std::f64::consts::PI / 8.;
    for (rules, expected) in [
        (vec![lens], v),
        (vec![Between(0, 1, None), lens, Difference(0, 1)], 192. - v),
    ] {
        let model = build_regions(&[&a, &b, &c], &rules, 1e-6, 250000)
            .unwrap()
            .model;
        let mut previous_error = f64::INFINITY;
        for detail in [2, 7, 24, 32] {
            let t = nurbs(&model, detail)
                .unwrap_or_else(|e| panic!("LOD {detail}, faces {}: {e:?}", model.faces.len()));
            let r = t.built.report;
            assert!(r.closed);
            assert_eq!(r.degenerate_triangles, 0);
            assert_eq!(r.non_manifold_edges, 0);
            assert_eq!(r.orientation_conflicts, 0);
            assert!(r.signed_volume_mm3 > 0.);
            let error = (r.signed_volume_mm3 - expected).abs();
            assert!(error < previous_error);
            previous_error = error;
            assert!(t.face_ids.len() <= 20000);
            if detail == 32 {
                assert!(error < 0.002, "volume error {error}");
            }
            eprintln!(
                "LOD {detail} triangles {} volume {} expected {expected}",
                t.face_ids.len(),
                r.signed_volume_mm3
            );
        }
    }
}
