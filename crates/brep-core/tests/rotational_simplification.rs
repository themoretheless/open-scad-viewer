//! Preserve authored trims while discarding redundant or noisy axial poles.
use brep_core::{Model, direct_edit::*, frustum};
use nurbs_core::{
    editing::rotational_reduction::reduce_revolved_surface,
    foundation::guards::Budget,
    surface::{Axis, Surface},
    surface_edit,
};

fn budget() -> Budget {
    Budget::new(20_000_000, 12, 120_000).unwrap()
}
fn disturb(m: &mut Model, i: usize, amount: f64) {
    let mut s = m.faces[i].surface.clone();
    for v in [0.125, 0.375, 0.875] {
        s = surface_edit::insert(&s, Axis::V, v, 1).unwrap()
    }
    s.control_points[1][2][0] += amount;
    s.control_points[1][1][2] -= amount / 2.;
    m.faces[i].surface = s;
}
fn point(s: &Surface, u: f64, v: f64) -> Vec<f64> {
    s.evaluate(u, v).unwrap().point.to_vec()
}
fn compare(a: &Surface, b: &Surface, bound: f64) {
    for i in 0..=14 {
        for j in 0..=14 {
            let (u, v) = (i as f64 / 14., j as f64 / 14.);
            let p = point(a, u, v);
            let q = point(b, u, v);
            let d = p
                .iter()
                .zip(q)
                .map(|(x, y)| (x - y).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!(d <= bound + 1e-13, "{d} > {bound}");
        }
    }
}
#[test]
fn uneven_knots_and_transposed_cones_keep_both_clocks() {
    let mut model = frustum(3., 1., 5.).unwrap();
    disturb(&mut model, 0, 2e-5);
    let s = &model.faces[0].surface;
    for (surface, axial_u) in [
        (s.clone(), false),
        (surface_edit::transpose(s).unwrap(), true),
    ] {
        let r = reduce_revolved_surface(&surface, 1e-4, 1e-7, &budget()).unwrap();
        assert_eq!(r.axial_u, axial_u);
        assert_eq!(r.removed_poles, 9);
        assert!(r.deviation_upper_mm >= 1.99e-5 && r.deviation_upper_mm <= 2.01e-5);
        assert!(r.recognition.distance_upper <= 1e-7);
        compare(&surface, &r.surface, r.deviation_upper_mm);
        assert!(reduce_revolved_surface(&surface, 1e-6, 1e-7, &budget()).is_err());
    }
}
#[test]
fn all_rational_weights_participate_in_the_displacement_bound() {
    let mut model = frustum(2., 2., 5.).unwrap();
    disturb(&mut model, 0, 0.);
    let s = &mut model.faces[0].surface;
    s.weights[1][2] *= 1.00001;
    let r = reduce_revolved_surface(s, 1e-3, 1e-7, &budget()).unwrap();
    assert!(r.deviation_upper_mm > 1e-6);
    compare(s, &r.surface, r.deviation_upper_mm);
    assert!(reduce_revolved_surface(s, 1e-7, 1e-7, &budget()).is_err());
    let err =
        reduce_revolved_surface(s, 1e-3, 1e-7, &Budget::new(1, 2, 120000).unwrap()).unwrap_err();
    assert_eq!(err.code, "NURBS_RESOURCE_LIMIT");
}
#[test]
fn snap_handles_cones_with_both_pole_directions_and_keeps_all_edges() {
    for (r0, r1) in [(2., 2.), (3., 1.), (1., 3.), (3., 0.), (0., 3.)] {
        let mut m = frustum(r0, r1, 5.).unwrap();
        let original = m.faces[0].surface.clone();
        disturb(&mut m, 0, 2e-5);
        m.validate().unwrap();
        let report = snap_face_to_analytic(&m, 0, 1e-4, &budget())
            .unwrap_or_else(|e| panic!("{r0} {r1}: {e:?}"));
        assert_eq!(
            report.target_kind,
            if r0 == r1 { "cylinder" } else { "cone" }
        );
        assert_eq!(report.model.faces[0].surface, original);
        assert_eq!(report.removed_poles, 9);
        assert_eq!(report.model.edges, m.edges);
        assert_eq!(report.model.loops, m.loops);
        assert_eq!(report.model.1, m.1);
        report.model.validate_continuous(200000).unwrap();
    }
}
#[test]
fn iterative_reduction_is_reversible_and_respects_volume_limits() {
    for r in [2., 1.] {
        let mut model = frustum(2., r, 5.).unwrap();
        disturb(&mut model, 0, 1e-4);
        disturb(&mut model, 2, -1e-4);
        let mut options = SimplifyOptions {
            planes: false,
            cylinders: r == 2.,
            cones: r != 2.,
            max_relative_volume_delta: 1e-3,
            ..Default::default()
        };
        let run = simplify_to_analytic(&model, options, &budget()).unwrap();
        assert_eq!(run.log.len(), 2, "{:?}", run.report);
        assert_eq!(
            run.report.cylinder_replacements,
            if r == 2. { 2 } else { 0 }
        );
        assert_eq!(run.report.cone_replacements, if r != 2. { 2 } else { 0 });
        assert_eq!(run.report.removed_poles, 18);
        assert_eq!(
            rollback_simplification(&run, run.log.replacements[0].face_id).unwrap(),
            model
        );
        let partial = rollback_simplification(&run, run.log.replacements[1].face_id).unwrap();
        assert_eq!(partial.faces[2], model.faces[2]);
        assert_ne!(partial.faces[0], model.faces[0]);
        options.max_relative_volume_delta = 0.;
        let limited = simplify_to_analytic(&model, options, &budget()).unwrap();
        assert!(limited.log.is_empty());
        assert!(
            limited
                .report
                .skipped
                .iter()
                .any(|s| s.code == SIMPLIFY_VOLUME_DRIFT)
        );
        assert_eq!(limited.model, model);
    }
}

fn chart(s: &Surface, orientation: u8) -> Surface {
    let mut t = s.clone();
    for (bit, axis) in [(1, Axis::U), (2, Axis::V)] {
        if orientation & bit != 0 {
            t = surface_edit::reverse(&t, axis).unwrap();
        }
    }
    if orientation & 4 != 0 {
        t = surface_edit::transpose(&t).unwrap();
    }
    for v in &mut t.knots_u {
        *v = 3. + *v * 2.;
    }
    for v in &mut t.knots_v {
        *v = -7. + *v * 4.;
    }
    t
}

#[test]
fn explicit_replacement_maps_all_eight_charts_without_moving_incident_curves() {
    for r in [3., 1.] {
        let mut m = frustum(3., r, 5.).unwrap();
        let s = m.faces[0].surface.clone();
        disturb(&mut m, 0, 1e-4);
        for orientation in 0..8u8 {
            let t = chart(&s, orientation);
            let x = replace_face(&m, 0, &t, &budget())
                .unwrap_or_else(|e| panic!("r={r} chart={orientation}: {e:?}"));
            assert_eq!(x.target_kind, if r == 3. { "cylinder" } else { "cone" });
            assert_eq!(x.reauthored_edges, 0);
            assert_eq!(x.retrimmed_vertices, 0);
            assert_eq!(x.correspondences.len(), 4);
            assert_eq!(x.recomputed_pcurves, 4);
            assert!(x.max_surface_residual_mm < 1e-12);
            assert_eq!(x.model.faces[0].surface, t);
            assert_eq!(x.model.faces[1..], m.faces[1..]);
            assert_eq!(x.model.edges, m.edges);
            assert_eq!(x.model.vertices, m.vertices);
            assert_eq!(x.model.1, m.1);
            assert!(
                (x.volume_after_mm3 - 5. * std::f64::consts::PI * (9. + 3. * r + r * r) / 3.).abs()
                    < 1e-5
            );
            x.model.validate_continuous(200000).unwrap();
        }
    }
}

#[test]
fn healing_reduces_redundant_walls_and_rolls_back_on_area_or_count() {
    use brep_core::healing::{CanonicalCastBudget, cast_canonical_surfaces};
    for r in [3., 1.] {
        let mut model = frustum(3., r, 5.).unwrap();
        disturb(&mut model, 0, 0.);
        disturb(&mut model, 1, 1e-4);
        let original = model.clone();
        let mut opts = CanonicalCastBudget {
            tolerance_mm: 2e-4,
            area_delta_cap_mm2: 1e-3,
            max_candidates: 1,
            ..Default::default()
        };
        assert_eq!(
            cast_canonical_surfaces(&model, opts).unwrap_err().code,
            "BREP_CANONICAL_CAST_BUDGET"
        );
        opts.max_candidates = 2;
        opts.area_delta_cap_mm2 = 1e-9;
        let error = cast_canonical_surfaces(&model, opts).unwrap_err();
        assert!(
            matches!(
                error.code,
                "BREP_CANONICAL_CAST_AREA_GREW" | "BREP_CANONICAL_CAST_AREA_DELTA"
            ),
            "{error:?}"
        );
        assert_eq!(model, original);
        opts.area_delta_cap_mm2 = 1e-3;
        let run = cast_canonical_surfaces(&model, opts).unwrap();
        assert_eq!(run.report.conversions.len(), 2);
        assert!(
            run.report
                .conversions
                .iter()
                .all(|c| c.to == if r == 3. { "cylinder" } else { "cone" })
        );
        assert_eq!(run.model.loops, model.loops);
        assert_eq!(run.model.1, model.1);
        assert_eq!(run.model.edges, model.edges);
        assert_eq!(run.model.faces[1].surface.control_points[0].len(), 2);
        assert!(run.report.gaps.before_mm <= opts.tolerance_mm && run.report.gaps.after_mm < 1e-7);
        let again = cast_canonical_surfaces(&run.model, opts).unwrap();
        assert!(again.report.conversions.is_empty());
        assert_eq!(again.model, run.model);
        run.model.validate_continuous(200000).unwrap();
    }
}

fn independent_wall_clocks(m: &mut Model, face: usize) {
    use brep_topology::CoedgeTrim;
    let w = m.faces[face].outer;
    for j in 0..m.loops[w].coedges.len() {
        let c = &m.loops[w].coedges[j];
        let mut p = c.pcurve.clone();
        let (a, b) = (&p.control_points[0], &p.control_points[1]);
        p.control_points = vec![
            a.iter().zip(b).map(|(x, y)| 2. * x - y).collect(),
            a.iter().zip(b).map(|(x, y)| 3. * y - 2. * x).collect(),
        ];
        let mut uv = [3., 4.];
        if j % 2 == 1 {
            p.control_points.reverse();
            uv = [5., 4.];
        }
        p.knots = vec![2., 2., 6., 6.];
        m.loops[w].coedges[j] = brep_core::Coedge::new(c.edge, c.reversed, p)
            .with_trim(CoedgeTrim {
                curve_parameter: m.edges[c.edge].curve.domain(),
                pcurve_parameter: uv,
                periodic_lift: [[0; 2]; 2],
            })
            .unwrap();
    }
    m.validate_continuous(200000).unwrap();
}

#[test]
fn rechart_and_area_retain_only_the_active_clock_of_each_directed_use() {
    use brep_core::analysis::surface_classify::face_area;
    let mut model = frustum(3., 1., 5.).unwrap();
    let area = face_area(&model, 0, &budget()).unwrap();
    let t = chart(&model.faces[0].surface, 4);
    independent_wall_clocks(&mut model, 0);
    assert!((face_area(&model, 0, &budget()).unwrap() - area).abs() < 1e-10);
    let x = replace_face(&model, 0, &t, &budget()).unwrap();
    assert_eq!(x.model.edges, model.edges);
    assert_eq!(x.model.faces[0].surface, t);
    assert!((face_area(&x.model, 0, &budget()).unwrap() - area).abs() < 1e-9);
    assert!(x.delta_volume_actual_mm3.abs() < 1e-7);
    x.model.validate_continuous(200000).unwrap();
}

#[test]
fn rechart_preserves_a_hole_pole_torus_and_a_nonanalytic_wall() {
    let mut freeform = frustum(3., 1., 5.).unwrap();
    disturb(&mut freeform, 0, 0.7);
    let tube = brep_core::tube(3., 1.5, 5.).unwrap();
    let annulus = tube
        .faces
        .iter()
        .position(|face| !face.holes.is_empty())
        .unwrap();
    for (name, source, face) in [
        ("torus", brep_core::torus(6., 2.).unwrap(), 0),
        ("pole", frustum(3., 0., 5.).unwrap(), 0),
        ("hole", tube, annulus),
        ("freeform", freeform, 0),
    ] {
        let count = std::iter::once(&source.faces[face].outer)
            .chain(&source.faces[face].holes)
            .map(|&w| source.loops[w].coedges.len())
            .sum::<usize>();
        let opts = RechartOptions {
            endpoints: [[4., 2.], [-2., 6.]],
            transpose: true,
            require_exact_uv: true,
        };
        let x =
            rechart_face(&source, face, opts, &budget()).unwrap_or_else(|e| panic!("{name} {e:?}"));
        assert_eq!(x.target_kind, "rechart");
        assert_eq!(x.rounded_uv_poles, Some(0));
        assert_eq!(x.correspondences.len(), count);
        assert_eq!(x.model.1, source.1);
        assert_eq!(x.model.edges, source.edges);
        assert!((x.delta_volume_actual_mm3 / x.volume_before_mm3).abs() < 1e-7);
        x.model.validate_continuous(200000).unwrap();
        let s = &source.faces[face].surface;
        let u = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
        let mut v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
        v.reverse();
        let y = rechart_face(
            &x.model,
            face,
            RechartOptions {
                endpoints: [u, v],
                ..opts
            },
            &budget(),
        )
        .unwrap();
        assert_eq!(y.model, source, "{name}");
    }
}
