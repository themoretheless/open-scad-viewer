//! Central strip on the split x-edge of the unit tetrahedron sheared by z += x²/4.
use brep_core::region_replacement::{
    ContactQualificationLimits, inspect_runout_panels, propose_nurbs_edge_transition,
};
use nurbs_core::curve::Curve;

fn main() {
    // De Casteljau restriction of (x,0,x²/4) to the two exchange stations.
    let a = 1. - 0.5_f64.sqrt();
    let b = 1. - 0.125_f64.sqrt();
    let spine = Curve {
        degree: 2,
        knots: vec![a, a, a, b, b, b],
        weights: vec![1.; 3],
        periodic: false,
        control_points: vec![
            vec![a, 0., a * a / 4.],
            vec![(a + b) / 2., 0., a * b / 4.],
            vec![b, 0., b * b / 4.],
        ],
    };
    let setback = 0.30;
    let strip =
        propose_nurbs_edge_transition(&spine, &[setback; 3], [[0., 1., 0.], [0., 0., 1.]], 0.214)
            .unwrap()
            .blend;
    // In the unsheared chart the strip is (x,Y(u),Z(u)). The Bernstein
    // convex hull bounds both offsets and their sum over the whole profile.
    let mut maximum_offset_sum = 0_f64;
    for row in &strip.control_points {
        for (point, origin) in row.iter().zip(&spine.control_points) {
            let (y, z) = (point[1], point[2] - origin[2]);
            assert!(y >= 0. && z >= 0.);
            maximum_offset_sum = maximum_offset_sum.max(y + z);
        }
    }
    let slack = 1. - b - maximum_offset_sum;
    assert!(slack > 0.);
    let field = inspect_runout_panels(
        std::slice::from_ref(&strip),
        1e-7,
        1e-8,
        ContactQualificationLimits::default(),
    )
    .unwrap();
    let upper = field.panels[0]
        .curvature
        .as_ref()
        .and_then(|c| c.absolute_curvature_upper);
    assert!(
        field.complete && field.within_tolerance && upper.is_some_and(|k| k <= 10.),
        "unqualified central strip: {upper:?}"
    );
    use nurbs_core::{
        surface::{Axis, Surface},
        surface_g2_pcurves::{G2PcurveTolerance, PcurveSeam, inspect},
        surface_join::Decision,
    };
    let definition: value_codec::Value = value_codec::from_str(include_str!(
        "../../../tests/fixtures/cad-step/double-cut-tetrahedron.definition.json"
    ))
    .unwrap();
    let pair = &definition["shell"]["pairs"][6];
    let mut end_rails = [Vec::new(), Vec::new()];
    let mut ends = Vec::new();
    // Cubic width controls give zero first and second derivatives at the
    // join and allow independent runout lengths on the two ends.
    for (station, length) in [(a, -0.10), (b, 0.05)] {
        let controls = (0..4)
            .map(|j| {
                let k = j as f64;
                let x = station + length * k / 3.;
                let square = station * station
                    + 2. * station * length * k / 3.
                    + length * length * k * (k - 1.) / 6.;
                vec![x, 0., if j == 3 { x * x / 4. } else { square / 4. }]
            })
            .collect();
        let spine = Curve {
            degree: 3,
            knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
            control_points: controls,
            periodic: false,
            weights: vec![1.; 4],
        };
        let end_width = setback - length * length * 0.5;
        let panel = propose_nurbs_edge_transition(
            &spine,
            &[setback, setback, setback, end_width],
            [[0., 1., 0.], [0., 0., 1.]],
            0.214,
        )
        .unwrap()
        .blend;
        let field = inspect_runout_panels(
            std::slice::from_ref(&panel),
            1e-7,
            1e-8,
            ContactQualificationLimits::default(),
        )
        .unwrap();
        let curvature = field.panels[0]
            .curvature
            .as_ref()
            .and_then(|c| c.absolute_curvature_upper);
        assert!(
            field.complete && field.within_tolerance,
            "end at {station}: {curvature:?}"
        );
        let rail = strip.iso(Axis::V, station).unwrap();
        let uv = |v| Curve::from_polyline(vec![vec![0., v], vec![1., v]]).unwrap();
        let seam = inspect(
            PcurveSeam {
                curve: &rail,
                pcurves: [&uv(station), &uv(0.)],
                surfaces: [&strip, &panel],
                reversed: [false; 2],
            },
            G2PcurveTolerance {
                position: 1e-7,
                normal: 1e-5,
                curvature: 1e-4,
            },
            100_000,
            1_000_000,
        )
        .unwrap();
        assert!(
            seam.positions.proven
                && seam.geometric.regularity_proven
                && seam.geometric.decision == Decision::WithinTolerance,
            "end seam at {station}"
        );
        let mut contacts = Vec::new();
        let mut corner_samples = Vec::new();
        let mut corner_normals = Vec::new();
        for side in 0..2 {
            let support: Surface = value_codec::from_str(
                &value_codec::to_string(&pair["edge"]["uses"][side]["surface"]).unwrap(),
            )
            .unwrap();
            // The two closing contour legs end at the same sharp source vertex.
            let x = station + length;
            let (uv, sides) = if side == 0 {
                ([0., x], [Side::Right, Side::Automatic])
            } else {
                ([x, 0.], [Side::Automatic, Side::Right])
            };
            use nurbs_core::curve_differential::Side;
            corner_normals.push(
                nurbs_core::surface_shape_operator::at(&support, uv, sides)
                    .unwrap()
                    .normal
                    .expect("regular original support at closing vertex"),
            );
            corner_samples.push((support.clone(), uv, sides));
            let u = side as f64;
            let rail = panel.iso(Axis::U, u).unwrap();
            let boundary = Curve::from_polyline(vec![vec![u, 0.], vec![u, 1.]]).unwrap();
            let widths = [setback, setback, setback, end_width];
            let trace = Curve {
                control_points: spine
                    .control_points
                    .iter()
                    .zip(widths)
                    .map(|(point, width)| {
                        if side == 0 {
                            vec![width, point[0]]
                        } else {
                            vec![point[0], width]
                        }
                    })
                    .collect(),
                ..spine.clone()
            };
            // Both original UV charts contain the triangle u+v <= 1.
            assert!(
                trace
                    .control_points
                    .iter()
                    .all(|uv| uv[0] >= 0. && uv[1] >= 0. && uv[0] + uv[1] < 1.)
            );
            let proof = inspect(
                PcurveSeam {
                    curve: &rail,
                    pcurves: [&boundary, &trace],
                    surfaces: [&panel, &support],
                    reversed: [false; 2],
                },
                G2PcurveTolerance {
                    position: 1e-7,
                    normal: 1e-5,
                    curvature: 1e-4,
                },
                100_000,
                1_000_000,
            )
            .unwrap();
            assert!(
                proof.positions.proven
                    && proof.geometric.regularity_proven
                    && proof.geometric.decision == Decision::WithinTolerance,
                "side {side} at {station}"
            );
            end_rails[side].push((rail, trace.clone()));
            contacts.push(value_codec::json!({"sourceUse":pair["uses"][side].clone(),
                "trace":trace,"g2WithinTolerance":true,"positionUpperMm":proof.positions.upper}));
        }
        // A regular smooth cap would need a single tangent plane at this
        // vertex. Compare unoriented normals using outward-rounded intervals.
        use nurbs_core::interval_eval::Interval;
        let mut dot = Interval::point(0.);
        for axis in 0..3 {
            let interval = |side: usize| {
                let [lo, hi] = corner_normals[side][axis];
                Interval::new(lo, hi).unwrap()
            };
            dot = dot.add(interval(0).mul(interval(1)).unwrap()).unwrap();
        }
        let abs_dot_upper = dot.lo.abs().max(dot.hi.abs());
        assert!(
            abs_dot_upper < 1e-8,
            "expected incompatible source tangent planes"
        );
        let lower = brep_core::region_replacement::cap_normal_path_lower_mm(
            [0, 1].map(|i| {
                let (s, uv, sides) = &corner_samples[i];
                (s, *uv, *sides)
            }),
            10.,
        )
        .unwrap()
        .unwrap();
        assert!(lower > 0.1414 && lower <= 2_f64.sqrt() / 10.);
        ends.push(value_codec::json!({"joinXmm":station,"endXmm":station+length,
            "normalRotationPathLowerMm":lower,"closingVertexAbsNormalDotUpper":abs_dot_upper,"sourceContacts":contacts,"endWidthMm":end_width,"curvatureUpperPerMm":curvature,
            "joinPositionUpperMm":seam.positions.upper,"joinG2WithinTolerance":true,"surface":panel}));
    }
    let mut seams = Vec::new();
    for side in 0..2 {
        let support: Surface = value_codec::from_str(
            &value_codec::to_string(&pair["edge"]["uses"][side]["surface"]).unwrap(),
        )
        .unwrap();
        let u = side as f64;
        let rail = strip.iso(Axis::U, u).unwrap();
        let local = Curve::from_polyline(vec![vec![u, a], vec![u, b]]).unwrap();
        let uv = [a, b].map(|x| {
            if side == 0 {
                vec![setback, x]
            } else {
                vec![x, setback]
            }
        });
        let original = Curve::from_polyline(uv.to_vec()).unwrap();
        let proof = inspect(
            PcurveSeam {
                curve: &rail,
                pcurves: [&local, &original],
                surfaces: [&strip, &support],
                reversed: [false; 2],
            },
            G2PcurveTolerance {
                position: 1e-7,
                normal: 1e-5,
                curvature: 1e-4,
            },
            100_000,
            1_000_000,
        )
        .unwrap();
        assert!(
            proof.positions.proven
                && proof.geometric.regularity_proven
                && proof.geometric.decision == Decision::WithinTolerance,
            "Unproven rail {side}"
        );
        // Walk the retained triangle with a finite-width notch along its x edge.
        // Each point stores x and the transverse unsheared coordinate.
        let outer = |index: usize| {
            let point = end_rails[side][index].1.control_points.last().unwrap();
            if side == 0 {
                [point[1], point[0]]
            } else {
                [point[0], point[1]]
            }
        };
        let left = outer(0);
        let right = outer(1);
        let mut corners = vec![
            [0., 0.],
            [left[0], 0.],
            left,
            [a, setback],
            [b, setback],
            right,
            [right[0], 0.],
            [1., 0.],
            [0., 1.],
        ];
        if side == 0 {
            corners.reverse();
        }
        let mut wire = Vec::new();
        let mut rail_count = 0;
        for (start, finish) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            let chart = |p: &[f64; 2]| {
                if side == 0 {
                    vec![p[1], p[0]]
                } else {
                    p.to_vec()
                }
            };
            let lift = |x: f64, offset: f64, shear: f64| {
                if side == 0 {
                    vec![x, offset, shear]
                } else {
                    vec![x, 0., offset + shear]
                }
            };
            let [x, q] = *start;
            let [y, r] = *finish;
            let mut pcurve = Curve::from_polyline(vec![chart(start), chart(finish)]).unwrap();
            let curve = if q == setback && r == setback {
                rail_count += 1;
                if x < y {
                    rail.clone()
                } else {
                    rail.reverse().unwrap()
                }
            } else if q > 0. && r > 0. && (q == setback || r == setback) {
                let index = usize::from(x.max(y) > b);
                let (world, uv) = &end_rails[side][index];
                rail_count += 1;
                if q == setback {
                    pcurve = uv.clone();
                    world.clone()
                } else {
                    pcurve = uv.reverse().unwrap();
                    world.reverse().unwrap()
                }
            } else {
                Curve {
                    degree: 2,
                    periodic: false,
                    knots: vec![0., 0., 0., 1., 1., 1.],
                    weights: vec![1.; 3],
                    control_points: vec![
                        lift(x, q, x * x / 4.),
                        lift((x + y) / 2., (q + r) / 2., x * y / 4.),
                        lift(y, r, y * y / 4.),
                    ],
                }
            };
            wire.push(brep_core::trimmed_face_recipe::Boundary {
                curve,
                pcurve,
                reversed: false,
            });
        }
        assert_eq!(rail_count, 3);
        let trimmed = brep_core::source_contour_proposal::qualify_original_region(
            &cad_predicates::ToleranceContext::default_valid(),
            &support,
            std::slice::from_ref(&wire),
            1e-8,
            brep_core::trimmed_face_recipe::Limits {
                pairs: 1000,
                region_cells: 10000,
                domain_cells: 10000,
                agreement_cells: 10000,
            },
        )
        .unwrap();
        assert!(
            trimmed.region.is_some(),
            "support {side}: {} / {}",
            trimmed.reason,
            trimmed.audit.reason
        );
        let retained_uv: Vec<_> = wire.iter().map(|boundary| &boundary.pcurve).collect();
        seams.push(value_codec::json!({"sourceUse":pair["uses"][side].clone(),
            "positionUpperMm":proof.positions.upper,"retainedPcurves":retained_uv,"retainedContourXOffsetMm":corners,"retainedRegionQualified":true,"normalTolerance":1e-5,
            "curvatureTolerancePerMm":1e-4,"cells":proof.geometric.cells,"g2WithinTolerance":true}));
    }
    let report = value_codec::json!({"xRangeMm":[a,b],"setbackMm":setback,
        "oppositeFaceInequalitySlackMm":slack,"curvatureUpperPerMm":upper,
        "endPanels":ends,"sourceRailProofs":seams,"fieldCells":field.cells,"surface":strip});
    println!("{}", value_codec::to_string(&report).unwrap());
}
