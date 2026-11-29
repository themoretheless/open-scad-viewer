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
    let model = &out.panels()[0];
    let face = &model.faces[0];
    let panel_wire = model.loops[face.outer]
        .coedges
        .iter()
        .map(|coedge| brep_core::trimmed_face_recipe::Boundary {
            curve: model.edges[coedge.edge].curve.clone(),
            pcurve: coedge.pcurve.clone(),
            reversed: coedge.reversed,
        })
        .collect();
    let panel_proof = brep_core::source_contour_proposal::qualify_original_region(
        &cad_predicates::ToleranceContext::default_valid(),
        &face.surface,
        &[panel_wire],
        1e-8,
        brep_core::trimmed_face_recipe::Limits {
            pairs: 1000,
            region_cells: 10000,
            domain_cells: 10000,
            agreement_cells: 10000,
        },
    )
    .unwrap();
    let mut regions = vec![panel_proof.region.expect(panel_proof.reason)];
    let mut bindings = Vec::new();
    let mut addresses = Vec::new();
    let address = |face, edge| brep_core::source_shell_incidence::Address {
        face,
        wire: 0,
        edge,
    };
    // Both retained supports contain the same seam interval in their own UV
    // chart. The first loop traverses the seam backwards, the second forwards.
    for side in 0..2 {
        use brep_core::{source_contour_proposal, trimmed_face_recipe};
        use nurbs_core::curve::Curve;
        let (lo, hi, seam) = if side == 0 {
            (0., traces[side].at, 2)
        } else {
            (traces[side].at, 1., 0)
        };
        let uv = [[0., lo], [1., lo], [1., hi], [0., hi]];
        let wire = (0..4)
            .map(|i| {
                let ends = [uv[i], uv[(i + 1) % 4]];
                trimmed_face_recipe::Boundary {
                    curve: Curve::from_polyline(
                        ends.map(|[u, v]| s[side].evaluate(u, v).unwrap().point.to_vec())
                            .to_vec(),
                    )
                    .unwrap(),
                    pcurve: Curve::from_polyline(ends.map(|p| p.to_vec()).to_vec()).unwrap(),
                    reversed: false,
                }
            })
            .collect();
        let proof = source_contour_proposal::qualify_original_region(
            &cad_predicates::ToleranceContext::default_valid(),
            &s[side],
            &[wire],
            1e-8,
            trimmed_face_recipe::Limits {
                pairs: 1000,
                region_cells: 10000,
                domain_cells: 10000,
                agreement_cells: 10000,
            },
        )
        .unwrap();
        let region = proof.region.expect(proof.reason);
        let cut = out
            .partition_support_contour(side, &region, 0, seam, 10000)
            .unwrap();
        assert_eq!(cut.loops()[0].len(), 6);
        let middle = &cut.loops()[0][seam + 1];
        for (root, t) in middle.parameter_bounds().iter().zip([0.25, 0.75]) {
            assert!(root[0] <= t && t <= root[1]);
        }
        let shared = out.bind_support_seam(side, middle, 1_000_000).unwrap();
        assert!(shared.uses()[1].same_definition(&regions[0].loops()[0][2 * side]));
        assert!(shared.uses()[0].same_definition(middle));
        assert_ne!(shared.reversed()[0], shared.reversed()[1]);
        let replay = shared
            .requalify(brep_core::source_shared_edge::ReplayLimits {
                mapping_cells_per_use: 10000,
                exact_work: 1_000_000,
                driver_cells: 0,
            })
            .unwrap();
        let replayed = replay.edge.expect(replay.reason);
        assert_eq!(
            replayed.uses()[0].parameter_bounds(),
            middle.parameter_bounds()
        );
        assert!(replayed.sample_interior(0.5, 100).unwrap().sample.is_some());
        assert!(replayed.sample_interior(0.1, 100).unwrap().sample.is_none());
        assert!(
            out.bind_support_seam(side, &cut.loops()[0][seam], 1_000_000)
                .is_err()
        );
        assert!(out.bind_support_seam(side, middle, 1).is_err());
        let patch = &out.transition().construction.patches[0];
        for (end, owned) in middle.endpoints().iter().enumerate() {
            let brep_core::source_boundary_fragment::Endpoint::Crossing { point, .. } = owned
            else {
                panic!("Retained seam lost its original crossing")
            };
            let u = if side == 0 { 1 - end } else { end };
            let expected = patch.evaluate(u as f64, side as f64).unwrap().point;
            for ([lo, hi], coordinate) in point.world_box().into_iter().zip(expected) {
                assert!(lo <= coordinate && coordinate <= hi);
            }
        }
        assert!(
            out.partition_support_contour(1 - side, &region, 0, seam, 10000)
                .is_err()
        );
        assert!(
            out.partition_support_contour(side, &region, 0, 1, 10000)
                .is_err()
        );
        assert_eq!(region.loops()[0].len(), 4);
        addresses.push([address(regions.len(), seam + 1), address(0, 2 * side)]);
        bindings.push(shared);
        regions.push(cut);
    }
    for end in 0..2 {
        use brep_core::source_boundary_fragment::{Endpoint, Fragment};
        use nurbs_core::surface::Axis;
        let patch = &out.transition().construction.patches[0];
        let world = patch.iso(Axis::U, end as f64).unwrap();
        let x = world.control_points[0][0];
        let cap = Surface {
            knots_u: vec![-8., -8., 8., 8.],
            knots_v: vec![-8., -8., 8., 8.],
            control_points: [-8., 8.]
                .map(|y| {
                    [-8., 8.]
                        .map(|z| vec![x, y, if end == 0 { z } else { -z }])
                        .to_vec()
                })
                .to_vec(),
            ..s[0].clone()
        };
        let mut trace = world.clone();
        for q in &mut trace.control_points {
            q.remove(0);
            if end == 1 {
                q[1] = -q[1];
            }
        }
        let [lo, hi] = trace.domain();
        let ends = if end == 0 { [lo, hi] } else { [hi, lo] };
        let fragment = |c: &nurbs_core::curve::Curve| {
            Fragment::new(
                &cap,
                c,
                Endpoint::Parameter(ends[0]),
                Endpoint::Parameter(ends[1]),
            )
            .unwrap()
        };
        let edge = out
            .bind_end_seam(end, &fragment(&trace), 1_000_000)
            .unwrap();
        assert!(
            edge.uses()[0].same_definition(&regions[0].loops()[0][if end == 0 { 3 } else { 1 }])
        );
        assert_ne!(edge.reversed()[0], edge.reversed()[1]);
        assert!(
            out.bind_end_seam(1 - end, &fragment(&trace), 1_000_000)
                .is_err()
        );
        let oriented = if end == 0 {
            trace.clone()
        } else {
            trace.reverse().unwrap()
        };
        let start = oriented.control_points.first().unwrap().clone();
        let finish = oriented.control_points.last().unwrap().clone();
        // Continue both support walls to the far corner of the 4 mm section.
        let corners = if end == 0 {
            [[4., 4.], [0., 4.], [0., 0.]]
        } else {
            [[0., 0.], [0., -4.], [4., -4.]]
        };
        let mut wire = vec![brep_core::trimmed_face_recipe::Boundary {
            curve: if end == 0 {
                world.clone()
            } else {
                world.reverse().unwrap()
            },
            pcurve: oriented,
            reversed: false,
        }];
        let chain = [
            finish,
            corners[0].to_vec(),
            corners[1].to_vec(),
            corners[2].to_vec(),
            start,
        ];
        for points in chain.windows(2) {
            let points = [&points[0], &points[1]];
            let world_points = points
                .each_ref()
                .map(|p| cap.evaluate(p[0], p[1]).unwrap().point.to_vec());
            wire.push(brep_core::trimmed_face_recipe::Boundary {
                curve: nurbs_core::curve::Curve::from_polyline(world_points.to_vec()).unwrap(),
                pcurve: nurbs_core::curve::Curve::from_polyline(points.map(Clone::clone).to_vec())
                    .unwrap(),
                reversed: false,
            });
        }
        let proof = brep_core::source_contour_proposal::qualify_original_region(
            &cad_predicates::ToleranceContext::default_valid(),
            &cap,
            &[wire],
            1e-8,
            brep_core::trimmed_face_recipe::Limits {
                pairs: 1000,
                region_cells: 10000,
                domain_cells: 10000,
                agreement_cells: 10000,
            },
        )
        .unwrap();
        let region = proof.region.expect(proof.reason);
        bindings.push(
            out.bind_end_seam(end, &region.loops()[0][0], 1_000_000)
                .unwrap(),
        );
        addresses.push([
            address(0, if end == 0 { 3 } else { 1 }),
            address(regions.len(), 0),
        ]);
        regions.push(region);
        trace.control_points[1][0] += 1e-8;
        assert!(
            out.bind_end_seam(end, &fragment(&trace), 1_000_000)
                .is_err()
        );
    }
    // All four seams must survive the shell builder's ownership check. The
    // surrounding faces still have open boundaries and must not yield a solid.
    let sew = |addresses: &[_]| {
        brep_core::source_shell_incidence::assemble_regions_with_bound_edges(
            &regions,
            &bindings,
            addresses,
            &[],
            10000,
            brep_core::source_shell_incidence::AssemblyWork {
                max_work: 100_000_000,
                max_driver_cells: 10000,
            },
        )
    };
    let contour_uses: usize = regions
        .iter()
        .flat_map(|region| region.loops())
        .map(Vec::len)
        .sum();
    assert_eq!(contour_uses, 26);
    assert_eq!(contour_uses - bindings.len() * 2, 18);
    let open = sew(&addresses).err().expect("Incomplete shell accepted");
    assert!(
        open.to_string()
            .contains("Every directed source edge requires one partner"),
        "{open}"
    );
    let mut wrong_addresses = addresses.clone();
    wrong_addresses[0][1] = addresses[1][1];
    let wrong = sew(&wrong_addresses)
        .err()
        .expect("Wrong panel address accepted");
    assert!(
        wrong.to_string().contains("Recorded edge use disagrees"),
        "{wrong}"
    );
    let context = cad_predicates::ToleranceContext::default_valid();
    let face_limits = || brep_core::trimmed_face_recipe::Limits {
        pairs: 1000,
        region_cells: 10000,
        domain_cells: 10000,
        agreement_cells: 10000,
    };
    for (side, seam) in [2, 0].into_iter().enumerate() {
        let strip = out
            .retained_support_strip(side, &context, 1e-8, face_limits())
            .unwrap();
        bindings[side] = out
            .bind_support_seam(side, &strip.loops()[0][seam], 1_000_000)
            .unwrap();
        addresses[side][0] = address(1 + side, seam);
        regions[1 + side] = strip;
    }
    // The two far walls follow the straight back edges of the end sections.
    for (a, b) in [([4., 4.], [0., 4.]), ([0., 4.], [0., 0.])] {
        let wall = Surface {
            control_points: [1., 3.]
                .map(|x| [a, b].map(|[y, z]| vec![x, y, z]).to_vec())
                .to_vec(),
            ..s[0].clone()
        };
        let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let wire = (0..4)
            .map(|i| {
                let points = [corners[i], corners[(i + 1) % 4]];
                brep_core::trimmed_face_recipe::Boundary {
                    curve: nurbs_core::curve::Curve::from_polyline(
                        points
                            .map(|[u, v]| wall.evaluate(u, v).unwrap().point.to_vec())
                            .to_vec(),
                    )
                    .unwrap(),
                    pcurve: nurbs_core::curve::Curve::from_polyline(
                        points.map(|p| p.to_vec()).to_vec(),
                    )
                    .unwrap(),
                    reversed: false,
                }
            })
            .collect();
        let report = brep_core::source_contour_proposal::qualify_original_region(
            &context,
            &wall,
            &[wire],
            1e-8,
            face_limits(),
        )
        .unwrap();
        regions.push(report.region.expect(report.reason));
    }
    let mut unmatched = Vec::new();
    for (face, region) in regions.iter().enumerate() {
        for (i, fragment) in region.loops()[0].iter().enumerate() {
            let addr = address(face, i);
            if addresses.iter().any(|pair| pair.contains(&addr)) {
                continue;
            }
            let uv = &fragment.curve().control_points;
            assert_eq!(uv.len(), 2);
            let world = [&uv[0], &uv[1]].map(|uv| {
                fragment
                    .surface()
                    .evaluate(uv[0], uv[1])
                    .unwrap()
                    .point
                    .to_vec()
            });
            unmatched.push((addr, fragment, world));
        }
    }
    while let Some((a, first, ab)) = unmatched.pop() {
        let index = unmatched
            .iter()
            .position(|(_, _, ba)| ba[0] == ab[1] && ba[1] == ab[0])
            .expect("Missing opposite wall boundary");
        let (b, second, _) = unmatched.remove(index);
        let line = nurbs_core::curve::Curve::from_polyline(ab.to_vec()).unwrap();
        let report = brep_core::source_shared_edge::qualify(
            &line,
            [first, second],
            [false, true],
            1_000_000,
        )
        .unwrap();
        bindings.push(report.edge.expect(report.reason));
        addresses.push([a, b]);
    }
    let result = brep_core::source_shell_incidence::assemble_regions_with_bound_edges(
        &regions,
        &bindings,
        &addresses,
        &[],
        10000,
        brep_core::source_shell_incidence::AssemblyWork {
            max_work: 100_000_000,
            max_driver_cells: 10000,
        },
    )
    .unwrap();
    let shell = result.shell.expect(result.reason);
    assert_eq!(shell.faces().len(), 7);
    assert_eq!(shell.edges().len(), 15);
    assert!(
        brep_core::source_vertex_links::inspect(&shell, 10000)
            .unwrap()
            .all_manifold
    );
    let replay_limits = brep_core::source_shell_restore::Limits {
        regions: brep_core::source_region_restore::Limits {
            region: face_limits(),
            search_cells: 10000,
            point_checks: 10000,
            mapping_cells: 10000,
            driver_cells: 10000,
            membership_cells: 10000,
            controls: 10000,
            winding_cells: 10000,
            steps: 64,
        },
        exact_work: 100_000_000,
        driver_cells: 10000,
    };
    let restored = shell.requalify(&replay_limits).unwrap();
    let restored = restored.shell.expect(restored.reason);
    assert_eq!(restored.vertices(), shell.vertices());
    assert_eq!(restored.uses(), shell.uses());
    #[cfg(feature = "codec")]
    {
        let saved = shell.definition().unwrap();
        let loaded =
            brep_core::source_shell_restore::restore(saved.clone(), &replay_limits).unwrap();
        assert_eq!(
            loaded.shell.expect(loaded.reason).definition().unwrap(),
            saved
        );
    }
    // Independent section integral on the two restored planar caps. The
    // design quintic has y poles (2,2.4,2.8,4,4,4), z poles (0,0,0,1.2,1.6,2).
    // Integrating y dz gives 727/105 on the blend and 8 on the straight wall.
    let mut sections = Vec::new();
    for face in [3, 4] {
        let mut area = 0.;
        for fragment in restored.faces()[face][0].edges() {
            let pc = fragment.curve();
            assert!(pc.degree <= 5 && pc.control_points.len() == pc.degree + 1);
            assert!(pc.weights.iter().all(|w| *w == pc.weights[0]));
            let [a, b] = pc.domain();
            // Five-point Gauss-Legendre integrates polynomial degree nine.
            for (node, weight) in [
                (0., 0.5688888888888889),
                (-0.5384693101056831, 0.4786286704993665),
                (0.5384693101056831, 0.4786286704993665),
                (-0.906179845938664, 0.2369268850561891),
                (0.906179845938664, 0.2369268850561891),
            ] {
                let uv = pc.derivatives((a + b + (b - a) * node) * 0.5, 1).unwrap();
                let jet = fragment
                    .surface()
                    .derivatives(uv[0][0], uv[0][1], 1)
                    .unwrap();
                let dz = jet[1][0][2] * uv[1][0] + jet[0][1][2] * uv[1][1];
                area += weight * (b - a) * 0.5 * jet[0][0][1] * dz;
            }
        }
        sections.push(area);
    }
    assert!((sections[0] + sections[1]).abs() < 1e-10);
    // Measure the extrusion thickness from the original supports after replay.
    let stations = [3, 4].map(|face| {
        let cap = restored.faces()[face][0].edges()[0].surface();
        let x = cap.control_points[0][0][0];
        assert!(cap.control_points.iter().flatten().all(|p| p[0] == x));
        x
    });
    let thickness = stations[1] - stations[0];
    assert_eq!(thickness, 2.);
    for face in [0, 1, 2, 5, 6] {
        let wall = restored.faces()[face][0].edges()[0].surface();
        assert_eq!(wall.degree_u, 1);
        assert_eq!(wall.control_points.len(), 2);
        assert_eq!(wall.weights[0], wall.weights[1]);
        for (a, b) in wall.control_points[0].iter().zip(&wall.control_points[1]) {
            assert_eq!(a[0], wall.control_points[0][0][0]);
            assert_eq!(b[0], wall.control_points[1][0][0]);
            assert_eq!(a[1..], b[1..]);
        }
    }
    let measured_volume = sections[0].abs() * thickness;
    assert!(
        (measured_volume - 3134. / 105.).abs() < 1e-10,
        "{measured_volume}"
    );
    let contact_limits = || brep_core::face_contacts::Limits {
        pairs: 21,
        cells: 21000,
        domain_cells: 210000,
        cells_per_pair: 1000,
        domain_cells_per_pair: 10000,
    };
    let report =
        brep_core::source_face_contacts::inspect_shell_with_boundary_fibers_and_chart_work(
            &restored,
            1e-8,
            contact_limits(),
            100_000_000,
            100000,
            100000,
            100000,
        )
        .unwrap();
    let unresolved: Vec<_> = report
        .pairs
        .iter()
        .filter(|pair| !pair.qualification_proven())
        .map(|pair| pair.faces)
        .collect();
    eprintln!(
        "runout contact pairs={} unresolved={unresolved:?} next={:?}",
        report.pairs.len(),
        report.next_pair
    );
    assert_eq!(report.pairs.len(), 21);
    assert!(report.next_pair.is_none());
    assert!(report.all_pairs_qualified && unresolved.is_empty());
    let audit = brep_core::source_shell_geometry::qualify(
        restored,
        brep_core::source_shell_geometry::Limits {
            tolerance_uv: 1e-8,
            corners: 10000,
            spans: 100000,
            linear_cells: 100000,
            pairs: contact_limits(),
            exact_work: 100_000_000,
            driver_cells: 100000,
        },
    )
    .unwrap();
    let geometry = audit.geometry.expect(audit.reason);
    assert!(geometry.charts().all_injective);
    let volume = brep_core::source_volume::qualify(
        geometry,
        brep_core::source_volume::Limits {
            axis: 2,
            origin: 0.,
            absolute_error: 0.05,
            tolerance_uv: 1e-8,
            cells: 100000,
            spans: 100000,
            domain_cells: 1_000_000,
        },
    )
    .unwrap();
    let body = volume.body.expect(volume.reason);
    let [low, high] = body.volume();
    eprintln!("runout body volume [{low}, {high}], independent {measured_volume}");
    assert!(low <= measured_volume && measured_volume <= high);
    use brep_core::{source_wall_coverage as wall, source_wall_self_coverage as own};
    let self_limits = || own::Limits {
        plane_controls: 10000,
        cells: 10000,
        spans: 100000,
        cells_per_face: 2000,
        spans_per_face: 10000,
    };
    let mut self_report = own::qualify(&body, 1.99, 1e-8, self_limits()).unwrap();
    own::refine_unqualified(&body, 1.99, 1e-8, &mut self_report, self_limits()).unwrap();
    let wall = wall::qualify_with_mixed_pair_pass(
        &body,
        1.99,
        wall::WallLimits {
            limits: wall::Limits {
                pairs: 28,
                plane_controls: 10000,
                normal_spans: 100000,
                max_sine_squared: 1e-8,
                gap: brep_core::source_face_gap::Limits {
                    cells: 10000,
                    spans: 100000,
                },
            },
            products: wall::NormalProductLimits {
                cells: 10000,
                cells_per_pair: 1000,
            },
            factors: wall::FactoredNormalLimits {
                exact_work: 1000000,
                queries: 10000,
                cells: 10000,
                cells_per_pair: 1000,
            },
        },
        self_report.into_certificates(),
        wall::RetainedGapPass {
            certificates: vec![],
            limits: None,
        },
        wall::MixedPairPass {
            certificates: vec![],
            limits: Some(wall::MixedPairLimits {
                domains: wall::RetainedGapLimits {
                    cells: 10000,
                    spans: 100000,
                    domain_cells: 1000000,
                    cells_per_pair: 2000,
                    spans_per_pair: 20000,
                    domain_cells_per_pair: 100000,
                    domain_cells_per_query: 1000,
                    tolerance_uv: 1e-8,
                },
                normal_spans: 100000,
                normal_spans_per_pair: 20000,
            }),
        },
    )
    .unwrap();
    let unresolved: Vec<_> = wall
        .pairs
        .iter()
        .filter(|p| !p.proven)
        .map(|p| (p.faces, p.reason))
        .collect();
    eprintln!("runout wall {:?} unresolved={unresolved:?}", wall.reason);
    if let Some(mixed) = &wall.mixed {
        for product in &mixed.pairs {
            let pair = &product.retained;
            if !pair.qualified {
                eprintln!(
                    "wall {:?}: {} after {} cells, {} normal spans; first unresolved UV {:?}",
                    pair.faces,
                    pair.reason,
                    pair.cells,
                    product.normal_spans,
                    pair.unresolved_products.first()
                );
            }
        }
    }
    assert!(wall.enumeration_complete);
    assert_eq!(wall.pairs.len(), 28);
    for first in 0..7 {
        for second in first..7 {
            let faces = [first, second];
            let pair = wall
                .pairs
                .iter()
                .find(|pair| pair.faces == faces)
                .expect("missing wall face pair");
            assert!(pair.proven, "wall coverage regressed for {faces:?}");
        }
    }
    let certificate = wall.certificate.as_ref().expect("missing whole-wall proof");
    assert_eq!(certificate.minimum_mm(), 1.99);
    assert!(std::ptr::eq(certificate.body(), &body));
    let scan = brep_core::source_wall_scan::search(
        &body,
        2.01,
        4,
        112,
        1e-8,
        brep_core::source_material_chord::Limits {
            cells: 10000,
            domain_cells: 10000,
            normal_spans: 1000,
            max_sine_squared: 1e-8,
        },
    )
    .unwrap();
    assert_eq!(scan.faces_visited, 7);
    assert!(scan.proposals_exhausted);
    let witness = scan
        .thin_witness()
        .expect("Expected 2 mm chord below the 2.01 mm threshold");
    let mut caps = witness.faces();
    caps.sort_unstable();
    assert_eq!(caps, [3, 4]);
    let [lower, upper] = witness.length_mm();
    assert!(lower <= 2.0 && 2.0 <= upper && upper - lower < 1e-9);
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
    assert!(err.message.contains("curvature"), "{err:?}");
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
    qualify_rational_part(0);
}

#[test]
fn varying_back_wall_height_preserves_sewing_and_wall_minimum() {
    qualify_rational_part(1);
}

fn qualify_rational_part(rise_per_eight_mm: i64) {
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
    // Keep the panel's original rational basis and restrict its face in UV.
    // At the requested ends x is 38/35 or 102/35, so neither can be stored
    // exactly as a Euclidean f64 control point of a new clamped panel.
    let (mut full, options) = request(2.);
    for trace in &mut full {
        trace.along = [0., 1.];
    }
    let extended = surface_blend::g2_traces(
        [&s[0], &s[1]],
        full,
        options,
        [1e-7, 1e-5, 1e-4],
        100_000,
        1_000_000,
    )
    .unwrap();
    assert!(extended.complete && extended.within_tolerance);
    let [parent] = extended.construction.patches.as_slice() else {
        panic!("expected one parent panel")
    };
    for side in 0..2 {
        let carrier = s[side]
            .iso(nurbs_core::surface::Axis::V, full[side].at)
            .unwrap();
        let line = nurbs_core::curve::Curve::from_polyline(vec![
            vec![0.25, side as f64],
            vec![0.75, side as f64],
        ])
        .unwrap();
        let identity = nurbs_core::curve_surface_affine::verify_algebraic(
            &carrier,
            &line,
            parent,
            [[0.25, 1.], [0.75, 1.]],
            1_000_000,
        )
        .unwrap()
        .unwrap();
        assert_eq!(identity.outcome, cad_predicates::BezierIdentity::Equal);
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
    assert_eq!(out.panels().len(), 1);
    assert_eq!(out.transition().support_seams.len(), 2);
    assert!(out.transition().complete && out.transition().within_tolerance);
    let mut caps = Vec::new();
    let walls = [[[4., 4.], [0., 4.]], [[0., 4.], [0., 0.]]].map(|yz| Surface {
        control_points: [(0., 0.), (2., 0.25), (4., 0.)]
            .map(|(x, dy)| {
                yz.map(|[y, z]| {
                    let rise = if y == 0. && z == 4. {
                        rise_per_eight_mm as f64 * x / 8.
                    } else {
                        0.
                    };
                    vec![x, y + dy, z + rise]
                })
                .to_vec()
            })
            .to_vec(),
        ..s[0].clone()
    });
    for (end, numerator) in [38, 102].into_iter().enumerate() {
        let x = num_rational::BigRational::new(numerator.into(), 35.into());
        let controls = out.exact_end_controls(end).unwrap();
        assert_eq!(controls.len(), 6);
        let mut plane = [1_i64, 0, 0, 0].map(|i| num_rational::BigRational::from_integer(i.into()));
        plane[3] = -x.clone();
        if end == 1 {
            for coefficient in &mut plane {
                *coefficient *= num_bigint::BigInt::from(-3);
            }
        }
        // Independent authored cap sections. The outer U rows have equal
        // sections; the middle row is displaced 0.25 mm in Y. At either
        // quarter station the normalized middle-row weight is 15/35.
        use num_rational::BigRational as Q;
        let middle_weight = Q::new(15.into(), 35.into());
        let sections = [
            (2., 2.25, 0.),
            (2.4, 2.65, 0.),
            (2.8, 3.05, 0.),
            (4., 4.25, 1.2),
            (4., 4.25, 1.6),
            (4., 4.25, 2.),
        ];
        let mut cap: Vec<_> = sections
            .into_iter()
            .map(|(outer, middle, z)| {
                let outer = Q::from_float(outer).unwrap();
                let middle = Q::from_float(middle).unwrap();
                let y = &outer + &middle_weight * (middle - &outer);
                [y, Q::from_float(z).unwrap(), Q::from_integer(1.into())]
            })
            .collect();
        if end == 1 {
            cap.reverse();
        }
        assert!(out.verify_planar_end_trace(end, &plane, 0, &cap).unwrap());
        let offset = Q::new(3.into(), 28.into());
        let corner = |y: i64, z: i64| {
            [
                Q::from_integer(y.into()) + &offset,
                Q::from_integer(z.into()),
                Q::from_integer(1.into()),
            ]
        };
        let mut back = [corner(4, 4), corner(0, 4), corner(0, 0)];
        back[1][1] += &x * Q::new(rise_per_eight_mm.into(), 8.into());
        if end == 1 {
            back.reverse();
        }
        let mut wire = vec![cap.clone()];
        let mut previous = cap.last().unwrap().clone();
        for next in back.into_iter().chain([cap[0].clone()]) {
            wire.push(vec![previous, next.clone()]);
            previous = next;
        }
        assert!(
            out.verify_planar_end_wire(end, &plane, 0, &wire, 0)
                .unwrap()
        );
        let face = out
            .build_planar_end_face(end, plane.clone(), 0, wire.clone(), 0)
            .unwrap();
        assert!(std::ptr::eq(face.runout(), &out));
        assert_eq!((face.end(), face.seam(), face.wire().len()), (end, 0, 5));
        for (index, curve) in wire.iter().enumerate() {
            let spatial = face.spatial_edge(index).unwrap();
            assert_eq!(spatial.len(), curve.len());
            for (p, uv) in spatial.iter().zip(curve) {
                assert_eq!(p[0], &x * &p[3]);
                assert_eq!(&p[1..], uv);
            }
        }
        assert_eq!(
            face.support_edges().unwrap(),
            Some(if end == 0 { [4, 1] } else { [1, 4] })
        );
        for side in 0..2 {
            let edge = if end == side { 4 } else { 1 };
            assert!(face.matches_support_edge(side, edge).unwrap());
            assert!(!face.matches_support_edge(side, 5 - edge).unwrap());
        }
        // Independently authored walls share the rational longitudinal bend
        // of the supports. Their V direction follows the low-end cap wire.
        if end == 0 {
            assert!(
                out.verify_back_wall_joins(walls.each_ref(), 1_000_000)
                    .unwrap()
            );
            let mut bowed = walls[1].clone();
            bowed.control_points[1][0][2] += 0.001;
            assert!(
                !out.verify_back_wall_joins([&walls[0], &bowed], 1_000_000)
                    .unwrap()
            );
            assert!(!out.verify_back_wall_joins(walls.each_ref(), 0).unwrap());
        }
        for (wall_index, wall) in walls.iter().enumerate() {
            let edge = if end == 0 {
                2 + wall_index
            } else {
                3 - wall_index
            };
            let u = [0.25, 0.75][end];
            let direction = if end == 0 { [0., 1.] } else { [1., 0.] };
            assert!(face.matches_wall_section(edge, wall, u, direction).unwrap());
            assert!(
                !face
                    .matches_wall_section(5 - edge, wall, u, direction)
                    .unwrap()
            );
            assert!(
                !face
                    .matches_wall_section(edge, wall, u, [direction[1], direction[0]])
                    .unwrap()
            );
        }
        assert!(face.spatial_edge(5).is_none());
        caps.push(face);
        let mut crossed = wire.clone();
        // Swap the two interior corners of the rectangular return path.
        let a = crossed[1][1].clone();
        let b = crossed[2][1].clone();
        crossed[1][1] = b.clone();
        crossed[2] = vec![b, a.clone()];
        crossed[3][0] = a;
        assert!(
            !out.verify_planar_end_wire(end, &plane, 0, &crossed, 0)
                .unwrap()
        );
        wire.rotate_left(1);
        assert!(
            out.verify_planar_end_wire(end, &plane, 0, &wire, 4)
                .unwrap()
        );
        assert!(
            !out.verify_planar_end_wire(end, &plane, 0, &wire, 0)
                .unwrap()
        );
        wire[1][1][0] += Q::new(1.into(), 1_000_000_000.into());
        assert!(
            !out.verify_planar_end_wire(end, &plane, 0, &wire, 4)
                .unwrap()
        );
        // A degree-elevated cap stores different controls for the same trace.
        let mut elevated = vec![cap[0].clone()];
        for i in 1..cap.len() {
            let alpha = num_rational::BigRational::new(i.into(), cap.len().into());
            elevated.push(std::array::from_fn(|axis| {
                &cap[i][axis] + &alpha * (&cap[i - 1][axis] - &cap[i][axis])
            }));
        }
        elevated.push(cap.last().unwrap().clone());
        assert!(
            out.verify_planar_end_trace(end, &plane, 0, &elevated)
                .unwrap()
        );
        assert!(
            !out.verify_planar_end_trace(1 - end, &plane, 0, &cap)
                .unwrap()
        );
        cap.reverse();
        assert!(!out.verify_planar_end_trace(end, &plane, 0, &cap).unwrap());
        cap.reverse();
        cap[2][0] += num_rational::BigRational::new(1.into(), 1_000_000_000.into());
        assert!(!out.verify_planar_end_trace(end, &plane, 0, &cap).unwrap());
    }
    let shell = r::CappedRunoutShell::assemble(&out, caps.try_into().ok().unwrap(), walls).unwrap();
    assert_eq!(shell.faces().iter().map(Vec::len).sum::<usize>(), 30);
    assert_eq!(shell.caps()[1].end(), 1);
    assert_eq!(
        shell.face_injectivity(0).unwrap(),
        [true, false, false, false, false, true, true]
    );
    assert_eq!(shell.face_injectivity(100_000).unwrap(), [true; 7]);
    assert!(shell.cap_contacts_only_at_registered_edges());
    assert!(
        shell
            .side_contacts_only_at_registered_edges(100_000)
            .unwrap()
    );
    let [volume_lo, volume_hi] = shell.section_volume_bounds(100_000).unwrap().unwrap();
    use num_traits::ToPrimitive;
    // Added triangular area is 4*(rise*x/8)/2. Its mean on this
    // interval equals its value at the midpoint X=2 mm.
    let reference = (727.0 / 105.0 + 8.0 + rise_per_eight_mm as f64 / 2.) * 64.0 / 35.0;
    let lower = volume_lo.to_f64().unwrap();
    let upper = volume_hi.to_f64().unwrap();
    assert!(volume_lo <= volume_hi && lower <= reference + 1e-12 && upper >= reference - 1e-12);
    assert!((upper - lower).abs() < 1e-12, "[{lower}, {upper}]");
    eprintln!("section volume interval [{lower}, {upper}], independent {reference}");
    assert!(shell.section_volume_bounds(0).unwrap().is_none());
    assert_eq!(
        shell.exclude_cap_side_wall_chords(1e-8, 0).unwrap(),
        [false; 5]
    );
    assert_eq!(
        shell.exclude_cap_side_wall_chords(1e-8, 10_000).unwrap(),
        [true; 5]
    );
    assert_eq!(
        shell.exclude_cap_side_wall_chords(0.5, 10_000).unwrap(),
        [false; 5]
    );
    assert_eq!(
        shell.exclude_adjacent_wall_chords(1e-8, 0).unwrap(),
        [false; 5]
    );
    assert_eq!(
        shell.exclude_adjacent_wall_chords(1e-8, 10000).unwrap(),
        [true; 5]
    );
    let axial_gap = num_rational::BigRational::new(64.into(), 35.into());
    let min_mm = axial_gap.to_f64().unwrap().next_up();
    use nurbs_core::surface_self_chord_coverage::Limits as SelfChordLimits;
    assert_eq!(
        shell
            .exclude_same_face_wall_chords(min_mm, 1e-8, SelfChordLimits { cells: 0, spans: 0 })
            .unwrap(),
        [false, false, false, false, false, true, true]
    );
    let same_face = shell
        .exclude_same_face_wall_chords(
            min_mm,
            1e-8,
            SelfChordLimits {
                cells: 10_000,
                spans: 100_000,
            },
        )
        .unwrap();
    assert_eq!(same_face, [true; 7]);
    let side_gaps = shell.nonadjacent_side_gap_bounds_squared().unwrap();
    assert!(
        side_gaps.iter().all(|gap| gap > &(&axial_gap * &axial_gap)),
        "{side_gaps:?}"
    );
    eprintln!(
        "nonadjacent side distance lower bounds (mm): {:?}",
        side_gaps.map(|q| q.to_f64().unwrap().sqrt())
    );
    let yz = |y: i64, z: i64| [y, z].map(|v| num_rational::BigRational::from_integer(v.into()));
    assert_eq!(
        shell
            .minimum_wall_at_axial_chord(yz(1, 3), 1e-8, 100_000)
            .unwrap(),
        Some(axial_gap.clone())
    );
    assert!(
        shell
            .minimum_wall_at_axial_chord(yz(1, 3), 1e-8, 0)
            .unwrap()
            .is_none()
    );
    let chord = shell
        .axial_material_chord(yz(1, 3), 100_000)
        .unwrap()
        .unwrap();
    assert_eq!(&chord[1][0] - &chord[0][0], axial_gap);
    assert_eq!(chord[0][1..], yz(1, 3));
    assert_eq!(chord[1][1..], yz(1, 3));
    for outside_or_boundary in [yz(-1, 3), yz(9, 3), yz(1, 0)] {
        assert!(
            shell
                .axial_material_chord(outside_or_boundary, 100_000)
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(
        shell.parallel_cap_gap_squared(),
        Some(&axial_gap * &axial_gap)
    );
    let (distance_squared, witnesses) = shell.cap_distance_at_vertices([0, 1]).unwrap();
    assert_eq!(distance_squared, &axial_gap * &axial_gap);
    assert_eq!(&witnesses[1][0] - &witnesses[0][0], axial_gap);
    assert_eq!(witnesses[0][1..], witnesses[1][1..]);
    assert!(shell.cap_distance_at_vertices([0, 0]).is_none());
    assert!(shell.cap_distance_at_vertices([5, 1]).is_none());
    for role in 0..5 {
        let longitudinal = shell.spatial_edge_controls(10 + role).unwrap();
        for (end, station) in [longitudinal.first().unwrap(), longitudinal.last().unwrap()]
            .into_iter()
            .enumerate()
        {
            let transverse = shell.spatial_edge_controls(5 * end + role).unwrap();
            for k in 0..3 {
                assert_eq!(
                    &station[k] * &transverse[0][3],
                    &transverse[0][k] * &station[3]
                );
            }
        }
    }
    assert!(shell.spatial_edge_controls(15).is_err());
    let mut incidence = std::collections::BTreeMap::new();
    for (face_index, wire) in shell.faces().iter().enumerate() {
        let mut endpoints = Vec::new();
        for &(edge, reversed) in wire {
            let j = edge % 5;
            let base = edge - j;
            let mut pair = if base == 10 {
                [j, 5 + j]
            } else {
                [base + j, base + (j + 1) % 5]
            };
            if reversed {
                pair.reverse();
            }
            endpoints.push(pair);
            incidence
                .entry(edge)
                .or_insert_with(Vec::new)
                .push((face_index, reversed));
        }
        for i in 0..wire.len() {
            assert_eq!(endpoints[i][1], endpoints[(i + 1) % wire.len()][0]);
        }
    }
    assert_eq!(incidence.len(), 15);
    for uses in incidence.values() {
        assert_eq!(uses.len(), 2);
        assert_ne!(uses[0].0, uses[1].0);
        assert_ne!(uses[0].1, uses[1].1);
    }
    assert!(out.exact_end_controls(2).is_err());
    let context = cad_predicates::ToleranceContext::default_valid();
    for (side, seam) in [2, 0].into_iter().enumerate() {
        let strip = out
            .retained_support_strip(
                side,
                &context,
                1e-8,
                brep_core::trimmed_face_recipe::Limits {
                    pairs: 1000,
                    region_cells: 10000,
                    domain_cells: 10000,
                    agreement_cells: 10000,
                },
            )
            .unwrap();
        let wire = &strip.loops()[0];
        assert_eq!(wire.len(), 4);
        for (i, fragment) in wire.iter().enumerate() {
            assert_eq!(fragment.surface(), &s[side]);
            assert!(fragment.joins(&wire[(i + 1) % wire.len()]));
        }
        let carrier = s[side]
            .iso(nurbs_core::surface::Axis::V, t[side].at)
            .unwrap();
        let trace = wire[seam].curve();
        let limits = [
            trace.control_points.first().unwrap(),
            trace.control_points.last().unwrap(),
        ]
        .map(|point| [point[0], 1.]);
        let support_identity = nurbs_core::curve_surface_affine::verify_algebraic(
            &carrier, trace, &s[side], limits, 1_000_000,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            support_identity.outcome,
            cad_predicates::BezierIdentity::Equal
        );
        // Bind the retained support directly to a trim on the original panel.
        let panel_trim = nurbs_core::curve::Curve::from_polyline(vec![
            vec![limits[1][0], side as f64],
            vec![limits[0][0], side as f64],
        ])
        .unwrap();
        use brep_core::source_boundary_fragment::{Endpoint, Fragment};
        let domain = panel_trim.domain();
        let parent_fragment = Fragment::new(
            parent,
            &panel_trim,
            Endpoint::Parameter(domain[0]),
            Endpoint::Parameter(domain[1]),
        )
        .unwrap();
        let binding = brep_core::source_mapped_edge::qualify(
            &carrier,
            [&wire[seam], &parent_fragment],
            [limits, [limits[1], limits[0]]],
            [None; 2],
            1_000_000,
            0,
        )
        .unwrap();
        assert!(binding.edge.is_some(), "{}", binding.reason);
        let panel = &out.panels()[0];
        let face = &panel.faces[0];
        let panel_trace = &panel.loops[face.outer].coedges[2 * side].pcurve;
        let panel_identity = nurbs_core::curve_surface_affine::verify_algebraic(
            &carrier,
            panel_trace,
            &face.surface,
            [limits[1], limits[0]],
            1_000_000,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            panel_identity.outcome,
            cad_predicates::BezierIdentity::Equal
        );
        use brep_core::source_seam_tangency::Carrier;
        let edge = out.bind_support_seam(side, &wire[seam], 1_000_000).unwrap();
        assert_eq!(edge.fragment(0).surface(), &s[side]);
        assert_eq!(edge.fragment(1).surface(), &face.surface);
    }
    eprintln!(
        "rational_runout upper={:?} work={:?}",
        out.fields()[0].absolute_curvature_upper,
        out.work()
    );
}

#[test]
fn increasing_setback_changes_both_contact_distances_along_the_g2_strip() {
    let mut faces = supports();
    // Both supports meet along (x, 4, 0). Scale the end section about that
    // edge, so the longitudinal variation changes the shape of the fillet.
    for face in &mut faces {
        for point in &mut face.control_points[1] {
            point[1] = 4. + (point[1] - 4.) * 1.25;
            point[2] *= 1.25;
        }
    }
    let (traces, options) = request(2.);
    let strip = r::build_g2_end_runout(
        [&faces[0], &faces[1]],
        traces,
        options,
        [[1, 0, 0], [0, 1, 1]],
        1e-7,
        1e-8,
        r::ContactQualificationLimits::default(),
    )
    .unwrap();
    assert!(strip.transition().complete && strip.transition().within_tolerance);
    assert_eq!(strip.transition().support_seams.len(), 2);
    assert_eq!(strip.fields().len(), 1);
    assert!(strip.fields()[0].absolute_curvature_upper.unwrap() <= 10.);
    let walls = [[[4., 4.], [0., 4.]], [[0., 4.], [0., 0.]]].map(|section| Surface {
        control_points: [0., 4.]
            .map(|x| {
                let scale = 1. + x / 16.;
                section
                    .map(|[y, z]| vec![x, 4. + (y - 4.) * scale, z * scale])
                    .to_vec()
            })
            .to_vec(),
        ..faces[0].clone()
    });
    let mut caps = Vec::new();
    for (end, setback) in [2.125, 2.375].into_iter().enumerate() {
        let controls = strip.exact_end_controls(end).unwrap();
        assert_eq!(controls.len(), 6);
        let x = 1. + 2. * end as f64;
        let endpoints = [[x, 4. - setback, 0.], [x, 4., setback]];
        for (control, expected) in [controls.first().unwrap(), controls.last().unwrap()]
            .into_iter()
            .zip(endpoints)
        {
            for (weighted, value) in control.iter().zip(expected) {
                assert_eq!(
                    weighted / &control[3],
                    num_rational::BigRational::from_float(value).unwrap()
                );
            }
        }
        use num_rational::BigRational as Q;
        let mut curve: Vec<_> = controls
            .iter()
            .map(|p| [p[1].clone(), p[2].clone(), p[3].clone()])
            .collect();
        let span = 2. * setback;
        let mut corners = [[4., span], [4. - span, span], [4. - span, 0.]];
        if end == 1 {
            curve.reverse();
            corners.reverse();
        }
        let mut wire = vec![curve.clone()];
        let mut prev = curve.last().unwrap().clone();
        for next in corners
            .map(|[y, z]| [y, z, 1.].map(|n| Q::from_float(n).unwrap()))
            .into_iter()
            .chain([curve[0].clone()])
        {
            wire.push(vec![prev, next.clone()]);
            prev = next;
        }
        let plane = [1., 0., 0., -x].map(|n| Q::from_float(n).unwrap());
        caps.push(strip.build_planar_end_face(end, plane, 0, wire, 0).unwrap());
    }
    let shell = r::CappedRunoutShell::from_axial_walls(&strip, walls).unwrap();
    let body = shell.axial_body_model(1e-7).unwrap();
    assert_eq!(
        (
            body.vertices.len(),
            body.edges.len(),
            body.faces.len(),
            body.bodies.len()
        ),
        (10, 15, 7, 1)
    );
    assert!(body.shells[body.bodies[0].outer_shell].closed);
    for (built, reference) in shell.caps().iter().zip(caps) {
        assert_eq!(built.wire(), reference.wire());
    }
    assert_eq!(shell.faces().iter().map(Vec::len).sum::<usize>(), 30);
    assert_eq!(shell.face_injectivity(100_000).unwrap(), [true; 7]);
    assert!(shell.cap_contacts_only_at_registered_edges());
    assert!(
        shell
            .side_contacts_only_at_registered_edges(100_000)
            .unwrap()
    );
    use num_rational::BigRational as Q;
    use num_traits::ToPrimitive;
    // Independent frustum formula: the two end sections are similar, with
    // scales 17/16 and 19/16 relative to the nominal rounded section.
    let area = 8. + 727. / 105.;
    let reference = 2. * area * (17. * 17. + 17. * 19. + 19. * 19.) / (3. * 256.);
    let [lo, hi] = shell.section_volume_bounds(100_000).unwrap().unwrap();
    assert_eq!(lo, hi);
    assert!(
        (lo.to_f64().unwrap() - reference).abs() < 1e-12,
        "{lo} vs {reference}"
    );
    let witness = [1, 3].map(|n| Q::from_integer(n.into()));
    let chord = shell
        .axial_material_chord(witness.clone(), 100_000)
        .unwrap()
        .unwrap();
    assert_eq!(&chord[1][0] - &chord[0][0], Q::from_integer(2.into()));
    let gaps = shell.nonadjacent_side_gap_bounds_squared().unwrap();
    assert!(
        gaps.iter().all(|g| g >= &Q::from_integer(4.into())),
        "{gaps:?}"
    );
    assert_eq!(
        shell.exclude_adjacent_wall_chords(1e-8, 100_000).unwrap(),
        [true; 5]
    );
    assert_eq!(
        shell
            .minimum_wall_at_axial_chord(witness, 1e-8, 100_000)
            .unwrap(),
        Some(Q::from_integer(2.into()))
    );
}
