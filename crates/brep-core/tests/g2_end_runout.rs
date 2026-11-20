use brep_core::region_replacement as r;
use nurbs_core::{
    surface::Surface,
    surface_blend::{self, Options, Trace},
};
fn supports() -> [Surface; 2] {
    let a = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 4., 0.]],
            vec![vec![4., 0., 0.], vec![4., 4., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let mut b = a.clone();
    for p in b.control_points.iter_mut().flatten() {
        p[2] = p[1];
        p[1] = 4.;
    }
    [a, b]
}
fn request(width: f64) -> ([Trace; 2], Options) {
    (
        [
            Trace {
                at: 1. - width / 4.,
                along: [0.25, 0.75],
            },
            Trace {
                at: width / 4.,
                along: [0.25, 0.75],
            },
        ],
        Options {
            gains: [width / 4.; 2],
            ..Default::default()
        },
    )
}
#[test]
fn finite_g2_end_transition_has_whole_field_bound_and_immutable_supports() {
    let s = supports();
    let before = s.clone();
    let (traces, options) = request(2.);
    let limits = r::ContactQualificationLimits::default();
    let out = r::build_g2_end_runout(
        [&s[0], &s[1]],
        traces,
        options,
        [[1, 0, 0], [0, 1, 1]],
        1e-7,
        1e-8,
        limits,
    )
    .unwrap();
    assert_eq!(s, before);
    assert_eq!(out.panels().len(), 1);
    assert_eq!(out.transition().support_seams.len(), 2);
    assert!(out.transition().complete && out.transition().within_tolerance);
    assert!(
        out.fields()
            .iter()
            .all(|f| f.absolute_curvature_upper.unwrap() <= 10.)
    );
    assert!(out.interiors().iter().all(|i| i.certified));
    let (c, e, d, h) = out.work();
    assert!(
        c <= limits.cells
            && e <= limits.exact_work
            && d <= limits.domain_cells
            && h <= limits.shape_cells
    );
    eprintln!(
        "runout upper={:?} work={:?}",
        out.fields()[0].absolute_curvature_upper,
        out.work()
    );
}
#[test]
fn one_tenth_mm_g2_seams_cannot_hide_excessive_interior_curvature() {
    // For a convex planar profile turning through 90 degrees at k <= 10/mm,
    // ds >= dtheta/10. Integrating cos(theta) and sin(theta) separately gives
    // at least 0.1 mm of travel on each axis. Equality requires k = 10/mm
    // throughout the turn, incompatible with the zero-curvature G2 ends.
    // This test checks the actual Hermite patch, independent of that argument.
    let s = supports();
    let before = s.clone();
    let (t, o) = request(0.1);
    let seam_only =
        surface_blend::g2_traces([&s[0], &s[1]], t, o, [1e-7, 1e-5, 1e-4], 100_000, 1_000_000)
            .unwrap();
    assert!(seam_only.complete && seam_only.within_tolerance);
    // A rigorous point witness is enough to disprove a whole-field upper
    // bound. A diagonal Rayleigh quotient of the symmetric world shape
    // tensor is bounded by the absolute principal-curvature maximum.
    let patch = &seam_only.construction.patches[0];
    let u = (patch.knots_u[patch.degree_u] + patch.knots_u[patch.control_points.len()]) * 0.5;
    let witness = nurbs_core::surface_shape_operator::at(
        patch,
        [u, 0.125],
        [nurbs_core::curve_differential::Side::Automatic; 2],
    )
    .unwrap()
    .tensor
    .unwrap();
    assert!(
        (0..3).any(|k| witness[k][k][0] > 10. || witness[k][k][1] < -10.),
        "{witness:?}"
    );

    let err = match r::build_g2_end_runout(
        [&s[0], &s[1]],
        t,
        o,
        [[1, 0, 0], [0, 1, 1]],
        1e-7,
        1e-8,
        r::ContactQualificationLimits::default(),
    ) {
        Ok(_) => panic!("Seam smoothness cannot grant the 10/mm field bound"),
        Err(e) => e,
    };
    assert!(
        err.message.contains("panel 1 curvature exceeds 10/mm"),
        "{err:?}"
    );
    assert!(err.message.contains("UV Some(["), "{err:?}");
    assert!(
        err.message.contains("absolute curvature bounds Some(["),
        "{err:?}"
    );
    eprintln!("{}", err.message);
    assert_eq!(s, before);
}
#[test]
fn exhausted_budget_and_degenerate_projection_cannot_publish_panels() {
    let s = supports();
    let (t, o) = request(2.);
    let l = r::ContactQualificationLimits::default();
    let mut invalid = s[0].clone();
    for p in invalid.control_points.iter_mut().flatten() {
        p.pop();
    }
    assert!(
        r::build_g2_end_runout(
            [&invalid, &s[1]],
            t,
            o,
            [[1, 0, 0], [0, 1, 1]],
            1e-7,
            1e-8,
            l
        )
        .is_err()
    );

    assert!(
        r::build_g2_end_runout(
            [&s[0], &s[1]],
            t,
            o,
            [[1, 0, 0], [0, 1, 1]],
            1e-7,
            1e-8,
            r::ContactQualificationLimits { cells: 8, ..l }
        )
        .is_err()
    );
    assert!(
        r::build_g2_end_runout([&s[0], &s[1]], t, o, [[1, 0, 0], [1, 0, 0]], 1e-7, 1e-8, l)
            .is_err()
    );
}

#[test]
fn rational_curved_original_supports_keep_their_full_g2_and_field_checks() {
    let mut s = supports();
    for support in &mut s {
        let a = support.control_points[0].clone();
        let b = support.control_points[1].clone();
        let middle = a
            .iter()
            .zip(&b)
            .map(|(a, b)| vec![2., 0.5 * (a[1] + b[1]) + 0.25, 0.5 * (a[2] + b[2])])
            .collect();
        support.control_points = vec![a, middle, b];
        support.degree_u = 2;
        support.knots_u = vec![0., 0., 0., 1., 1., 1.];
        support.weights = vec![vec![1.; 2], vec![1.25; 2], vec![1.; 2]];
    }
    let before = s.clone();
    let (t, o) = request(2.);
    let out = r::build_g2_end_runout(
        [&s[0], &s[1]],
        t,
        o,
        [[1, 0, 0], [0, 1, 1]],
        1e-7,
        1e-8,
        r::ContactQualificationLimits::default(),
    )
    .unwrap();
    assert_eq!(s, before);
    assert!(
        out.transition()
            .support_seams
            .iter()
            .all(|(_, _, p)| p.positions.proven)
    );
    assert!(
        out.fields()
            .iter()
            .all(|f| f.absolute_curvature_upper.unwrap() <= 10.)
    );
    eprintln!(
        "rational_runout upper={:?} work={:?}",
        out.fields()[0].absolute_curvature_upper,
        out.work()
    );
}

/// Angular sectors from the 20 mm outer rim of the 6 mm high annulus.
fn annular_support_sector(start: f64, sweep: f64) -> [Surface; 2] {
    let weight = (sweep / 2.).cos();
    let mut cap = supports()[0].clone();
    cap.degree_u = 2;
    cap.knots_u = vec![0., 0., 0., 1., 1., 1.];
    cap.weights = vec![vec![1.; 2], vec![weight; 2], vec![1.; 2]];
    let mut wall = cap.clone();
    let rows = [
        (start, 1.),
        (start + sweep / 2., weight),
        (start + sweep, 1.),
    ];
    let point = |angle: f64, w: f64, radius: f64, z: f64| {
        vec![radius * angle.cos() / w, radius * angle.sin() / w, z]
    };
    cap.control_points = rows
        .iter()
        .map(|&(a, w)| vec![point(a, w, 5., 6.), point(a, w, 20., 6.)])
        .collect();
    wall.control_points = rows
        .iter()
        .map(|&(a, w)| vec![point(a, w, 20., 6.), point(a, w, 20., 0.)])
        .collect();
    [cap, wall]
}

fn annular_panel(start: f64, sweep: f64, width: f64, sign: i8) -> r::QualifiedEndRunout {
    let s = annular_support_sector(start, sweep);
    let traces = [
        Trace {
            at: 1. - width / 15.,
            along: [0., 1.],
        },
        Trace {
            at: width / 6.,
            along: [0., 1.],
        },
    ];
    let options = Options {
        gains: [width / 15., width / 6.],
        ..Default::default()
    };
    let axes = if start.abs() < 0.5 {
        [[0, sign, 0], [1, 0, -1]]
    } else {
        [[-1, 0, 0], [0, sign, -1]]
    };
    r::build_g2_end_runout(
        [&s[0], &s[1]],
        traces,
        options,
        axes,
        1e-7,
        1e-8,
        r::ContactQualificationLimits::default(),
    )
    .unwrap()
}

#[test]
fn finite_annular_end_sections_cover_both_radius_orders() {
    for sign in [-1_i8, 1] {
        for (start, sweep, width) in [
            (0., 0.3, 0.5),
            (1., 0.4, 1.25),
            (0., 0.3, 1.25),
            (1., 0.4, 0.5),
        ] {
            let patch = annular_panel(
                start * f64::from(sign),
                sweep * f64::from(sign),
                width,
                sign,
            );
            assert_eq!(patch.panels().len(), 1);
            assert_eq!(patch.transition().support_seams.len(), 2);
            assert!(patch.interiors().iter().all(|i| i.certified));
            assert!(patch.transition().within_tolerance && patch.transition().complete);
            assert!(
                patch
                    .fields()
                    .iter()
                    .all(|p| p.absolute_curvature_upper.is_some_and(|u| u <= 10.))
            );
            eprintln!(
                "annular finite sector sign={sign} start={start} sweep={sweep} width={width} upper={:?}",
                patch.fields()[0].absolute_curvature_upper
            );
        }
    }
}

#[test]
fn annular_middle_panel_joins_finite_sections() {
    use brep_core::face_curvature as curvature;
    use nurbs_core::surface_blend::Boundary;
    for sign in [-1, 1] {
        for widths in [[0.5, 1.25], [1.25, 0.5]] {
            let direction = f64::from(sign);
            let entry = annular_panel(0., 0.3 * direction, widths[0], sign);
            let exit = annular_panel(direction, 0.4 * direction, widths[1], sign);
            let surfaces = [
                &entry.panels()[0].faces[0].surface,
                &exit.panels()[0].faces[0].surface,
            ];
            let proposal = surface_blend::g2(
                surfaces[0],
                surfaces[1],
                Options {
                    boundaries: [Boundary::UEnd, Boundary::UStart],
                    gains: [0.7 / 0.3, 0.7 / 0.4],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(proposal.patches.len(), 1);
            let mut middle =
                nurbs_core::core::surface_transpose::transpose(&proposal.patches[0]).unwrap();
            // Author the endpoint rows from the two retained sections; all
            // following field and seam audits operate on this final control net.
            for (row, source, i) in [
                (0, surfaces[0], surfaces[0].degree_u),
                (middle.degree_u, surfaces[1], 0),
            ] {
                middle.control_points[row] = source.control_points[i].clone();
                middle.weights[row] = source.weights[i].clone();
            }
            let before = middle.evaluate(0.5, 1.).unwrap().point;
            eprintln!(
                "old cylinder midpoint residual {}",
                before[0].hypot(before[1]) - 20.
            );
            assert!((before[0].hypot(before[1]) - 20.).abs() > 0.02);
            middle = brep_core::circular_blend::annular_section_bridge(
                surfaces,
                0.3 * direction,
                direction,
                1e-7,
            )
            .unwrap();
            let sources = annular_support_sector(0.3 * direction, 0.7 * direction);
            let region = brep_core::circular_blend::annular_retained_region(
                &middle,
                [&sources[0], &sources[1]],
                [widths.map(|w| 1. - w / 15.), widths.map(|w| w / 6.)],
                1e-7,
            )
            .unwrap();
            assert_eq!(region.faces.len(), 3);
            assert_eq!(region.faces[1].surface, sources[0]);
            assert_eq!(region.faces[2].surface, sources[1]);
            assert_eq!(region.validate().unwrap().boundary_edge_count, 8);
            let source_sections = [
                annular_support_sector(0., 0.3 * direction),
                sources.clone(),
                annular_support_sector(direction, 0.4 * direction),
            ];
            let panels = [surfaces[0], &middle, surfaces[1]];
            let ranges = [[widths[0]; 2], widths, [widths[1]; 2]];
            let sectors =
                std::array::from_fn::<_, 3, _>(|i| brep_core::circular_blend::AnnularSector {
                    panel: panels[i],
                    sources: source_sections[i].each_ref(),
                    levels: [ranges[i].map(|w| 1. - w / 15.), ranges[i].map(|w| w / 6.)],
                });
            let strip = brep_core::circular_blend::annular_retained_strip(&sectors, 1e-7).unwrap();
            assert_eq!(strip.faces.len(), 9);
            assert_eq!(strip.edges.len(), 24);
            let shell = brep_core::circular_blend::annular_sector_shell(&sectors, 1e-7).unwrap();
            assert_eq!(shell.faces.len(), 15);
            assert_eq!(shell.validate().unwrap().boundary_edge_count, 10);
            if let Some(dir) = std::env::var_os("CAD_ANNULAR_PANEL_OUTPUT") {
                std::fs::write(
                    std::path::Path::new(&dir)
                        .join(format!("sector-shell-{sign}-{}.json", widths[0])),
                    value_codec::to_string(&shell).unwrap(),
                )
                .unwrap();
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("strip-{sign}-{}.json", widths[0])),
                    value_codec::to_string(&strip).unwrap(),
                )
                .unwrap();
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("region-{sign}-{}.json", widths[0])),
                    value_codec::to_string(&region).unwrap(),
                )
                .unwrap();
                let path =
                    std::path::Path::new(&dir).join(format!("panel-{sign}-{}.json", widths[0]));
                let supports = annular_support_sector(0.3 * direction, 0.7 * direction);
                std::fs::write(
                    path,
                    value_codec::to_string(&[&middle, &supports[0], &supports[1]]).unwrap(),
                )
                .unwrap();
            }
            let (plane, radial) = rail_bounds(&middle);
            eprintln!("complete longitudinal rails plane={plane:e} radial={radial:e}");
            assert!(plane <= 1e-7 && radial <= 1e-7);
            let field = curvature::inspect_natural_support(
                &middle,
                10.,
                1e-7,
                1e-8,
                curvature::Limits {
                    cells: 50_000,
                    domain_cells: 1_000_000,
                    shape_cells: 1_000_000,
                },
            )
            .unwrap();
            for (a, b) in [(surfaces[0], &middle), (&middle, surfaces[1])] {
                use nurbs_core::{curve::Curve, surface_g2_pcurves as g};
                let trace = Curve {
                    degree: a.degree_v,
                    knots: a.knots_v.clone(),
                    weights: a.weights[a.degree_u].clone(),
                    control_points: a.control_points[a.degree_u].clone(),
                    periodic: false,
                };
                let line = |u| Curve {
                    degree: 1,
                    knots: vec![0., 0., 1., 1.],
                    weights: vec![1., 1.],
                    control_points: vec![vec![u, 0.], vec![u, 1.]],
                    periodic: false,
                };
                let seam = g::inspect(
                    g::PcurveSeam {
                        curve: &trace,
                        surfaces: [a, b],
                        pcurves: [&line(1.), &line(0.)],
                        reversed: [false; 2],
                    },
                    g::G2PcurveTolerance {
                        position: 1e-7,
                        normal: 1e-7,
                        curvature: 1e-6,
                    },
                    50_000,
                    500_000,
                )
                .unwrap();
                assert!(seam.positions.proven);
                assert_eq!(
                    seam.geometric.decision,
                    nurbs_core::surface_join::Decision::WithinTolerance,
                    "{:?}",
                    seam.geometric
                );
            }
            eprintln!(
                "middle sign={sign} widths={widths:?} both_seams=G2 curvature={:?} upper={:?} cells={}",
                field.decision, field.absolute_curvature_upper, field.cells
            );
            assert_eq!(field.decision, curvature::Decision::Within);
        }
    }
}

// Bound the actual saved rail over its full positive-weight Bernstein span.
// (X²+Y²-R²W²)/(W²(r+R)) is its radial displacement.
fn rail_bounds(s: &Surface) -> (f64, f64) {
    use num_rational::BigRational as Q;
    use num_traits::{Signed, ToPrimitive, Zero};
    let q = |x: f64| Q::from_float(x).unwrap();
    let integer = |x: u64| Q::from_integer(x.into());
    let choose = |n: usize, k: usize| (0..k).fold(1u64, |b, i| b * (n - i) as u64 / (i + 1) as u64);
    let n = s.degree_u;
    let j = s.degree_v;
    let min = s.weights.iter().map(|row| q(row[j])).min().unwrap();
    assert!(min > Q::zero());
    let mut radial = Q::zero();
    for k in 0..=2 * n {
        let mut c = Q::zero();
        for i in k.saturating_sub(n)..=k.min(n) {
            let l = k - i;
            let a = &s.control_points[i][j];
            let b = &s.control_points[l][j];
            c += (q(a[0]) * q(b[0]) + q(a[1]) * q(b[1]) - integer(400))
                * q(s.weights[i][j])
                * q(s.weights[l][j])
                * integer(choose(n, i) * choose(n, l))
                / integer(choose(2 * n, k));
        }
        radial = radial.max(c.abs());
    }
    let plane = s
        .control_points
        .iter()
        .map(|row| (q(row[0][2]) - integer(6)).abs())
        .max()
        .unwrap();
    (
        plane.to_f64().unwrap().next_up(),
        (radial / (integer(20) * &min * &min))
            .to_f64()
            .unwrap()
            .next_up(),
    )
}
