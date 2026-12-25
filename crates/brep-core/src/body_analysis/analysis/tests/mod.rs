use super::*;
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-7 * b.abs().max(1.), "{a} != {b}");
}
#[test]
fn a_trim_that_only_touches_a_knot_line_needs_no_break() {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 1.], vec![1., 0.]],
        weights: vec![1.; 3],
        periodic: false,
    };
    let mut surface = cuboid([0.; 3], [1.; 3]).unwrap().faces[0].surface.clone();
    surface = surface
        .edit_axis(nurbs_core::surface::Axis::V, |c| c.insert(0.5, 1))
        .unwrap();
    let mut budget = Budget {
        used: 0,
        limit: 200_000,
    };
    let grid = conditioned_surface_grid(&surface, &mut budget).unwrap();
    // The trim touches the inserted knot line v = 0.5 at its apex t = 0.5 and
    // stays on one side of it, so the integrand is smooth across the contact.
    let intervals = trim_intervals(&curve, &grid, 1, 1e-7, &mut budget).unwrap();
    assert_eq!(intervals, vec![[0., 1.]]);
    assert!(
        budget.used > curve.control_points.len(),
        "Root search work must count against the budget"
    );
}
#[test]
fn a_trim_that_grazes_a_knot_line_is_split_around_the_contact() {
    // Foreign files store such trims: the curve runs along the knot line, a
    // little to either side of it, and touches it at no representable root.
    let grid = [vec![0., 1.], vec![0., 0.5, 1.]];
    for lift in [0.3e-10, 1e-10, 1e-8, 1e-6] {
        let curve = Curve {
            degree: 3,
            knots: vec![0., 0., 0., 0., 0.7, 1., 1., 1., 1.],
            control_points: [0., lift, -lift / 3., lift / 7., 0.]
                .iter()
                .enumerate()
                .map(|(i, v)| vec![i as f64 / 4., 0.5 + v])
                .collect(),
            weights: vec![1.; 5],
            periodic: false,
        };
        let mut budget = Budget {
            used: 0,
            limit: 20_000,
        };
        let spans = trim_intervals(&curve, &grid, 0, 1e-7, &mut budget).unwrap();
        assert_eq!(spans[0][0], 0.);
        assert_eq!(spans.last().unwrap()[1], 1.);
        assert!(spans.windows(2).all(|p| p[0][1] == p[1][0]));
        // Every span keeps one side of the line, up to the admitted residual.
        for [a, b] in spans {
            let sides: Vec<f64> = (0..=16)
                .map(|i| curve.evaluate(a + (b - a) * f64::from(i) / 16.).unwrap().point[1] - 0.5)
                .collect();
            assert!(
                sides.iter().all(|v| *v <= 1e-9) || sides.iter().all(|v| *v >= -1e-9),
                "{lift}: {sides:?}"
            );
        }
    }
}
#[test]
fn an_open_sheet_beside_a_body_does_not_stop_its_mass() {
    let mut model = crate::model::boolean_support::stage_bodies(
        &cuboid([0.; 3], [2., 3., 4.]).unwrap(),
        &cuboid([9.; 3], [10.; 3]).unwrap(),
    );
    // The second shell belongs to no body and is not declared closed.
    model.bodies.pop();
    model.1.bodies.pop();
    model.shells[1].closed = false;
    let mass = mass_properties(&model, 1e-7, 200_000).unwrap();
    near(mass.signed_volume_mm3, 24.);
    near(mass.surface_area_mm2, 52.);
    let proven = boundary_mass_bounds(&model, 1e-8, 4096).unwrap();
    assert!(proven.within_tolerance && proven.joints == 0);
    assert!(proven.volume_mm3.lower <= 24. && 24. <= proven.volume_mm3.upper);
    assert!(proven.surface_area_mm2.lower <= 52. && 52. <= proven.surface_area_mm2.upper);
}
#[test]
fn proven_bounds_accept_rounded_corners_and_reach_a_whole_cylinder() {
    let mut model = crate::analytic::frustum(2., 2., 3.).unwrap();
    let exact = boundary_mass_bounds(&model, 1e-8, 4096).unwrap();
    assert!(exact.within_tolerance, "{exact:?}");
    let volume = std::f64::consts::PI * 12.;
    assert!(exact.volume_mm3.lower <= volume && volume <= exact.volume_mm3.upper);
    // Move one UV corner by a rounding error.
    let coedge = &mut model.loops[0].coedges[0];
    let last = coedge.pcurve.control_points.len() - 1;
    let k = usize::from(coedge.pcurve.control_points[last][0] == 0.);
    let corner = &mut coedge.pcurve.control_points[last][k];
    *corner *= 1. - 1e-12;
    let rounded = boundary_mass_bounds(&model, 1e-8, 4096).unwrap();
    assert!(rounded.joints >= 1 && rounded.widest_joint_mm < 1e-10, "{rounded:?}");
    assert!(rounded.within_tolerance);
}
#[test]
fn horizontal_trim_must_split_for_the_green_integral_along_v() {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.5], vec![1., 0.5]],
        weights: vec![1.; 2],
        periodic: false,
    };
    let grid = [vec![0., 0.25, 0.75, 1.], vec![0., 1.]];
    let mut budget = Budget { used: 0, limit: 5000 };
    let along_v = trim_intervals(&curve, &grid, 0, 1e-7, &mut budget).unwrap();
    assert_eq!(along_v, [[0., 0.25], [0.25, 0.75], [0.75, 1.]]);
    let along_u = trim_intervals(&curve, &grid, 1, 1e-7, &mut budget).unwrap();
    assert_eq!(along_u, [[0., 1.]]);
}

#[test]
fn ruled_conical_sector_flux_includes_area_and_second_moments() {
    let m = crate::analytic::frustum(3., 1., 5.).unwrap();
    let p = mass_properties(&m, 1e-8, 200_000).unwrap();
    let pi = std::f64::consts::PI;
    near(p.signed_volume_mm3, pi * 5. * 13. / 3.);
    near(p.centroid[2], 5. * 18. / (4. * 13.));
    near(p.surface_area_mm2, pi * (10. + 4. * 29_f64.sqrt()));
    near(p.inertia_mm5[2][2], pi * 5. * (3_f64.powi(5) - 1.) / 20.);
}

#[test]
fn planar_and_round_solids_match_analytic_mass_properties() {
    let b = mass_properties(&cuboid([1., 2., 3.], [3., 6., 9.]).unwrap(), 1e-7, 200_000).unwrap();
    near(b.signed_volume_mm3, 48.);
    near(b.surface_area_mm2, 88.);
    assert_eq!(b.centroid, [2., 4., 6.]);
    near(b.inertia_mm5[0][0], 48. * (16. + 36.) / 12.);
    let c = mass_properties(&cylinder(3., 8.).unwrap(), 1e-7, 200_000).unwrap();
    near(c.signed_volume_mm3, 72. * std::f64::consts::PI);
    near(c.surface_area_mm2, 66. * std::f64::consts::PI);
    near(c.centroid[2], 4.);
    near(c.inertia_mm5[2][2], c.signed_volume_mm3 * 9. / 2.);
    let t = mass_properties(&tube(3., 2., 8.).unwrap(), 1e-7, 200_000).unwrap();
    near(t.signed_volume_mm3, 40. * std::f64::consts::PI);
    near(t.surface_area_mm2, 90. * std::f64::consts::PI);
    near(t.inertia_mm5[2][2], t.signed_volume_mm3 * 13. / 2.);
}
#[test]
fn world_coordinate_trim_endpoints_preserve_cap_mass() {
    let shell = crate::operations::boolean(
        &cuboid([0.; 3], [40., 30., 20.]).unwrap(),
        &cuboid([2., 2., 2.], [38., 28., 22.]).unwrap(),
        "difference",
    )
    .unwrap();
    let top = shell
        .faces
        .iter()
        .position(|f| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[2] == 20.)
        })
        .unwrap();
    let edited = crate::operations::push_planar_face(&shell, top, 0.5).unwrap();
    near(
        mass_properties(&edited, 1e-7, 200_000)
            .unwrap()
            .signed_volume_mm3,
        7152. + 264. * 0.5,
    );
}
#[test]
fn narrow_world_chart_after_repeated_cap_placement_preserves_mass() {
    let model:Model=value_codec::from_str(include_str!("../../../../../../docs/qualification/cad-roadmap-2026-09-28/p1-development-2026-10-03/whole-wall/rotated-enclosure-mass.json")).unwrap();
    near(
        mass_properties(&model, 1e-7, 300_000)
            .unwrap()
            .signed_volume_mm3,
        7416.,
    );
}
#[test]
fn holes_translations_and_resource_refusals_are_explicit() {
    let outline = [[0., 0.], [4., 0.], [4., 4.], [2., 4.], [2., 2.], [0., 2.]];
    let h = vec![[2.5, 0.5], [2.5, 1.5], [3.5, 1.5], [3.5, 0.5]];
    let mut m = extrude_polygon_with_holes(&outline, &[h], 0., 3.).unwrap();
    let before = mass_properties(&m, 1e-7, 200_000).unwrap();
    near(before.signed_volume_mm3, 33.);
    let delta = [10000., -50000., 70000.];
    for v in &mut m.vertices {
        for i in 0..3 {
            v.point[i] += delta[i];
        }
    }
    for e in &mut m.edges {
        for p in &mut e.curve.control_points {
            for i in 0..3 {
                p[i] += delta[i];
            }
        }
    }
    for f in &mut m.faces {
        for p in f.surface.control_points.iter_mut().flatten() {
            for i in 0..3 {
                p[i] += delta[i];
            }
        }
    }
    let after = mass_properties(&m, 1e-7, 200_000).unwrap();
    near(after.signed_volume_mm3, before.signed_volume_mm3);
    for i in 0..3 {
        near(after.centroid[i], before.centroid[i] + delta[i]);
        near(after.inertia_mm5[i][i], before.inertia_mm5[i][i]);
    }
    assert_eq!(
        mass_properties(&m, 1e-7, 100).unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );
}

fn contains(interval: CertifiedInterval, value: f64) {
    assert!(
        interval.lower <= value && value <= interval.upper,
        "{interval:?} excludes {value}"
    );
}

#[test]
fn certified_mass_encloses_box_cylinder_tube_and_exact_profile() {
    let box_mass = certified_mass_properties(&cuboid([1., 2., 3.], [3., 6., 9.]).unwrap()).unwrap();
    contains(box_mass.volume_mm3, 48.);
    contains(box_mass.surface_area_mm2, 88.);
    assert!(box_mass.audit.ok && box_mass.naming_complete);
    assert_eq!(box_mass.context, box_mass.evidence.context);

    let cylinder_mass = certified_mass_properties(&cylinder(3., 8.).unwrap()).unwrap();
    contains(cylinder_mass.volume_mm3, 72. * std::f64::consts::PI);
    contains(cylinder_mass.inertia_mm5[2][2], 324. * std::f64::consts::PI);

    let tube_mass = certified_mass_properties(&tube(3., 2., 8.).unwrap()).unwrap();
    contains(tube_mass.volume_mm3, 40. * std::f64::consts::PI);
    contains(tube_mass.surface_area_mm2, 90. * std::f64::consts::PI);

    let prism = extrude_polygon(&[[0., 0.], [4., 0.], [1., 3.]], -2., 5.).unwrap();
    let prism_mass = certified_mass_properties(&prism).unwrap();
    contains(prism_mass.volume_mm3, 42.);
}

#[test]
fn certified_mass_is_scale_and_rigid_transform_stable_and_refuses_mutation() {
    let large = certified_mass_properties(&cuboid([0.; 3], [1e4, 2e4, 3e4]).unwrap()).unwrap();
    contains(large.volume_mm3, 6e12);

    let placed = crate::transform::affine(
        &cylinder(2., 6.).unwrap(),
        [
            [0., 0., 1., 7.],
            [1., 0., 0., -3.],
            [0., 1., 0., 5.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let transformed = certified_mass_properties(&placed).unwrap();
    contains(transformed.volume_mm3, 24. * std::f64::consts::PI);
    contains(transformed.centroid[0], 10.);

    let mut mutated = cuboid([0.; 3], [1.; 3]).unwrap();
    mutated.1.change_set.changes.clear();
    assert_eq!(
        certified_mass_properties(&mutated).unwrap_err().code,
        "BREP_CERTIFIED_MASS_REFUSED"
    );
    let sphere = certified_mass_properties(&sphere(2.).unwrap()).unwrap();
    contains(sphere.volume_mm3, 32. * std::f64::consts::PI / 3.);
}

#[test]
fn certified_successor_encloses_cone_frustum_torus_and_spherical_cavity() {
    let cone = certified_mass_properties(&frustum(3., 0., 4.).unwrap()).expect("cone");
    contains(cone.volume_mm3, 12. * std::f64::consts::PI);
    contains(cone.surface_area_mm2, 24. * std::f64::consts::PI);
    contains(cone.centroid[2], 1.);
    contains(cone.inertia_mm5[2][2], 32.4 * std::f64::consts::PI);
    contains(cone.inertia_mm5[0][0], 23.4 * std::f64::consts::PI);

    let frustum = certified_mass_properties(&frustum(3., 1., 4.).unwrap()).expect("frustum");
    contains(frustum.volume_mm3, 52. * std::f64::consts::PI / 3.);

    let torus = certified_mass_properties(&torus(5., 2.).unwrap()).expect("torus");
    contains(torus.volume_mm3, 40. * std::f64::consts::PI.powi(2));
    contains(torus.surface_area_mm2, 40. * std::f64::consts::PI.powi(2));
    contains(
        torus.inertia_mm5[2][2],
        1120. * std::f64::consts::PI.powi(2),
    );
    contains(torus.inertia_mm5[0][0], 600. * std::f64::consts::PI.powi(2));

    let cavity =
        crate::imprint_pipeline::cavity(&sphere(3.).unwrap(), &sphere(1.).unwrap(), 1e-7).unwrap();
    let hollow = certified_mass_properties(&cavity).expect("cavity");
    contains(hollow.volume_mm3, 104. * std::f64::consts::PI / 3.);
    assert_eq!(hollow.component_count, 2);
    assert_eq!(hollow.cavity_count, 1);
}

#[test]
fn freeform_tessellation_bounds_planar_cuboid_and_bump() {
    let planar = crate::freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    assert_eq!(
        certified_tessellation_deviation(&planar, 4)
            .unwrap_err()
            .code,
        "BREP_CERTIFIED_TESSELLATION_REFUSED"
    );
    let planar_dev = certified_freeform_tessellation_deviation(&planar, 1).unwrap();
    assert!(
        planar_dev <= 1e-12,
        "planar elevated cuboid should be zero-bound"
    );

    let bump = crate::freeform_cuboid_with_bump_face([0., 0., 0.], [2., 2., 2.]).unwrap();
    let coarse = certified_freeform_tessellation_deviation(&bump, 1).unwrap();
    let fine = certified_freeform_tessellation_deviation(&bump, 4).unwrap();
    assert!(coarse > 0., "bump needs a positive Bernstein bound");
    assert!(fine < coarse, "bound must tighten with subdivisions");
    assert!(fine <= coarse / 15., "1/n² scaling should dominate");

    let mut unequal = bump.clone();
    unequal.faces[1].surface.weights[1][1] = 2.;
    assert_eq!(
        certified_freeform_tessellation_deviation(&unequal, 4)
            .unwrap_err()
            .code,
        "BREP_CERTIFIED_TESSELLATION_REFUSED"
    );
}

#[test]
fn freeform_mass_encloses_planar_cuboid_and_refuses_bump() {
    let planar = crate::freeform_cuboid_solid([1., 2., 3.], [3., 6., 9.]).unwrap();
    assert_eq!(
        certified_mass_properties(&planar).unwrap_err().code,
        "BREP_CERTIFIED_MASS_REFUSED"
    );
    let mass = certified_freeform_mass_properties(&planar).unwrap();
    assert_eq!(mass.capability, FREEFORM_MASS_CAPABILITY);
    contains(mass.volume_mm3, 48.);
    contains(mass.surface_area_mm2, 88.);
    assert!(mass.audit.ok && mass.naming_complete);

    let bump = crate::freeform_cuboid_with_bump_face([0., 0., 0.], [2., 2., 2.]).unwrap();
    assert_eq!(
        certified_freeform_mass_properties(&bump).unwrap_err().code,
        "BREP_CERTIFIED_MASS_REFUSED"
    );
}

#[test]
fn mass_properties_include_holes_and_convergence_evidence() {
    let m = extrude_polygon_with_holes(
        &[[0., 0.], [4., 0.], [4., 4.], [0., 4.]],
        &[vec![[1., 1.], [1., 2.], [2., 2.], [2., 1.]]],
        0.,
        3.,
    )
    .unwrap();
    assert!(m.faces.iter().any(|face| !face.holes.is_empty()));
    let report = mass_properties(&m, 1e-8, 200_000).unwrap();
    near(report.surface_area_mm2, 90.);
    near(report.signed_volume_mm3, 45.);
    assert!(report.area_error_estimate_mm2 >= 0. && report.evaluations > 0);
}
