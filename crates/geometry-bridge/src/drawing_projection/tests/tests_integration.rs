    use super::*;
    fn body(a: [f64; 3], b: [f64; 3]) -> Value {
        let model = brep_core::cuboid(a, b).unwrap();
        let mesh = crate::brep::nurbs(&model, 1).unwrap().built.mesh;
        json!({"brep":model,"mesh":mesh})
    }
    #[test]
    fn curved_cylinder_hides_a_body_behind_its_retained_wall() {
        let model = brep_core::cylinder(2., 4.).unwrap();
        let front = json!({"brep":model,"mesh":crate::brep::nurbs(&model,1).unwrap().built.mesh});
        let behind = body([-0.2, 4., 1.], [0.2, 5., 2.]);
        let source: brep_core::Model = field(&behind, "brep").unwrap();
        let mut vertical_paths = Vec::new();
        for edge in &source.edges {
            if edge.curve.control_points.first().unwrap()[2]
                == edge.curve.control_points.last().unwrap()[2]
            {
                continue;
            }
            let mut curve = edge.curve.clone();
            for p in &mut curve.control_points {
                *p = project(p, "front").to_vec();
            }
            vertical_paths.push(curve_path(&curve).unwrap());
        }
        assert_eq!(vertical_paths.len(), 4);
        let result = drawing(
            &json!({"bodies":[front,behind],"view":"front","hidden":"dash","occlusion":"brep"}),
        )
        .unwrap();
        for path in vertical_paths {
            assert!(
                result["paths"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["d"].as_str() == Some(&path) && p["hidden"] == true)
            );
        }
        assert!(
            result["paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["hidden"] == true)
        );
    }
    #[test]
    fn sphere_hides_separate_body_without_display_mesh() {
        let model = brep_core::sphere(2.).unwrap();
        let front = json!({"brep":model,"mesh":crate::brep::nurbs(&model,1).unwrap().built.mesh});
        let behind = body([0.3, 0.3, -4.], [0.5, 0.5, -3.]);
        let alone = drawing(
            &json!({"bodies":[behind.clone()],"view":"top","hidden":"show","occlusion":"brep"}),
        )
        .unwrap();
        for view in ["front", "right"] {
            drawing(&json!({"bodies":[front.clone(),behind.clone()],"view":view,"hidden":"dash","occlusion":"brep"})).unwrap_or_else(|e|panic!("{view}: {e:?}"));
        }
        let result = drawing(
            &json!({"bodies":[front,behind],"view":"top","hidden":"dash","occlusion":"brep"}),
        )
        .unwrap();
        for path in alone["paths"].as_array().unwrap() {
            assert!(
                result["paths"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["d"] == path["d"] && p["hidden"] == true),
                "missing hidden path: {}",
                path["d"]
            );
        }
    }
    #[test]
    fn curved_retained_face_uses_uniform_surface_proof() {
        let model = brep_core::cuboid([0., 0., 0.], [1., 1., 1.]).unwrap();
        let surface = nurbs_core::surface::Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![0.5, 0., 3.], vec![0.5, 1., 3.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 3],
            periodic_u: false,
            periodic_v: false,
        };
        // The cuboid contributes only its authored unit-square UV trim; the
        // surface under test is the independent curved chart with that domain.
        let face = RetainedFace::Curved {
            surface,
            domain: brep_core::face_domain::FaceDomain::new(&model, 0, 1e-9).unwrap(),
        };
        let behind = Curve::from_polyline(vec![vec![0.4, 0.4, -1.], vec![0.6, 0.6, -1.]]).unwrap();
        let mut work = 0;
        assert_eq!(face.state(&behind, 1e-5, &mut work).unwrap(), 1);
        assert!(work > 0);
        let front = Curve::from_polyline(vec![vec![0.4, 0.4, 5.], vec![0.6, 0.6, 5.]]).unwrap();
        assert_eq!(face.state(&front, 1e-5, &mut work).unwrap(), 0);
    }
    #[test]
    fn curved_chart_uv_hole_keeps_the_body_behind_it_visible() {
        let outer =
            brep_core::sketch::polygon_wire(vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]).unwrap();
        let hole = brep_core::sketch::polygon_wire(vec![
            [0.35, 0.35],
            [0.65, 0.35],
            [0.65, 0.65],
            [0.35, 0.65],
        ])
        .unwrap();
        let loops = brep_core::planar_trim::orient_even_odd(&[outer, hole], 1e-7).unwrap();
        let model = brep_core::prism::extrude(&loops, 0., 1.).unwrap();
        let index = model
            .faces
            .iter()
            .position(|face| !face.holes.is_empty())
            .unwrap();
        let surface = nurbs_core::surface::Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![0.5, 0., 3.], vec![0.5, 1., 3.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 3],
            periodic_u: false,
            periodic_v: false,
        };
        let face = RetainedFace::Curved {
            surface,
            domain: brep_core::face_domain::FaceDomain::new(&model, index, 1e-9).unwrap(),
        };
        let through_hole =
            Curve::from_polyline(vec![vec![0.45, 0.5, -1.], vec![0.55, 0.5, -1.]]).unwrap();
        let behind_material =
            Curve::from_polyline(vec![vec![0.1, 0.1, -1.], vec![0.2, 0.1, -1.]]).unwrap();
        let mut work = 0;
        assert_eq!(face.state(&through_hole, 1e-5, &mut work).unwrap(), 0);
        assert_eq!(face.state(&behind_material, 1e-5, &mut work).unwrap(), 1);
    }
    #[test]
    fn retained_box_edges_and_hidden_lines_have_native_proof() {
        let b = body([0., 0., 0.], [10., 8., 6.]);
        let all = drawing(&json!({"bodies":[b.clone()],"view":"top","hidden":"show"})).unwrap();
        assert_eq!(all["paths"].as_array().unwrap().len(), 12);
        assert_eq!(all["approximate"].as_bool(), Some(false));
        let dashed_box =
            drawing(&json!({"bodies":[b.clone()],"view":"top","hidden":"dash"})).unwrap();
        assert_eq!(dashed_box["paths"].as_array().unwrap().len(), 12);
        let behind = body([2., 2., -4.], [8., 6., -2.]);
        let dashed =
            drawing(&json!({"bodies":[b.clone(),behind.clone()],"view":"top","hidden":"dash"}))
                .unwrap();
        assert!(
            dashed["paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["hidden"].as_bool() == Some(true))
        );
        let hidden = drawing(&json!({"bodies":[b,behind],"view":"top","hidden":"hide"})).unwrap();
        assert!(
            hidden["paths"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["hidden"].as_bool() == Some(false))
        );
        assert!(
            hidden["paths"].as_array().unwrap().len() < dashed["paths"].as_array().unwrap().len()
        );
    }
    #[test]
    fn planar_brep_occlusion_is_independent_of_display_mesh() {
        let front = body([0., 0., 0.], [10., 8., 6.]);
        let mut behind = body([2., 2., -4.], [8., 6., -2.]);
        let baseline=drawing(&json!({"bodies":[front.clone(),behind.clone()],"view":"top","hidden":"dash","occlusion":"brep"})).unwrap();
        assert!(
            baseline["paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["hidden"] == true)
        );
        behind["mesh"] = front["mesh"].clone();
        let changed = drawing(
            &json!({"bodies":[front,behind],"view":"top","hidden":"dash","occlusion":"brep"}),
        )
        .unwrap();
        assert_eq!(baseline["paths"], changed["paths"]);
        assert_eq!(baseline["bounds"], changed["bounds"]);
    }
    #[test]
    fn retained_planar_hole_does_not_occlude_a_body_behind_it() {
        let outer = brep_core::sketch::polygon_wire(vec![[0., 0.], [10., 0.], [10., 8.], [0., 8.]])
            .unwrap();
        let mut inner = brep_core::sketch::circle_wire(1.).unwrap();
        for curve in &mut inner {
            for p in &mut curve.control_points {
                p[0] += 5.;
                p[1] += 4.;
            }
        }
        let loops = brep_core::planar_trim::orient_even_odd(&[outer, inner], 1e-7).unwrap();
        let model = brep_core::prism::extrude(&loops, 0., 6.).unwrap();
        let front = json!({"brep":model,"mesh":crate::brep::nurbs(&model,2).unwrap().built.mesh});
        let behind = body([4.7, 3.7, -4.], [5.3, 4.3, -2.]);
        let all = drawing(
            &json!({"bodies":[behind.clone()],"view":"top","hidden":"show","occlusion":"brep"}),
        )
        .unwrap();
        let result = drawing(
            &json!({"bodies":[front,behind],"view":"top","hidden":"dash","occlusion":"brep"}),
        )
        .unwrap();
        for path in all["paths"].as_array().unwrap() {
            assert!(
                result["paths"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["d"] == path["d"] && p["hidden"] == false)
            );
        }
    }
    #[test]
    fn durable_dimensions_survive_subdivision_reordering_and_transform() {
        let source = brep_core::cuboid([0., 0., 0.], [2., 1., 1.]).unwrap();
        let second = source
            .vertices
            .iter()
            .position(|v| v.point[0] != source.vertices[0].point[0])
            .unwrap();
        let ids = [source.1.vertices[0], source.1.vertices[second]];
        let request = json!({"bodyId":"part","vertices":[0,second],"topologySignature":topology_signature(&source),"vertexIds":ids,"axis":"horizontal"});
        let wire =
            brep_core::sketch::polygon_wire(vec![[0., 0.], [1., 0.], [2., 0.], [2., 1.], [0., 1.]])
                .unwrap();
        let mut changed = brep_core::prism::extrude(&[wire], 0., 1.).unwrap();
        changed.inherit_topology_ids(&[&source]);
        changed.vertices.swap(0, 1);
        changed.1.vertices.swap(0, 1);
        for edge in &mut changed.edges {
            for v in &mut edge.vertices {
                if *v == 0 {
                    *v = 1;
                } else if *v == 1 {
                    *v = 0;
                }
            }
        }
        let changed = brep_core::transform::affine(
            &changed,
            [
                [2., 0., 0., 0.],
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap();
        let body = json!({"id":"part","brep":changed,"mesh":crate::brep::nurbs(&changed,1).unwrap().built.mesh});
        let result =
            drawing(&json!({"bodies":[body],"view":"top","hidden":"show","dimensions":[request]}))
                .unwrap();
        assert_eq!(result["dimensions"][0]["valueMm"].as_f64(), Some(4.));
        assert_eq!(result["dimensions"][0]["vertexIds"], json!(ids));
        assert_eq!(
            result["dimensions"][0]["referenceStatus"],
            json!(["persistent", "persistent"])
        );
        assert_eq!(
            result["references"][0]["vertexIds"]
                .as_array()
                .unwrap()
                .len(),
            10
        );
    }
    #[test]
    fn durable_dimension_split_or_deleted_vertex_requires_explicit_reattachment() {
        let mut model = brep_core::cuboid([0., 0., 0.], [2., 1., 1.]).unwrap();
        let ids = [model.1.vertices[0], model.1.vertices[1]];
        let request = json!({"bodyId":"part","vertices":[0,1],"topologySignature":topology_signature(&model),"vertexIds":ids,"axis":"horizontal"});
        model.1.change_set.changes.push(brep_core::TopologyChange {
            kind: brep_core::ChangeKind::Split,
            topo_kind: brep_core::TopoKind::Vertex,
            parents: vec![ids[0]],
            children: ids.to_vec(),
            provenance: brep_core::ChangeProvenance {
                operation: "drawing-test".into(),
                operand: None,
                occurrence: "part".into(),
            },
            role: "vertex".into(),
            anchor: None,
        });
        let body = json!({"id":"part","brep":model,"mesh":crate::brep::nurbs(&model,1).unwrap().built.mesh});
        let error = drawing(
            &json!({"bodies":[body],"view":"top","hidden":"show","dimensions":[request.clone()]}),
        )
        .unwrap_err();
        assert!(error.message.contains("surviving vertices"));
        let mut replacement = self::body([10., 0., 0.], [12., 1., 1.]);
        replacement["id"] = json!("part");
        let error = drawing(
            &json!({"bodies":[replacement],"view":"top","hidden":"show","dimensions":[request]}),
        )
        .unwrap_err();
        assert!(error.message.contains("deleted"));
    }
    #[test]
    fn linked_vertex_dimensions_recompute_and_reject_changed_topology() {
        let mut b = body([0., 0., 0.], [10., 8., 6.]);
        b["id"] = json!("part");
        let first = drawing(&json!({"bodies":[b.clone()],"view":"top","hidden":"show"})).unwrap();
        let signature = &first["references"][0]["topologySignature"];
        let model: brep_core::Model = field(&b, "brep").unwrap();
        let pair = (0..model.vertices.len())
            .flat_map(|i| (i + 1..model.vertices.len()).map(move |j| [i, j]))
            .find(|p| (model.vertices[p[0]].point[0] - model.vertices[p[1]].point[0]).abs() > 1.)
            .unwrap();
        let request = json!({"bodyId":"part","vertices":pair,"topologySignature":signature,"axis":"horizontal"});
        let original = drawing(
            &json!({"bodies":[b],"view":"top","hidden":"show","dimensions":[request.clone()]}),
        )
        .unwrap();
        let mut changed = body([0., 0., 0.], [20., 8., 6.]);
        changed["id"] = json!("part");
        let next=drawing(&json!({"bodies":[changed.clone()],"view":"top","hidden":"show","dimensions":[request.clone()]})).unwrap();
        assert_eq!(
            next["dimensions"][0]["valueMm"].as_f64().unwrap(),
            2. * original["dimensions"][0]["valueMm"].as_f64().unwrap()
        );
        let mut invalid = request;
        invalid["topologySignature"] = json!("stale");
        assert!(
            drawing(
                &json!({"bodies":[changed],"view":"top","hidden":"show","dimensions":[invalid]})
            )
            .is_err()
        );
    }
    #[test]
    fn original_cubic_and_conic_paths_are_not_polyline_approximations() {
        let c = Curve::from_polyline(vec![vec![0., 0., 0.], vec![1., 1., 0.]]).unwrap();
        assert!(curve_path(&c).unwrap().contains('L'));
        let c = Curve {
            periodic: false,
            degree: 3,
            control_points: vec![
                vec![0., 0., 0.],
                vec![0., 1., 0.],
                vec![1., 1., 0.],
                vec![1., 0., 0.],
            ],
            weights: vec![1.; 4],
            knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        };
        assert!(curve_path(&c).unwrap().contains('C'));
        let c = Curve {
            periodic: false,
            degree: 2,
            control_points: vec![vec![1., 0., 0.], vec![1., 1., 0.], vec![0., 1., 0.]],
            weights: vec![1., 0.5_f64.sqrt(), 1.],
            knots: vec![0., 0., 0., 1., 1., 1.],
        };
        assert!(curve_path(&c).unwrap().contains('A'));
    }
    #[test]
    fn threads_are_three_quarter_circles_from_their_end_and_lines_from_the_side() {
        let plate = body([0., 0., 0.], [40., 30., 20.]);
        let marks = |view: &str, through: bool| {
            let thread = json!({"originMm":[10.,10.,20.],"direction":[0.,0.,-1.],
                "spanMm":[0.,if through {20.} else {12.}],"diameterMm":8.,"minorDiameterMm":6.6,"modeled":false,"bodyId":"","through":through});
            let drawn = drawing(&json!({"bodies":[plate.clone()],"view":view,"hidden":"dash","occlusion":"brep","threads":[thread]})).unwrap();
            let paths = drawn["paths"].as_array().unwrap().clone();
            let marks = paths.into_iter().filter(|p| p.get("thread").is_some());
            marks.map(|p| (p["d"].as_str().unwrap().to_owned(), p["hidden"].as_bool().unwrap())).collect::<Vec<_>>()
        };
        let top = marks("top", false);
        assert!(top.len() == 3 && top.iter().all(|(d, hidden)| d.contains("A4") && !hidden), "{top:?}");
        // The open quarter is the upper right one: the arc starts at the top and ends on the right.
        assert!(top[0].0.starts_with("M10 -14 ") && top[2].0.ends_with("14 -10"), "{top:?}");
        // Inside the plate the thread is hidden; a blind one also shows where it ends.
        let front = marks("front", false);
        assert!(front.len() == 3 && front.iter().all(|(_, hidden)| *hidden), "{front:?}");
        let side = marks("right", true);
        assert!(side.iter().all(|(d, _)| d.starts_with("M6 ") || d.starts_with("M14 ")), "{side:?}");
        assert!(side.len() == 2 && side.iter().all(|(_, hidden)| *hidden), "{side:?}");
        let bad = json!({"bodies":[plate],"view":"top","hidden":"dash","threads":[{"originMm":[0.,0.,0.],
            "direction":[0.,0.,0.],"spanMm":[0.,1.],"diameterMm":8.,"minorDiameterMm":6.6,"modeled":false,"bodyId":"","through":false}]});
        assert!(drawing(&bad).is_err());
    }
    #[test]
    fn an_external_thread_is_a_rod_with_thin_lines_at_its_roots() {
        let rod = brep_core::cylinder(4., 30.).unwrap();
        let flat = |f: &usize| rod.faces[*f].surface.control_points.iter().flatten().all(|p| p[2] == 30.);
        let end = (0..rod.faces.len()).find(flat).unwrap();
        let built = brep_core::drilled_hole::thread_boss(&rod, end, 1.25, false, 1, 12., Default::default()).unwrap();
        let thread = json!({"originMm":[0.,0.,30.],"direction":[0.,0.,-1.],"spanMm":[0.,12.],"diameterMm":8.,
            "minorDiameterMm":built.minor,"modeled":true,"external":true,"bodyId":"rod","through":false});
        let round = json!({"id":"rod","brep":built.model,"mesh":crate::brep::nurbs(&built.model,8).unwrap().built.mesh});
        let lines = |view: &str| {
            let drawn = drawing(&json!({"bodies":[round.clone()],"view":view,"hidden":"dash","threads":[thread.clone()]})).unwrap();
            let paths = drawn["paths"].as_array().unwrap().clone();
            paths.into_iter().partition::<Vec<_>, _>(|p| p.get("thread").is_some())
        };
        let (thin, thick) = lines("front");
        assert!(thin.len() == 2 && thin.iter().all(|p| p["hidden"] == false), "{thin:?}");
        // Two sides, the free end, the end of the thread and the outline of the shank with its far end.
        assert!(thick.len() < 16 && thick.iter().all(|p| p["hidden"] == false), "{thick:?}");
        let (thin, thick) = lines("top");
        assert!(thin.len() == 3 && thin.iter().all(|p| p["hidden"] == false), "{thin:?}");
        // Upright seams of the shank are points from here.
        let arc = |d: &str| d.contains("A4") || d.split_once(" L").is_some_and(|(a, b)| a.trim_start_matches('M') == b);
        assert!(thick.iter().all(|p| arc(p["d"].as_str().unwrap())), "{thick:?}");
        // A designated one keeps the rod, and the line of its end is as wide as the rod.
        let mut named = thread.clone();
        named["modeled"] = json!(false);
        let plain = json!({"id":"rod","brep":rod,"mesh":crate::brep::nurbs(&rod,8).unwrap().built.mesh});
        let drawn = drawing(&json!({"bodies":[plain],"view":"front","hidden":"dash","threads":[named]})).unwrap();
        let marks: Vec<_> = drawn["paths"].as_array().unwrap().iter().filter(|p| p.get("thread").is_some()).collect();
        assert!(marks.len() == 3 && marks.iter().all(|p| p["hidden"] == false), "{marks:?}");
        assert!(marks.iter().any(|p| p["d"] == "M4 -18 L-4 -18"), "{marks:?}");
    }
    #[test]
    fn the_chamfer_of_an_external_thread_and_a_core_below_an_internal_one_are_drawn() {
        use brep_core::drilled_hole::{BossEnds, Thread, ThreadedHole, thread_boss, thread_hole};
        let front = |model: &brep_core::Model, thread: Value| {
            let round = json!({"id":"rod","brep":model,"mesh":crate::brep::nurbs(model,8).unwrap().built.mesh});
            let drawn = drawing(&json!({"bodies":[round],"view":"front","hidden":"dash","threads":[thread]})).unwrap();
            drawn["paths"].as_array().unwrap().clone()
        };
        let has = |paths: &[Value], d: &str| paths.iter().any(|p| p["d"] == d);
        let rod = brep_core::cylinder(4., 30.).unwrap();
        let flat = |m: &brep_core::Model, z: f64| {
            m.faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == z)).unwrap()
        };
        let built = thread_boss(&rod, flat(&rod, 30.), 1.25, false, 1, 12., BossEnds { chamfer: Some(1.), run_out: Some(2.) }).unwrap();
        let thread = json!({"originMm":[0.,0.,30.],"direction":[0.,0.,-1.],"spanMm":[0.,12.],"diameterMm":8.,"minorDiameterMm":built.minor,
            "leadInMm":[1.,3.],"runOutMm":2.,"modeled":true,"external":true,"bodyId":"rod","through":false});
        let paths = front(&built.model, thread);
        // The end of radius 3, the slanted lines of the chamfer and its line at the nominal diameter.
        for (a, b) in [("3 -30", "-3 -30"), ("4 -29", "-4 -29")] {
            assert!(has(&paths, &format!("M{a} L{b}")) || has(&paths, &format!("M{b} L{a}")), "{a} {b}: {paths:?}");
        }
        assert!(paths.iter().all(|p| p["hidden"] == false), "{paths:?}");
        let plate = brep_core::cuboid([-10., -10., 0.], [20., 20., 20.]).unwrap();
        let m8 = Thread { diameter: 8., pitch: 1.25, left: false, starts: 1 };
        let hole = ThreadedHole { end: Some(10.), run_out: Some(2.), ..ThreadedHole::new(m8, Some(15.)) };
        let built = thread_hole(&plate, flat(&plate, 20.), [0., 0., 20.], hole).unwrap();
        let thread = json!({"originMm":[0.,0.,20.],"direction":[0.,0.,-1.],"spanMm":[0.,10.],"diameterMm":8.,
            "minorDiameterMm":m8.minor(),"runOutMm":2.,"modeled":true,"bodyId":"rod","through":false});
        let paths = front(&built.model, thread);
        let ends: Vec<_> = paths.iter().filter(|p| p["hidden"] == true).map(|p| p["d"].as_str().unwrap()).collect();
        // The bore goes on to its floor at 15 mm below the thread that ends at 10 mm. No turns are drawn.
        assert!(ends.iter().any(|d| d.contains(" -5")) && ends.iter().any(|d| d.contains(" -10")), "{ends:?}");
        assert!(ends.iter().all(|d| !d.contains('C') || d.ends_with(" -5")), "{ends:?}");
    }
    #[test]
    fn seams_of_a_smooth_wall_are_drawn_only_as_its_outline() {
        let model = brep_core::cylinder(2., 4.).unwrap();
        let round = json!({"brep":model,"mesh":crate::brep::nurbs(&model,1).unwrap().built.mesh});
        let lines = |view: &str| {
            let drawn = drawing(&json!({"bodies":[round.clone()],"view":view,"hidden":"show"})).unwrap();
            let paths = drawn["paths"].as_array().unwrap().clone();
            let mut upright: Vec<_> = paths
                .iter()
                .filter_map(|p| p["d"].as_str().unwrap().split_once(" L"))
                .filter_map(|(a, b)| {
                    let x = |s: &str| s.trim_start_matches('M').split(' ').next().unwrap().parse::<f64>().unwrap();
                    let y = |s: &str| s.trim().rsplit(' ').next().unwrap().parse::<f64>().unwrap();
                    ((y(a) - y(b)).abs() > 3.).then(|| x(a).round() as i64)
                })
                .collect();
            upright.sort_unstable();
            upright.dedup();
            upright
        };
        // The quarters meet at -2, 0 and 2; the middle line is no edge of the shape.
        assert_eq!(lines("front"), [-2, 2]);
        assert_eq!(lines("right"), [-2, 2]);
        // Every edge of a block is one of the shape.
        let block = drawing(&json!({"bodies":[body([0.; 3], [1.; 3])],"view":"front","hidden":"show"})).unwrap();
        assert_eq!(block["paths"].as_array().unwrap().len(), 12);
        // The far edges of the block fall on the near ones, so no hidden line is left.
        let clipped = drawing(&json!({"bodies":[body([0.; 3], [1.; 3])],"view":"front","hidden":"dash"})).unwrap();
        assert!(clipped["paths"].as_array().unwrap().iter().all(|p| p["hidden"] == false), "{clipped:?}");
    }
