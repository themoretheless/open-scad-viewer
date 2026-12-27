use brep_core::{
    analysis::mass_properties,
    cuboid, extrude_polygon_with_holes,
    prism::{LighteningPlan, lighten},
    solid_audit::audit_solid,
    tube,
};

fn plan(axis: usize) -> LighteningPlan {
    LighteningPlan {
        axis,
        pattern: "grid".to_owned(),
        cell_mm: 9.,
        rib_mm: 1.2,
        rim_mm: 1.,
        bottom_mm: 0.,
        top_mm: 0.,
        seed: 42,
        jitter: 0.6,
        line_width_mm: 0.4,
        perimeters: 2,
    }
}
#[test]
fn through_blind_and_sealed_patterns_in_all_three_coordinate_frames() {
    for axis in 0..3 {
        let min = [2., -17., 60.];
        let mut max = min;
        for (i, n) in [20., 16., 10.].into_iter().enumerate() {
            max[(i + axis + 1) % 3] += n;
        }
        let m = cuboid(min, max).unwrap();
        for (bottom_mm, top_mm) in [(0., 0.), (2., 0.), (0., 3.), (2., 3.)] {
            let opts = LighteningPlan {
                bottom_mm,
                top_mm,
                ..plan(axis)
            };
            let result = lighten(&m, &opts).unwrap_or_else(|e| panic!("{opts:?} {e:?}"));
            let skins = usize::from(bottom_mm > 0.) + usize::from(top_mm > 0.);
            let depth = 10. - bottom_mm - top_mm;
            assert_eq!(result.cut_count, 4);
            assert_eq!(result.skipped, 0);
            assert_eq!(result.model.faces.len(), 6 + 4 * (4 + skins));
            assert_eq!(result.closed_cavities, if skins == 2 { 4 } else { 0 });
            assert_eq!(result.through, skins == 0);
            assert_eq!(
                result.model.bodies[0].inner_shells.len(),
                result.closed_cavities
            );
            for (i, s) in [bottom_mm, top_mm].into_iter().enumerate() {
                assert_eq!(
                    result.model.faces[result.caps[i]].holes.len(),
                    if s == 0. { 4 } else { 0 }
                );
            }
            let report = mass_properties(&result.model, 1e-9, 2_000_000).unwrap();
            let a = 4. * 7.8 * 5.8;
            assert!((report.signed_volume_mm3 - (3200. - a * depth)).abs() < 1e-7);
            assert!(
                (report.surface_area_mm2
                    - (1360. + 4. * (7.8 + 5.8) * 2. * depth + 2. * (skins as f64 - 1.) * a))
                    .abs()
                    < 1e-7
            );
            let center = min[axis]
                + (3200. * 5. - a * depth * (bottom_mm + depth * 0.5)) / (3200. - a * depth);
            assert!((report.centroid[axis] - center).abs() < 1e-7);
            assert!(result.model.persistent_naming_complete());
            for id in &m.1.edges {
                assert!(result.model.1.edges.contains(id));
            }
            assert_eq!(m.faces.len(), 6);
        }
    }
}
#[test]
fn five_print_patterns_retain_one_closed_body_and_are_repeatable() {
    let m = cuboid([-3., 7., -8.], [17., 23., 2.]).unwrap();
    for pattern in ["grid", "web", "honeycomb", "isogrid", "triangles"] {
        let p = LighteningPlan {
            pattern: pattern.into(),
            bottom_mm: 1.,
            ..plan(2)
        };
        let a = lighten(&m, &p).unwrap_or_else(|e| panic!("{pattern} {e:?}"));
        let b = lighten(&m, &p).unwrap();
        assert!(a.cut_count >= 2);
        assert_eq!(a.model.1.faces, b.model.1.faces);
        assert_eq!(a.model.bodies.len(), 1);
        assert!(a.volume_after_mm3 > 0. && a.removed_mm3 > 0.);
        assert!(audit_solid(&a.model).unwrap().sew.complete);
    }
}
/// Cells of a web often come nearest corner to corner.
#[test]
fn a_web_of_any_seed_keeps_its_ribs() {
    let m = cuboid([0.; 3], [30., 24., 6.]).unwrap();
    for seed in 0..32 {
        let p = LighteningPlan {
            pattern: "web".into(),
            cell_mm: 8.,
            rib_mm: 1.35,
            rim_mm: 2.,
            bottom_mm: 0.6,
            seed,
            jitter: 0.7,
            line_width_mm: 0.45,
            perimeters: 3,
            ..plan(2)
        };
        let cut = lighten(&m, &p).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
        assert!(cut.cut_count > 4, "seed {seed}: {}", cut.cut_count);
        assert!(audit_solid(&cut.model).unwrap().sew.complete);
    }
}
#[test]
fn keep_the_complete_rim_around_curved_and_hole_boundaries() {
    let p = LighteningPlan {
        cell_mm: 7.,
        ..plan(2)
    };
    let plate = extrude_polygon_with_holes(
        &[[0., 0.], [30., 0.], [30., 30.], [0., 30.]],
        &[vec![[11., 11.], [11., 19.], [19., 19.], [19., 11.]]],
        -2.,
        4.,
    )
    .unwrap();
    let cut = lighten(&plate, &p).unwrap();
    assert_eq!((cut.cut_count, cut.skipped), (12, 4));
    for i in cut.caps {
        assert_eq!(cut.model.faces[i].holes.len(), 13);
    }
    let ring = tube(22., 4., 8.).unwrap();
    let cut = lighten(&ring, &p).unwrap();
    assert!(cut.skipped > 0 && cut.cut_count > 0);
    for v in cut.model.vertices.iter().skip(ring.vertices.len()) {
        let r = v.point[0].hypot(v.point[1]);
        assert!(r > 5. && r < 21.);
    }
}
#[test]
fn reject_impossible_sizes_spatial_patterns_nonprismatic_sources_and_resource_exhaustion() {
    let m = cuboid([0.; 3], [20., 16., 10.]).unwrap();
    for p in [
        LighteningPlan { axis: 4, ..plan(2) },
        LighteningPlan {
            cell_mm: 0.02,
            rib_mm: 0.005,
            line_width_mm: 0.001,
            ..plan(2)
        },
        LighteningPlan {
            rim_mm: 9.,
            ..plan(2)
        },
        LighteningPlan {
            pattern: "bone".into(),
            ..plan(2)
        },
        LighteningPlan {
            line_width_mm: 0.8,
            ..plan(2)
        },
        LighteningPlan {
            jitter: f64::NAN,
            ..plan(2)
        },
        LighteningPlan {
            top_mm: 5.,
            bottom_mm: 5.,
            ..plan(2)
        },
        LighteningPlan {
            bottom_mm: 1e-10,
            ..plan(2)
        },
    ] {
        assert!(lighten(&m, &p).is_err());
    }
    assert!(lighten(&tube(20., 3., 17.).unwrap(), &plan(1)).is_err());
}
