//! UV footprints on saddle stock with parallel but curved top and bottom.
use brep_core::{
    Model,
    analysis::mass_properties,
    ruled::{
        Rule::*,
        RuledPolygon,
        Side::{Above, Below},
        build_trimmed_regions, slice_trimmed_regions,
    },
};
use nurbs_core::{patches::bezier, surface::Surface};
fn sheet(z: f64) -> Surface {
    bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| vec![4. * i as f64, 4. * j as f64, z + (i * j) as f64 / 16.])
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn volume(m: &Model, expected: f64) {
    m.validate_continuous(250000).unwrap();
    let actual = mass_properties(m, 1e-7, 300000).unwrap().signed_volume_mm3;
    assert!((actual - expected).abs() < 2e-6, "{actual} vs {expected}");
}
fn rect(a: f64, b: f64, c: f64, d: f64) -> Vec<[f64; 2]> {
    vec![[a, b], [c, b], [c, d], [a, d]]
}
fn frame() -> RuledPolygon {
    RuledPolygon {
        surface: 1,
        outer: rect(0.125, 0.125, 0.875, 0.875),
        holes: vec![rect(0.375, 0.375, 0.625, 0.625)],
    }
}
#[test]
fn finite_frame_trims_both_caps_and_sews_inner_walls() {
    let (a, b) = (sheet(0.), sheet(3.));
    let s = [&a, &b];
    let trim = [Between(0, 1, None), Trim(0, 0)];
    let p = build_trimmed_regions(&s, &trim, &[frame().into()], 1e-6, 250000).unwrap();
    volume(&p.model, 96.);
    assert_eq!(p.model.bodies.len(), 1);
    assert_eq!(
        p.partition.footprints.iter().filter(|v| **v == [0]).count(),
        4
    );
    let punched = build_trimmed_regions(
        &s,
        &[trim[0], trim[1], Difference(0, 1)],
        &[frame().into()],
        1e-6,
        250000,
    )
    .unwrap();
    assert_eq!(punched.model.bodies.len(), 2);
    volume(&punched.model, 96.);
    let section =
        slice_trimmed_regions(&s, &trim, &[frame().into()], &sheet(1.), 1e-6, 250000).unwrap();
    volume(&section.below, 32.);
    volume(&section.above, 64.);
    assert_eq!(section.outside.shells.len(), 2);
    assert_eq!(section.inside.shells.len(), 1);
    assert_eq!(section.curves.len(), 12);
}
#[test]
fn diamond_pocket_leaves_a_step_in_each_diagonal_wall() {
    let (a, b, c) = (sheet(0.), sheet(3.), sheet(1.5));
    let diamond = RuledPolygon {
        surface: 1,
        outer: vec![[0.125, 0.5], [0.5, 0.875], [0.875, 0.5], [0.5, 0.125]],
        holes: vec![],
    };
    let rules = [
        Between(0, 1, None),
        Between(2, 1, None),
        Trim(1, 0),
        Difference(0, 2),
    ];
    let p = build_trimmed_regions(&[&a, &b, &c], &rules, &[diamond.into()], 1e-6, 250000).unwrap();
    volume(&p.model, 165.);
    assert_eq!(p.model.bodies.len(), 1);
    assert!(p.model.faces.iter().any(|f| f.surface == c));
}
#[test]
fn transposed_native_window_and_radical_cut_have_common_vertices() {
    let (a, b) = (sheet(0.), sheet(3.));
    let q = [0.25, -0.25, 0.25];
    let mut cap = sheet(3.);
    for (i, row) in cap.control_points.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            p[2] += q[i] + q[j] - 1. / 16.;
        }
    }
    let mut b = nurbs_core::surface_edit::transpose(&b).unwrap();
    b.knots_u.iter_mut().for_each(|u| *u = *u * 4. - 3.);
    b.knots_v.iter_mut().for_each(|v| *v = *v * 2. + 8.);
    let half = RuledPolygon {
        surface: 1,
        outer: rect(-3., 8., 1., 9.),
        holes: vec![],
    };
    let p = build_trimmed_regions(
        &[&a, &b, &cap],
        &[Between(1, 2, Some(Above)), Trim(0, 0)],
        &[half.clone().into()],
        1e-6,
        250000,
    )
    .unwrap();
    volume(&p.model, std::f64::consts::PI / 16.);
    assert!(p.partition.maps[1].transpose && p.partition.maps[1].opposite_normals);
    // The transposition flips Su x Sv. The other side picks the outer
    // region. Its signed integral over the entire half-chart is 10/3.
    let remainder = build_trimmed_regions(
        &[&a, &b, &cap],
        &[Between(1, 2, Some(Below)), Trim(0, 0)],
        &[half.into()],
        1e-6,
        250000,
    )
    .unwrap();
    volume(&remainder.model, 10. / 3. + std::f64::consts::PI / 16.);
    assert!(p.model.vertices.iter().all(|v| v.point[0] <= 4. + 1e-8));
}
#[test]
fn invalid_trim_loops_and_indices_fail_before_emitting_material() {
    let (a, b) = (sheet(0.), sheet(3.));
    let s = [&a, &b];
    let run = |f: RuledPolygon, i| {
        build_trimmed_regions(
            &s,
            &[Between(0, 1, None), Trim(0, i)],
            &[f.into()],
            1e-6,
            250000,
        )
    };
    assert!(run(frame(), 1).is_err());
    let mut f = frame();
    f.outer.swap(1, 2);
    assert_eq!(run(f, 0).unwrap_err().code, "NURBS_RULED_FOOTPRINT");
    let mut f = frame();
    f.holes.push(rect(0.2, 0.2, 0.4, 0.4));
    assert!(run(f, 0).is_err());
    let mut f = frame();
    f.holes[0] = rect(0.125, 0.25, 0.5, 0.5);
    assert!(run(f, 0).is_err());
    let mut f = frame();
    f.outer[0][1] = 1.001;
    assert!(run(f, 0).is_err());
}

fn sheet_body(w: RuledPolygon, reversed: bool) -> Model {
    use brep_core::{
        retained_uv_boolean::build_uv_region_sheet,
        same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
    };
    let mut surface = sheet(3.);
    for row in &mut surface.control_points {
        for (j, p) in row.iter_mut().enumerate() {
            p[2] += j as f64 / 2. - 0.5;
        }
    }
    let region = UvRegion {
        outer: w.outer,
        holes: w
            .holes
            .into_iter()
            .map(|mut r| {
                r.reverse();
                r
            })
            .collect(),
    };
    build_uv_region_sheet(
        &surface,
        &[region],
        reversed,
        1e-6,
        SameSurfaceUvLimits::default(),
    )
    .unwrap()
}
fn stock() -> Model {
    brep_core::ruled::make_solid(&sheet(0.), &sheet(3.), 1e-6, 100000)
        .unwrap()
        .model
}
#[test]
fn the_sheet_cut_is_broken_at_the_actual_window_and_keeps_face_sense() {
    let stock = stock();
    let input = sheet_body(frame(), true);
    let result = brep_core::sheet_boolean::split_sheet_by_solid(&input, &stock).unwrap();
    assert_eq!(result.curves.len(), 2);
    for curve in result.curves {
        let x = curve
            .control_points
            .iter()
            .map(|p| p[0])
            .collect::<Vec<_>>();
        assert!(
            x.iter().all(|v| (1.0..=3.).contains(v)) || x.iter().all(|v| (5.0..=7.).contains(v))
        );
        assert!(curve.control_points.iter().all(|p| p[1] == 4.));
    }
    for m in [result.inside, result.outside] {
        m.validate_continuous(150000).unwrap();
        assert_eq!(m.shells.len(), 1);
        assert!(m.shells[0].faces.iter().all(|f| f.reversed));
        let mut area = 0.;
        for f in &m.faces {
            assert_eq!(f.surface, input.faces[0].surface);
            for e in &m.loops[f.outer].coedges {
                let a = &e.pcurve.control_points[0];
                let b = e.pcurve.control_points.last().unwrap();
                area += (a[0] * b[1] - a[1] * b[0]) / 2.;
            }
        }
        assert!((area - 0.25).abs() < 1e-10);
    }
}
#[test]
fn finite_sheet_must_cover_the_cut_but_need_not_fill_the_unused_domain() {
    use brep_core::boolean_robustness::{
        SheetBooleanSemantics::TrimSolidBySheet, boolean_with_sheet_semantics,
    };
    let stock = stock();
    let trim = |w, rev| boolean_with_sheet_semantics(&stock, &sheet_body(w, rev), TrimSolidBySheet);
    let cutter = RuledPolygon {
        surface: 0,
        outer: rect(0., 0., 1., 0.875),
        holes: vec![rect(0.25, 0.625, 0.75, 0.75)],
    };
    volume(&trim(cutter.clone(), false).unwrap(), 184.);
    volume(&trim(cutter.clone(), true).unwrap(), 8.);
    let mut short = cutter.clone();
    short.outer = rect(0., 0., 0.999, 0.875);
    assert!(trim(short, false).is_err());
    let mut pierced = cutter;
    pierced.holes = vec![rect(0.25, 0.499, 0.75, 0.75)];
    assert_eq!(
        trim(pierced, false).unwrap_err().code,
        "BREP_SHEET_BOOLEAN_UNSUPPORTED"
    );
}

fn circle(u: f64, v: f64, r: f64) -> brep_core::ruled::RuledFootprint {
    brep_core::ruled::RuledFootprint::Ellipse {
        surface: 1,
        center: [u, v],
        axis_u: [r, 0.],
        axis_v: [0., r],
    }
}
#[test]
fn circular_bore_and_annular_lip_share_exact_curved_wall_edges() {
    let (base, roof) = (sheet(0.), sheet(3.));
    let s = [&base, &roof];
    let area = std::f64::consts::PI;
    let disk = circle(0.5, 0.5, 0.25);
    let stock = Between(0, 1, None);
    let bore = build_trimmed_regions(
        &s,
        &[stock, Trim(0, 0), Difference(0, 1)],
        std::slice::from_ref(&disk),
        1e-6,
        250000,
    )
    .unwrap();
    assert_eq!(bore.partition.footprints, vec![vec![], vec![0]]);
    assert_eq!(bore.partition.seam_count, 0);
    assert_eq!(
        bore.model
            .faces
            .iter()
            .filter(|f| f.holes.len() == 1)
            .count(),
        2
    );
    assert_eq!(bore.model.faces.len(), 10);
    assert!(bore.partition.holes[0][0].iter().all(|e| {
        let w = &e.uv.weights;
        e.uv.degree == 2 && !e.seam && (2. * w[1] * w[1] - w[0] * w[2]).abs() < 1e-14
    }));
    volume(&bore.model, 192. - 12. * area);
    let rings = [disk, circle(0.5, 0.5, 0.125)];
    let annulus = build_trimmed_regions(
        &s,
        &[stock, Trim(0, 0), Trim(0, 1), Difference(1, 2)],
        &rings,
        1e-6,
        250000,
    )
    .unwrap();
    assert_eq!(
        annulus.partition.footprints,
        vec![vec![], vec![0], vec![0, 1]]
    );
    volume(&annulus.model, 9. * area);
}
#[test]
fn native_axis_vectors_shape_an_oblique_elliptic_recess() {
    use brep_core::ruled::RuledFootprint::Ellipse;
    let (a, b, c) = (sheet(0.), sheet(3.), sheet(2.));
    let e = Ellipse {
        surface: 2,
        center: [0.5, 0.5],
        axis_u: [0.25, 0.125],
        axis_v: [-0.125, 0.1875],
    };
    let rules = [
        Between(0, 1, None),
        Between(1, 2, None),
        Trim(1, 0),
        Difference(0, 2),
    ];
    let result = build_trimmed_regions(&[&a, &b, &c], &rules, &[e], 1e-6, 250000).unwrap();
    volume(&result.model, 192. - 4. * std::f64::consts::PI);
    let bad = Ellipse {
        surface: 0,
        center: [0.5, 0.5],
        axis_u: [0.25, 0.125],
        axis_v: [-0.5, -0.25],
    };
    assert!(build_trimmed_regions(&[&a, &b, &c], &rules, &[bad], 1e-6, 250000).is_err());
}
#[test]
fn two_overlapping_round_windows_are_fused_before_walling() {
    let (a, b) = (sheet(0.), sheet(3.));
    let cuts = [circle(0.375, 0.5, 0.25), circle(0.625, 0.5, 0.25)];
    let rules = [Between(0, 1, None), Trim(0, 0), Trim(0, 1), Union(1, 2)];
    let result = build_trimmed_regions(&[&a, &b], &rules, &cuts, 1e-6, 250000).unwrap();
    assert_eq!(result.model.bodies.len(), 1);
    assert!(result.partition.footprints.iter().any(|v| v == &[0, 1]));
    volume(&result.model, 16. * std::f64::consts::PI + 6. * 3f64.sqrt());
}
#[test]
fn semicircle_and_chart_edge_trim_without_a_full_ellipse() {
    let (a, b) = (sheet(0.), sheet(3.));
    let rules = [Between(0, 1, None), Trim(0, 0)];
    let p =
        build_trimmed_regions(&[&a, &b], &rules, &[circle(0., 0.5, 0.25)], 1e-6, 250000).unwrap();
    volume(&p.model, 6. * std::f64::consts::PI);
}
