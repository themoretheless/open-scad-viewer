use brep_core::{
    Model,
    analysis::{BoundaryMassBounds, CertifiedInterval, boundary_mass_bounds, mass_properties},
    boolean, cuboid,
    graph_columns::{GraphBooleanOperation as Op, column_boolean, make_column},
};

fn contains(x: CertifiedInterval, y: f64) {
    assert!(x.lower <= y && y <= x.upper, "{x:?} does not enclose {y}");
}
fn compare(model: &Model) -> BoundaryMassBounds {
    let r = boundary_mass_bounds(model, 1e-8, 4096).unwrap();
    assert!(r.within_tolerance, "{r:?}");
    let q = mass_properties(model, 1e-10, 1_000_000).unwrap();
    contains(r.volume_mm3, q.signed_volume_mm3);
    contains(r.surface_area_mm2, q.surface_area_mm2);
    for i in 0..3 {
        contains(r.centroid[i], q.centroid[i]);
        for j in 0..3 {
            contains(r.inertia_mm5[i][j], q.inertia_mm5[i][j]);
        }
    }
    r
}
fn column(z: impl Fn(usize, usize) -> f64, base: f64) -> Model {
    let roof = nurbs_core::patches::bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64 / 2., j as f64 / 2., z(i, j)])
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap();
    make_column(roof, base, 1e-7).unwrap()
}
#[test]
fn translated_box_does_not_lose_central_inertia_to_large_world_coordinates() {
    let a = 999_996.;
    let solid = cuboid([a, -a, a], [a + 2., -a + 3., a + 4.]).unwrap();
    let r = boundary_mass_bounds(&solid, 1e-8, 128).unwrap();
    assert!(r.within_tolerance, "{r:?}");
    contains(r.surface_area_mm2, 52.);
    contains(r.volume_mm3, 24.);
    for (i, x) in [a + 1., -a + 1.5, a + 2.].into_iter().enumerate() {
        contains(r.centroid[i], x);
        for j in 0..3 {
            contains(
                r.inertia_mm5[i][j],
                if i == j { [50., 40., 26.][i] } else { 0. },
            );
        }
    }
}
#[test]
fn separated_layers_are_individually_measured_and_keep_their_ids() {
    let outer = column(|i, j| 2. + (i * j) as f64 / 16., 0.);
    let inner = column(|i, j| 1. + (i * j) as f64 / 16., 0.25);
    let mut result = column_boolean(&outer, &inner, Op::Difference { minuend: 0 }).unwrap();
    let key = result.1.edges[0];
    result
        .1
        .local_tolerances_mm
        .insert(key, result.tolerance_mm);
    let raw = result.clone();
    let mut volumes = vec![];
    for i in 0..2 {
        let m = result.isolated_body(i).unwrap();
        assert_eq!(m.1.bodies, vec![result.1.bodies[i]]);
        assert_eq!(
            m.1.local_tolerances_mm.contains_key(&key),
            m.1.edges.contains(&key)
        );
        volumes.push(compare(&m).volume_mm3);
    }
    volumes.sort_by(|x, y| x.lower.total_cmp(&y.lower));
    contains(volumes[0], 0.25);
    contains(volumes[1], 1.);
    contains(compare(&result).volume_mm3, 1.25);
    assert!(result.isolated_body(2).is_err());
    assert_eq!(result, raw);
}
#[test]
fn cavity_surface_adds_area_and_removes_volume_and_inertia() {
    let outer = cuboid([-2.; 3], [2.; 3]).unwrap();
    let inner = cuboid([-1.; 3], [1.; 3]).unwrap();
    let m = boolean(&outer, &inner, "difference").unwrap();
    let r = compare(&m);
    contains(r.volume_mm3, 56.);
    contains(r.surface_area_mm2, 120.);
    contains(r.inertia_mm5[2][2], (4f64.powi(5) - 2f64.powi(5)) / 6.);
}
#[test]
fn rational_elliptic_trim_on_curved_column_has_enclosed_volume_and_centroid() {
    let k = [0.25, -0.25, 0.25];
    let a = column(|i, j| 2. + k[i] + k[j] - 0.0625, 0.);
    let b = column(|_, _| 2., 0.);
    let lens = column_boolean(&b, &a, Op::Difference { minuend: 0 }).unwrap();
    let r = boundary_mass_bounds(&lens, 1e-7, 4096).unwrap();
    assert!(r.within_tolerance, "{r:?}");
    contains(r.volume_mm3, std::f64::consts::PI / 512.);
    contains(r.centroid[0], 0.5);
    contains(r.centroid[1], 0.5);
    contains(r.centroid[2], 2. - 1. / 48.);
}
#[test]
fn incomplete_geometry_and_invalid_tolerances_never_report_success() {
    let mut solid = cuboid([0.; 3], [1.; 3]).unwrap();
    assert!(boundary_mass_bounds(&solid, 1e-10, 1).is_err());
    assert!(boundary_mass_bounds(&solid, f64::NAN, 100).is_err());
    solid.shells[0].faces[0].reversed ^= true;
    assert!(boundary_mass_bounds(&solid, 1e-6, 1024).is_err());
}

#[test]
fn diagonal_cut_tapering_walls_converge_without_shifting_the_tips() {
    let first = column(|i, j| 1. + (i + j) as f64 / 2. + (i * j) as f64 / 16., 0.);
    let second = column(|i, j| 2. + (i * j) as f64 / 16., 0.);
    for (a, b) in [(&first, &second), (&second, &first)] {
        let cut = column_boolean(a, b, Op::Difference { minuend: 0 }).unwrap();
        let r = boundary_mass_bounds(&cut, 1e-7, 512).unwrap();
        assert!(r.within_tolerance, "{r:?}");
        contains(r.volume_mm3, 1. / 6.);
    }
}

#[test]
fn rational_sphere_and_torus_include_the_analytic_area_and_central_inertia() {
    use brep_core::{
        analytic::{sphere_pole_charts, torus},
        retained_uv_boolean::merge_surface_grid_faces,
    };
    use std::f64::consts::PI;
    for (source, n, area, volume, per_mass) in [
        (
            sphere_pole_charts(2.).unwrap(),
            8,
            16. * PI,
            32. * PI / 3.,
            [1.6; 3],
        ),
        (
            torus(3., 1.).unwrap(),
            16,
            12. * PI * PI,
            6. * PI * PI,
            [5.125, 5.125, 9.75],
        ),
    ] {
        let merged =
            merge_surface_grid_faces(&source, &(0..n).collect::<Vec<_>>(), 1_000_000).unwrap();
        let r = boundary_mass_bounds(&merged.model, 1e-8, 4096).unwrap();
        assert!(r.within_tolerance, "{r:?}");
        contains(r.surface_area_mm2, area);
        contains(r.volume_mm3, volume);
        for (i, coefficient) in per_mass.iter().enumerate() {
            contains(r.centroid[i], 0.);
            for j in 0..3 {
                contains(
                    r.inertia_mm5[i][j],
                    if i == j { coefficient * volume } else { 0. },
                );
            }
        }
    }
}
