use brep_core::{
    analytic::{cylinder, frustum, sphere_pole_charts, torus, tube},
    retained_uv_boolean::merge_surface_grid_faces,
};
use std::{collections::BTreeSet, f64::consts::PI};

#[test]
fn coalesced_charts_keep_original_seam_incidence_and_cover_every_face() {
    let mut failures = Vec::new();
    for (name, m, count, volume) in [
        ("cylinder", cylinder(2., 8.).unwrap(), 4, 32. * PI),
        ("cone", frustum(4., 0., 6.).unwrap(), 4, 32. * PI),
        ("taper", frustum(3., 1., 5.).unwrap(), 4, 65. * PI / 3.),
        ("tube", tube(3., 1., 5.).unwrap(), 8, 40. * PI),
        ("torus", torus(3., 1.).unwrap(), 16, 6. * PI * PI),
        ("sphere", sphere_pole_charts(2.).unwrap(), 8, 32. * PI / 3.),
    ] {
        for n in [2, count] {
            let report =
                merge_surface_grid_faces(&m, &(0..n).collect::<Vec<_>>(), 1_000_000).unwrap();
            let merged = report.model;
            for detail in [4, 12] {
                let mesh = match geometry_bridge::brep::nurbs(&merged, detail) {
                    Ok(m) => m,
                    Err(e) => {
                        failures.push(format!("{name} {n} {detail}: {e:?}"));
                        continue;
                    }
                };
                let r = mesh.built.report;
                let ids = mesh.face_ids.into_iter().collect::<BTreeSet<_>>();
                let rel = (r.signed_volume_mm3 / volume - 1.).abs();
                if !r.closed
                    || ids.len() != merged.faces.len()
                    || rel > if detail == 4 { 0.1 } else { 0.025 }
                {
                    failures.push(format!(
                        "{name} {n} {detail}: closed={} volume error={rel} faces={}",
                        r.closed,
                        ids.len()
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"))
}
