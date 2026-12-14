use brep_core::region_replacement::ridge_corner::{
    RidgeFillet, RidgeStock, ridge_corner_stock, round_ridge_corner,
};

fn stock(rim: &[[i32; 2]]) -> RidgeStock {
    RidgeStock {
        apex: [0., 0., 18.],
        base_z_mm: 0.,
        rim: rim
            .iter()
            .map(|[x, y]| [*x as f64, *y as f64, 6.])
            .collect(),
        tolerance_mm: 1e-7,
    }
}
fn quad() -> RidgeStock {
    stock(&[[-12, -12], [12, -12], [12, 12], [-12, 12]])
}
fn blend(n: usize) -> RidgeFillet {
    RidgeFillet {
        radii_mm: (0..n).map(|i| 0.75 + i as f64 * 0.125).collect(),
        transition_mm: [3., 8.],
        crown_radius_mm: None,
        trim_to_walls: false,
    }
}
#[test]
fn four_arms_have_independent_radii_and_exact_design_volume() {
    let stock = quad();
    let blank = ridge_corner_stock(&stock).unwrap();
    let original = blank.clone();
    let plan = blend(4);
    let out = round_ridge_corner(&blank, &stock, &plan).unwrap();
    let report = &out.report;
    assert_eq!(report.original_volume_mm3, 5760.);
    assert_eq!(report.centre_mm, [0., 0., 12.5]);
    assert!(report.volume_mm3 > 3456. && report.volume_mm3 < report.original_volume_mm3);
    assert!(report.max_position_gap_mm < stock.tolerance_mm);
    assert!(report.max_gradient_gap < 1e-6);
    assert!(report.max_hessian_gap_per_mm < 1e-5);
    assert_eq!(report.arms.len(), 4);
    for (i, a) in report.arms.iter().enumerate() {
        assert_eq!(a.requested_radius_mm, plan.radii_mm[i]);
        assert!(
            a.radius_interval_mm
                .iter()
                .all(|r| (r - plan.radii_mm[i]).abs() < stock.tolerance_mm)
        );
    }
    assert_eq!(out.model.faces.len(), report.roof_faces + 5);
    assert!(out.model.persistent_naming_complete());
    assert_eq!(blank, original);
    out.model.validate_continuous(1_000_000).unwrap();
}

#[test]
fn three_and_five_sided_roofs_have_one_common_crown() {
    for mut s in [
        stock(&[[-12, -8], [12, -8], [0, 14]]),
        stock(&[[-12, -7], [2, -13], [13, -2], [6, 13], [-10, 9]]),
    ] {
        for p in s.rim.iter_mut().chain([&mut s.apex]) {
            p[0] += 13.5;
            p[1] -= 24.75;
        }
        let n = s.rim.len();
        let blank = ridge_corner_stock(&s).unwrap();
        let mut p = blend(n);
        p.crown_radius_mm = Some(480.);
        let r = round_ridge_corner(&blank, &s, &p).unwrap();
        assert_eq!(r.report.corner_radius_mm, 480.);
        assert_eq!(r.report.arms.len(), n);
        assert_eq!(r.report.centre_mm, [13.5, -24.75, 12.5]);
        assert!(r.report.smooth_edges.len() > n * 4);
        assert!(r.report.material_allowance_mm < s.tolerance_mm);
        assert!(r.report.minimum_height_mm > 0.);
    }
}

#[test]
fn refuse_collisions_reversed_rims_bad_crowns_and_stale_carriers() {
    let stock = quad();
    let blank = ridge_corner_stock(&stock).unwrap();
    let mut reverse = stock.clone();
    reverse.rim.reverse();
    assert!(ridge_corner_stock(&reverse).is_err());
    for plan in [
        blend(3),
        RidgeFillet {
            radii_mm: vec![7.; 4],
            ..blend(4)
        },
        RidgeFillet {
            radii_mm: vec![0.; 4],
            ..blend(4)
        },
        RidgeFillet {
            crown_radius_mm: Some(0.1),
            ..blend(4)
        },
        RidgeFillet {
            transition_mm: [8., 7.],
            ..blend(4)
        },
    ] {
        assert!(round_ridge_corner(&blank, &stock, &plan).is_err());
    }
    let mut stale = blank.clone();
    stale.faces[1].surface.control_points[0][0][2] += 1e-9;
    assert!(round_ridge_corner(&stale, &stock, &blend(4)).is_err());
    assert_eq!(blank, ridge_corner_stock(&stock).unwrap());
}

#[test]
fn overlapping_ramps_add_without_a_second_cut() {
    let s = quad();
    let b = ridge_corner_stock(&s).unwrap();
    let plan = RidgeFillet {
        radii_mm: vec![6.0, 5.5, 5.75, 5.25],
        ..blend(4)
    };
    let r = round_ridge_corner(&b, &s, &plan).unwrap();
    assert!(r.report.interacting_faces.len() >= 4);
    assert!(r.report.arms.len() == 4);
    r.model.validate_continuous(1_000_000).unwrap();
}

#[test]
fn overflow_is_an_explicit_wall_intersection() {
    let s = quad();
    let b = ridge_corner_stock(&s).unwrap();
    let mut plan = RidgeFillet {
        radii_mm: vec![7., 1., 8., 0.75],
        ..blend(4)
    };
    assert!(round_ridge_corner(&b, &s, &plan).is_err());
    plan.trim_to_walls = true;
    let out = round_ridge_corner(&b, &s, &plan).unwrap();
    assert_eq!(out.report.clipped_ends, [0, 2]);
    for i in 0..=4 {
        assert_eq!(
            out.model.faces[out.report.roof_faces + i].surface,
            b.faces[4 + i].surface
        );
    }
    plan.transition_mm = [5., 12.1];
    assert!(round_ridge_corner(&b, &s, &plan).is_err());
}

#[test]
fn oblique_ridges_with_sloping_end_walls_do_not_share_a_height_clock() {
    let mut s = stock(&[[-10, -7], [8, -11], [14, 1], [4, 12], [-9, 10], [-14, 1]]);
    for (p, z) in s.rim.iter_mut().zip([6.3, 5.9, 5.5, 6.5, 5.8, 6.]) {
        p[2] = z;
    }
    let b = ridge_corner_stock(&s).unwrap();
    let out = round_ridge_corner(&b, &s, &blend(6)).unwrap();
    assert_eq!(out.report.arms.len(), 6);
    assert!(out.report.clipped_ends.is_empty());
    assert!(out.report.volume_mm3 < out.report.original_volume_mm3);
}
