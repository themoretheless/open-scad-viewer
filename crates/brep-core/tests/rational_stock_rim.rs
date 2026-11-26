//! Face 1 and its original directed rim extracted from the rational stock cut.
use brep_core::{Model, face_cut};
#[path = "support/closed_solid_policy.rs"]
mod admission;
use num_rational::BigRational as Q;
use nurbs_core::ss_intersection as ss;
use nurbs_core::surface::Surface;

#[test]
fn rational_stock_path_splits_original_directed_rim() {
    let model: Model =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/face.json")).unwrap();
    let saddle: Surface =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/saddle.json")).unwrap();
    let source = ss::FiberSources::new(&model.faces[0].surface, &saddle).unwrap();
    let limits = stock_limits();
    let owner = ss::discover_regular_ss_components(&source, limits).unwrap();
    let components = owner.proof();
    let boundary = components.components_reaching_boundary(ss::FiberAxis::FirstV, false);
    assert_eq!(boundary.len(), 1);
    let path = components
        .oriented_open_path(boundary[0], Default::default())
        .unwrap();
    let cut =
        face_cut::oriented_path_face_contours(&model, 0, &path, 0, Default::default()).unwrap();
    let ports = components.complete_simple_boundary_ports().unwrap();
    let interior = ports
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_empty())
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(interior.len(), 1);
    assert!(
        cut.interior_component_wire(
            &owner,
            boundary[0],
            limits.physical,
            Default::default(),
            Default::default(),
        )
        .is_err()
    );

    for id in interior {
        let (walk, wire) = cut
            .interior_component_wire(
                &owner,
                id,
                limits.physical,
                Default::default(),
                Default::default(),
            )
            .expect("bind the complete oval to its child face");
        wire.reverify().expect("replay original-root closure");
        // The oval is on the side of the original U-min edge (local edge 3).
        assert!(cut.rim().walks[walk].iter().any(|part| part.edge == 3));
        assert!(!cut.rim().walks[1 - walk].iter().any(|part| part.edge == 3));
    }
    assert!(
        cut.interior_component_walk(components, boundary[0])
            .is_err()
    );
    let stock: Model =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/stock.json")).unwrap();
    let solid = brep_core::closed_solid::qualify(stock, admission::policy())
        .unwrap()
        .into_solid()
        .unwrap();
    use face_cut::MixedFaceRegion::{InteriorCycle, OuterWalk};
    for (u, expected) in [
        (0.125, (OuterWalk(1), true)),
        (0.375, (InteriorCycle, false)),
        (0.625, (OuterWalk(1), true)),
        (0.875, (OuterWalk(0), false)),
    ] {
        assert_eq!(
            cut.classify_material_witness(
                components,
                &solid,
                [u, 0.5],
                &[[0., 0., 1.]],
                Default::default(),
                1e-8
            )
            .unwrap(),
            expected
        );
    }
    assert!(cut.witness_region(components, [0.5, 0.]).is_err());
    let labels = cut
        .classify_material_regions(
            components,
            &solid,
            &[[0., 0., 1.]],
            Default::default(),
            1e-8,
            64,
        )
        .unwrap();
    assert_eq!(
        labels.map(|w| (w.region, w.inside)),
        [
            (OuterWalk(0), false),
            (OuterWalk(1), true),
            (InteriorCycle, false)
        ]
    );
    assert!(
        cut.classify_material_regions(
            components,
            &solid,
            &[[0., 0., 1.]],
            Default::default(),
            1e-8,
            1
        )
        .is_err()
    );
    let split = cut.rim();
    let count = cut.path_edges().len();
    assert!(count > 1);
    assert!(cut.path_edges().windows(2).all(|edges| {
        edges[0]
            .end()
            .point()
            .same_selector(edges[1].start().point())
    }));
    for (walk, uses) in cut.contours().iter().enumerate() {
        assert_eq!(uses.len(), count + split.walks[walk].len());
        let chain = uses.iter().skip(split.walks[walk].len());
        for (i, usage) in chain.enumerate() {
            assert_eq!(
                *usage,
                face_cut::OrientedPathBoundaryUse::Path {
                    edge: if walk == 0 { count - 1 - i } else { i },
                    reversed: walk == 0,
                }
            );
        }
    }
    assert_eq!(split.ports.each_ref().map(|p| p.edge), [0, 2]);
    let half = Q::new(1.into(), 2.into());
    for port in &split.ports {
        assert!(port.edge_parameter[0] <= half && half <= port.edge_parameter[1]);
    }
    use face_cut::MixedRimNode::Port;
    for (i, walk) in split.walks.iter().enumerate() {
        assert_eq!(walk.len(), 3);
        for (j, fragment) in walk.iter().enumerate() {
            let [a, b] = split.fragment_edge_parameters(i, j).unwrap();
            assert!(if fragment.reversed {
                b[1] < a[0]
            } else {
                a[1] < b[0]
            });
        }
        assert_eq!(walk[0].ends[0], Port(i));
        assert_eq!(walk[2].ends[1], Port(1 - i));
        assert!(walk.windows(2).all(|w| w[0].ends[1] == w[1].ends[0]));
    }
    assert!(face_cut::partition_oriented_path_rim(&model, 0, &path, 1).is_err());
    let daughters = cut
        .into_daughter_faces(
            &owner,
            limits.physical,
            Default::default(),
            Default::default(),
            labels[2].uv,
        )
        .unwrap();
    assert!(daughters.faces[0].holes.is_empty() && daughters.faces[2].holes.is_empty());
    assert_eq!(daughters.faces[1].holes.len(), 1);
    let hole = &daughters.faces[1].holes[0];
    assert_eq!(hole.len(), daughters.oval.edges().len());
    assert_eq!(hole.len(), daughters.faces[2].outer.len());
    for (a, b) in hole.iter().zip(daughters.faces[2].outer.iter().rev()) {
        use face_cut::OrientedPathBoundaryUse::Oval;
        assert!(
            matches!((a,b), (Oval {edge:i,reversed:x}, Oval {edge:j,reversed:y}) if i==j && x!=y)
        );
    }
    let patch = face_cut::oriented_path_face_contours(&model, 0, &path, 0, Default::default())
        .unwrap()
        .into_mixed_patch(
            &owner,
            limits.physical,
            Default::default(),
            Default::default(),
            labels[2].uv,
        )
        .unwrap();
    let topology = patch.topology();
    assert_eq!(topology.faces.len(), 3);
    assert_eq!(topology.faces[1].holes.len(), 1);
    let hole = &topology.loops[topology.faces[1].holes[0]].coedges;
    let inner = &topology.loops[topology.faces[2].outer].coedges;
    assert_eq!(hole.len(), inner.len());
    assert!(
        hole.iter()
            .zip(inner.iter().rev())
            .all(|(a, b)| a.edge == b.edge && a.reversed != b.reversed)
    );
    assert!(topology.bodies.is_empty() && !topology.shells[0].closed);
    let full: Model =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/source.json")).unwrap();
    let original =
        face_cut::oriented_path_face_contours(&full, 1, &path, 0, Default::default()).unwrap();
    let neighbours = original.rim().neighbouring_rims(0).unwrap();
    assert_eq!(neighbours.len(), 4);
    let mut sizes = neighbours
        .iter()
        .map(|n| n.fragments.len())
        .collect::<Vec<_>>();
    sizes.sort_unstable();
    assert_eq!(sizes, [1, 1, 2, 2]);
    assert!(original.rim().neighbouring_rims(1).is_err());
    let opposing_face = solid
        .model()
        .faces
        .iter()
        .position(|f| f.surface == saddle)
        .unwrap();
    let (split, roles) = face_cut::subdivide_face_with_ss_material(
        &full,
        0,
        1,
        &solid,
        opposing_face,
        limits,
        &[[0., 0., 1.]],
        Default::default(),
        1e-8,
        64,
    )
    .unwrap();
    assert_eq!(
        roles.map(|(id, r)| (id, r.inside)),
        [
            (1, false),
            (full.faces.len(), true),
            (full.faces.len() + 1, false)
        ]
    );
    let t = split.topology();
    assert_eq!(t.bodies, full.bodies);
    assert_eq!(t.shells[1], full.shells[1]);
    assert_eq!(t.shells[0].faces.len(), full.shells[0].faces.len() + 2);
    let mut counts = std::collections::BTreeMap::new();
    for f in &t.shells[0].faces {
        let face = &t.faces[f.face];
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for c in &t.loops[wire].coedges {
                counts.entry(c.edge).or_insert([0usize; 2])
                    [usize::from(f.reversed ^ c.reversed)] += 1;
            }
        }
    }
    assert!(counts.values().all(|n| *n == [1, 1]));
}

fn stock_limits() -> ss::ClosedSSBuildLimits {
    ss::ClosedSSBuildLimits {
        max_charts: 192,
        max_repairs: 128,
        seed_steps: 32,
        proposal_rectangles: 250000,
        coverage: ss::CoverageLimits {
            max_cells: 65536,
            max_rectangles: 100000,
            max_depth: 32,
        },
        components: ss::MixedComponentDiscoveryLimits {
            max_bridges: 191,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn stock_walls_continue_the_section_through_the_original_rims() {
    let source: Model =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/source.json")).unwrap();
    let stock: Model =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/stock.json")).unwrap();
    for face in [2, 4, 5, 8, 10, 11] {
        let pair =
            ss::FiberSources::new(&source.faces[face].surface, &stock.faces[1].surface).unwrap();
        let owner = ss::discover_regular_ss_components(&pair, stock_limits())
            .unwrap_or_else(|e| panic!("wall {face}: {e:?}"));
        let components = owner.proof();
        let ports = components
            .complete_simple_boundary_ports()
            .expect("complete wall boundary");
        assert_eq!(ports.len(), 1, "wall {face}");
        assert_eq!(ports[0].len(), 2, "wall {face}");
        let path = components
            .oriented_open_path(0, Default::default())
            .unwrap();
        let contours =
            face_cut::oriented_path_face_contours(&source, face, &path, 0, Default::default())
                .unwrap();
        assert_ne!(contours.rim().ports[0].edge, contours.rim().ports[1].edge);
        let shell = source.shells.iter().position(|s| s.faces.iter().any(|u| u.face == face)).unwrap();
        let split = contours.subdivide_single_path_shell(shell, &owner)
            .unwrap_or_else(|e| panic!("wall subdivision {face}: {e:?}"));
        let t = split.topology();
        assert_eq!(t.bodies, source.bodies);
        assert_eq!(t.faces.len(), source.faces.len() + 1);
        let mut incidence = vec![[0usize; 2]; t.edges.len()];
        for s in &t.shells {
            assert!(s.closed);
            for f in &s.faces {
                let daughter = &t.faces[f.face];
                for w in std::iter::once(daughter.outer).chain(daughter.holes.iter().copied()) {
                    for c in &t.loops[w].coedges {
                        incidence[c.edge][usize::from(c.reversed ^ f.reversed)] += 1;
                    }
                }
            }
        }
        assert!(incidence.iter().all(|uses| *uses == [1, 1]), "wall {face}");
    }
    let touching =
        ss::FiberSources::new(&source.faces[7].surface, &stock.faces[1].surface).unwrap();
    let crossing = ss::discover_axial_conic_section(&touching)
        .unwrap()
        .unwrap();
    let nodes = crossing.crossings();
    let zero = Q::from_integer(0.into());
    let one = Q::from_integer(1.into());
    let half = Q::new(1.into(), 2.into());
    for arc in 0..2 {
        for j in 0..8 {
            let range = [j, j + 1].map(|n| Q::new(n.into(), 8.into()));
            let bounds = crossing.ellipse_arc_bounds(arc, range).unwrap().unwrap();
            for k in 0..=4 {
                let t = Q::new((4*j + k).into(), 32.into());
                let uv = crossing.ellipse_arc_station(arc, &t).unwrap();
                assert!((0..4).all(|i| bounds[i][0] <= uv[i] && uv[i] <= bounds[i][1]));
            }
        }
        assert_eq!(crossing.ellipse_arc_station(arc, &zero).unwrap(), nodes[0]);
        assert_eq!(crossing.ellipse_arc_station(arc, &one).unwrap(), nodes[1]);
        let p = crossing.ellipse_arc_station(arc, &half).unwrap();
        assert_eq!(
            crossing.gap_sign([p[0].clone(), p[1].clone()]).unwrap(),
            std::cmp::Ordering::Equal
        );
    }
    assert_ne!(
        crossing.ellipse_arc_station(0, &half).unwrap(),
        crossing.ellipse_arc_station(1, &half).unwrap()
    );
    for arc in 0..3 {
        let p = crossing.line_arc_station(arc, &half).unwrap();
        assert_eq!(p[0], half);
        assert_eq!(
            crossing.gap_sign([p[0].clone(), p[1].clone()]).unwrap(),
            std::cmp::Ordering::Equal
        );
    }
    use std::cmp::Ordering::{Greater, Less};
    for (u, side) in [(7, Less), (9, Greater)] {
        for (v, oval) in [(1, Greater), (8, Less)] {
            let uv = [Q::new(u.into(), 16.into()), Q::new(v.into(), 16.into())];
            assert_eq!(crossing.region_at(uv).unwrap(), (side, oval));
            let cell = [u, v].map(|coord| {
                let center = f64::from(coord) / 16.;
                [center - 1./256., center + 1./256.]
            });
            assert_eq!(crossing.rectangle_signs(cell).unwrap(), [Some(side), Some(oval)]);

        }
    }
    let on_line = crossing.rectangle_signs([[0.49, 0.51], [0.49, 0.51]]).unwrap();
    assert_eq!(on_line, [None, Some(Less)]);
    // A rectangle containing the whole oval has outside corners and an inside centre.
    assert_eq!(crossing.rectangle_signs([[0., 1.], [0., 1.]]).unwrap(), [None, None]);
    assert_eq!(nodes.len(), 2);
    for (node, v) in nodes.iter().zip([3, 13]) {
        assert_eq!(node[0], Q::new(1.into(), 2.into()));
        assert_eq!(node[1], Q::new(v.into(), 16.into()));
        assert_eq!(node[2], Q::new(3.into(), 4.into()));
        assert_eq!(
            node[3],
            (Q::from_integer(1.into()) + &node[1]) / Q::from_integer(3.into())
        );
    }
    for v in [3. / 16., 13. / 16.] {
        assert!(ss::certify_graph_crossing_node(&touching, [0.5, v]).unwrap());
    }
    assert!(!ss::certify_graph_crossing_node(&touching, [0.5, 0.5]).unwrap());
    assert!(!ss::certify_graph_crossing_node(&touching, [0.5, 0.]).unwrap());
    let mut policy = admission::policy();
    policy.geometry.boundary.contacts.cells_per_pair = 512;
    policy.geometry.boundary.spans = 10_000;
    let material = brep_core::closed_solid::qualify(source.clone(), policy)
        .unwrap().into_solid().expect("both source shells must qualify");
    let target = brep_core::closed_solid::qualify(stock.clone(), policy).unwrap().into_solid().unwrap();
    let candidates = face_cut::QualifiedTargetCut::candidate_target_faces(&material,&target).unwrap();
    assert_eq!(candidates,[1]);
    let reverse_candidates = face_cut::QualifiedTargetCut::candidate_target_faces(&target,&material).unwrap();
    assert!(reverse_candidates.len()>1);
    let pairs = face_cut::QualifiedTargetCut::candidate_face_pairs(&material,&target).unwrap();
    assert_eq!(pairs,reverse_candidates.iter().map(|&face| [face,1]).collect::<Vec<_>>());
    let reversed = face_cut::QualifiedTargetCut::candidate_face_pairs(&target,&material).unwrap();
    assert_eq!(reversed,pairs.iter().map(|&[a,b]| [b,a]).collect::<Vec<_>>());
    let cut = face_cut::QualifiedTargetCut::discover(&material, &target, candidates[0], stock_limits(),
        &[[0., 0., 1.], [1., 0., 0.]], Default::default()).unwrap();
    let layout = cut.layout();
    let rim_model = cut.subdivide_source_rims().unwrap();
    let shared = rim_model.topology();
    let joins: usize = layout.sections.iter().map(|s| s.section.rim_vertices.len()).sum();
    assert_eq!(joins, 8);
    assert_eq!(shared.vertices.len(), source.vertices.len() + joins);
    assert_eq!(shared.edges.len(), source.edges.len() + joins);
    assert_eq!(shared.shells, source.shells);
    assert_eq!(shared.bodies, source.bodies);
    let mut rim_incidence = vec![[0usize; 2]; shared.edges.len()];
    for shell in &shared.shells {
        for u in &shell.faces {
            let f = &shared.faces[u.face];
            for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for c in &shared.loops[w].coedges {
                    rim_incidence[c.edge][usize::from(c.reversed ^ u.reversed)] += 1;
                }
            }
        }
    }
    assert!(rim_incidence.iter().all(|uses| *uses == [1, 1]));
    let material_partition = cut.classify_partitions(&[[0.,0.,1.],[1.,0.,0.],[0.,1.,0.]], Default::default()).unwrap();
    let shared = material_partition.shared_vertices().unwrap();
    assert!(!shared.is_empty());
    let mut compound = false;
    for i in 0..material_partition.target().edges.len() {
        if let Some(chain) = material_partition.source_chain(i).unwrap() { compound |= chain.len()>1; }
    }
    assert!(compound);
    for (op,side) in [(Op::Union,Side::First),(Op::Intersection,Side::First),
        (Op::Difference,Side::First),(Op::Difference,Side::Second),(Op::Xor,Side::First)] {
        let sewn = material_partition.sew_shells(op,side).unwrap_or_else(|e|panic!("{op:?} {side:?}: {e:?}"));
        assert_eq!(sewn.len(), if matches!(op, Op::Xor) {2} else {1});
        eprintln!("{op:?} {side:?} shell sizes {:?}", sewn.iter()
            .map(|t| t.shells.iter().map(|s| s.faces.len()).collect::<Vec<_>>()).collect::<Vec<_>>());
        for t in sewn {
            assert!(!t.shells.is_empty());
            assert!(brep_topology::explorer::boundary_edges(&t).is_empty());
            assert!(t.shells.iter().all(|s| s.closed));
        }
    }
    let nested=material_partition.oriented_shells(Op::Union,Side::First).unwrap().pop().unwrap();
    eprintln!("union cavity roles {:?}",nested.cavity);
    assert_eq!(nested.topology.bodies.len(),1);
    let body=&nested.topology.bodies[0];
    assert_eq!(nested.cavity[body.outer_shell],Some(false));
    assert_eq!(body.inner_shells.len(),2);
    for &id in &body.inner_shells {
        assert_eq!(nested.topology.shells[id].faces.len(),2);
        assert_eq!(nested.cavity[id],Some(true));
    }
    let intersection = material_partition.oriented_shells(Op::Intersection,Side::First).unwrap().pop().unwrap();
    for (i,s) in intersection.topology.shells.iter().enumerate() {
        if s.faces.len()==2 {assert_eq!(intersection.cavity[i],Some(false));}
    }
    assert_eq!(intersection.topology.bodies.len(),3);
    assert_eq!(intersection.cavity,vec![Some(false);3]);
    for part in material_partition.oriented_shells(Op::Xor,Side::First).unwrap() {
        assert_eq!(part.topology.bodies.len(),part.topology.shells.len());
        assert!(part.cavity.iter().all(|&r| r==Some(false)));
    }
    let remainder = material_partition.oriented_shells(Op::Difference,Side::Second).unwrap().pop().unwrap();
    assert_eq!(remainder.cavity,[Some(false)]);
    assert_eq!(remainder.topology.bodies.len(),1);
    assert!(remainder.topology.bodies[0].inner_shells.is_empty());
    let volume = material_partition.reference_volume([64,48,128],24,
        &[[0.,0.,1.],[1.,0.,0.],[0.,1.,0.]],Default::default()).unwrap();
    for (op,side) in [(Op::Union,Side::First),(Op::Intersection,Side::First),
        (Op::Difference,Side::First),(Op::Difference,Side::Second),(Op::Xor,Side::First)] {
        let [lo,hi]=volume.bounds(op,side);
        let flux=material_partition.sewn_boundary_flux(op,side,2,0.,4).unwrap();
        let [a,b]=flux.signed_bounds.map(|x|Q::from_float(x).unwrap());
        assert!(a<=hi && lo<=b, "disjoint reference and shell flux: {op:?}");
        assert!(flux.interior_cells+flux.unresolved_cells>0);
        if matches!(op, Op::Intersection) {
            // On this fixed 4x4 grid, dropping the opposing trim widens the
            // certified interval past 6.5 and loses exterior exclusions.
            let [lower, upper] = flux.signed_bounds;
            assert!(upper - lower < 6.1, "opposing trim interval {lower}..{upper}");
            assert!(flux.interior_cells >= 2);
            let capped = material_partition.refine_sewn_boundary_flux(op, side, 2, 0., 0.01, 5).unwrap();
            assert_eq!(capped.divisions, 5);
            assert!(!capped.tolerance_met);
            let fixed = material_partition.sewn_boundary_flux(op, side, 2, 0., 16).unwrap();
            assert!(fixed.signed_bounds[0] > 0.);
            let fine = material_partition.refine_sewn_boundary_flux(op, side, 2, 0., 1., 64).unwrap();
            assert!(fine.tolerance_met, "flux at {}: {:?}", fine.divisions, fine.signed_bounds);
            let [left, right] = fine.signed_bounds;
            assert!(left > 0. && left <= right, "positive sewn volume [{left}, {right}]");
            assert!(left <= upper && lower <= right);
            let fine_interval = [left,right].map(|x| Q::from_float(x).unwrap());
            assert!(fine_interval[0] <= hi && lo <= fine_interval[1]);
            eprintln!("refined intersection flux [{left}, {right}] at {}", fine.divisions);
            let strict = material_partition.refine_sewn_boundary_flux(op, side, 2, 0., 0.01, 64).unwrap();
            let [lo64, hi64] = strict.signed_bounds;
            assert!(lo64 > 0. && lo64 <= hi64);
            assert!(hi64 - lo64 < 0.13);
            assert!(fine.divisions <= 16);
            let adaptive = material_partition.adaptive_sewn_boundary_flux(op, side, 2, 0., 4096).unwrap();
            let [l,r] = adaptive.signed_bounds;
            assert!(l <= hi64 && lo64 <= r && l <= r);
            let [adaptive_lo, adaptive_hi] = [l, r].map(|v| Q::from_float(v).unwrap());
            assert!(adaptive_lo <= hi && lo <= adaptive_hi);
            assert!(r-l < 0.035);
            let tighter = material_partition.adaptive_sewn_boundary_flux(op, side, 2, 0., 32768).unwrap();
            let [la,ra] = tighter.signed_bounds;
            assert!(la <= r && l <= ra && la <= ra);
            let [strict_lo, strict_hi] = [la, ra].map(|v| Q::from_float(v).unwrap());
            assert!(&strict_hi - &strict_lo <= Q::new(1.into(), 100.into()));
            assert!(strict_lo <= hi && lo <= strict_hi);
            eprintln!("adaptive 32768 intersection flux [{la}, {ra}]");
            eprintln!("adaptive intersection flux [{l}, {r}]");
            eprintln!("strict intersection flux [{lo64}, {hi64}] at {}", strict.divisions);

        }
        eprintln!("{op:?} {side:?} boundary flux {:?}, interior {}, unresolved {}",flux.signed_bounds,flux.interior_cells,flux.unresolved_cells);
        eprintln!("{op:?} {side:?} volume [{lo},{hi}]");
        assert!(lo > Q::from_integer(0.into()) && lo <= hi);
    }
    let stock_volume = Q::from_integer(120.into());
    let cut_volume = volume.bounds(Op::Intersection,Side::First);
    let stock_remains = volume.bounds(Op::Difference,Side::Second);
    assert!(&cut_volume[0]+&stock_remains[0] <= stock_volume);
    assert!(&cut_volume[1]+&stock_remains[1] >= stock_volume);
    let all = material_partition.source();
    let inside = material_partition.source_inside_target();
    assert_eq!(inside.len(), all.faces.len());
    assert!(inside.iter().any(|&v| v));
    assert!(!inside[0] && !inside[6]);
    // Independent oracle for this fixture: stock spans z = xy/8 - 10 to xy/8.
    let mut witnessed = std::collections::BTreeSet::new();
    for (i, f) in all.faces.iter().enumerate() {
        for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            for c in &all.loops[w].coedges {
                for &v in &all.edges[c.edge].vertices {
                    if let face_cut::source_partition::PartitionGeometry::Regular(
                        brep_core::mixed_root_model::MixedVertex::Rational([x,y,z])
                    ) = all.vertices[v].point {
                        assert!((-1.0..3.0).contains(&x) && (-1.0..2.0).contains(&y));
                        let roof = x*y/8.0;
                        assert!(z != roof && z != roof-10.0);
                        assert_eq!(inside[i], z < roof && z > roof-10.0, "source face {i} at vertex {v}");
                        witnessed.insert(i);
                    }
                }
            }
        }
    }
    assert!(witnessed.len() >= source.faces.len());
    let regular_cap: Vec<_> = all.faces.iter().enumerate().filter(|(_, f)| f.surface == source.faces[1].surface).collect();
    assert_eq!(regular_cap.len(), 3);
    for ((i, _), expected) in regular_cap.into_iter().zip([false,true,false]) {
        assert_eq!(inside[i], expected);
        witnessed.insert(i);
    }
    let target_labels = material_partition.target_inside_source();
    assert_eq!(&target_labels[..layout.crossing_parity.len()], &layout.crossing_parity);
    assert!(target_labels[layout.crossing_parity.len()..].iter().all(|v| !v));
    for (labels, a, b) in [(inside,0,1),(target_labels,1,0)] {
        let union = material_partition.selected(Op::Union, Side::First);
        let intersection = material_partition.selected(Op::Intersection, Side::First);
        let difference = material_partition.selected(Op::Difference, Side::First);
        let xor = material_partition.selected(Op::Xor, Side::First);
        assert_eq!(xor[a].len(), labels.len());
        for (face, &inside) in labels.iter().enumerate() {
            assert_eq!(union[a].iter().any(|u| u.face == face), !inside);
            assert_eq!(intersection[a].iter().any(|u| u.face == face), inside);
            assert_eq!(difference[a].iter().any(|u| u.face == face), inside == (b==0));
        }
    }
    assert_eq!(all.faces.len(), source.faces.len() + 11);
    assert_eq!(all.bodies, source.bodies);
    let mut all_incidence = vec![[0usize; 2]; all.edges.len()];
    for shell in &all.shells {
        assert!(shell.closed);
        for u in &shell.faces {
            let f = &all.faces[u.face];
            for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for c in &all.loops[w].coedges {
                    all_incidence[c.edge][usize::from(u.reversed ^ c.reversed)] += 1;
                }
            }
        }
    }
    assert!(all_incidence.iter().all(|uses| *uses == [1, 1]));
    use face_cut::source_partition::PartitionGeometry::Conic;
    let conic_edges: Vec<_> = all.edges.iter().enumerate()
        .filter(|(_, e)| matches!(e.curve, Conic {..})).collect();
    assert_eq!(conic_edges.len(), 5);
    let cap: Vec<_> = all.faces.iter().filter(|f| f.surface == source.faces[7].surface).collect();
    assert_eq!(cap.len(), 4);
    for f in cap {
        for c in &all.loops[f.outer].coedges {
            if let Conic { section, geometry: face_cut::CrossingProjection::Section {edge, support} } = &c.pcurve {
                assert_eq!((*edge, *support), (c.edge, 0));
                let Conic { section: world, .. } = &all.edges[*edge].curve else { panic!("missing conic world edge") };
                assert!(std::sync::Arc::ptr_eq(world, section));
            }
        }
    }
    let singular: Vec<_> = all.vertices.iter().enumerate().filter(|(_,v)| matches!(v.point, Conic {..})).collect();
    assert_eq!(singular.len(), 2);
    for (id, _) in singular {
        assert_eq!(all.edges.iter().filter(|e| e.vertices.contains(&id)).count(), 4);
    }
    let regular = cut.subdivide_regular_source_faces().unwrap();
    let regular = regular.topology();
    assert_eq!(regular.faces.len(), source.faces.len() + 8);
    assert_eq!(regular.bodies, source.bodies);
    assert_eq!(regular.faces.iter().filter(|f| !f.holes.is_empty()).count(), 1);
    let annulus = regular.faces.iter().find(|f| !f.holes.is_empty()).unwrap();
    assert_eq!(annulus.surface, source.faces[1].surface);
    assert_eq!(annulus.holes.len(), 1);
    let hole = &regular.loops[annulus.holes[0]].coedges;
    let disk = regular.faces.iter().find(|f| {
        let outer = &regular.loops[f.outer].coedges;
        outer.len() == hole.len() && outer.iter().zip(hole.iter().rev())
            .all(|(a, b)| a.edge == b.edge && a.reversed != b.reversed)
    }).expect("the oval's disk and hole must use the same directed geometry");
    assert_eq!(disk.surface, annulus.surface);
    assert!(disk.holes.is_empty());
    let mut incidence = vec![[0; 2]; regular.edges.len()];
    for shell in &regular.shells {
        for u in &shell.faces {
            let f = &regular.faces[u.face];
            for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for c in &regular.loops[w].coedges {
                    incidence[c.edge][usize::from(c.reversed ^ u.reversed)] += 1;
                }
            }
        }
    }
    assert!(incidence.iter().all(|n| *n == [1, 1]));
    let walls = cut.subdivide_source_walls().unwrap();
    let walls = walls.topology();
    assert_eq!(walls.faces.len(), source.faces.len() + 6);
    assert_eq!(walls.bodies, source.bodies);
    let mut counts = vec![[0usize; 2]; walls.edges.len()];
    for (shell, original) in walls.shells.iter().zip(&source.shells) {
        assert!(shell.closed);
        assert_eq!(shell.faces.len(), original.faces.len() + 3);
        for u in &shell.faces {
            let f = &walls.faces[u.face];
            for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for c in &walls.loops[w].coedges {
                    counts[c.edge][usize::from(u.reversed ^ c.reversed)] += 1;
                }
            }
        }
    }
    assert!(counts.iter().all(|n| *n == [1, 1]));
    // The incidence and loops stay identical when substituting a foreign
    // world arc. Storage must still reject its endpoint selectors.
    use brep_core::mixed_root_model::{MixedBrep, MixedEdge};
    let mut changed = walls.clone();
    let mut roots = walls.edges.iter().enumerate().filter(|(_, e)| matches!(e.curve, MixedEdge::Root(_)));
    let (i, a) = roots.next().unwrap();
    let (_, b) = roots.find(|(_, e)| e.vertices.iter().all(|v| !a.vertices.contains(v))).unwrap();
    changed.edges[i].curve = b.curve.clone();
    assert!(MixedBrep::from_topology(changed).is_err());
    use brep_core::closed_solid::{BooleanMaterialOp as Op, BooleanSourceSide as Side};
    let parent = stock.shells[0].faces.iter().find(|u| u.face == 1).unwrap();
    for (op, side, keep_even, keep_odd, flip_odd) in [
        (Op::Union, Side::Second, true, false, false),
        (Op::Intersection, Side::Second, false, true, false),
        (Op::Difference, Side::First, true, false, false),
        (Op::Difference, Side::Second, false, true, true),
        (Op::Xor, Side::Second, true, true, true),
    ] {
        let selected = cut.selected_faces(op, side);
        for (i, &odd) in layout.crossing_parity.iter().enumerate() {
            let want = if odd { keep_odd } else { keep_even };
            assert_eq!(selected.iter().find(|u| u.face == i).map(|u| u.reversed),
                want.then_some(parent.reversed ^ (odd && flip_odd)));
        }
    }
    let target_topology = &layout.topology;
    let whole = &layout.subdivided_target;
    assert_eq!(whole.bodies, stock.bodies);
    assert_eq!(whole.shells.len(), stock.shells.len());
    assert!(whole.shells[0].closed);
    assert_eq!(whole.shells[0].faces.len(), stock.shells[0].faces.len() + 5);
    let mut shell_incidence = vec![[0usize; 2]; whole.edges.len()];
    for u in &whole.shells[0].faces {
        let f = &whole.faces[u.face];
        for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            for c in &whole.loops[w].coedges {
                shell_incidence[c.edge][usize::from(c.reversed ^ u.reversed)] += 1;
            }
        }
    }
    assert!(shell_incidence.iter().all(|n| *n == [1, 1]));
    assert_eq!(target_topology.faces.len(), 6);
    assert_eq!(layout.crossing_parity.iter().filter(|&&odd| odd).count(), 3);
    assert!(!layout.crossing_parity[0]);
    for (i, f) in target_topology.faces.iter().enumerate() {
        if f.holes.len() == 1 {
            assert!(layout.crossing_parity[i]);
        }
    }
    assert_eq!(target_topology.faces[0].holes.len(), 2);
    assert_eq!(
        target_topology
            .faces
            .iter()
            .filter(|f| f.holes.len() == 1)
            .count(),
        1
    );
    let mut target_uses = vec![[0usize; 2]; target_topology.edges.len()];
    for f in &target_topology.faces {
        for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            for c in &target_topology.loops[wire].coedges {
                target_uses[c.edge][usize::from(c.reversed)] += 1;
            }
        }
    }
    for (e, uses) in target_topology.edges.iter().zip(target_uses) {
        match e.curve {
            face_cut::TargetEdge::Section { .. } => assert_eq!(uses, [1, 1]),
            face_cut::TargetEdge::Original { .. } => assert_eq!(uses.iter().sum::<usize>(), 1),
        }
    }
    assert_eq!(layout.sections.len(), 2);
    let witness = layout.exterior_witness_uv.as_ref().unwrap();
    assert!(layout.sections.iter().all(|section| witness[0] < section.uv_bounds[0][0]));
    assert!(layout.sections[0].uv_bounds[0][1] < layout.sections[1].uv_bounds[0][0]);
    for (shell, placed) in layout.sections.iter().enumerate() {
        assert_eq!(placed.source_shell, shell);
        let section = &placed.section;
        assert_eq!(placed.holes.len(), usize::from(shell == 0));
        assert_eq!(placed.network.walks[placed.exterior].len(), [4, 6][shell]);
        let mut endpoints = std::collections::BTreeMap::new();
        for path in &section.paths {
            for (edge, bounds) in path.rim_edges.iter().zip(&path.rim_parameters) {
                let common = &section.rim_vertices[edge];
                assert!(bounds[0] <= common[0] && common[0] <= common[1] && common[1] <= bounds[1]);
                *endpoints.entry(*edge).or_insert(0) += 1;
            }
        }
        assert_eq!(endpoints.len(), section.rim_vertices.len());
        assert!(endpoints.values().all(|&count| count == 2));
        let network = section.opposite_boundary_walks().unwrap();
        assert_eq!(network.walks.len(), 4);
        let mut incidence = vec![[0usize; 2]; network.edges.len()];
        for w in &network.walks {
            for (a, b) in w.iter().zip(w.iter().cycle().skip(1)) {
                assert_eq!(
                    network.edges[a.edge].ends[usize::from(!a.reversed)],
                    network.edges[b.edge].ends[usize::from(b.reversed)]
                );
                incidence[a.edge][usize::from(a.reversed)] += 1;
            }
        }
        assert!(incidence.iter().all(|u| *u == [1, 1]));
        if shell == 1 {
            let mut lengths: Vec<_> = network.walks.iter().map(Vec::len).collect();
            lengths.sort_unstable();
            assert_eq!(lengths, [2, 2, 6, 6]);
        }
        assert_eq!(section.crossing_patches.len(), shell);
        if let Some((id, patch)) = section.crossing_patches.first() {
            assert_eq!(*id, 7);
            let lobes = section.opposite_conic_faces(*id).unwrap();
            let target_faces = &lobes.topology;
            assert_eq!(target_faces.faces.len(), 2);
            assert!(
                target_faces
                    .faces
                    .iter()
                    .all(|f| f.surface == stock.faces[1].surface)
            );
            let mid = lobes.source_edges.iter().position(|&id| id == 1).unwrap();
            let mut directions = Vec::new();
            for wire in &target_faces.loops {
                for c in &wire.coedges {
                    assert!(
                        matches!(c.pcurve,face_cut::CrossingProjection::Section{edge,support:1} if edge==c.edge)
                    );
                    if c.edge == mid {
                        directions.push(c.reversed);
                    }
                }
            }
            directions.sort();
            assert_eq!(directions, [false, true]);
            let target = brep_core::closed_solid::qualify(stock.clone(), admission::policy())
                .unwrap()
                .into_solid()
                .unwrap();
            let labels = patch
                .material_regions(
                    &source,
                    &target,
                    &[[0., 0., 1.]],
                    Default::default(),
                    1e-8,
                    256,
                )
                .unwrap();
            assert_eq!(labels.iter().filter(|(_, inside)| *inside).count(), 2);
            let cap_ids: Vec<_> = all.faces.iter().enumerate().filter_map(|(i,f)| (f.surface == source.faces[*id].surface).then_some(i)).collect();
            assert_eq!(cap_ids.len(), labels.len());
            for (i, (uv, inside)) in labels.into_iter().enumerate() {
                assert_eq!(material_partition.source_inside_target()[cap_ids[i]], inside);
                witnessed.insert(cap_ids[i]);
                assert_eq!(
                    patch.section.region_at(uv.clone()).unwrap(),
                    patch.regions[i]
                );
                assert_eq!(
                    inside,
                    patch.section.gap_sign(uv).unwrap() == std::cmp::Ordering::Greater
                );
            }
            let whole = patch.subdivided_source();
            assert_eq!(whole.bodies, source.bodies);
            assert_eq!(
                whole.shells[1].faces.len(),
                source.shells[1].faces.len() + 3
            );
            let mut incidence = std::collections::BTreeMap::new();
            for use_ in &whole.shells[1].faces {
                let f = &whole.faces[use_.face];
                for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                    for c in &whole.loops[w].coedges {
                        incidence.entry(c.edge).or_insert([0usize; 2])
                            [usize::from(use_.reversed ^ c.reversed)] += 1;
                    }
                }
            }
            assert!(incidence.values().all(|n| *n == [1, 1]));
            let t = &patch.topology;
            assert_eq!(t.faces.len(), 4);
            let mut uses = [[0usize; 2]; 5];
            for wire in &t.loops {
                for c in &wire.coedges {
                    if c.edge < 5 {
                        uses[c.edge][usize::from(c.reversed)] += 1;
                    }
                }
            }
            assert_eq!(uses, [[1, 1]; 5]);
            assert_eq!(
                patch
                    .regions
                    .into_iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                4
            );
            for v in [1, 2] {
                assert_eq!(
                    t.edges.iter().filter(|e| e.vertices.contains(&v)).count(),
                    4
                );
            }
        }
        assert_eq!(section.paths.len(), 4);
        assert_eq!(section.interior_wires.len(), usize::from(shell == 0));
        assert_eq!(
            section
                .paths
                .iter()
                .filter(|p| matches!(p.path, face_cut::ShellPathGeometry::CrossingEllipse(_)))
                .count(),
            shell
        );
        assert_eq!(section.cycles.len(), 1);
        assert_eq!(section.cycles[0].len(), 4);
        for (a, b) in section.cycles[0]
            .iter()
            .zip(section.cycles[0].iter().cycle().skip(1))
        {
            assert_eq!(
                section.paths[a.0].rim_edges[usize::from(!a.1)],
                section.paths[b.0].rim_edges[usize::from(b.1)]
            );
        }
    }
    assert_eq!(witnessed.len(), all.faces.len());
}

#[test]
fn section_candidates_cover_the_six_edges_of_an_overlapping_box_corner() {
    use brep_core::closed_solid::qualify;
    let box_at = |low: f64| {
        let model = brep_core::cuboid([low; 3], [low + 2.; 3]).unwrap();
        qualify(model, admission::policy()).unwrap().into_solid().unwrap()
    };
    let (first, second) = (box_at(0.), box_at(1.));
    let plane = |surface: &Surface, coordinate| {
        (0..3).find(|&axis| surface.control_points.iter().flatten().all(|p| p[axis] == coordinate))
    };
    let pairs = face_cut::QualifiedTargetCut::candidate_face_pairs(&first, &second).unwrap();
    let mut axes = Vec::new();
    for [a, b] in pairs {
        axes.push((
            plane(&first.model().faces[a].surface, 2.).unwrap(),
            plane(&second.model().faces[b].surface, 1.).unwrap(),
        ));
    }
    axes.sort_unstable();
    assert_eq!(axes, [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)]);
    assert!(face_cut::QualifiedTargetCut::candidate_face_pairs(&first, &box_at(3.)).unwrap().is_empty());
}
