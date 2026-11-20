//! Fresh whole-boundary diagnostics of a saved model, with explicit coverage.
#[path = "support/graph_rail_bound.rs"]
mod graph_rail_bound;
#[path = "support/owned_endpoint.rs"]
mod owned_endpoint;
#[path = "support/trim_graph_separation.rs"]
mod trim_graph_separation;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("Need qualification directory")?,
    );
    let source = std::fs::read_to_string(root.join("model.json"))?;
    let model: brep_core::Model = value_codec::from_str(&source)?;
    model.validate()?;
    if std::env::args().nth(2).as_deref() == Some("--trim-graph-slopes") {
        let mut rows = Vec::new();
        for (index, face) in model.faces.iter().enumerate() {
            let uses = &model.loops[face.outer].coedges;
            if uses.len() < 8 || uses.iter().any(|c| c.trim().is_some()) { continue; }
            let chain = &uses[1..uses.len()-6];
            let curves: Vec<_> = chain.iter().map(|c| &c.pcurve).collect();
            if let Some(slope) = brep_core::self_intersection::projected_strip::trim_graph_slope(&face.surface, &curves) {
                let mut panels = Vec::new();
                for c in chain {
                    for (panel,other) in model.faces.iter().enumerate().filter(|(f,_)| *f!=index) {
                        for co in model.loops[other.outer].coedges.iter().filter(|co| co.edge==c.edge && co.trim().is_none()) {
                            let pc=&co.pcurve;
                            if pc.degree!=1 || pc.control_points.len()!=2 {continue;}
                            for (axis,knots) in [&other.surface.knots_u,&other.surface.knots_v].into_iter().enumerate() {
                                let t=pc.control_points[0][axis];
                                if t!=pc.control_points[1][axis] || (t!=knots[0] && t!=*knots.last().unwrap()) {continue;}
                                let sign=face.surface.control_points[0][1][1].signum() as i8;
                                if let Some(ratio)=brep_core::self_intersection::projected_strip::rail_excursion_ratio(
                                    &other.surface,axis,t!=knots[0],sign,&slope) {
                                    let ends=brep_core::self_intersection::projected_strip::retained_graph_ends(&model,index,panel,c.edge);
                                    let s=&other.surface;
                                    let moving=1-axis;
                                    let clock=[&s.knots_u,&s.knots_v][moving];
                                    let (a,b)=(pc.control_points[0][moving],pc.control_points[1][moving]);
                                    if a.min(b)!=clock[0] || a.max(b)!=*clock.last().unwrap() || pc.weights[0]!=pc.weights[1] {continue;}
                                    let far=t!=knots[0];
                                    let points=if axis==0 {s.control_points[if far {s.control_points.len()-1} else {0}].clone()}
                                        else {s.control_points.iter().map(|r| r[if far {r.len()-1} else {0}].clone()).collect()};
                                    let weights=if axis==0 {s.weights[if far {s.weights.len()-1} else {0}].clone()}
                                        else {s.weights.iter().map(|r| r[if far {r.len()-1} else {0}]).collect()};
                                    let rail=nurbs_core::curve::Curve {degree:[s.degree_u,s.degree_v][moving],knots:clock.clone(),
                                        control_points:points,weights,periodic:false};
                                    let xy=graph_rail_bound::projected_errors(&rail,(b<a)^(c.reversed!=co.reversed),
                                        &c.pcurve,&face.surface.weights[0],sign as f64);
                                    let world=graph_rail_bound::boundary_upper(&model.edges[c.edge].curve,pc,s,co.reversed);
                                    let tube=ends.as_ref().and_then(|_| {
                                        let [dx,dy]=xy.as_ref()?;
                                        Some(num_rational::BigRational::from_float(world?)? + &ratio*(dy+&slope*dx))
                                    });
                                    panels.push(value_codec::json!({"face":panel,"edge":c.edge,"terminalCarriers":ends,"closedContactUpperMm":tube.map(|q| q.to_string()),"projectedErrorsMm":xy.map(|v| v.map(|q| q.to_string())),"excursionRatio":ratio.to_string()}));
                                }
                            }
                        }
                    }
                }
                rows.push(value_codec::json!({"face":index,"edges":chain.iter().map(|c| c.edge).collect::<Vec<_>>(),
                    "worldSlopeUpper":slope.to_string(),"panels":panels}));
            }
        }
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(source.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
        let report = value_codec::json!({"modelSha256":digest,"graphs":rows});
        std::fs::write(root.join("trim-graph-slopes.json"), value_codec::to_string_pretty(&report)?)?;
        return Ok(());
    }
    if std::env::args().nth(2).as_deref()==Some("--opposed-supports") {
        let mut contacts=Vec::new();
        for a in 0..model.faces.len() {
            for b in a+1..model.faces.len() {
                if let Some(edges)=trim_graph_separation::opposed_support_edges(&model,a,b) {
                    contacts.push(value_codec::json!({"faces":[a,b],"exactOwnedEdges":edges}));
                }
            }
        }
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(source.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
        let report = value_codec::json!({"modelSha256":digest,"contacts":contacts});
        std::fs::write(root.join("opposed-supports.json"), value_codec::to_string_pretty(&report)?)?;
        return Ok(());
    }
    if std::env::args().nth(2).as_deref() == Some("--pair-ledger") {
        use sha2::{Digest, Sha256};
        let r = brep_core::self_intersection::inspect_qualified(
            &model, 1e-8, 1024, brep_core::face_contacts::Limits {
                pairs: 10000, cells: 100000, domain_cells: 1000000,
                cells_per_pair: 1000, domain_cells_per_pair: 10000,
            }, 1000000,
        )?;
        let rows = r.pairs.pairs.iter().map(|p| value_codec::json!({
            "faces":p.faces, "reason":p.reason, "exactVertex":r.exact_vertices.iter().any(|v|v.faces==p.faces),
            "disjoint":p.hull_disjoint || p.result.as_ref().is_some_and(|v|v.absence_proven),
            "boundary":p.boundary.is_some(),
        })).collect::<Vec<_>>();
        let localized=r.localized.iter().map(|p| value_codec::json!({
            "faces":p.faces,"edges":p.owned_edges,"upperMm":p.distance_upper_mm,
        })).collect::<Vec<_>>();
        let digest=Sha256::digest(source.as_bytes()).iter().map(|b|format!("{b:02x}")).collect::<String>();
        let report=value_codec::json!({"modelSha256":digest,"allFacesInjective":r.faces.all_faces_injective,
            "totalPairs":r.pairs.total_pairs,"nextPair":r.pairs.next_pair,"pairs":rows,"localized":localized,
            "interiorContacts":r.interior_contacts,"unresolvedAfterFallback":r.unresolved,
            "toleranceContactLocalityProven":r.tolerance_contact_locality_proven,"absenceProven":r.absence_proven});
        std::fs::write(root.join("pair-ledger.json"),value_codec::to_string_pretty(&report)?)?;
        return Ok(());
    }
    if std::env::args().nth(2).as_deref() == Some("--owned-projected-contacts") {
        use sha2::{Digest, Sha256};
        let mut pairs = Vec::new();
        let mut localized = Vec::new();
        for support in 0..model.faces.len() {
            for (panel, face) in model.faces.iter().enumerate() {
                let Some(edges) = trim_graph_separation::contact_carriers(&model, support, panel) else {
                    continue;
                };
                let rail = edges[0];
                let uses = &model.loops[face.outer].coedges;
                let Some(co) = uses.iter().find(|co| co.edge == rail) else { continue };
                let upper = graph_rail_bound::boundary_upper(
                    &model.edges[rail].curve, &co.pcurve, &face.surface, co.reversed,
                );
                if upper == Some(0.) {
                    pairs.push(value_codec::json!({"faces":[support,panel],"ownedEdges":edges}));
                } else {
                    // Contact carriers include the closed end slices. For the longitudinal
                    // rail, bound every panel point's distance to the owned 3D edge.
                    let proof = nurbs_core::surface_g2_pcurves::verify_positions(
                        &model.edges[rail].curve, [&co.pcurve; 2], [&face.surface; 2],
                        [co.reversed; 2], model.tolerance_mm, 100_000, 1_000_000,
                    )?;
                    if let Some(bound) = proof.upper.filter(|_| proof.proven) {
                        localized.push(value_codec::json!({"faces":[support,panel],"ownedEdges":edges,"upperMm":bound}));
                    }
                }
            }
        }
        let digest = Sha256::digest(source.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
        let report = value_codec::json!({"modelSha256":digest,"pairs":pairs,"localized":localized});
        std::fs::write(root.join("owned-projected-contacts.json"), value_codec::to_string_pretty(&report)?)?;
        return Ok(());
    }
    if std::env::args().nth(2).as_deref()==Some("--projected-interiors") {
        let mut pairs=Vec::new();
        for support in 0..model.faces.len() {
            for panel in 0..model.faces.len() {
                if let Some(edge)=trim_graph_separation::separated(&model,support,panel) {
                    let carriers=trim_graph_separation::contact_carriers(&model,support,panel);
                    pairs.push(value_codec::json!({"support":support,"panel":panel,"edge":edge,"contactCarrierEdges":carriers}));
                }
            }
        }
        std::fs::write(root.join("native-projected-interiors.json"),value_codec::to_string_pretty(&pairs)?)?;
        return Ok(());
    }
    let boundary_only = std::env::args().nth(2).as_deref() == Some("--natural-boundaries");
    let mut rail_bounds=Vec::new();
    for (face,f) in model.faces.iter().enumerate() {
        for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            for c in &model.loops[wire].coedges {
                if c.trim().is_some() { continue; }
                let owned = &model.edges[c.edge].curve;
                if let Some(bound) = graph_rail_bound::boundary_upper(owned,&c.pcurve,&f.surface,c.reversed)
                    .or_else(|| if boundary_only { None } else { graph_rail_bound::upper(owned,&c.pcurve,&f.surface,c.reversed) }) {
                    rail_bounds.push(value_codec::json!({"face":face,"edge":c.edge,"upperMm":bound,"within":bound<=model.tolerance_mm}));
                }
            }
        }
    }
    if boundary_only {
        std::fs::write(root.join("natural-boundary-lifts.json"), value_codec::to_string_pretty(&rail_bounds)?)?;
        return Ok(());
    }
    let agreement = brep_core::boundary_agreement::verify_exact(&model, 1_000_000)?;
    let edge_uses = agreement.uses.iter().map(|u| value_codec::json!({
        "face": u.face, "edge": u.edge, "wire": u.wire, "coedge": u.coedge,
        "identity": u.decision.as_ref().map(|d| format!("{:?}", d.outcome)),
        "pointWitness": u.point_witness.as_ref().map(|w| value_codec::json!({
            "parameter": w.normalized_parameter, "equality": format!("{:?}", w.result.point_equality)
        }))
    })).collect::<Vec<_>>();
    let r = brep_core::self_intersection::inspect_qualified(
        &model,
        1e-8,
        1024,
        brep_core::face_contacts::Limits {
            pairs: 10000,
            cells: 100000,
            domain_cells: 1000000,
            cells_per_pair: 1000,
            domain_cells_per_pair: 10000,
        },
        1000000,
    )?;
    let face_status=r.faces.faces.iter().map(|f|value_codec::json!({"face":f.face,"contraction":f.result.as_ref().is_some_and(|r|r.proven),"linear":f.linear.as_ref().is_some_and(|r|r.certified)})).collect::<Vec<_>>();
    let pair_status=r.pairs.pairs.iter().map(|p|value_codec::json!({"faces":p.faces,"reason":p.reason,"hullDisjoint":p.hull_disjoint,"sharedBoundary":p.boundary.is_some()})).collect::<Vec<_>>();
    let localized=r.localized.iter().map(|p|value_codec::json!({"faces":p.faces,"edges":p.owned_edges,"vertex":p.owned_vertex,"distanceUpperMm":p.distance_upper_mm})).collect::<Vec<_>>();
    let vertices = r
        .exact_vertices
        .iter()
        .map(|p| value_codec::json!({"faces":p.faces,"vertex":p.vertex}))
        .collect::<Vec<_>>();
    let covered_pairs = r.pairs.pairs.len() + r.pairs.grouped_pairs;
    let unchecked_pairs = r.pairs.total_pairs.checked_sub(covered_pairs)
        .ok_or("Face-pair coverage exceeds the number of possible pairs")?;
    let mut separated_interiors = Vec::new();
    for &[a, b] in &r.unresolved {
        for (support, strip) in [(a, b), (b, a)] {
            if let Some(edge) = trim_graph_separation::separated(&model,support,strip).or_else(||brep_core::self_intersection::projected_strip::open_slab(&model,support,strip)) {
                separated_interiors.push(value_codec::json!({
                    "supportFace": support, "stripFace": strip, "edge": edge,
                    "scope": "open x slab only"
                }));
            }
        }
    }
    let endpoints = owned_endpoint::audit(&model);
    let report = value_codec::json!({"ownedEndpoints":endpoints,"separatedProjectedInteriors":separated_interiors,"polynomialRailBounds":rail_bounds,"edgeUses":edge_uses,"allEdgesAgree":agreement.all_equal,"exactCounterexample":agreement.has_exact_counterexample(),"agreementWork":agreement.work,"allFacesInjective":r.faces.all_faces_injective,"initialAllPairsClassified":r.pairs.all_pairs_classified,"totalPairs":r.pairs.total_pairs,"individuallyInspectedPairs":r.pairs.pairs.len(),"groupedDisjointPairs":r.pairs.grouped_pairs,"uncheckedPairs":unchecked_pairs,"nextPair":r.pairs.next_pair,"spans":r.faces.spans,"cells":r.cells,"domainCells":r.domain_cells,"additionalExactWork":r.fallback_exact_work,"faces":face_status,"pairs":pair_status,"exactVertexContacts":vertices,"localized":localized,"unresolved":r.unresolved,"interiorContacts":r.interior_contacts,"absenceProven":r.absence_proven,"toleranceContactLocalityProven":r.tolerance_contact_locality_proven,"thicknessClaim":false});
    std::fs::write(
        root.join("qualified-diagnostics.json"),
        value_codec::to_string_pretty(&report)?,
    )?;
    println!("{}", value_codec::to_string_pretty(&report)?);
    Ok(())
}
