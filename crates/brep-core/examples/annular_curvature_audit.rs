//! Interval face curvature and exact full-edge G2 audits for a saved B-rep.
#[path = "annular_curvature_audit/chart.rs"]
mod chart;
use std::collections::BTreeSet;

use brep_core::{
    Model,
    analytic::g2_annular,
    boundary_embedding, face_contacts,
    face_curvature::{Decision, Limits, inspect, inspect_natural_support},
    region_replacement::{
        inspect_circular_rim_g2_rooted_closure, prepare_circular_rim_g2, rim_line_contact,
        sew_circular_rim_g2_with_active_candidate,
    },
    sweep_cap_contacts,
    sweep_smoothness::inspect_profile,
    volume_validity,
};

fn embedding(model: &Model, dimensions: [f64; 7]) -> Result<(), Box<dyn std::error::Error>> {
    let [outer, inner, height, a, b, c, d] = dimensions;
    let source = g2_annular::cylinder_with_transitions(
        outer,
        inner,
        height,
        [a, b, c, d],
        model.tolerance_mm,
    )?;
    let proposals = source.projection_hints();
    let report = volume_validity::inspect_sweep_with_projections(
        model,
        1e-8,
        volume_validity::Limits {
            boundary: boundary_embedding::Limits {
                exact_work: 1_000_000,
                trim_pairs: 10_000,
                trim_cells: 100_000,
                trim_domain_cells: 1_000_000,
                spans: 1024,
                contacts: face_contacts::Limits {
                    pairs: 10_000,
                    cells: 100_000,
                    domain_cells: 1_000_000,
                    cells_per_pair: 1000,
                    domain_cells_per_pair: 10_000,
                },
            },
            nesting_pairs: 100,
            nesting_cells: 100_000,
            nesting_domain_cells: 1_000_000,
            orientation_cells: 100_000,
            orientation_domain_cells: 1_000_000,
            orientation_spans: 100,
        },
        100_000,
        &[],
        sweep_cap_contacts::Budgets {
            max_walls: 1024,
            max_exact_work: 1_000_000,
            max_chart_cells: 1000,
            max_trim_pairs: 10_000,
            max_trim_cells: 100_000,
            max_trim_domain_cells: 1_000_000,
        },
        &proposals,
    )?;
    let intersections = &report.boundary.intersections;
    let pairs = &intersections.pairs;
    println!(
        "volume_proven={} boundary_proven={} no_self_intersections={} injective_faces={} pair_count={} all_pairs_classified={} next_pair={:?}",
        report.proven,
        report.boundary.proven,
        intersections.absence_proven,
        intersections.faces.all_faces_injective,
        pairs.total_pairs,
        pairs.all_pairs_classified,
        pairs.next_pair,
    );
    if !report.proven {
        return Err("Global material and boundary validity was not certified".into());
    }
    Ok(())
}

fn inspect_nonincident_contacts(model: &Model) -> Result<(), Box<dyn std::error::Error>> {
    use brep_core::face_domain::FaceDomain;
    use nurbs_core::{
        surface_contact_search::{self, DomainClassification, DomainClassifier},
        trim_domain::Location,
    };

    // The interval-authored faces can have algebraic joins. Use their
    // complete support as a conservative superset until those joins have
    // a trim classifier. Unrestricted coedges retain their original clocks.
    struct Domain(Option<FaceDomain>);
    impl DomainClassifier for Domain {
        fn classify_domain(
            &self,
            rectangle: [[f64; 2]; 2],
            max_cells: usize,
        ) -> nurbs_core::Result<DomainClassification> {
            let (location, cells) = match &self.0 {
                Some(domain) => {
                    let result = domain.classify(rectangle, max_cells)?;
                    (result.location, result.cells)
                }
                None => (Location::Inside, 0),
            };
            Ok(DomainClassification { location, cells })
        }
    }

    let mut vertices = Vec::new();
    let mut domains = Vec::new();
    for (index, face) in model.faces.iter().enumerate() {
        let coedges = || {
            std::iter::once(face.outer)
                .chain(face.holes.iter().copied())
                .flat_map(|wire| &model.loops[wire].coedges)
        };
        vertices.push(coedges().flat_map(|c| model.edges[c.edge].vertices).collect::<BTreeSet<_>>());
        let mut exact_numeric = coedges().all(|c| c.trim().is_none());
        if exact_numeric {
            for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                let curves: Vec<_> = model.loops[wire].coedges.iter().map(|c| c.pcurve.clone()).collect();
                exact_numeric &= nurbs_core::trim_domain::exact_loop_joins(&curves)? == Some(true);
            }
        }
        domains.push(Domain(if exact_numeric {
            Some(FaceDomain::new(model, index, 1e-8)?)
        } else {
            None
        }));
    }

    let mut checked = 0;
    let mut excluded = 0;
    for a in 0..model.faces.len() {
        for b in a + 1..model.faces.len() {
            if !vertices[a].is_disjoint(&vertices[b]) {
                continue;
            }
            let surfaces = [&model.faces[a].surface, &model.faces[b].surface];
            if surface_contact_search::search(surfaces[0], surfaces[1], 128)?.absence_proven {
                continue;
            }
            checked += 1;
            let result = surface_contact_search::search_domains(
                surfaces[0], surfaces[1], [&domains[a], &domains[b]], 4096, 200_000,
            )?;
            excluded += usize::from(result.absence_proven);
            println!(
                "pair={a},{b} disjoint={} numeric_trims={:?} cells={} remaining={}",
                result.absence_proven,
                [domains[a].0.is_some(), domains[b].0.is_some()],
                result.cells,
                result.unresolved.len(),
            );
        }
    }
    println!("nonincident_support_candidates={checked} proven_disjoint={excluded}");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "Usage: annular_curvature_audit MODEL.json (--body-roof-chart | --roof-chart REFERENCE.json PLACEMENT.json | --g2 | --g2-faces FACES | --g2-edges EDGES | --g2-span-edges EDGES [CELLS_PER_RANGE [RANGES]] | --support-contacts | --nonincident-contacts | --full-edge-contacts | --rooted-planar-contacts EDGES SETBACK ACTIVE.json [RANGES [CELLS_PER_RANGE]] | --edge-lifts | --edge-lift-costs | --active-trims | --segment-contacts X Y Z DX DY DZ | --shell-orientation X Y Z DX DY DZ | --rooted-seam-progress EDGES SETBACK RANGES CELLS | --rooted-winding EDGES SETBACK | --rooted-volume EDGES SETBACK X Y Z DX DY DZ | (--rooted-chord | --rooted-wall | --rooted-application) EDGES SETBACK X Y Z DX DY DZ A B C DA DB DC [WALL_TARGET_MM] | CAP [FACE] | --support-curvature CAP [FACE] | --embedding OUTER INNER HEIGHT A B C D | --prepare-rim EDGES SETBACK | --sew-rim EDGES SETBACK OUTPUT)";
    let path = args.next().ok_or(usage)?;
    let operation = args.next().ok_or(usage)?;
    if operation == "--generate-quintic" {
        let values = args.map(|arg| arg.parse()).collect::<Result<Vec<f64>, _>>()?;
        let [outer, inner, height, r0, r1, entry, middle, exit] = values[..] else {
            return Err("Expected outer inner height r0 r1 entry middle exit".into());
        };
        let body = brep_core::circular_blend::partial_annular_quintic_arc(
            outer, inner, height, [r0, r1], [entry, middle, exit], 1e-7,
        )?;
        std::fs::write(path, value_codec::to_string(&body)?)?;
        return Ok(());
    }
    let model: Model = value_codec::from_str(&std::fs::read_to_string(path)?)?;
    if operation == "--body-roof-chart" { return chart::run_from_body(&model); }
    if operation == "--roof-chart" {
        let reference = value_codec::from_str(&std::fs::read_to_string(args.next().ok_or(usage)?)?)?;
        let values: Vec<Vec<f64>> = value_codec::from_str(&std::fs::read_to_string(args.next().ok_or(usage)?)?)?;
        if values.len() != 4 || values.iter().any(|row| row.len() != 4) {
            return Err("Expected a 4x4 placement".into());
        }
        return chart::run(&model, &reference, std::array::from_fn(|i| std::array::from_fn(|j| values[i][j])));
    }
    if operation == "--rooted-seam-progress" {
        let edges = args.next().ok_or(usage)?.split(',').map(str::parse).collect::<Result<Vec<_>, _>>()?;
        let setback = args.next().ok_or(usage)?.parse()?;
        let ranges = args.next().ok_or(usage)?.parse()?;
        let cells = args.next().ok_or(usage)?.parse()?;
        if args.next().is_some() { return Err(usage.into()); }
        let (_, rooted) = sew_circular_rim_g2_with_active_candidate(&model, &edges, setback)?;
        let rooted = rooted.ok_or("No rooted candidate was produced")?;
        let mut audit = rooted.begin_seam_check(ranges, cells)?;
        while let Some((edge, range)) = audit.resume_at() {
            audit.advance()?;
            println!("edge={edge} range={range} completed={}", audit.completed_seams());
        }
        let report = audit.finish()?;
        println!("total={} within={} flat={} unresolved={:?}",
            report.seam_count, report.within_tolerance, report.flat_seams, report.unresolved_edges);
        return Ok(());
    }
    if matches!(operation.as_str(), "--rooted-chord" | "--rooted-wall" | "--rooted-application") {
        let edges = args.next().ok_or(usage)?.split(',').map(str::parse).collect::<Result<Vec<_>, _>>()?;
        let setback = args.next().ok_or(usage)?.parse()?;
        let mut values = args.map(|arg| arg.parse()).collect::<Result<Vec<f64>, _>>()?;
        let refine_to = if operation != "--rooted-chord" && values.len() == 13 {
            values.pop()
        } else {
            None
        };
        let [x, y, z, dx, dy, dz, a, b, c, da, db, dc] = <[f64; 12]>::try_from(values).map_err(|_| usage)?;
        let (_, rooted) = sew_circular_rim_g2_with_active_candidate(&model, &edges, setback)?;
        let rooted = rooted.ok_or("No rooted candidate was produced")?;
        let orientation = [[x, y, z], [dx, dy, dz]];
        let chord = [[a, b, c], [da, db, dc]];
        if operation == "--rooted-application" {
            let result = rooted.audit_application(orientation, chord, refine_to, 16, 60_000)?;
            println!("proven={} wall={:?} curvature={:?} seams={:?}",
                result.proven(), result.wall.interval_mm,
                result.curvature.map(|r| r.upper_per_mm),
                result.seams.map(|r| (r.seam_count,r.within_tolerance,r.unresolved_edges)));
        } else if operation == "--rooted-wall" {
            let wall = rooted.audit_wall(orientation, chord, 1e-6, refine_to)?;
            println!("{wall:?}");
        } else {
            let audit = rooted.audit_material_chord(orientation, chord, 1e-6)?;
            println!("chord={audit:?}");
        }
        return Ok(());
    }
    if operation == "--rooted-volume" {
        let edges = args.next().ok_or(usage)?.split(',').map(str::parse).collect::<Result<Vec<_>, _>>()?;
        let setback = args.next().ok_or(usage)?.parse()?;
        let values = args.map(|arg| arg.parse()).collect::<Result<Vec<f64>, _>>()?;
        let [x, y, z, dx, dy, dz] = <[f64; 6]>::try_from(values).map_err(|_| usage)?;
        let (_, rooted) = sew_circular_rim_g2_with_active_candidate(&model, &edges, setback)?;
        let rooted = rooted.ok_or("No rooted candidate was produced")?;
        let volume = rooted.audit_volume([x, y, z], [dx, dy, dz])?;
        println!("proven={} {volume:?}", volume.proven());
        return Ok(());
    }
    if operation == "--segment-contacts" {
        let values = args.map(|arg| arg.parse()).collect::<Result<Vec<f64>, _>>()?;
        let [x, y, z, dx, dy, dz] = <[f64; 6]>::try_from(values).map_err(|_| usage)?;
        let report = brep_core::material_segment::inspect_boundary(
            &model, [x, y, z], [dx, dy, dz], 1e-8, 100_000, 1_000_000,
        )?;
        println!("contacts={:?} unresolved={:?}", report.contacts, report.unresolved);
        return Ok(());
    }
    if operation == "--shell-orientation" {
        let values = args.map(|arg| arg.parse()).collect::<Result<Vec<f64>, _>>()?;
        let [x, y, z, dx, dy, dz] = <[f64; 6]>::try_from(values).map_err(|_| usage)?;
        let result = brep_core::shell_orientation::inspect_trimmed(
            &model, [x, y, z], [dx, dy, dz], 1e-8,
            brep_core::shell_orientation::RayBudget {
                max_cells: 100_000, max_domain_cells: 1_000_000, max_spans: 4096,
            },
            10_000,
        )?;
        println!("face={:?} parity={:?} outward={:?} unresolved={:?}",
            result.chart.face, result.chart.ray.parity, result.outward, result.chart.ray.unresolved);
        return Ok(());
    }
    if operation == "--active-trims" {
        if args.next().is_some() {
            return Err(usage.into());
        }
        let report = brep_core::face_domain::audit_trim_regions(&model, 1e-8, 10_000, 100_000, 1_000_000)?;
        for (face, error) in &report.unsupported_active_faces {
            println!("face={face} exact_restriction_unavailable={}", error.message);
        }
        for (face, trim) in report.faces.iter().enumerate() {
            match trim {
                Some(trim) if trim.valid == Some(true) => {}
                Some(trim) => println!("face={face} reason={} winding={:?}", trim.reason, trim.winding),
                None => println!("face={face} unresolved"),
            }
        }
        println!("faces={} all_valid={} pairs={} cells={} domain_cells={}",
            report.faces.len(), report.all_valid, report.pairs, report.cells, report.domain_cells);
        return Ok(());
    }
    if operation == "--edge-lifts" || operation == "--edge-lift-costs" {
        if args.next().is_some() {
            return Err(usage.into());
        }
        let report = brep_core::boundary_agreement::verify_exact_active_edges(&model, 1_000_000)?;
        let mut unresolved = 0;
        for edge_use in &report.uses {
            if edge_use
                .decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal)
            {
                continue;
            }
            unresolved += 1;
            println!("{edge_use:?}");
            if operation == "--edge-lift-costs" {
                let co = &model.loops[edge_use.wire].coedges[edge_use.coedge];
                if co.trim().is_some() { return Err("Cost probe requires full edge clocks".into()); }
                let independent = nurbs_core::curve_surface_agreement::verify_exact(
                    &model.edges[co.edge].curve, &co.pcurve, &model.faces[edge_use.face].surface,
                    co.reversed, 1_000_000,
                )?;
                println!("independent face={} edge={} decision={:?} work={}",
                    edge_use.face, co.edge, independent.as_ref().map(|d|d.outcome),
                    independent.as_ref().map_or(0,|d|d.work_used));
            }
        }
        println!(
            "uses={} without_exact_equality={} work={}",
            report.uses.len(),
            unresolved,
            report.work
        );
        return Ok(());
    }
    let audit_natural_support = operation == "--support-curvature";
    if audit_natural_support
        || matches!(operation.as_str(), "--g2-span-edges" | "--support-contacts" | "--nonincident-contacts" | "--full-edge-contacts")
        || operation.parse::<f64>().is_ok()
    {
        model.validate_active_edge_geometry()?;
    } else {
        model.validate()?;
    }
    if operation == "--full-edge-contacts" {
        if args.next().is_some() { return Err(usage.into()); }
        let certificates = brep_core::boundary_hull_contact::inspect_full_edge_contacts(&model, 1e-8)?;
        for proof in &certificates {
            println!("pair={:?} edges={:?} vertex={:?}", proof.faces, proof.edges, proof.vertex);
        }
        println!("confined_contacts={}", certificates.len());
        let rows = brep_core::boundary_hull_contact::inspect_shared_height_edges(&model)?;
        for (pair, edge) in &rows {
            println!("height_pair={pair:?} edge={edge}");
        }
        println!("height_contacts={}", rows.len());
        let seams = brep_core::boundary_hull_contact::inspect_shared_height_seams(&model)?;
        for (pair, edge) in &seams {
            println!("height_seam_pair={pair:?} edge={edge}");
        }
        println!("height_seam_contacts={}", seams.len());
        for (pair, vertex) in brep_core::boundary_hull_contact::inspect_shared_height_vertices(&model)? {
            println!("height_vertex_pair={pair:?} vertex={vertex}");
        }
        return Ok(());
    }
    if operation == "--nonincident-contacts" {
        if args.next().is_some() || model.faces.is_empty() || model.faces.len() > 64 {
            return Err(usage.into());
        }
        return inspect_nonincident_contacts(&model);
    }
    if operation == "--rooted-planar-contacts" {
        let edges = args.next().ok_or(usage)?.split(',').map(str::parse).collect::<Result<Vec<_>, _>>()?;
        let setback = args.next().ok_or(usage)?.parse()?;
        let expected: Model = value_codec::from_str(&std::fs::read_to_string(args.next().ok_or(usage)?)?)?;
        let ranges = args.next().map(|value| value.parse()).transpose()?.unwrap_or(1);
        let cells = args.next().map(|value| value.parse()).transpose()?.unwrap_or(20_000);
        if args.next().is_some() { return Err(usage.into()); }
        let (_, rooted) = sew_circular_rim_g2_with_active_candidate(&model, &edges, setback)?;
        let rooted = rooted.ok_or("No rooted candidate was produced")?;
        if rooted.model != expected { return Err("Rooted candidate differs from the supplied active model".into()); }
        let embedding = rooted.audit_embedding()?;
        println!(
            "native_embedding injective={} disjoint={} confined={} unresolved={:?}",
            embedding.injective_faces, embedding.disjoint_pairs, embedding.confined_contacts,
            embedding.unresolved_pairs
        );
        let seams = rooted.audit_seams(ranges, cells)?;
        println!(
            "native_seams total={} within={} flat={} unresolved={:?}",
            seams.seam_count, seams.within_tolerance, seams.flat_seams, seams.unresolved_edges
        );
        let planes: BTreeSet<_> = rooted.boundaries.iter().flat_map(|b| &b.arcs).map(|arc| arc.planar_face).collect();
        for &face in &planes {
            let report = rooted.inspect_planar_contour(face, rooted.model.faces[face].outer, 100_000)?;
            let separated = rooted.separate_planar_face_supports(face, 100_000)?;
            println!("face={face} exact_simple_outer={} disjoint_supports={separated:?}", report.simple);
        }
        let height_edges = brep_core::boundary_hull_contact::inspect_shared_height_edges(&rooted.model)?;
        for &a in &planes {
            for &b in planes.range((std::ops::Bound::Excluded(a), std::ops::Bound::Unbounded)) {
                let proven = rooted.prove_planar_wedge_contact([a, b], 100_000)?;
                println!("pair={a},{b} rooted_planar_contact_proven={proven}");
                if !proven {
                    continue;
                }
                let outer_edges = [a, b].map(|i| rooted.model.loops[rooted.model.faces[i].outer]
                    .coedges.iter().map(|c| c.edge).collect::<BTreeSet<_>>());
                let dividing: BTreeSet<_> = outer_edges[0].intersection(&outer_edges[1]).copied().collect();
                let vertices = |edges: &BTreeSet<usize>| edges.iter()
                    .flat_map(|&e| rooted.model.edges[e].vertices).collect::<BTreeSet<_>>();
                let dividing_vertices = vertices(&dividing);
                if !vertices(&outer_edges[0]).intersection(&vertices(&outer_edges[1]))
                    .all(|v| dividing_vertices.contains(v))
                {
                    continue;
                }
                for (i, [owner, neighbor]) in [[a, b], [b, a]].into_iter().enumerate() {
                    for &(pair, edge) in &height_edges {
                        if !pair.contains(&owner) || pair.contains(&neighbor)
                            || !outer_edges[i].contains(&edge) || dividing.contains(&edge)
                        {
                            continue;
                        }
                        let wall = pair[usize::from(pair[0] == owner)];
                        let contact: Vec<_> = rooted.model.edges[edge].vertices.into_iter()
                            .filter(|v| dividing_vertices.contains(v)).collect();
                        // The wall can meet either planar face only on its
                        // Z=0 boundary row. Following its owner across the
                        // certified simple contour leaves the common ends.
                        println!("pair={:?} rooted_partition_vertices={contact:?}", [wall.min(neighbor),wall.max(neighbor)]);
                    }
                }
            }
        }
        for (pair, edges) in rooted.inspect_split_row_contacts(100_000, 1_000_000)? {
            println!("pair={pair:?} rooted_row_edges={edges:?}");
        }
        return Ok(());
    }
    if operation == "--rooted-winding" {
        let edges = args.next().ok_or(usage)?.split(',').map(str::parse).collect::<Result<Vec<_>, _>>()?;
        let setback = args.next().ok_or(usage)?.parse()?;
        if args.next().is_some() { return Err(usage.into()); }
        let (_, rooted) = sew_circular_rim_g2_with_active_candidate(&model, &edges, setback)?;
        let rooted = rooted.ok_or("No rooted candidate was produced")?;
        let closure = rooted.audit_closure(1_000_000)?;
        let unresolved = rooted.audit_trim_winding(1e-8, 10_000, 100_000, 1_000_000)?;
        println!("faces={} contours_closed={} exact_lifts={} unresolved_trim_faces={unresolved:?}",
            rooted.model.faces.len(), closure.all_rooted_contours_closed, closure.numeric.all_equal);
        let planes: BTreeSet<_> = rooted.boundaries.iter().flat_map(|b| &b.arcs).map(|arc| arc.planar_face).collect();
        for face in planes {
            let winding = rooted.inspect_planar_winding(face, rooted.model.faces[face].outer, 100_000)?;
            println!("face={face} winding={winding:?}");
        }
        return Ok(());
    }
    if operation == "--support-contacts" {
        use nurbs_core::{surface_contact_search, surface_injectivity, surface_linear_monotonicity};
        if args.next().is_some() || model.faces.is_empty() || model.faces.len() > 64 {
            return Err(usage.into());
        }
        let mut injective = 0;
        let mut disjoint = 0;
        for (a, face) in model.faces.iter().enumerate() {
            let chart = surface_injectivity::certify_chart(&face.surface, 1024)?;
            let proven = chart.proven
                || surface_linear_monotonicity::inspect_candidate(&face.surface, 2048)?.certified;
            injective += usize::from(proven);
            println!("face={a} support_injective={proven} chart_reason={}", chart.reason);
            for (b, other) in model.faces.iter().enumerate().skip(a + 1) {
                let result = surface_contact_search::search(&face.surface, &other.surface, 128)?;
                disjoint += usize::from(result.absence_proven);
                println!(
                    "pair={a},{b} support_disjoint={} cells={} remaining={}",
                    result.absence_proven, result.cells, result.unresolved.len()
                );
            }
        }
        let faces = model.faces.len();
        let pairs = faces * (faces - 1) / 2;
        println!("faces={faces} support_injective={injective} pairs={pairs} support_disjoint={disjoint}");
        return Ok(());
    }
    if operation == "--g2-span-edges" {
        use nurbs_core::surface_g2_pcurves::{
            FieldDecision, G2PcurveTolerance, PcurveSeam, inspect_span_fields_on_range,
        };
        let edges: BTreeSet<usize> = args
            .next()
            .ok_or(usage)?
            .split(',')
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        let max_cells = args.next().map(|value| value.parse()).transpose()?.unwrap_or(20_000);
        let ranges = args.next().map(|value| value.parse()).transpose()?.unwrap_or(1);
        if args.next().is_some()
            || !(1..=100_000).contains(&max_cells)
            || !(1..=16).contains(&ranges)
            || edges.iter().any(|&i| i >= model.edges.len())
        {
            return Err(usage.into());
        }
        let mut accepted = 0;
        for &edge in &edges {
            let uses = model
                .faces
                .iter()
                .flat_map(|face| {
                    std::iter::once(face.outer)
                        .chain(face.holes.iter().copied())
                        .flat_map(|wire| &model.loops[wire].coedges)
                        .filter(move |c| c.edge == edge)
                        .map(move |c| (face, c))
                })
                .collect::<Vec<_>>();
            let [(a, ca), (b, cb)] = uses.as_slice() else {
                return Err("G2 span check needs two incident uses".into());
            };
            // The field audit gives one-sided bounds. Single nonperiodic
            // spans ensure there are no internal knot joins left to qualify.
            if model.edges[edge].degenerate
                || [ca, cb].iter().any(|c| c.trim().is_some())
                || [a, b].iter().any(|f| {
                    let s = &f.surface;
                    s.periodic_u
                        || s.periodic_v
                        || s.control_points.len() != s.degree_u + 1
                        || s.control_points[0].len() != s.degree_v + 1
                })
            {
                return Err("G2 span check needs full edge clocks and single-span supports".into());
            }
            let seam = PcurveSeam {
                curve: &model.edges[edge].curve,
                pcurves: [&ca.pcurve, &cb.pcurve],
                surfaces: [&a.surface, &b.surface],
                reversed: [ca.reversed, cb.reversed],
            };
            let tolerance = G2PcurveTolerance {
                position: model.tolerance_mm,
                normal: 1e-7,
                curvature: 1e-6,
            };
            let mut viable = [true; 2];
            for i in 0..ranges {
                let range = [i, i + 1].map(|j| j as f64 / ranges as f64);
                let r = inspect_span_fields_on_range(seam, tolerance, range, max_cells, 100_000)?;
                for (candidate, bounds) in viable.iter_mut().zip(&r.branches) {
                    *candidate &= r.decision == FieldDecision::Enclosed
                        && r.one_sided_regular
                        && bounds.normal_upper.is_some_and(|n| n <= tolerance.normal)
                        && bounds.tensor_upper.is_some_and(|k| k <= tolerance.curvature);
                }
                println!(
                    "edge={edge} range={:?} decision={:?} cells={} orientation={:?} branches={:?}",
                    r.range, r.decision, r.cells, r.orientation, r.branches
                );
            }
            let passed = viable[0] || viable[1];
            accepted += usize::from(passed);
            println!("edge={edge} complete={passed} viable_orientations={viable:?}");
        }
        println!("seams={} accepted={accepted}", edges.len());
        if accepted != edges.len() {
            return Err("Not all single-span seams passed".into());
        }
        return Ok(());
    }
    if matches!(operation.as_str(), "--g2-faces" | "--g2-edges") {
        let selected: BTreeSet<usize> = args
            .next()
            .ok_or(usage)?
            .split(',')
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        let by_edge = operation == "--g2-edges";
        let limit = if by_edge { model.edges.len() } else { model.faces.len() };
        if args.next().is_some() || selected.iter().any(|&i| i >= limit) {
            return Err(usage.into());
        }
        let edges: BTreeSet<_> = if by_edge { selected.clone() } else { selected
            .iter()
            .flat_map(|&i| {
                let face = &model.faces[i];
                std::iter::once(&face.outer)
                    .chain(&face.holes)
                    .flat_map(|&wire| {
                        model.loops[wire]
                            .coedges
                            .iter()
                            .map(|edge_use| edge_use.edge)
                    })
            })
            .collect() };
        use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_exact};
        if edges.is_empty() {
            return Err("No seams on the selected faces".into());
        }
        let count = edges.len();
        let (mut accepted, mut cells, mut exact_work) = (0, 0, 0);
        let tolerances = Tolerances {
            position: model.tolerance_mm,
            normal: 1e-7,
            curvature: 1e-6,
        };
        // Apply the same total budget across independent seam probes so one
        // expensive seam cannot leave the rest of the selected edges unvisited.
        for edge in edges {
            let result = inspect_edges_with_exact(
                &model,
                &[edge],
                tolerances,
                100_000 / count,
                1_000_000 / count as u64,
            )?;
            cells += result.cells;
            exact_work += result.exact_work;
            accepted += usize::from(result.complete && result.within_tolerance);
            for seam in &result.seams {
                println!(
                    "edge={} faces={:?} inspection={:?}",
                    seam.edge, seam.faces, seam.inspection
                );
            }
        }
        println!(
            "{operation}={selected:?} seams={count} accepted={accepted} cells={cells} exact_work={exact_work}"
        );
        if accepted != count {
            return Err("Transition seams did not all pass continuous geometric G2".into());
        }
        return Ok(());
    }
    if operation == "--sew-rim" {
        let edges = args.next().ok_or(usage)?;
        let edges: Vec<usize> = edges.split(',').map(str::parse).collect::<Result<_, _>>()?;
        let setback = args.next().ok_or(usage)?.parse()?;
        let output = args.next().ok_or("Missing sewn candidate path")?;
        if args.next().is_some() {
            return Err(usage.into());
        }
        let (display, rooted) = sew_circular_rim_g2_with_active_candidate(&model, &edges, setback)?;
        let rooted = rooted.ok_or("Active candidate was unavailable")?;
        rooted.model.validate_active_edge_geometry()?;
        let closure = inspect_circular_rim_g2_rooted_closure(&model, &edges, setback, 1_000_000)?
            .ok_or("Rooted trim audit was unavailable")?;
        println!(
            "faces={} edges={} shells={} closed={} roots={} root_joins={} all_rooted_contours_closed={} exact_numeric_lifts={}",
            rooted.model.faces.len(),
            rooted.model.edges.len(),
            rooted.model.shells.len(),
            rooted.model.shells.iter().all(|s| s.closed),
            rooted.roots.len(),
            closure.root_joins.len(),
            closure.all_rooted_contours_closed,
            closure.numeric.all_equal,
        );
        std::fs::write(&output, value_codec::to_string(&rooted.model)?)?;
        std::fs::write(
            format!("{output}.display.json"),
            value_codec::to_string(&display)?,
        )?;
        if !closure.all_rooted_contours_closed {
            return Err("Not all contours were closed under exact root ownership".into());
        }
        return Ok(());
    }
    if operation == "--prepare-rim" {
        let edges = args.next().ok_or(usage)?;
        let edges: Vec<usize> = edges.split(',').map(str::parse).collect::<Result<_, _>>()?;
        let setback = args.next().ok_or(usage)?.parse()?;
        if args.next().is_some() {
            return Err(usage.into());
        }
        let patches = prepare_circular_rim_g2(&model, &edges, setback)?;
        let mut planar_incidence = vec![0; model.edges.len()];
        for face in &model.faces {
            if face
                .surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[2] == 0.)
            {
                for wire in std::iter::once(&face.outer).chain(&face.holes) {
                    for edge_use in &model.loops[*wire].coedges {
                        planar_incidence[edge_use.edge] += 1;
                    }
                }
            }
        }
        let mut verified = BTreeSet::new();
        for patch in patches {
            println!(
                "edge={} cylinder_face={} contact_v={} patch_degree={}/{}",
                patch.edge,
                patch.cylinder_face,
                patch.contact_v,
                patch.transition.degree_u,
                patch.transition.degree_v
            );
            let boundary = patch.transition.iso(nurbs_core::surface::Axis::V, 0.)?;
            let rim_vertices = model.edges[patch.edge].vertices;
            for (i, edge) in model.edges.iter().enumerate() {
                if planar_incidence[i] != 2 || edge.curve.degree != 1 {
                    continue;
                }
                let retained = match edge.vertices.map(|v| rim_vertices.contains(&v)) {
                    [true, false] => 1,
                    [false, true] => 0,
                    _ => continue,
                };
                let [a, b] = edge.curve.control_points.as_slice() else {
                    return Err("Expected a single retained straight span".into());
                };
                let mut segment = [
                    <[f64; 3]>::try_from(a.as_slice())?,
                    b.as_slice().try_into()?,
                ];
                let retained_point = model.vertices[edge.vertices[retained]].point;
                let [dx, dy, dz]: [f64; 3] =
                    std::array::from_fn(|k| segment[retained][k] - retained_point[k]);
                if dx.hypot(dy).hypot(dz) > model.tolerance_mm {
                    return Err("Retained segment does not meet its authored vertex".into());
                }
                segment[retained] = retained_point;
                let Some(hit) = rim_line_contact(&boundary, segment, [0., 0., 1.], 1e-9)? else {
                    continue;
                };
                if !hit.reverify()?
                    || !hit.matches_carrier(&boundary)
                    || hit.authored_segment() != Some(segment)
                    || !verified.insert(i)
                {
                    return Err("Unverified or ambiguous retained-line root".into());
                }
                println!(
                    "rim_edge={} split_edge={} carrier_parameter={:?} segment_fraction={:?}",
                    patch.edge,
                    i,
                    hit.point.parameter_interval,
                    hit.line_interval()
                );
            }
        }
        println!("verified_split_roots={}", verified.len());
        return Ok(());
    }
    if operation == "--embedding" {
        let dimensions = args
            .map(|x| x.parse())
            .collect::<Result<Vec<f64>, _>>()?
            .try_into()
            .map_err(|_| usage)?;
        return embedding(&model, dimensions);
    }
    if operation == "--g2" {
        if args.next().is_some() {
            return Err(usage.into());
        }
        let report = inspect_profile(&model, &[], 2_000_000)?;
        let profile = report.profile;
        let station = report.station;
        let edge_ids = profile.edge_ids.iter().chain(&station.edge_ids);
        let unique: BTreeSet<_> = edge_ids.copied().collect();
        let complete = !model.edges.is_empty()
            && profile.extraction_complete
            && station.extraction_complete
            && unique.len() == profile.edge_ids.len() + station.edge_ids.len()
            && unique == (0..model.edges.len()).collect();
        println!(
            "faces={} edges={} profile={} station={} complete={} g2={} exact_work={}",
            model.faces.len(),
            model.edges.len(),
            profile.edge_ids.len(),
            station.edge_ids.len(),
            complete,
            profile.g2_certified && station.g2_certified,
            report.total_exact_work,
        );
        if !complete || !profile.g2_certified || !station.g2_certified {
            return Err("Full-edge G2 was not certified".into());
        }
        return Ok(());
    }
    let cap: f64 = if audit_natural_support { args.next().ok_or(usage)? } else { operation }.parse()?;
    let face: Option<usize> = args.next().map(|s| s.parse()).transpose()?;
    if args.next().is_some() {
        return Err(usage.into());
    }
    if model.faces.is_empty() || face.is_some_and(|i| i >= model.faces.len()) {
        return Err("Missing curvature face".into());
    }
    let mut within = true;
    for i in face.map_or(0..model.faces.len(), |i| i..i + 1) {
        let limits = Limits { cells: 50_000, domain_cells: 1_000_000, shape_cells: 1_000_000 };
        let report = if audit_natural_support {
            inspect_natural_support(&model.faces[i].surface, cap, model.tolerance_mm, 1e-8, limits)?
        } else {
            inspect(&model, i, cap, 1e-8, limits, &[])?
        };
        println!(
            "face={} decision={:?} upper={:?} witness={:?} cells={} reason={}",
            i + 1,
            report.decision,
            report.absolute_curvature_upper,
            report.witness_curvature,
            report.cells,
            report.reason,
        );
        within &= report.decision == Decision::Within;
    }
    if !within {
        std::process::exit(1);
    }
    Ok(())
}
