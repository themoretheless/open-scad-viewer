#[path = "../examples/support/compatible_contact_fixture.rs"]
mod fixture;
#[path = "../examples/support/natural_patch_sheet.rs"]
mod natural_sheet;
#[path = "../examples/support/expanded_contact_runout.rs"]
mod runout;
use brep_core::{fillet_contact, fillet_radius, region_replacement};
use nurbs_core::offset::fillet_surfaces::{FilletOptions, RadiusLaw};
#[test]
fn automatic_r1_contacts_on_original_curved_nurbs_stay_on_selected_branch() {
    check_r1_domain([0.5, 1.5], true);
}

#[test]
fn extended_r1_contacts_on_original_curved_nurbs() {
    check_r1_domain([0.45, 1.55], false);
}

#[test]
fn trim_interface_uses_both_vertices_and_refuses_ambiguous_direction() {
    use nurbs_core::curve::Curve;
    use region_replacement::oriented_trim_interface;
    let (mut model, _, _, _) = fixture::fixture();
    let vertices = [0, 1];
    for pair in [[[0, 1], [1, 2]], [[1, 0], [2, 1]]] {
        model.edges[0].vertices = pair[0];
        model.edges[1].vertices = pair[1];
        assert_eq!(region_replacement::trim_chain_vertex(&model, [0, 1]).unwrap(), 1);
    }
    model.edges[1].vertices = [0, 1];
    assert!(region_replacement::trim_chain_vertex(&model, [0, 1]).is_err());
    model.edges[1].vertices = [2, 3];
    assert!(region_replacement::trim_chain_vertex(&model, [0, 1]).is_err());
    let start = [10., 4., 7.];
    let end = [10., 4., 11.];
    model.vertices[0].point = start;
    model.vertices[1].point = end;
    let line =
        |a: [f64; 3], b: [f64; 3]| Curve::from_polyline(vec![a.to_vec(), b.to_vec()]).unwrap();
    for curve in [line(start, end), line(end, start)] {
        let edge = oriented_trim_interface(&model, vertices, curve, model.tolerance_mm).unwrap();
        assert_eq!(
            edge.curve.evaluate(edge.curve.domain()[0]).unwrap().point,
            start
        );
        assert_eq!(edge.vertices, vertices);
    }
    assert!(
        oriented_trim_interface(
            &model,
            vertices,
            line(start, [10., 4., 12.]),
            model.tolerance_mm
        )
        .is_err()
    );
    model.vertices[1].point = [10., 4., 7. + model.tolerance_mm * 0.5];
    assert!(
        oriented_trim_interface(
            &model,
            vertices,
            line(start, model.vertices[1].point),
            model.tolerance_mm
        )
        .is_err()
    );
}

#[test]
fn unordered_interfaces_bind_by_both_endpoint_positions() {
    use nurbs_core::curve::Curve;
    let mut model = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    for (edge, vertices) in model.edges.iter_mut().zip([[0,1],[1,2],[2,3],[4,5],[5,6],[6,7]]) {
        edge.vertices = vertices;
    }
    let line = |a: usize,b: usize| Curve::from_polyline(vec![
        model.vertices[a].point.to_vec(), model.vertices[b].point.to_vec()
    ]).unwrap();
    let bind = |curves| region_replacement::bind_trim_interfaces(
        &model, [&[0,1,2], &[3,4,5]], curves, model.tolerance_mm,
    );
    let edges = bind(vec![line(6,2),line(5,1)]).unwrap();
    assert_eq!(edges.iter().map(|e| e.vertices).collect::<Vec<_>>(), [[1,5],[2,6]]);
    assert!(bind(vec![line(1,5),line(5,1)]).is_err());
    assert!(bind(vec![line(1,6),line(2,5)]).is_err());
    let curves = vec![line(1,5),line(2,6)];
    model.edges[2].vertices = [2,0];
    assert!(region_replacement::bind_trim_interfaces(
        &model, [&[0,1,2], &[3,4,5]], curves, model.tolerance_mm,
    ).is_err());
}

#[test]
fn runout_rims_use_spatial_endpoints_and_reject_ties() {
    use nurbs_core::curve::Curve;
    use region_replacement::runout_rim_reversed;
    let line =
        |a: [f64; 3], b: [f64; 3]| Curve::from_polyline(vec![a.to_vec(), b.to_vec()]).unwrap();
    let a = line([3., 4., 1.], [3., 4., 5.]);
    let b = line([4., 4., 1.], [4., 4., 5.]);
    assert!(!runout_rim_reversed([&a, &b], 1e-7).unwrap());
    assert!(runout_rim_reversed([&a, &b.reverse().unwrap()], 1e-7).unwrap());
    let transverse = line([2., 4., 3.], [4., 4., 3.]);
    assert!(runout_rim_reversed([&a, &transverse], 1e-7).is_err());
}

#[test]
fn spatial_midpoint_correction_preserves_boundary_jets() {
    use nurbs_core::surface::Surface;
    let patch = Surface {
        degree_u: 1,
        degree_v: 5,
        periodic_u: false,
        periodic_v: false,
        knots_u: vec![2., 2., 5., 5.],
        knots_v: [vec![3.; 6], vec![7.; 6]].concat(),
        weights: vec![vec![1., 1.2, 1.1, 1.4, 1.3, 1.]; 2],
        control_points: (0..2)
            .map(|i| {
                (0..6)
                    .map(|j| vec![i as f64, j as f64, (i * j) as f64])
                    .collect()
            })
            .collect(),
    };
    let shifts = [[0.2, -0.1, 0.03], [-0.1, 0.4, -0.2]];
    let translated = shifts.map(|delta| {
        let mut support = patch.clone();
        for point in support.control_points.iter_mut().flatten() {
            for (x, d) in point.iter_mut().zip(delta) {
                *x += d;
            }
        }
        support
    });
    let targets = [(&translated[0], [2., 5.]), (&translated[1], [5., 5.])];
    let corrected = region_replacement::fit_runout_midpoints(&patch, targets, 1e-12).unwrap();
    assert!(
        region_replacement::fit_runout_midpoints(
            &patch,
            [(&translated[0], [1., 5.]), targets[1]],
            1e-12
        )
        .is_err()
    );
    for (u, shift) in [2., 5.].into_iter().zip(shifts) {
        let before = patch.evaluate(u, 5.).unwrap().point;
        let after = corrected.evaluate(u, 5.).unwrap().point;
        for k in 0..3 {
            assert!((after[k] - before[k] - shift[k]).abs() < 1e-12);
        }
    }
    for u in [2., 3.5, 5.] {
        for v in [3., 7.] {
            let jets = |s: &Surface| {
                let e = s.evaluate(u, v).unwrap();
                let (du, dv) = e.first_derivatives().unwrap();
                let (duu, duv, dvv) = e.second_derivatives().unwrap();
                [e.point, du, dv, duu, duv, dvv]
            };
            for (a, b) in jets(&patch)
                .into_iter()
                .flatten()
                .zip(jets(&corrected).into_iter().flatten())
            {
                assert!((a - b).abs() < 1e-12);
            }
        }
    }
}

#[test]
fn runout_point_requires_one_trimmed_support() {
    let (source, request, _, _) = fixture::fixture();
    let plan = region_replacement::plan_radius_network(&source, 0, &[request], 10000).unwrap();
    let [a, b] = plan.edges[0].supports;
    let locate = |u, v| {
        region_replacement::locate_runout_support(
            &source,
            [(a, [1., u]), (b, [1., v])],
            1e-8,
            100_000,
        )
    };
    assert_eq!(locate(-0.5, 0.5).unwrap().0, b);
    assert_eq!(locate(0.5, -0.5).unwrap().0, a);
    assert!(locate(0.5, 0.5).is_err());
    assert!(locate(-0.5, -0.5).is_err());
    assert!(locate(0., 0.).is_err());
}

#[test]
fn runout_support_excludes_hole_inside_natural_chart() {
    let model = brep_core::extrude_polygon_with_holes(
        &[[0., 0.], [10., 0.], [10., 10.], [0., 10.]],
        &[vec![[4., 4.], [4., 6.], [6., 6.], [6., 4.]]],
        0.,
        1.,
    )
    .unwrap();
    let caps = model
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| f.holes.len() == 1)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(caps.len(), 2);
    let center = |wire: usize| {
        let edges = &model.loops[wire].coedges;
        std::array::from_fn::<_, 2, _>(|k| {
            edges
                .iter()
                .map(|c| c.pcurve.control_points[0][k])
                .sum::<f64>()
                / edges.len() as f64
        })
    };
    let hole = |i| {
        let f: usize = caps[i];
        center(model.faces[f].holes[0])
    };
    let left = hole(0);
    let right = hole(1);
    assert!(
        region_replacement::locate_runout_support(
            &model,
            [(caps[0], left), (caps[1], right)],
            1e-8,
            100_000
        )
        .is_err()
    );
    let corner = &model.loops[model.faces[caps[1]].outer].coedges[0]
        .pcurve
        .control_points[0];
    let inside = std::array::from_fn(|k| (right[k] + corner[k]) * 0.5);
    assert_eq!(
        region_replacement::locate_runout_support(
            &model,
            [(caps[0], left), (caps[1], inside)],
            1e-8,
            100_000
        )
        .unwrap()
        .0,
        caps[1]
    );
}

#[test]
fn runout_chart_inverse_survives_a_rotated_translated_part() {
    let (source, request, _, _) = fixture::fixture();
    let plan = region_replacement::plan_radius_network(&source, 0, &[request], 10000).unwrap();
    let edge = &plan.edges[0];
    let f = edge.supports[1];
    let point = source.faces[f].surface.evaluate(0.75, 0.375).unwrap().point;
    let transform = |p: [f64; 3]| [4. + p[2], -8. - p[0], 16. - p[1]];
    let mut moved = source.clone();
    for vertex in &mut moved.vertices {
        vertex.point = transform(vertex.point);
    }
    for e in &mut moved.edges {
        for p in &mut e.curve.control_points {
            let rotated = transform([p[0], p[1], p[2]]);
            p.copy_from_slice(&rotated);
        }
    }
    for face in &mut moved.faces {
        for p in face.surface.control_points.iter_mut().flatten() {
            let rotated = transform([p[0], p[1], p[2]]);
            p.copy_from_slice(&rotated);
        }
    }
    moved.validate().unwrap();
    let (face, uv) = region_replacement::locate_affine_runout_target(
        &moved,
        edge,
        transform(point),
        1e-8,
        100_000,
    )
    .unwrap();
    assert_eq!(face, f);
    assert!((uv[0] - 0.75).abs() < 1e-12 && (uv[1] - 0.375).abs() < 1e-12);
}

#[test]
fn runout_inverse_recovers_nonlinear_rational_parameters() {
    let (source, request, _, _) = fixture::fixture();
    let plan = region_replacement::plan_radius_network(&source, 0, &[request], 10000).unwrap();
    let [a, b] = plan.edges[0].supports;
    let mut weighted = source.faces[b].surface.clone();
    for (i, row) in weighted.weights.iter_mut().enumerate() {
        for (j, w) in row.iter_mut().enumerate() {
            *w = 2f64.powi(i as i32) * 3f64.powi(j as i32);
        }
    }
    let point = weighted.evaluate(0.25, 0.375).unwrap().point;
    let charts = [&source.faces[a].surface, &weighted];
    assert!(nurbs_core::surface_injectivity::paired_affine_chart_points(charts, point).is_none());
    let [_, uv] =
        nurbs_core::surface_injectivity::paired_runout_chart_points(charts, point).unwrap();
    assert!((uv[0] - 0.25).abs() < 1e-12 && (uv[1] - 0.375).abs() < 1e-12);
    weighted.weights[2][0] = weighted.weights[2][0].next_up();
    assert!(
        nurbs_core::surface_injectivity::paired_runout_chart_points(
            [&source.faces[a].surface, &weighted],
            point
        )
        .is_none()
    );
}

#[test]
fn rational_runout_support_preserves_closed_source_and_selected_edge() {
    use brep_core::watertight;
    let (mut source, request, _, _) = fixture::fixture();
    let plan = region_replacement::plan_radius_network(&source, 0, &[request], 10000).unwrap();
    let edge = &plan.edges[0];
    let face = edge.supports[1];
    let outer = source.faces[face].outer;
    let wire = &source.loops[outer];
    let curves = wire.coedges.iter().map(|c| c.pcurve.clone()).collect();
    let transfer = nurbs_core::editing::exact_projective::mobius_trimmed_surface(
        &source.faces[face].surface,
        &[curves],
        [1., 2.],
        1_000_000,
    )
    .unwrap();
    let geometry = transfer
        .geometry
        .expect("surface and source trim must transfer together");
    source.faces[face].surface = geometry.surface;
    assert_eq!(geometry.loops.len(), 1);
    let curves = geometry.loops.into_iter().next().unwrap();
    assert_eq!(curves.len(), source.loops[outer].coedges.len());
    for (coedge, curve) in source.loops[outer].coedges.iter_mut().zip(curves) {
        coedge.pcurve = curve;
    }
    source.validate().unwrap();
    let closure = watertight::inspect_with_exact(&source, 100_000, 1_000_000).unwrap();
    assert_eq!(closure.closure.status, watertight::Closure::WithinTolerance);
    let uv = [0.25, 0.375];
    let point = source.faces[face]
        .surface
        .evaluate(uv[0], uv[1])
        .unwrap()
        .point;
    let (owner, recovered) =
        region_replacement::locate_affine_runout_target(&source, edge, point, 1e-8, 100_000)
            .unwrap();
    assert_eq!(face, owner);
    assert!(recovered.iter().zip(uv).all(|(a, b)| (a - b).abs() < 1e-12));
    let options = FilletOptions {
        side_a: 1.,
        side_b: -1.,
        max_sections: 21,
        tolerance: 1e-9,
        ..Default::default()
    };
    let (contact, roots) = fillet_contact::build_selected_g2_contacts(
        &source,
        0,
        request,
        [[0.45, 1.55, 0., 1.]; 2],
        &options,
        "rational-support-r1",
        1e-8,
        Default::default(),
    )
    .unwrap();
    assert_eq!(contact.status, fillet_contact::Status::VerifiedContacts);
    roots.reverify().unwrap();
    let root_ids = roots.endpoint_identities();
    let retained = brep_core::face_cut::retain_selected_contact_interval(
        roots,
        [&[[1., 0.75]], &[[1., 0.75]]],
        1_000_000,
        100_000,
    )
    .unwrap();
    assert_eq!(retained.roots().endpoint_identities(), root_ids);
    assert_eq!(retained.plan().regions.len(), 2);
    for region in &retained.plan().regions {
        assert_eq!(region.cut_edges.len(), 3);
        assert_eq!(region.discard_faces.len(), 1);
        assert_eq!(region.retained_faces.len(), 1);
    }
    retained.reverify().unwrap();

    let actual = contact.contacts.as_ref().unwrap();
    let skin = contact.fillet.surface.as_ref().unwrap();
    let field = brep_core::face_curvature::inspect(
        &natural_sheet::unit_sheet(skin),
        0,
        10.,
        1e-8,
        brep_core::face_curvature::Limits {
            cells: 4000,
            domain_cells: 1_000_000,
            shape_cells: 100_000,
        },
        &[],
    )
    .unwrap();
    eprintln!(
        "rational R1 skin curvature {:?} ({})",
        field.absolute_curvature_upper, field.reason
    );
    assert_eq!(field.decision, brep_core::face_curvature::Decision::Within);
    assert!(field.absolute_curvature_upper.is_some_and(|v| v <= 10.));
    let radius = contact
        .inspect_spine_radius(
            &RadiusLaw::Constant(request.radius_mm),
            1e-7,
            100_000,
            20_000_000,
        )
        .unwrap();
    eprintln!(
        "rational R1 skin radius error {:?} ({})",
        radius.error_upper, radius.reason
    );
    assert!(radius.certificate.is_some());
    assert!(radius.error_upper.is_some_and(|v| v <= 1e-7));
    let outer = runout::build();
    use brep_core::face_cut::{self, Segment};
    use nurbs_core::curve::Curve;
    let mut bridges = Vec::new();
    let mut rims = Vec::new();
    let mut laterals = Vec::new();
    let mut outer_trims = Vec::new();
    for (index, &owner) in edge.supports.iter().enumerate() {
        let side = index as f64;
        let rim = outer.skin.iso(nurbs_core::surface::Axis::V, side).unwrap();
        for (lo, hi) in [(0., 0.375), (1.625, 2.)] {
            let curve = rim.trim(lo, hi).unwrap();
            let rational = owner == face;
            let mut uv = curve.clone();
            uv.control_points = curve.control_points.iter()
                .map(|p| vec![p[0], if rational { p[1] } else { -p[1] }])
                .collect();
            if rational {
                // X follows the affine station clock on these strips. In
                // homogeneous coordinates only X times (2 - V) raises the
                // degree. The lift below checks the proposal on the source.
                let n = uv.degree;
                assert_eq!(uv.control_points.len(), n + 1);
                assert!(uv.weights.iter().all(|&w| w == 1.));
                let mut points = Vec::new();
                let mut weights = Vec::new();
                for k in 0..=n+1 {
                    let t = k as f64 / (n+1) as f64;
                    let a = uv.control_points[k.min(n)][1];
                    let b = uv.control_points[k.saturating_sub(1)][1];
                    let da = (1.-t)*(2.-a);
                    let db = t*(2.-b);
                    let w = da+db;
                    points.push(vec![(lo*da+hi*db)/w, ((1.-t)*a+t*b)/w]);
                    weights.push(w);
                }
                uv = Curve {
                    degree: n+1, control_points: points, weights,
                    knots: [vec![lo;n+2],vec![hi;n+2]].concat(), periodic: false,
                };
            }
            let skin_uv = nurbs_core::curve::Curve {
                degree: 1,
                knots: vec![lo, lo, hi, hi],
                control_points: vec![vec![lo, side], vec![hi, side]],
                weights: vec![1.; 2],
                periodic: false,
            };
            let positions = nurbs_core::surface_g2_pcurves::verify_positions(
                &curve, [&uv, &skin_uv], [&source.faces[owner].surface, &outer.skin],
                [false; 2], source.tolerance_mm, 100_000, 1_000_000,
            ).unwrap();
            assert!(positions.proven, "outer contact owner={owner} range={lo}..{hi}");
            outer_trims.push((owner, curve, uv));
        }
    }
    for station in [0., 1.] {
        let (bridge, target_x, _) = end_bridge(
            skin,
            &outer.skin,
            station,
            [0.45, 1.55],
            source.tolerance_mm,
        );
        let initial = &bridge.construction.patches[0];
        let target = |p| {
            region_replacement::locate_affine_runout_target(&source, edge, p, 1e-8, 100_000)
                .unwrap()
        };
        let targets = [0., 1.].map(|u| {
            let (f, uv) = target(initial.evaluate(u, 0.5).unwrap().point);
            (&source.faces[f].surface, uv)
        });
        let mut corrected =
            region_replacement::fit_runout_midpoints(initial, targets, source.tolerance_mm)
                .unwrap();
        corrected = nurbs_core::surface_edit::elevate(&corrected, Axis::V, 8).unwrap();
        for side in [0usize, 1] {
            let n = corrected.degree_u;
            let row = |j| if side == 0 { j } else { n - j };
            let stations = [0.25_f64, 0.5, 0.75];
            let bernstein = |t: f64| -> [f64; 9] {
                let binomial = [1., 8., 28., 56., 70., 56., 28., 8., 1.];
                std::array::from_fn(|k| {
                    binomial[k] * t.powi(k as i32) * (1. - t).powi(8 - k as i32)
                })
            };
            let matrix = stations.map(|t| {
                let b = bernstein(t);
                [b[3], b[4], b[5]]
            });
            let rhs = stations.map(|t| {
                let p = corrected.evaluate(side as f64, t).unwrap().point;
                let (face, uv) = target(p);
                let z = source.faces[face]
                    .surface
                    .evaluate(uv[0], uv[1])
                    .unwrap()
                    .point[2];
                let w = corrected.weights[row(0)]
                    .iter()
                    .zip(bernstein(t))
                    .map(|(a, b)| a * b)
                    .sum::<f64>();
                (z - p[2]) * w
            });
            for (j, x) in solve_three(matrix, rhs).into_iter().enumerate() {
                corrected.control_points[row(0)][3 + j][2] += x / corrected.weights[row(0)][3 + j];
            }
            let mut coefficients = [[0.; 3]; 2];
            for (i, t) in stations.into_iter().enumerate() {
                let basis = bernstein(t);
                let w = |r: usize| {
                    corrected.weights[row(r)]
                        .iter()
                        .zip(basis)
                        .map(|(a, b)| a * b)
                        .sum::<f64>()
                };
                let p = corrected.evaluate(side as f64, t).unwrap();
                let (f, uv) = target(p.point);
                let g = source.faces[f].surface.evaluate(uv[0], uv[1]).unwrap();
                let (gu, gv) = g.first_derivatives().unwrap();
                let (guu, guv, gvv) = g.second_derivatives().unwrap();
                let du = p.first_derivatives().unwrap().0;
                let duu = p.second_derivatives().unwrap().0;
                let det = gu[0] * gv[1] - gu[1] * gv[0];
                let solve = |x, y| [(gv[1] * x - gv[0] * y) / det, (gu[0] * y - gu[1] * x) / det];
                let [u, v] = solve(du[0], du[1]);
                let q = |k: usize| guu[k] * u * u + 2. * guv[k] * u * v + gvv[k] * v * v;
                let [uu, vv] = solve(duu[0] - q(0), duu[1] - q(1));
                let dz = (gu[2] * u + gv[2] * v - du[2]) * if side == 0 { 1. } else { -1. };
                let ddz = gu[2] * uu + gv[2] * vv + q(2) - duu[2];
                coefficients[0][i] = w(0) * dz / n as f64;
                coefficients[1][i] = 2. * coefficients[0][i]
                    + (w(0) * ddz + 2. * n as f64 * (w(1) - w(0)) * dz) / (n * (n - 1)) as f64;
            }
            for (r, rhs) in coefficients.into_iter().enumerate() {
                let r = row(r + 1);
                for (j, x) in solve_three(matrix, rhs).into_iter().enumerate() {
                    corrected.control_points[r][3 + j][2] += x / corrected.weights[r][3 + j];
                }
            }
        }
        bridges.push(corrected.clone());
        for (v, interface) in [(0., if target_x < 1. { 1 } else { 2 }), (1., if target_x < 1. { 0 } else { 3 })] {
            rims.push((interface, corrected.iso(Axis::V, v).unwrap()));
        }
        let panel = &corrected;
        for side in [0., 1.] {
            let curve = panel.iso(Axis::U, side).unwrap();
            let (owner, _) = target(curve.evaluate(0.5).unwrap().point.try_into().unwrap());
            let rational = owner == face;
            let mut uv = curve.clone();
            uv.control_points = curve
                .control_points
                .iter()
                .map(|p| vec![p[0], if rational { p[1] } else { -p[1] }])
                .collect();
            if rational {
                uv = pullback_half_clock(&uv);
            }
            // The lateral and central trims must name the same root on the
            // same source face, including its rational parameter chart.
            let support_index = edge.supports.iter().position(|&f| f == owner).unwrap();
            let central = &actual[support_index];
            let roots: Vec<_> = central.fillet_pcurve.domain().into_iter().filter(|&t| {
                (central.fillet_pcurve.evaluate(t).unwrap().point[1] - station).abs() < 1e-10
            }).collect();
            assert_eq!(roots.len(), 1);
            let root = roots[0];
            let (_, outer_curve, outer_pcurve) = outer_trims.iter().find(|(f, c, _)| {
                *f == owner && c.domain().contains(&target_x)
            }).unwrap();
            let outer_point = outer_curve.evaluate(target_x).unwrap().point;
            let outer_uv = outer_pcurve.evaluate(target_x).unwrap().point;
            for (boundary, middle, outer_end, tolerance) in [
                (&curve, &central.curve, outer_point.to_vec(), source.tolerance_mm),
                (&uv, &central.support_pcurve, outer_uv, 1e-10),
            ] {
                let expected = [middle.evaluate(root).unwrap().point, outer_end];
                for (t, point) in boundary.domain().into_iter().zip(expected) {
                    let measured = boundary.evaluate(t).unwrap().point;
                    assert_eq!(measured.len(), point.len());
                    let gap = measured.iter().zip(point).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt();
                    assert!(gap <= tolerance, "station={station} owner={owner} t={t} root gap={gap}");
                }
            }
            let panel_uv = Curve::from_polyline(vec![vec![side, 0.], vec![side, 1.]]).unwrap();
            let seam = seams::inspect(
                seams::PcurveSeam {
                    curve: &curve,
                    pcurves: [&uv, &panel_uv],
                    surfaces: [&source.faces[owner].surface, panel],
                    reversed: [false; 2],
                },
                seams::G2PcurveTolerance {
                    position: source.tolerance_mm,
                    normal: 1e-5,
                    curvature: 1e-4,
                },
                100_000,
                1_000_000,
            )
            .unwrap();
            eprintln!(
                "lateral station={station} side={side} rational={rational} whole_position={:?} geometry={:?} detail={:?}",
                seam.positions.upper, seam.geometric.decision, seam.geometric.branches
            );
            assert!(seam.positions.proven);
            assert_eq!(
                seam.geometric.decision,
                nurbs_core::surface_join::Decision::WithinTolerance
            );
            laterals.push((owner, curve.clone(), uv.clone()));
            let mut peak = 0_f64;
            for i in 0..=16 {
                let xyz = panel.evaluate(side, i as f64 / 16.).unwrap().point;
                let (f, uv) = target(xyz);
                let lifted = source.faces[f]
                    .surface
                    .evaluate(uv[0], uv[1])
                    .unwrap()
                    .point;
                peak = peak.max(
                    (xyz[0] - lifted[0])
                        .hypot(xyz[1] - lifted[1])
                        .hypot(xyz[2] - lifted[2]),
                );
            }
            eprintln!("rational corrected end {station} side {side} sampled max gap {peak} mm");
            assert!(peak <= source.tolerance_mm);
        }
        use nurbs_core::{curve::Curve, surface::Axis, surface_g2_pcurves as seams};
        let rim = skin.iso(Axis::V, station).unwrap();
        let outer_rim = outer.skin.iso(Axis::U, target_x).unwrap();
        let first = f64::from(
            region_replacement::runout_rim_reversed([&rim, &outer_rim], source.tolerance_mm)
                .unwrap(),
        );
        for v in [0., 1.] {
            let curve = panel.iso(Axis::V, v).unwrap();
            let panel_uv = Curve::from_polyline(vec![vec![0., v], vec![1., v]]).unwrap();
            let (support, uv) = if v == 0. {
                (skin, vec![vec![0., station], vec![1., station]])
            } else {
                (
                    &outer.skin,
                    vec![vec![target_x, first], vec![target_x, 1. - first]],
                )
            };
            let uv = Curve::from_polyline(uv).unwrap();
            let seam = seams::inspect(
                seams::PcurveSeam {
                    curve: &curve,
                    pcurves: [&uv, &panel_uv],
                    surfaces: [support, panel],
                    reversed: [false; 2],
                },
                seams::G2PcurveTolerance {
                    position: source.tolerance_mm,
                    normal: 1e-5,
                    curvature: 1e-4,
                },
                100_000,
                1_000_000,
            )
            .unwrap();
            assert!(seam.positions.proven);
            assert_eq!(
                seam.geometric.decision,
                nurbs_core::surface_join::Decision::WithinTolerance
            );
        }
        let curvature = brep_core::face_curvature::inspect(
            &natural_sheet::unit_sheet(panel),
            0,
            10.,
            1e-8,
            brep_core::face_curvature::Limits {
                cells: 4000,
                domain_cells: 1_000_000,
                shape_cells: 100_000,
            },
            &[],
        )
        .unwrap();
        eprintln!(
            "rational R1 end {station}: transverse G2 seams {}, curvature {:?}, {}",
            bridge.support_seams.len(),
            curvature.absolute_curvature_upper,
            curvature.reason
        );
        assert_eq!(
            curvature.decision,
            brep_core::face_curvature::Decision::Within
        );
    }
    for side in 0..2 {
        let c = &actual[side];
        let seam = nurbs_core::surface_g2_pcurves::inspect(
            nurbs_core::surface_g2_pcurves::PcurveSeam {
                curve: &c.curve,
                pcurves: [&c.support_pcurve, &c.fillet_pcurve],
                surfaces: [&source.faces[edge.supports[side]].surface, skin],
                reversed: [false; 2],
            },
            nurbs_core::surface_g2_pcurves::G2PcurveTolerance {
                position: 1e-7,
                normal: 1e-5,
                curvature: 1e-4,
            },
            100_000,
            1_000_000,
        )
        .unwrap();
        assert!(seam.positions.proven);
        assert_eq!(
            seam.geometric.decision,
            nurbs_core::surface_join::Decision::WithinTolerance
        );
    }
    let split = brep_core::feature_ops::edge_partition::split_with_uv_tolerance(
        &source, request.edge, &[0., 2.], "rational-outer-contact", 1e-8, Default::default(),
    ).unwrap();
    let endpoints = [split.vertices()[0], split.vertices()[1]];
    let mut removed_faces = Vec::new();
    let mut trim_edges = Vec::new();
    let mut partitioned = split.model().clone();
    for (side, &owner) in edge.supports.iter().enumerate() {
        let c = &actual[side];
        let mut path = outer_trims.iter().chain(&laterals)
            .filter(|(f, _, _)| *f == owner)
            .map(|(_, curve, pcurve)| Segment { curve: curve.clone(), pcurve: pcurve.clone() })
            .collect::<Vec<_>>();
        path.push(Segment { curve: c.curve.clone(), pcurve: c.support_pcurve.clone() });
        for segment in &mut path {
            if segment.curve.control_points.first().unwrap()[0] > segment.curve.control_points.last().unwrap()[0] {
                segment.curve = segment.curve.reverse().unwrap();
                segment.pcurve = segment.pcurve.reverse().unwrap();
            }
        }
        path.sort_by(|a,b| a.curve.control_points[0][0].total_cmp(&b.curve.control_points[0][0]));
        assert_eq!(path.len(), 5);
        for (i, vertex) in endpoints.into_iter().enumerate() {
            let root = partitioned.vertices[vertex].point;
            let terminal = if i == 0 { &path[0] } else { path.last().unwrap() };
            let end = terminal.curve.evaluate(terminal.curve.domain()[i]).unwrap().point;
            let rational = owner == face;
            let width = if rational { end[1] } else { -end[1] };
            let mut points = vec![root.to_vec(), end.clone()];
            let mut parameters = vec![vec![root[0],0.],vec![end[0],width]];
            if i == 1 { points.reverse(); parameters.reverse(); }
            let mut pcurve = Curve::from_polyline(parameters).unwrap();
            if rational { pcurve = pullback_half_clock(&pcurve); }
            let connector = Segment {curve: Curve::from_polyline(points).unwrap(), pcurve};
            if i == 0 { path.insert(0, connector); } else { path.push(connector); }
        }
        for j in 1..path.len() {
            let (left, right) = path.split_at_mut(j);
            let prev = left.last().unwrap();
            let next = &mut right[0];
            for (prior, current) in [(&prev.curve,&mut next.curve),(&prev.pcurve,&mut next.pcurve)] {
                let end = prior.control_points.last().unwrap();
                assert!(end.iter().zip(&current.control_points[0]).all(|(x,y)| (x-y).abs() <= 1e-13));
                current.control_points[0].clone_from(end);
            }
        }
        let cut = face_cut::partition(&partitioned, owner, endpoints, &path, 1e-8, 100_000).unwrap();
        assert_eq!(cut.edges.len(), 7);
        cut.model.validate().unwrap();
        assert!(cut.model.persistent_naming_complete());
        let removed: Vec<_> = cut.faces.into_iter().filter(|&f| {
            cut.model.loops[cut.model.faces[f].outer].coedges.iter().any(|c| c.edge == split.edges()[1])
        }).collect();
        assert_eq!(removed.len(), 1);
        removed_faces.extend(removed);
        trim_edges.extend(cut.edges);
        partitioned = cut.model;
    }

    let panels = [
        outer.skin.trim([0.,0.375,0.,1.]).unwrap(),
        bridges.pop().unwrap(), skin.clone(), bridges.pop().unwrap(),
        outer.skin.trim([1.625,2.,0.,1.]).unwrap(),
    ];
    sew_contact_panels(&partitioned, &removed_faces, &trim_edges, rims, panels);

}

fn solve_three(mut m: [[f64; 3]; 3], mut b: [f64; 3]) -> [f64; 3] {
    for k in 0..3 {
        let pivot = m[k][k];
        assert!(pivot.abs() > 1e-10);
        for j in k..3 {
            m[k][j] /= pivot;
        }
        b[k] /= pivot;
        for i in 0..3 {
            if i != k {
                let a = m[i][k];
                for j in k..3 {
                    m[i][j] -= a * m[k][j];
                }
                b[i] -= a * b[k];
            }
        }
    }
    b
}

fn fit_lateral_graph_jets(
    corrected: &mut nurbs_core::surface::Surface,
    targets: [(&nurbs_core::surface::Surface, [f64; 2]); 2],
) {
    // Match the transverse graph jets at mid-span without moving either
    // boundary curve or changing the end-position, tangent or curvature.
    for side in [0usize, 1] {
        let n = corrected.degree_u;
        assert!(n >= 5 && corrected.control_points.len() == n + 1);
        let row = |j| if side == 0 { j } else { n - j };
        let p = corrected.evaluate(side as f64, 0.5).unwrap();
        let du = p.first_derivatives().unwrap().0;
        let duu = p.second_derivatives().unwrap().0;
        let (surface, uv) = targets[side];
        let graph = surface.evaluate(uv[0], uv[1]).unwrap();
        let (gu, gv) = graph.first_derivatives().unwrap();
        let (guu, guv, gvv) = graph.second_derivatives().unwrap();
        let det = gu[0] * gv[1] - gu[1] * gv[0];
        assert!(det.abs() > 1e-12);
        let solve = |a, b| [(gv[1] * a - gv[0] * b) / det, (gu[0] * b - gu[1] * a) / det];
        let [u, v] = solve(du[0], du[1]);
        let quadratic = |k: usize| guu[k] * u * u + 2. * guv[k] * u * v + gvv[k] * v * v;
        let [uu, vv] = solve(duu[0] - quadratic(0), duu[1] - quadratic(1));
        let dz = gu[2] * u + gv[2] * v - du[2];
        let ddz = gu[2] * uu + gv[2] * vv + quadratic(2) - duu[2];
        let w = |j: usize| {
            corrected.weights[row(j)]
                .iter()
                .zip([1., 6., 15., 20., 15., 6., 1.])
                .map(|(w, b)| w * b / 64.)
                .sum::<f64>()
        };
        let (w0, w1) = (w(0), w(1));
        let inward = if side == 0 { dz } else { -dz };
        let first = w0 * inward / n as f64;
        let second =
            2. * first + (w0 * ddz + 2. * n as f64 * (w1 - w0) * inward) / (n * (n - 1)) as f64;
        for (j, change) in [(1, first), (2, second)] {
            let r = row(j);
            corrected.control_points[r][3][2] += change * 64. / (20. * corrected.weights[r][3]);
        }
    }
}

// Transfer the fixture's V coordinate to v/(2-v). Homogeneous Bernstein
// products preserve the edge parameter; the saved curves undergo a full lift audit.
fn pullback_half_clock(c: &nurbs_core::curve::Curve) -> nurbs_core::curve::Curve {
    let n = c.degree;
    assert_eq!(c.control_points.len(), n + 1);
    let choose = |n: usize, k: usize| (0..k).fold(1., |v, i| v * (n - i) as f64 / (i + 1) as f64);
    let mut points = Vec::new();
    let mut weights = Vec::new();
    for k in 0..=2 * n {
        let mut pole = [0.; 3];
        for i in k.saturating_sub(n)..=k.min(n) {
            let j = k - i;
            let scale =
                choose(n, i) * choose(n, j) / choose(2 * n, k) * c.weights[i] * c.weights[j];
            let d = 2. - c.control_points[j][1];
            pole[0] += scale * c.control_points[i][0] * d;
            pole[1] += scale * c.control_points[i][1];
            pole[2] += scale * d;
        }
        weights.push(pole[2]);
        points.push(vec![pole[0] / pole[2], pole[1] / pole[2]]);
    }
    let [a, b] = c.domain();
    nurbs_core::curve::Curve {
        degree: 2 * n,
        control_points: points,
        weights,
        knots: [vec![a; 2 * n + 1], vec![b; 2 * n + 1]].concat(),
        periodic: false,
    }
}

fn end_bridge(
    skin: &nurbs_core::surface::Surface,
    outer: &nurbs_core::surface::Surface,
    station: f64,
    domain: [f64; 2],
    tolerance: f64,
) -> (nurbs_core::surface_blend::TraceReport, f64, bool) {
    use nurbs_core::{
        surface::Axis,
        surface_blend::{self, Boundary, Options, Trace},
    };
    let rim = skin.iso(Axis::V, station).unwrap();
    let ends = rim.domain().map(|t| rim.evaluate(t).unwrap().point);
    let cut_x = ends[0][0].midpoint(ends[1][0]);
    let high = cut_x > domain[0].midpoint(domain[1]);
    let target_x = if high { 1.625 } else { 0.375 };
    let width = (target_x - cut_x).abs();
    let target_rim = outer.iso(Axis::U, target_x).unwrap();
    let reverse = region_replacement::runout_rim_reversed([&rim, &target_rim], tolerance).unwrap();
    let report = surface_blend::g2_traces(
        [skin, outer],
        [
            Trace {
                at: station,
                along: [0., 1.],
            },
            Trace {
                at: target_x,
                along: [0., 1.],
            },
        ],
        Options {
            boundaries: [
                if station == 0. {
                    Boundary::VStart
                } else {
                    Boundary::VEnd
                },
                if high {
                    Boundary::UStart
                } else {
                    Boundary::UEnd
                },
            ],
            gains: [width / (domain[1] - domain[0]), width],
            reverse_u: [false, reverse],
            ..Default::default()
        },
        [tolerance, 1e-5, 1e-4],
        100_000,
        1_000_000,
    )
    .unwrap();
    assert_eq!(report.construction.patches.len(), 1);
    assert_eq!(report.support_seams.len(), 2);
    assert!(report.complete && report.within_tolerance);
    (report, target_x, high)
}

fn check_r1_domain(domain: [f64; 2], expect_obstruction: bool) {
    let (source, request, _, _) = fixture::fixture();
    let before = source.clone();
    let plan = region_replacement::plan_radius_network(&source, 0, &[request], 10000).unwrap();
    let supports = plan.edges[0].supports.map(|f| &source.faces[f].surface);
    let options = FilletOptions { side_a:1., side_b:-1., max_sections:21,
        tolerance:1e-9, ..Default::default() };
    let (built, roots) = fillet_contact::build_selected_g2_contacts(
        &source, 0, request, [[domain[0],domain[1],0.,1.];2], &options,
        "qualified-fair-r1-roots", 1e-8, Default::default(),
    ).unwrap();
    assert_eq!(built.status, fillet_contact::Status::VerifiedContacts);
    assert_eq!(built.fillet.spine.len(),21);
    assert!(built.cells<=100000 && built.exact_work<=1000000);
    assert!(built.skin_edit_error_upper.is_some_and(|e| e<=0.25e-7));
    assert!(built.skin_edit_work<=2000000);
    let spine = built.propose_spine_curve().unwrap();
    for station in &built.fillet.spine {
        let point = spine.evaluate(station.t).unwrap().point;
        assert!(point.iter().zip(station.center).all(|(a,b)| (a-b).abs() <= 1e-10));
    }
    use nurbs_core::interval_eval::{Interval, evaluate_interval, evaluate_surface_interval};
    let as_box = |values: &[Interval]| std::array::from_fn(|i| [values[i].lo, values[i].hi]);
    let end_station = Interval::point(0.975);
    let end_center = evaluate_interval(&spine, end_station).unwrap();
    let end_point = evaluate_surface_interval(
        built.fillet.surface.as_ref().unwrap(), Interval::point(0.5), end_station,
    ).unwrap();
    let end_error = nurbs_core::moving_radius::bound_expression(
        as_box(&end_point), as_box(&end_center), [request.radius_mm; 2],
    ).unwrap();
    eprintln!("end_station_radius upper={}", end_error.error_upper);
    assert!(end_error.error_upper <= 1e-7);
    let limited = built.inspect_spine_radius(
        &RadiusLaw::Constant(request.radius_mm), 1e-7, 1, 1,
    ).unwrap();
    assert!(limited.certificate.is_none());
    let whole_skin = built.inspect_spine_radius(
        &RadiusLaw::Constant(request.radius_mm), 1e-7, 100_000, 20_000_000,
    ).unwrap();
    eprintln!(
        "whole_skin_radius reason={} upper={:?} uv={:?} cells={} work={}",
        whole_skin.reason, whole_skin.error_upper, whole_skin.uncertain_uv,
        whole_skin.cells, whole_skin.work,
    );
    assert!(whole_skin.certificate.is_some());
    assert!(whole_skin.error_upper.is_some_and(|error| error <= 1e-7));
    assert!(whole_skin.uncertain_uv.is_none() && whole_skin.violation.is_none());
    let contacts=built.contacts.as_ref().unwrap();
    for contact in contacts {
        assert!(contact.positions.proven);
        assert!(contact.support_pcurve.control_points.iter()
            .all(|p| (domain[0]..=domain[1]).contains(&p[0])));
    }
    let radius=fillet_radius::inspect(
        supports,
        built.fillet.surface.as_ref().unwrap(),
        [&contacts[0],&contacts[1]],
        fillet_radius::RadiusCheck {
            law: &RadiusLaw::Constant(request.radius_mm),
            sides: [1.,-1.],
            tolerance_mm: 1e-7,
            max_cells: 100000,
            max_exact: 1000000,
        },
    )
    .unwrap();
    assert_eq!(radius.decision,fillet_radius::Decision::WithinTolerance,"{}",radius.reason);
    assert!(radius.maximum_center_gap_mm.unwrap()[1]<=1e-7);
    let mut seam_cells=0;
    let mut seam_exact=0;
    for side in 0..2 {
        let c=&contacts[side];
        let seam=nurbs_core::surface_g2_pcurves::inspect(
            nurbs_core::surface_g2_pcurves::PcurveSeam { curve: &c.curve, pcurves: [&c.support_pcurve,&c.fillet_pcurve], surfaces: [supports[side],built.fillet.surface.as_ref().unwrap()], reversed: [false;2] },
            nurbs_core::surface_g2_pcurves::G2PcurveTolerance { position: 1e-7, normal: 1e-5, curvature: 1e-4 },
            100000-seam_cells,
            1000000-seam_exact,
        )
        .unwrap();
        assert!(seam.positions.proven);
        assert_eq!(seam.geometric.decision,nurbs_core::surface_join::Decision::WithinTolerance);
        seam_cells+=seam.geometric.cells;
        seam_exact+=seam.positions.exact_work;
    }
    eprintln!("automatic_curved_r1 g2_cells={seam_cells} g2_exact={seam_exact}");
    assert!(seam_cells<=100000 && seam_exact<=1000000);
    let skin=built.fillet.surface.as_ref().unwrap();
    if !expect_obstruction {
        use brep_core::face_cut::{self, Segment};
        let expanded = runout::build();
        let mut bridge_rims = Vec::new();
        let mut bridge_surfaces = Vec::new();
        let mut bridges: [Vec<Segment>;2] = Default::default();
        for station in [0., 1.] {
            let rim = skin.iso(nurbs_core::surface::Axis::V, station).unwrap();
            let ends = [rim.evaluate(0.).unwrap().point, rim.evaluate(1.).unwrap().point];
            let cut_x = (ends[0][0] + ends[1][0]) * 0.5;
            let section = expanded.skin.iso(nurbs_core::surface::Axis::U, cut_x).unwrap();
            let mut target = [section.evaluate(0.).unwrap().point, section.evaluate(1.).unwrap().point];
            if region_replacement::runout_rim_reversed([&rim, &section], source.tolerance_mm).unwrap() {
                target.swap(0, 1);
            }
            let gaps = std::array::from_fn::<_, 2, _>(|i| {
                ends[i].iter().zip(&target[i]).map(|(a,b)| (a-b).powi(2)).sum::<f64>().sqrt()
            });
            eprintln!("direct runout splice station={station} x={cut_x} endpoint_gaps_mm={gaps:?} tolerance={}",source.tolerance_mm);
            let (blend, target_x, high) = end_bridge(skin, &expanded.skin, station, domain, source.tolerance_mm);
            let patch = &blend.construction.patches[0];
            let targets = [0., 1.].map(|u| {
                let p = patch.evaluate(u,0.5).unwrap().point;
                {
                    let (face, uv) = region_replacement::locate_affine_runout_target(
                        &source, &plan.edges[0], p, 1e-8, 100_000,
                    ).unwrap();
                    (&source.faces[face].surface, uv)
                }
            });
            let mut corrected = region_replacement::fit_runout_midpoints(patch, targets, source.tolerance_mm).unwrap();
            fit_lateral_graph_jets(&mut corrected,targets);
            bridge_surfaces.push(corrected.clone());
            let patch = &corrected;
            let check_join = |edge: &nurbs_core::curve::Curve,
                              support: &nurbs_core::surface::Surface,
                              support_uv: &nurbs_core::curve::Curve,
                              patch_uv: &nurbs_core::curve::Curve| {
                use nurbs_core::surface_g2_pcurves::*;
                inspect(PcurveSeam { curve: edge, surfaces: [support,patch],
                    pcurves: [support_uv,patch_uv], reversed: [false;2] },
                    G2PcurveTolerance { position: source.tolerance_mm, normal: 1e-5, curvature: 1e-4 },
                    100000, 1000000).unwrap()
            };
            for border in [0.,1.] {
                use nurbs_core::{curve::Curve,surface::Axis};
                let edge = patch.iso(Axis::V,border).unwrap();
                // Index the four transverse interfaces from low to high X.
                let interface = match (high, border == 0.) {
                    (false, false) => 0, (false, true) => 1,
                    (true, true) => 2, (true, false) => 3,
                };
                bridge_rims.push((interface, edge.clone()));
                let patch_uv = Curve::from_polyline(vec![vec![0.,border],vec![1.,border]]).unwrap();
                let (support, uv) = if border == 0. {
                    (skin,vec![vec![0.,station],vec![1.,station]])
                } else {
                    let first = f64::from(ends[0][1] > ends[1][1]);
                    (&expanded.skin,vec![vec![target_x,first],vec![target_x,1.-first]])
                };
                let join = check_join(&edge,support,&Curve::from_polyline(uv).unwrap(),&patch_uv);
                assert!(join.positions.proven);
                assert_eq!(join.geometric.decision, nurbs_core::surface_join::Decision::WithinTolerance);
                eprintln!("corrected transverse station={station} border={border} position={} geometric={:?}",join.positions.proven,join.geometric.decision);
            }
            for side in [0., 1.] {
                use nurbs_core::{curve::Curve, surface::Axis};
                let edge = patch.iso(Axis::U, side).unwrap();
                let sign = edge.evaluate(0.5).unwrap().point[1].signum();
                let support = supports[usize::from(sign > 0.)];
                let support_uv = Curve {
                    control_points: edge.control_points.iter().map(|p| vec![p[0], sign*p[1]]).collect(),
                    ..edge.clone()
                };
                let patch_uv = Curve::from_polyline(vec![vec![side,0.],vec![side,1.]]).unwrap();
                for t in [0.,0.25,0.5,0.75,1.] {
                    use nurbs_core::{curve_differential::Side,surface_shape_operator};
                    let uv = support_uv.evaluate(t).unwrap().point;
                    let tensor = |s, uv| surface_shape_operator::at(s,uv,[Side::Automatic;2]).unwrap().tensor.unwrap();
                    let a = tensor(patch,[side,t]);
                    let b = tensor(support,[uv[0],uv[1]]);
                    // One separated component bounds the norm from below. Check
                    // both possible coherent orientations with outward rounding.
                    let lower = [1.,-1.].map(|sign| {
                        let mut gap = 0_f64;
                        for i in 0..3 { for j in 0..3 {
                            let [lo,hi] = b[i][j];
                            let [lo,hi] = if sign > 0. { [lo,hi] } else { [-hi,-lo] };
                            gap = gap.max((a[i][j][0]-hi).next_down()).max((lo-a[i][j][1]).next_down());
                        }}
                        gap
                    });
                    eprintln!("lateral tensor witness station={station} side={side} t={t} lower={}", lower[0].min(lower[1]));
                }
                let join = check_join(&edge,support,&support_uv,&patch_uv);
                assert_eq!(join.geometric.decision, nurbs_core::surface_join::Decision::WithinTolerance);
                eprintln!("corrected lateral station={station} side={side} geometric={:?} bounds={:?}",
                    join.geometric.decision,join.geometric.branches);
                let agreement = join.positions;
                assert!(agreement.proven && agreement.upper.is_some_and(|u| u <= source.tolerance_mm));
                for (surface_index, evidence) in agreement.sides.iter().enumerate() {
                    if let Some(interval) = &evidence.interval {
                        eprintln!("end side evidence station={station} side={side} surface={surface_index} status={:?} witness={:?} distance={:?} cells={}",
                            interval.status, interval.witness, interval.witness_distance, interval.cells);
                    }
                }
                bridges[usize::from(sign > 0.)].push(Segment { curve: edge.clone(), pcurve: support_uv.clone() });
                let mut peak = (0., 0.);
                for i in 0..=64 {
                    let t = i as f64 / 64.;
                    let xyz = edge.evaluate(t).unwrap().point;
                    let uv = support_uv.evaluate(t).unwrap().point;
                    let lifted = support.evaluate(uv[0],uv[1]).unwrap().point;
                    let gap = xyz.iter().zip(lifted).map(|(a,b)| (a-b).powi(2)).sum::<f64>().sqrt();
                    if gap > peak.1 { peak = (t,gap); }
                }
                eprintln!("end side sampled station={station} side={side} parameter={} gap_mm={}",peak.0,peak.1);
                eprintln!("end side station={station} side={side} proven={} upper={:?}",agreement.proven,agreement.upper);
            }
            let panel = natural_sheet::unit_sheet(patch);
            let field = brep_core::face_curvature::inspect(
                &panel, 0, 10., 1e-8,
                brep_core::face_curvature::Limits {cells: 10000, domain_cells: 1000000, shape_cells: 100000}, &[],
            ).unwrap();
            assert_eq!(field.decision, brep_core::face_curvature::Decision::Within);
            assert!(field.absolute_curvature_upper.is_some_and(|upper| upper <= 10.));
            eprintln!("end bridge curvature {station}: {:?} upper={:?} reason={}", field.decision, field.absolute_curvature_upper, field.reason);
            eprintln!("end bridge {station}: panels={} complete={} within={}",
                blend.construction.patches.len(), blend.complete, blend.within_tolerance);

        }
        let outer = runout::contacts(&expanded.skin,supports);
        let roots = brep_core::edge_partition::contact_interval::between_contacts(
            brep_core::edge_partition::contact_interval::EdgeContacts {
                source: &source,shell:0,request,skin:&expanded.skin,contacts:[&outer[0],&outer[1]],
            },"expanded-composite",1e-8,Default::default()).unwrap();
        let mut partitioned = roots.model().clone();
        let mut removed_faces = Vec::new();
        let mut trim_edges = Vec::new();
        for side in 0..2 {
            use nurbs_core::curve::Curve;
            let mut path = Vec::new();
            let mut endpoints = roots.endpoints();
            endpoints.sort_by(|&a,&b| partitioned.vertices[a].point[0].total_cmp(&partitioned.vertices[b].point[0]));
            let contact = &outer[side];
            let connector = |index:usize,t:f64| {
                let root=partitioned.vertices[endpoints[index]].point;
                Segment {curve:Curve::from_polyline(vec![root.to_vec(),contact.curve.evaluate(t).unwrap().point]).unwrap(),
                    pcurve:Curve::from_polyline(vec![vec![root[0],0.],contact.support_pcurve.evaluate(t).unwrap().point]).unwrap()}
            };
            let reverse = |s:Segment| Segment { curve:s.curve.reverse().unwrap(),pcurve:s.pcurve.reverse().unwrap() };
            let outer_segment = |lo,hi| Segment {curve:contact.curve.trim(lo,hi).unwrap(),pcurve:contact.support_pcurve.trim(lo,hi).unwrap()};
            path.push(connector(0,0.));
            path.push(outer_segment(0.,0.375));
            path.push(reverse(bridges[side].pop().unwrap()));
            path.push(reverse(Segment {curve:contacts[side].curve.clone(),pcurve:contacts[side].support_pcurve.clone()}));
            path.push(bridges[side].pop().unwrap());
            path.push(outer_segment(1.625,2.));
            path.push(reverse(connector(1,2.)));
            for dimension in [2,3] {
                let mut gap = 0_f64;
                for pair in path.windows(2) {
                    let points = pair.iter().enumerate().map(|(i,segment)| {
                        let curve = if dimension==2 {&segment.pcurve} else {&segment.curve};
                        curve.evaluate(curve.domain()[1-i]).unwrap().point
                    }).collect::<Vec<_>>();
                    gap=gap.max(points[0].iter().zip(&points[1]).map(|(a,b)|(a-b).powi(2)).sum::<f64>().sqrt());
                }
                eprintln!("composite joins side={side} dimensions={dimension} max_gap={gap}");
            }
            // The topology owns a single pole at each join. Only reconcile
            // rounding-scale discrepancies; partition rechecks every edited lift.
            for j in 1..path.len() {
                let (before,after)=path.split_at_mut(j);
                let prev=before.last().unwrap();
                let next=&mut after[0];
                for (a,b) in [(&prev.curve,&mut next.curve),(&prev.pcurve,&mut next.pcurve)] {
                    let last=a.control_points.last().unwrap();
                    assert!(last.iter().zip(&b.control_points[0]).all(|(x,y)| (x-y).abs()<=1e-13));
                    b.control_points[0].clone_from(last);
                }
            }
            let cut = face_cut::partition(&partitioned,plan.edges[0].supports[side],endpoints,&path,1e-8,100000);
            eprintln!("composite cut side={side} result={:?}",cut.as_ref().map(|p|p.edges.len()).map_err(|e|e.to_string()));
            let cut=cut.unwrap();
            assert_eq!(cut.edges.len(),7);
            cut.model.validate().unwrap();
            assert!(cut.model.persistent_naming_complete());
            let on_original_edge = |face: usize| {
                let outer = cut.model.faces[face].outer;
                cut.model.loops[outer].coedges.iter().any(|c| c.edge == roots.middle_edge())
            };
            let removed = cut.faces.into_iter().filter(|&f| on_original_edge(f)).collect::<Vec<_>>();
            assert_eq!(removed.len(), 1, "each support has one strip along the replaced edge");
            removed_faces.push(removed[0]);
            trim_edges.extend(cut.edges);
            partitioned=cut.model;
        }
        // The surviving shell must expose each contact segment exactly once.
        // The two removed strips are the only uses of the old middle edge.
        for edge in trim_edges.iter().copied().chain([roots.middle_edge()]) {
            let surviving_uses = partitioned.shells[0].faces.iter()
                .filter(|face_use| !removed_faces.contains(&face_use.face))
                .map(|face_use| &partitioned.faces[face_use.face])
                .flat_map(|face| std::iter::once(face.outer).chain(face.holes.iter().copied()))
                .flat_map(|wire| &partitioned.loops[wire].coedges)
                .filter(|coedge| coedge.edge == edge).count();
            assert_eq!(surviving_uses, usize::from(edge != roots.middle_edge()));
        }
        let panels = [
            expanded.skin.trim([0.,0.375,0.,1.]).unwrap(),
            bridge_surfaces.pop().unwrap(),skin.clone(),bridge_surfaces.pop().unwrap(),
            expanded.skin.trim([1.625,2.,0.,1.]).unwrap(),
        ];
        sew_contact_panels(&partitioned, &removed_faces, &trim_edges, bridge_rims, panels);
    }
    let sheet=natural_sheet::unit_sheet(skin);
    assert!(sheet.bodies.is_empty() && !sheet.shells[0].closed);
    let field=brep_core::face_curvature::inspect(&sheet,0,10.,1e-8,
        brep_core::face_curvature::Limits{cells:4000,domain_cells:1000000,shape_cells:100000},&[]).unwrap();
    assert_eq!(field.decision,brep_core::face_curvature::Decision::Within,"{}",field.reason);
    assert!(field.absolute_curvature_upper.is_some_and(|k| k<=10.));
    assert!(roots.branch().contacts.iter().all(|c|c.contact_reversed));
    assert!(roots.root_error_upper().iter().all(|&e|e<=source.tolerance_mm));
    roots.reverify().unwrap();
    eprintln!("automatic_curved_r1 curvature={:?} roots={:?} root_errors={:?}",
        field.absolute_curvature_upper,roots.root_parameters(),roots.root_error_upper());
    let root_ids = roots.endpoint_identities();
    let retained = brep_core::face_cut::retain_selected_contact_interval(
        roots, [&[[1.,0.75]], &[[1.,0.75]]], 1_000_000, 100_000,
    ).unwrap();
    assert_eq!(retained.roots().endpoint_identities(), root_ids);
    assert_eq!(retained.plan().regions.len(),2);
    assert_eq!(retained.plan().model.faces.len(),source.faces.len()+2);
    for region in &retained.plan().regions {
        assert_eq!(region.discard_faces.len(),1);
        assert!(region.descendants.iter().all(|&f|retained.plan().model.faces[f].surface
            ==source.faces[region.source_face].surface));
    }
    retained.reverify().unwrap();
    let ends=region_replacement::inspect_contact_end_normals(&retained).unwrap();
    assert_eq!(ends.ends.len(), 2);
    if !expect_obstruction {
        eprintln!("expanded domain={domain:?} ends={:?}", ends.ends.iter().map(|e| e.unsigned_normal_gap_lower).collect::<Vec<_>>());
        assert!(!ends.needs_expansion());
        let required = [ends.minimum_seams_at(0), ends.minimum_seams_at(1)];
        eprintln!("expanded endpoint minimum seam counts={required:?}");
        assert_eq!(required, [Some(55), Some(53)]);
        assert!(ends.minimum_seams_at(2).is_none());
        return;
    }
    for end in &ends.ends {
        assert!(end.unsigned_normal_gap_lower.is_some_and(|gap| {
            gap > ends.maximum_chain_normal_error
        }));
    }
    eprintln!("automatic_curved_r1 material_faces={} end_normal_gaps={:?} allowance={}",
        retained.plan().model.faces.len(),
        ends.ends.iter().map(|end| end.unsigned_normal_gap_lower).collect::<Vec<_>>(),
        ends.maximum_chain_normal_error);
    let called=std::cell::Cell::new(false);
    let limits=region_replacement::EmbeddedPatchLimits {
        construction:Default::default(),linear_cells:1,
        global:brep_core::boundary_embedding::Limits {exact_work:1,trim_pairs:1,
            trim_cells:1,trim_domain_cells:1,spans:1,
            contacts:brep_core::face_contacts::Limits{pairs:1,cells:1,domain_cells:1,
                cells_per_pair:1,domain_cells_per_pair:1}},
    };
    match region_replacement::sew_contact_g2_patch_set(retained,"r1-end-gate",1e-8,limits,|_| {
        called.set(true);
        Err(nurbs_core::Error::new("UNEXPECTED_END_BUILD","End region must be expanded first"))
    }) {
        Err(region_replacement::ContactPatchFailure::EndRegion(r))=>assert!(r.needs_expansion()),
        Err(e)=>panic!("Expected end-region refusal, got {e}"),
        Ok(_)=>panic!("An unexpanded R1 stop must not be admitted"),
    }
    assert!(!called.get());
    assert_eq!(source,before);
    eprintln!("automatic_curved_r1 contacts_cells={} contact_exact={} c2_work={} radius_upper={:?}",
        built.cells,built.exact_work,built.skin_edit_work,radius.maximum_center_gap_mm);
}

fn sew_contact_panels(
    partitioned: &brep_core::Model,
    removed_faces: &[usize],
    trim_edges: &[usize],
    bridge_rims: Vec<(usize, nurbs_core::curve::Curve)>,
    panels: [nurbs_core::surface::Surface; 5],
) {
    let candidates = bridge_rims.into_iter().rev().map(|(_, curve)| curve).collect();
    let interfaces = region_replacement::bind_trim_interfaces(
        partitioned, [&trim_edges[1..6], &trim_edges[8..13]], candidates, 1e-12,
    ).unwrap();
    assert_eq!(interfaces.len(), 4);
    let base = partitioned.edges.len();
    let edge_at = |id:usize| if id<base {&partitioned.edges[id]} else {&interfaces[id-base]};
    let mut wires = Vec::new();
    let mut orientations = Vec::new();
    for (i,panel) in panels.iter().enumerate() {
        let low = trim_edges[i+1];
        let high = trim_edges[7+i+1];
        let mut route = vec![(low,false)];
        if i==4 {route.extend([(trim_edges[6],false),(trim_edges[13],true)]);}
        else {route.push((base+i,false));}
        route.push((high,true));
        if i==0 {route.extend([(trim_edges[7],true),(trim_edges[0],false)]);}
        else {route.push((base+i-1,true));}
        let [u0,u1]=[panel.knots_u[panel.degree_u],panel.knots_u[panel.control_points.len()]];
        let [v0,v1]=[panel.knots_v[panel.degree_v],panel.knots_v[panel.control_points[0].len()]];
        let mut candidates=vec![[u0,v0],[u1,v0],[u1,v1],[u0,v1]];
        if i==0 {candidates.push([u0,(v0+v1)*0.5]);}
        if i==4 {candidates.push([u1,(v0+v1)*0.5]);}
        let mut uv=Vec::new();
        for &(edge,rev) in &route {
            let vertex=partitioned.vertices[edge_at(edge).vertices[usize::from(rev)]].point;
            let matches=candidates.iter().copied().filter(|&[u,v]| {
                panel.evaluate(u,v).unwrap().point.iter().zip(vertex).all(|(x,y)|(x-y).abs()<1e-10)
            }).collect::<Vec<_>>();
            assert_eq!(matches.len(),1,"panel {i}, vertex {vertex:?}");
            uv.push(matches[0]);
        }
        let clockwise=(0..uv.len()).map(|j| {
            let a=uv[j];let b=uv[(j+1)%uv.len()];a[0]*b[1]-a[1]*b[0]
        }).sum::<f64>()<0.;
        let mut wire=Vec::new();
        for j in 0..route.len() {
            let (edge,rev)=route[j];
            let mut points=vec![uv[j].to_vec(),uv[(j+1)%uv.len()].to_vec()];
            if clockwise {points.reverse();}
            let pcurve=nurbs_core::curve::Curve::from_polyline(points).unwrap();
            wire.push(brep_core::Coedge::new(edge,rev^clockwise,pcurve));
        }
        if clockwise {wire.reverse();}
        let support_use=partitioned.shells[0].faces.iter().filter(|f| !removed_faces.contains(&f.face))
            .find_map(|f| partitioned.loops[partitioned.faces[f.face].outer].coedges.iter()
                .find(|c| c.edge==low).map(|c| c.reversed^f.reversed)).unwrap();
        orientations.push(support_use==clockwise);
        wires.push(vec![wire]);
    }
    let patches=(0..panels.len()).map(|i| region_replacement::SewPatch {
        surface:&panels[i],loops:&wires[i],reversed:orientations[i],
    }).collect::<Vec<_>>();
    let sewn=region_replacement::sew_g2_patch_set_with_graph_work(&partitioned,region_replacement::PatchReplacement {
        selected:&removed_faces,new_vertices:&[],new_edges:&interfaces,patches:&patches,
    },"composite-r1",1e-8,region_replacement::ContactQualificationLimits { cells: 500_000, ..Default::default() },3_000_000_000).unwrap();
    eprintln!("saved composite R1: {} seams, {} coefficient work units, shared work {:?}",
        sewn.seams().seams.len(), sewn.seam_coefficient_work(), sewn.work());
    assert_eq!(sewn.patch_faces().len(),5);
    sewn.model().validate().unwrap();
    if let Some(directory) = std::env::var_os("CAD_R1_DIAGNOSTICS_DIR") {
        use std::io::Write;
        let path = std::path::Path::new(&directory).join("model.json");
        let encoded = value_codec::to_string(sewn.model()).unwrap();
        let restored: brep_core::Model = value_codec::from_str(&encoded).unwrap();
        assert_eq!(&restored, sewn.model());
        std::fs::File::create_new(path).unwrap().write_all(encoded.as_bytes()).unwrap();
    }
}
