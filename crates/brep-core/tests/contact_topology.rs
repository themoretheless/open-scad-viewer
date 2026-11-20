use brep_core::{fillet_contact::topology, region_replacement::EdgeRadius, *};
use nurbs_core::surface::Surface;
use std::collections::BTreeMap;
fn bipyramid(n: usize) -> Model {
    let mut m = Model::empty(1e-7).unwrap();
    m.vertices.push(Vertex {
        point: [0., 0., 10.],
    });
    m.vertices.push(Vertex {
        point: [0., 0., -10.],
    });
    for i in 0..n {
        let t = std::f64::consts::TAU * i as f64 / n as f64;
        m.vertices.push(Vertex {
            point: [10. * t.cos(), 10. * t.sin(), 0.],
        });
    }
    let mut edges = BTreeMap::new();
    for i in 0..n {
        let a = 2 + i;
        let b = 2 + (i + 1) % n;
        for ids in [[0, a, b], [1, b, a]] {
            let points = ids.map(|v| m.vertices[v].point);
            let mut cp = vec![vec![vec![0.; 3]; 2]; 2];
            for u in 0..2 {
                for v in 0..2 {
                    for k in 0..3 {
                        cp[u][v][k] = points[0][k]
                            + u as f64 * (points[1][k] - points[0][k])
                            + v as f64 * (points[2][k] - points[0][k]);
                    }
                }
            }
            let surface = Surface {
                degree_u: 1,
                degree_v: 1,
                knots_u: vec![0., 0., 1., 1.],
                knots_v: vec![0., 0., 1., 1.],
                control_points: cp,
                weights: vec![vec![1.; 2]; 2],
                periodic_u: false,
                periodic_v: false,
            };
            let uv = [[0., 0.], [1., 0.], [0., 1.]];
            let mut coedges = Vec::new();
            for j in 0..3 {
                let x = ids[j];
                let y = ids[(j + 1) % 3];
                let key = (x.min(y), x.max(y));
                let edge = *edges.entry(key).or_insert_with(|| {
                    let e = m.edges.len();
                    let endpoints =
                        vec![m.vertices[x].point.to_vec(), m.vertices[y].point.to_vec()];
                    m.edges.push(Edge {
                        vertices: [x, y],
                        curve: nurbs_core::curve::Curve::from_polyline(endpoints).unwrap(),
                        degenerate: false,
                    });
                    e
                });
                coedges.push(Coedge::new(
                    edge,
                    m.edges[edge].vertices[0] != x,
                    nurbs_core::curve::Curve::from_polyline(vec![
                        uv[j].to_vec(),
                        uv[(j + 1) % 3].to_vec(),
                    ])
                    .unwrap(),
                ));
            }
            let outer = m.loops.len();
            m.loops.push(Loop { coedges });
            m.faces.push(Face {
                surface,
                outer,
                holes: vec![],
            });
        }
    }
    let face_count = m.faces.len();
    m.shells.push(Shell {
        faces: (0..face_count)
            .map(|face| FaceUse {
                face,
                reversed: false,
            })
            .collect(),
        closed: true,
    });
    m.bodies.push(Body {
        outer_shell: 0,
        inner_shells: vec![],
    });
    m.rebuild_topology_ids();
    m.validate().unwrap();
    m
}
#[test]
fn cyclic_fans_preserve_five_six_and_eight_independent_radii() {
    for n in [5, 6, 8] {
        let m = bipyramid(n);
        let before = m.clone();
        let requested: Vec<_> = m
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.vertices.contains(&0))
            .enumerate()
            .map(|(i, (edge, _))| EdgeRadius {
                edge,
                radius_mm: 2. + i as f64 / 10.,
            })
            .collect();
        let layout = region_replacement::plan_convex_corner_setbacks(
            &m, 0, 0, &requested, 0.25, 10000,
        ).unwrap();
        assert_eq!(layout.ports.len(), n);
        assert_eq!(layout.edges.len(), n);
        for port in &layout.ports {
            let point = port.position_mm.map(|r| 0.5 * (r[0]+r[1]));
            let apex = m.vertices[0].point;
            for (i, edge) in port.edges.iter().enumerate() {
                let v = m.edges[*edge].vertices.iter().copied().find(|&v| v != 0).unwrap();
                let ray: [f64;3] = std::array::from_fn(|k| m.vertices[v].point[k]-apex[k]);
                let length = ray.iter().map(|v| v*v).sum::<f64>().sqrt();
                let along = (0..3).map(|k| (point[k]-apex[k])*ray[k]/length).sum::<f64>();
                let offset = (0..3).map(|k| (point[k]-apex[k]-along*ray[k]/length).powi(2)).sum::<f64>().sqrt();
                assert!((offset-port.offsets_mm[i][0]).abs()<1e-10);
                assert!((along-port.feet_mm[i][0]).abs()<1e-10);
            }
        }
        assert!(region_replacement::plan_convex_corner_setbacks(
            &m, 0, 0, &requested, 100., 10000,
        ).is_err());
        let (rim,mut strips) = region_replacement::propose_convex_corner_strips(
            &m, 0, 0, &requested, 0.25, 1.5, [1e-7,1e-5,1e-4],10000,
        ).unwrap();
        let stopped = region_replacement::partition_convex_corner_stops(
            &m,0,0,&requested,0.25,1.5,[1e-7,1e-5,1e-4],10000,
        ).unwrap();
        assert_eq!(stopped.bindings.len(),n);
        assert_eq!(stopped.face_paths.len(), n);
        for (index,path) in stopped.face_paths.iter().enumerate() {
            let retained = stopped.retained_boundary(index,1e-8,10000).unwrap();
            assert_eq!(retained.original_coedges.len(),3);
            assert_eq!(retained.uv.len(),8);
            assert_eq!(retained.audit.valid,Some(true), "face {index}: {} {:?}",retained.audit.reason,retained.audit.loops[0].outcome());
            assert_ne!(path.stop_vertices[0],path.stop_vertices[1]);
            assert_eq!(path.segments.len(),5);
            let face=m.1.faces.iter().position(|&id| id==path.face).unwrap();
            for (curve,pc) in &path.segments {
                let proof=nurbs_core::curve_surface_agreement::verify(curve,pc,&m.faces[face].surface,
                    false,m.tolerance_mm,10000).unwrap();
                assert_eq!(proof.status,nurbs_core::curve_surface_agreement::Status::WithinTolerance);
            }
        }
        assert_eq!(stopped.model.edges.len(),m.edges.len()+n);
        assert_eq!(stopped.model.vertices.len(),m.vertices.len()+n);
        let sheet=stopped.retained_shell(0,1e-8,10000).unwrap();
        assert!(!sheet.model.shells[0].closed);
        assert_eq!(sheet.model.faces.len(),2*n);
        let mut uses=vec![0;sheet.model.edges.len()];
        for co in sheet.model.loops.iter().flat_map(|l| &l.coedges) { uses[co.edge]+=1; }
        let open:std::collections::BTreeSet<_>=sheet.cut_edges.iter().flatten().copied().collect();
        assert_eq!(open.len(),5*n);
        assert!(uses.iter().enumerate().all(|(i,count)| *count==if open.contains(&i){1}else{2}));
        for binding in &stopped.bindings {
            for (id,near) in [(binding.corner_edge,true),(binding.retained_edge,false)] {
                let index=stopped.model.1.edges.iter().position(|x| *x==id).unwrap();
                let ends=stopped.model.edges[index].vertices;
                assert!(ends.contains(&binding.vertex));
                assert_eq!(ends.contains(&0),near);
                let uses=stopped.model.loops.iter().flat_map(|l| &l.coedges)
                    .filter(|c| c.edge==index).count();
                assert_eq!(uses,2);
            }
        }
        let options = region_replacement::GraphOptions{
            frame:[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],degree:5,spans:2,
            align_junctions:false,junction_refinement:0.,stations_per_side:17,regularization:1e-12,
        };
        let panels = region_replacement::propose_convex_center_panels(&m,0,0,&requested,0.25,1.5,
            [1e-7,1e-5,1e-4],1e-8,10000,100000,options).unwrap();
        assert_eq!(panels.len(),rim.len());
        let sewn=stopped.sew_corner_candidate(0,&panels,1e-8,100000).unwrap();
        assert_eq!(sewn.bodies.len(),1);
        assert!(sewn.shells[0].closed);
        assert_eq!(sewn.faces.len(),6*n);
        let trims = brep_core::face_domain::audit_trim_regions(&sewn, 1e-8, 10000, 4096, 65536).unwrap();
        assert!(trims.all_valid, "unverified retained UV region in {n}-edge corner");
        assert_eq!(trims.faces.len(), sewn.faces.len());
        if n == 8 {
            let charts = face_injectivity::inspect(&sewn, 4096).unwrap();
            assert!(charts.all_faces_injective, "missing whole-chart proof: {:?}",
                charts.faces.iter().filter(|f| !f.absence_proven()).map(|f| f.face).collect::<Vec<_>>());
            assert!(charts.spans <= 4096);
        }
        for stop in (2*n+1..4*n).step_by(2) {
            let face = &sewn.faces[stop];
            assert_eq!((face.surface.degree_u, face.surface.degree_v), (5, 1));
            assert!(brep_core::material_wall_coverage::plane(&face.surface, 12).0.is_some());
            let wire = &sewn.loops[face.outer].coedges;
            assert_eq!(wire.len(), 4);
            assert_eq!(wire.iter().filter(|co| sewn.edges[co.edge].degenerate).count(), 1);
        }
        #[cfg(feature = "codec")]
        if let Some(directory) = std::env::var_os("CAD_SEWN_CORNER_OUTPUT") {
            let output = std::path::PathBuf::from(directory).join(format!("corner-{n}.json"));
            std::fs::write(output, value_codec::to_string(&sewn).unwrap()).unwrap();
        }
        use nurbs_core::{curve_surface_agreement as agreement,surface::Axis};
        let base = nurbs_core::curve::Curve::from_polyline(vec![vec![0.,0.],vec![1.,0.]]).unwrap();
        let side = nurbs_core::curve::Curve::from_polyline(vec![vec![0.,0.],vec![0.,1.]]).unwrap();
        for (i,panel) in panels.iter().enumerate() {
            let check=agreement::verify(&rim[i],&base,panel,false,m.tolerance_mm,10000).unwrap();
            assert_eq!(check.status,agreement::Status::WithinTolerance);
            let spoke=panel.iso(Axis::U,1.).unwrap();
            let next=&panels[(i+1)%panels.len()];
            assert_eq!(agreement::verify(&spoke,&side,next,false,m.tolerance_mm,10000).unwrap().status,
                       agreement::Status::WithinTolerance);
        }
        // Locate internal defects separately from the full outer-seam proofs.
        let mut worst_angle = (0.0, 0, 0.0);
        let mut worst_curvature = (0.0, 0, 0.0);
        for (i, panel) in panels.iter().enumerate() {
            let next = &panels[(i + 1) % panels.len()];
            // The collapsed endpoint requires a separate limiting analysis.
            for station in 0..128 {
                let v = f64::from(station) / 128.0;
                let a = panel.evaluate(1., v).unwrap();
                let b = next.evaluate(0., v).unwrap();
                let na = a.unit_normal().unwrap();
                let nb = b.unit_normal().unwrap();
                let dot: f64 = na.iter().zip(nb).map(|(x,y)| x*y).sum();
                let angle = dot.abs().min(1.).acos().to_degrees();
                if angle > worst_angle.0 { worst_angle = (angle, i, v); }
                for (owner, evaluation) in [(i,a), ((i+1)%panels.len(),b)] {
                    let (gaussian, mean) = evaluation.curvatures().unwrap();
                    let peak = mean.abs() + (mean*mean-gaussian).max(0.).sqrt();
                    if peak > worst_curvature.0 { worst_curvature = (peak, owner, v); }
                }
            }
        }
        assert!(worst_angle.0 < 1e-5, "internal seam tangent regression: {worst_angle:?}");
        assert!(worst_curvature.0 <= 10., "sampled internal seam curvature: {worst_curvature:?}");
        eprintln!("internal seams n={n}: max sampled tangent-plane angle (degrees,seam,v) {worst_angle:?}, max sampled curvature (1/mm,panel,v) {worst_curvature:?}");
        // Locate an interior witness, then enclose both principal curvatures
        // independently on the original surface at its exact dyadic UV.
        let mut peak = (0.0, 0, [0.;2]);
        for (i, panel) in panels.iter().enumerate() {
            let mut evaluator = nurbs_core::surface::SurfaceEvaluator::new(panel).unwrap();
            let mut panel_peak = 0.0_f64;
            // Include the optimizer's stations and the intervening half steps,
            // so qualification can expose peaks missed during shape selection.
            for u in 1..64 {
                for v in 1..64 {
                    let uv = [f64::from(u)/64., f64::from(v)/64.];
                    let (k,h) = evaluator.evaluate(uv[0],uv[1]).unwrap().curvatures().unwrap();
                    let curvature = h.abs() + (h*h-k).max(0.).sqrt();
                    panel_peak = panel_peak.max(curvature);
                    if curvature > peak.0 { peak = (curvature,i,uv); }
                }
            }
            if i == 1 { eprintln!("panel-one n={n} peak={panel_peak}"); }
        }
        let enclosure = nurbs_core::surface_differential::at(&panels[peak.1], peak.2,
            [nurbs_core::curve_differential::Side::Automatic;2]).unwrap().principal.unwrap();
        let witness_mm = panels[peak.1].evaluate(peak.2[0],peak.2[1]).unwrap().point;
        eprintln!("interior n={n} panel={} uv={:?} xyz_mm={witness_mm:?} principal={enclosure:?}",peak.1,peak.2);
        {
            assert!(peak.0 <= 10. && enclosure.iter().flatten().all(|k| k.abs() <= 10.),
                "interior curvature regression at {witness_mm:?} mm");
        }
        if n == 8 {
            // Recheck both known peaks even if a proposal moves the grid maximum.
            for uv in [[0.640625,0.046875], [0.6875,0.8125]] {
                let measured = nurbs_core::surface_differential::at(&panels[1],uv,
                    [nurbs_core::curve_differential::Side::Automatic;2]).unwrap().principal.unwrap();
                let upper = measured.iter().flatten().fold(0.0_f64, |m,k| m.max(k.abs()));
                assert!(upper <= 10., "eight-edge panel regression at {uv:?}: {upper}");
            }
        }
        // Certify a positive-area neighborhood of the worst sampled station.
        // The interval tensor is evaluated on the original panel before trimming.
        use nurbs_core::surface_shape_operator::{rectangle_bounds, absolute_spectral_bounds};
        let peak_exceeds = enclosure.iter().any(|range| range[0] > 10. || range[1] < -10.);
        let neighborhood = (6..=32).find_map(|power| {
            let radius = 2.0_f64.powi(-power);
            let uv = peak.2.map(|t| [t-radius, t+radius]);
            let tensor = rectangle_bounds(&panels[peak.1], uv, 1).unwrap().shape.tensor?;
            let spectrum = absolute_spectral_bounds(tensor).unwrap()?;
            let decided = if peak_exceeds { spectrum[0] > 10. } else { spectrum[1] <= 10. };
            decided.then_some((uv, spectrum))
        }).expect("curvature around the interior station remains unresolved");
        eprintln!("peak neighborhood n={n} (UV, absolute curvature range): {neighborhood:?}");
        // Use the radial coordinate as u for the pole factorization. This
        // transposes the stored controls without refitting their geometry.
        let mut common_band = 1.0_f64;
        let mut largest_pole_bound = 0.0_f64;
        for (i,panel) in panels.iter().enumerate() {
            let radial = nurbs_intersect::transpose_surface(panel);
            let original_band = 1.0 / 256.0;
            let inspection = nurbs_core::surface_shape_operator::inspect_original_flat_pole(
                &radial, true, 2, original_band, 1024,
            ).unwrap();
            let certificate = inspection.certificate.unwrap_or_else(||
                panic!("panel {i} pole: {}", inspection.report.reason));
            let coefficient = certificate.tensor_coefficient();
            // The certificate bounds the tensor by t*C at each radial t.
            // Choose a dyadic sub-band and round its product outward.
            let mut band = original_band;
            while (band * coefficient).next_up() > 10. {
                band *= 0.5;
                assert!(band > 0., "no representable pole band");
            }
            let upper = (band * coefficient).next_up();
            common_band = common_band.min(band);
            largest_pole_bound = largest_pole_bound.max(upper);
        }
        eprintln!("central pole n={n} normalized common band={common_band} curvature upper={largest_pole_bound}");
        // Compare the saved polynomial charts on the complete strip ends.
        // Bernstein coefficients bound each derivative everywhere on [0,1].
        for strip in &strips {
            let end = strip.surface.iso(Axis::V, 0.).unwrap();
            let reversed = end.reverse().unwrap();
            let i = rim.iter().position(|edge| edge == &end || edge == &reversed).unwrap();
            assert_strip_end_jets(&panels[i], &strip.surface, rim[i] == reversed);
        }
        let outer=region_replacement::inspect_convex_center_rim_g2(&m,0,0,&requested,0.25,1.5,
            [1e-7,1e-5,1e-4],1e-8,10000,100000,&panels).unwrap();
        assert!(outer.iter().all(|s|s.positions.proven));
        eprintln!("outer G2 {n}: {:?}",outer.iter().map(|s|s.geometric.decision).collect::<Vec<_>>());
        let graph = region_replacement::propose_convex_corner_center(&m,0,0,&requested,0.25,1.5,
            [1e-7,1e-5,1e-4],1e-8,10000,100000,options).unwrap();
        assert_eq!(graph.pcurves.len(),2*n);
        graph.surface.validate().unwrap();
        eprintln!("corner {n} sampled jet residuals {:?}",graph.sampled_jet_residual);
        assert_eq!(strips.len(),n);
        let supports = region_replacement::inspect_convex_strip_supports(&m,0,&strips,1e-8,100000).unwrap();
        assert_eq!(supports.pcurves.len(),2*n);
        assert!(supports.cells <= 100000);
        for strip in &strips {
            let requested = requested.iter().find(|r| m.1.edges[r.edge]==strip.edge).unwrap();
            let tip = m.edges[requested.edge].curve.evaluate(strip.end_parameter).unwrap().point;
            let cap = &strip.end_cap;
            assert_eq!(cap.iso(Axis::V,0.).unwrap(), strip.surface.iso(Axis::V,1.).unwrap());
            assert!(cap.control_points.iter().all(|row| row.last() == Some(&tip)));
            assert!(strip.radius_mm.iter().all(|v| (v-requested.radius_mm).abs()<=1e-7));
            for t in [0.,0.25,0.5,0.75,1.] {
                let sample=strip.surface.evaluate(0.5,t).unwrap();
                let (du,_) = sample.first_derivatives().unwrap();
                let (duu,_,_) = sample.second_derivatives().unwrap();
                let c=[du[1]*duu[2]-du[2]*duu[1],du[2]*duu[0]-du[0]*duu[2],du[0]*duu[1]-du[1]*duu[0]];
                let radius=du[0].hypot(du[1]).hypot(du[2]).powi(3)/c[0].hypot(c[1]).hypot(c[2]);
                assert!((radius-requested.radius_mm).abs()<=1e-7);
            }
        }
        let check = |strips: &[region_replacement::ConvexEdgeStrip]| {
            region_replacement::inspect_convex_strip_g2(
                &m,0,strips,1e-8,[1e-7,1e-5,1e-4],100000,1000000,
            ).unwrap()
        };
        let seams = check(&strips);
        use nurbs_core::surface_join::Decision;
        assert_eq!(seams.len(),2*n);
        assert!(seams.iter().all(|r| r.positions.proven && r.geometric.decision == Decision::WithinTolerance));
        // Moving the third pole row leaves position and first derivatives at u=0 intact.
        let original = strips[0].surface.control_points[2].clone();
        for p in &mut strips[0].surface.control_points[2] { p[2] += 0.1; }
        let damaged = check(&strips);
        assert!(damaged[0].positions.proven);
        assert_ne!(damaged[0].geometric.decision,Decision::WithinTolerance);
        strips[0].surface.control_points[2] = original;
        strips[0].support_faces.swap(0,1);
        assert!(region_replacement::inspect_convex_strip_supports(&m,0,&strips,1e-8,100000).is_err());
        assert_eq!(rim.len(),2*n);
        let mut measured = rim.iter().step_by(2).map(|c| {
            let jets = c.derivatives(0.5,2).unwrap();
            let (v,a) = (&jets[1],&jets[2]);
            let cross = [v[1]*a[2]-v[2]*a[1],v[2]*a[0]-v[0]*a[2],v[0]*a[1]-v[1]*a[0]];
            v[0].hypot(v[1]).hypot(v[2]).powi(3)/cross[0].hypot(cross[1]).hypot(cross[2])
        }).collect::<Vec<_>>();
        measured.sort_by(f64::total_cmp);
        assert!(measured.iter().zip(&requested).all(|(r,req)| (r-req.radius_mm).abs()<=1e-7));
        let spatial = region_replacement::inspect_spatial_rim(&rim,1e-7,100000).unwrap();
        assert!(spatial.proven_simple,"{n} incident edges");
        let d = topology::discover(&m, 0, &requested, 10000).unwrap();
        // The shell has 2n triangular faces. Discovering every selected
        // corner costs at most one shell scan plus tracing the emitted fans.
        let fan_edges: usize = d.fans.iter().map(|fan| fan.edges.len()).sum();
        assert!(d.topology_visits - d.network.topology_visits <= 8 * n + fan_edges);
        let fan = d.fans.iter().find(|f| f.vertex == 0).unwrap();
        assert_eq!(fan.edges.len(), n);
        assert_eq!(fan.faces.len(), n);
        for i in 0..n {
            let face = &m.faces[fan.faces[i]];
            let wire = &m.loops[face.outer];
            let position = wire.coedges.iter().position(|c| c.edge == fan.edges[i]).unwrap();
            let following = &wire.coedges[(position + 1) % wire.coedges.len()];
            assert_eq!(following.edge == fan.edges[(i + 1) % n], fan.follows_shell_orientation);
            assert!(wire.coedges.iter().any(|c| c.edge == fan.edges[i]));
            assert!(
                wire.coedges
                    .iter()
                    .any(|c| c.edge == fan.edges[(i + 1) % n])
            );
            assert_eq!(
                fan.radii_mm[i],
                Some(
                    requested
                        .iter()
                        .find(|r| r.edge == fan.edges[i])
                        .unwrap()
                        .radius_mm
                )
            );
        }
        let mut reversed = m.clone();
        for face in &mut reversed.shells[0].faces {
            face.reversed = !face.reversed;
        }
        let mut shuffled = requested.clone();
        shuffled.reverse();
        let reversed_plan = topology::discover(&reversed, 0, &shuffled, 10000).unwrap();
        let other = reversed_plan.fans.iter().find(|f| f.vertex == fan.vertex).unwrap();
        assert_eq!(other.edges, fan.edges);
        assert_eq!(other.faces, fan.faces);
        assert_eq!(other.radii_mm, fan.radii_mm);
        assert_ne!(other.follows_shell_orientation, fan.follows_shell_orientation);
        assert_eq!(m, before);
        assert!(topology::discover(&m, 0, &requested, d.topology_visits - 1).is_err());
        assert!(topology::discover(&m, 0, &requested, d.topology_visits).is_ok());
    }
}
#[test]
fn partial_selection_retains_unselected_fan_roles_and_rejects_duplicate_radii() {
    let m = bipyramid(5);
    let edge = m
        .edges
        .iter()
        .position(|e| e.vertices.contains(&0))
        .unwrap();
    let r = EdgeRadius {
        edge,
        radius_mm: 2.,
    };
    let d = topology::discover(&m, 0, &[r], 10000).unwrap();
    let fan = d.fans.iter().find(|f| f.vertex == 0).unwrap();
    assert_eq!(fan.radii_mm.iter().filter(|r| r.is_some()).count(), 1);
    assert!(topology::discover(&m, 0, &[r, r], 10000).is_err());
    let mut open = m.clone();
    open.shells[0].closed = false;
    assert!(topology::discover(&open, 0, &[r], 10000).is_err());
}
#[test]
fn source_lifts_are_checked_against_actual_supports_not_only_incidence() {
    let m = region_replacement::four_edge_corner_stock().unwrap();
    let request = EdgeRadius {
        edge: 0,
        radius_mm: 2.8,
    };
    let proof = topology::inspect_source_edge(&m, 0, request, 10000, 1024, 100000).unwrap();
    assert!(proof.proven);
    let plan = region_replacement::plan_radius_network(&m, 0, &[request], 10000).unwrap();
    let mut damaged = m.clone();
    for row in &mut damaged.faces[plan.edges[0].supports[0]]
        .surface
        .control_points
    {
        for p in row {
            p[2] += 1.;
        }
    }
    assert!(topology::inspect_source_edge(&damaged, 0, request, 10000, 1024, 100000).is_err());
    assert!(
        topology::propose_edge(
            &damaged,
            0,
            request,
            &Default::default(),
            10000,
            1024,
            100000
        )
        .is_err()
    );
}
#[test]
fn fan_order_is_independent_of_coordinates_and_shell_storage_order() {
    let m = bipyramid(6);
    let request = m
        .edges
        .iter()
        .enumerate()
        .find(|(_, e)| e.vertices.contains(&0))
        .map(|(edge, _)| EdgeRadius {
            edge,
            radius_mm: 2.7,
        })
        .unwrap();
    let a = topology::discover(&m, 0, &[request], 10000).unwrap();
    let mut moved = m.clone();
    moved.shells[0].faces.reverse();
    // Transform all geometric definitions consistently; fan discovery must
    // depend on incidence, not world-coordinate angular order.
    let map = |p: &mut [f64]| {
        let x = p[0];
        p[0] = p[2] + 32.;
        p[2] = -x + 16.;
    };
    for v in &mut moved.vertices {
        map(&mut v.point);
    }
    for e in &mut moved.edges {
        for p in &mut e.curve.control_points {
            map(p);
        }
    }
    for f in &mut moved.faces {
        for row in &mut f.surface.control_points {
            for p in row {
                map(p);
            }
        }
    }
    let b = topology::discover(&moved, 0, &[request], 10000).unwrap();
    assert_eq!(a.fans, b.fans);
}

fn assert_strip_end_jets(
    panel: &nurbs_core::surface::Surface,
    strip: &nurbs_core::surface::Surface,
    reversed: bool,
) {
    use num_rational::BigRational as R;
    use num_traits::Signed;

    let degree = panel.degree_u;
    assert_eq!(degree, strip.degree_u);
    assert_eq!((panel.degree_v, strip.degree_v), (5, 1));
    for surface in [panel, strip] {
        for (p, knots) in [(degree, &surface.knots_u), (surface.degree_v, &surface.knots_v)] {
            assert_eq!(knots.as_slice(), [vec![0.; p+1], vec![1.; p+1]].concat());
        }
        assert!(surface.weights.iter().flatten().all(|w| *w == 1.));
    }
    let integer = |n: usize| R::from_integer(n.into());
    let limit = R::new(1.into(), 1_000_000_000_i64.into());
    // The fixtures' construction parameters are exact: runout 0.25, span 1.5.
    let scale = R::new((-1).into(), 6.into());
    // Each tangent is a convex combination of its Bernstein coefficients.
    // By bilinearity, every area vector lies in the convex hull of all
    // pairwise cross products. A signed coordinate interval excluding zero
    // therefore supplies a lower bound on its length over the whole seam.
    let mut tangent_upper = integer(0);
    let mut area_bounds = Vec::new();
    for (surface, flip, transverse) in [(strip, reversed, scale.clone()), (panel, false, integer(1))] {
        let pole = |i: usize, j: usize, k: usize| {
            let row = if flip { degree-i } else { i };
            R::from_float(surface.control_points[row][j][k]).unwrap()
        };
        let du: Vec<[R; 3]> = (0..degree).map(|i| std::array::from_fn(|k|
            integer(degree)*(pole(i+1,0,k)-pole(i,0,k)))).collect();
        let dv: Vec<[R; 3]> = (0..=degree).map(|i| std::array::from_fn(|k|
            &transverse*integer(surface.degree_v)*(pole(i,1,k)-pole(i,0,k)))).collect();
        for t in du.iter().chain(&dv) {
            tangent_upper = tangent_upper.max(t.iter().map(|c| c.abs()).sum());
        }
        let mut area_lower = integer(0);
        for k in 0..3 {
            let (x,y) = ((k+1)%3,(k+2)%3);
            let components: Vec<_> = du.iter().flat_map(|u| dv.iter().map(move |v|
                &u[x]*&v[y]-&u[y]*&v[x])).collect();
            let lo = components.iter().min().unwrap();
            let hi = components.iter().max().unwrap();
            area_lower = area_lower.max(lo.clone()).max(-hi);
        }
        assert!(area_lower > integer(0), "singular or unresolved strip end chart");
        area_bounds.push(area_lower);
    }
    let mut first_error = integer(0);
    let mut second_error = integer(0);
    let mut hessian_entry = integer(0);
    for axis in 0..3 {
        for v_order in 0..=2 {
            let mut error: Vec<_> = (0..=degree).map(|i| {
                let j = if reversed { degree-i } else { i };
                let a = |v: usize| R::from_float(panel.control_points[i][v][axis]).unwrap();
                let b = |v: usize| R::from_float(strip.control_points[j][v][axis]).unwrap();
                match v_order {
                    0 => a(0)-b(0),
                    1 => integer(5)*(a(1)-a(0)) - &scale*(b(1)-b(0)),
                    _ => integer(20)*(a(2)-integer(2)*a(1)+a(0)),
                }
            }).collect();
            for u_order in 0..=2-v_order {
                let maximum = error.iter().map(|x| x.abs()).max().unwrap();
                match u_order + v_order {
                    1 => first_error = first_error.max(maximum),
                    2 => second_error = second_error.max(maximum),
                    _ => (),
                }
                assert!(error.iter().all(|x| x.abs() < limit),
                    "strip end derivative ({u_order},{v_order}), axis {axis}");
                if u_order < 2-v_order {
                    error = error.windows(2).map(|w| integer(degree-u_order)*(&w[1]-&w[0])).collect();
                }
            }
        }
    }
    // Bound every component of the panel Hessian throughout the rim.
    for k in 0..3 {
        let a = |i: usize, j: usize| R::from_float(panel.control_points[i][j][k]).unwrap();
        for i in 0..=degree {
            hessian_entry = hessian_entry.max((integer(20)*(a(i,2)-integer(2)*a(i,1)+a(i,0))).abs());
            if i < degree {
                hessian_entry = hessian_entry.max((integer(5*degree)*(a(i+1,1)-a(i+1,0)-a(i,1)+a(i,0))).abs());
            }
            if i+2 <= degree {
                hessian_entry = hessian_entry.max((integer(degree*(degree-1))*(a(i+2,0)-integer(2)*a(i+1,0)+a(i,0))).abs());
            }
        }
    }
    // Each first derivative differs by at most 3*first_error in Euclidean norm.
    // The cross-product difference is bounded by 6*T*first_error; normalization
    // costs at most twice the reciprocal of the proven area lower bound.
    let area_lower = area_bounds.iter().min().unwrap();
    let normal_error = integer(12)*&tangent_upper*&first_error/area_lower;
    assert!(normal_error < R::new(1.into(), 100_000.into()), "normal tolerance exceeded");

    // A is the 3x2 Jacobian. Its singular values multiply to the area,
    // hence ||A+|| <= ||A|| / area. For full column rank, the difference
    // of two pseudoinverses is bounded by 2*max(||A+||)^2*||delta A||
    // (split into the range and its orthogonal complement).
    let inverse = integer(2)*tangent_upper/area_lower;
    let jacobian_error = integer(3)*first_error;
    let hessian = integer(6)*(&hessian_entry+&second_error);
    let form_error = integer(6)*second_error+&hessian*&normal_error;
    // Compare the ambient shape tensors A+ transposed * II * A+,
    // which act on the same world-space vectors on both sides.
    let shape_error = &inverse*&inverse*(form_error+integer(4)*&hessian*&inverse*jacobian_error);
    assert!(shape_error < R::new(1.into(), 10_000.into()), "shape tensor tolerance exceeded");

}
