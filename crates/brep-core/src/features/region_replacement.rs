//! Replace connected retained-face sectors by one authored transition chart.
//! Boundary identity is topological; no fitting, welding or tolerance growth.
use crate::{Coedge, Face, FaceUse, Loop, Model, TopologyLineageRecord};
use nurbs_core::{Error, Result, surface::Surface};
use std::collections::{BTreeMap, BTreeSet};
#[path = "region_replacement/mapped.rs"]
mod mapped;
pub use mapped::{MappedCorner, MappedReplacement, replace_g2_mapped};
#[path = "region_replacement/network.rs"]
mod network;
pub use network::{NetworkReplacement, RegionPatch, replace_g2_network};
#[path = "region_replacement/cap.rs"]
mod cap;
pub use cap::{SurfaceCap, cap_region, cap_region_with_pcurves};

pub struct Replacement {
    pub model: Model,
    pub face: usize,
    pub source_faces: Vec<Option<usize>>,
    pub source_edges: Vec<Option<usize>>,
    pub source_vertices: Vec<Option<usize>>,
    pub trims: crate::face_domain::TrimAudit,
    pub closure: crate::watertight::QualifiedReport,
    pub cells: usize,
    pub exact_work: u64,
}
fn refused(message: &str) -> Error {
    Error::new("BREP_REGION_REPLACEMENT_UNPROVEN", message)
}
pub struct SmoothReplacement {
    pub replacement: Replacement,
    pub corner: nurbs_core::corner_blend::Report,
    pub cells: usize,
    pub exact_work: u64,
}
/// UV tolerance, the position/tangent/curvature seam tolerances and the shared
/// cell and exact-work budgets of one G2 region replacement.
#[derive(Clone, Copy, Debug)]
pub struct G2Qualification {
    pub tolerance_uv: f64,
    pub tolerances: [f64; 3],
    pub max_cells: usize,
    pub max_exact: u64,
}
pub struct QualifiedCandidate {
    pub replacement: Replacement,
    pub seams: Vec<(usize, nurbs_core::surface_g2_pcurves::Report)>,
    pub interior: nurbs_core::surface_linear_monotonicity::Report,
    pub cells: usize,
    pub exact_work: u64,
}
/// Admit an authored transition with arbitrary original face-local pcurves.
/// Every boundary edge must have one surviving original support use, with fresh
/// whole-curve position/G2 proof. The complete candidate chart also needs an
/// injectivity certificate. Geometry construction and radius laws are separate.
pub fn replace_g2_candidate(
    source: &Model,
    selected: &[usize],
    surface: &Surface,
    loops: &[Vec<Coedge>],
    reversed: bool,
    qualification: G2Qualification,
) -> Result<QualifiedCandidate> {
    let G2Qualification {
        tolerance_uv,
        tolerances,
        max_cells,
        max_exact,
    } = qualification;
    if source.has_active_edge_intervals() {
        source.validate_active_edge_geometry()?;
    } else {
        source.validate()?;
    }
    surface.validate()?;
    if !(4..=100000).contains(&max_cells)
        || max_exact > 1000000
        || tolerances.iter().any(|x| !x.is_finite() || *x < 0.)
        || tolerances[0] > source.tolerance_mm
        || tolerances[1] > 2.
        || !(1..=256).contains(&selected.len())
        || !(1..=16).contains(&loops.len())
        || loops.iter().map(Vec::len).sum::<usize>() > 256
        || surface.periodic_u
        || surface.periodic_v
        || surface
            .control_points
            .len()
            .checked_mul(surface.control_points[0].len())
            .is_none_or(|n| n > 4096)
    {
        return Err(refused(
            "Need bounded finite transition qualification inputs",
        ));
    }
    for (knots, degree, n) in [
        (
            &surface.knots_u,
            surface.degree_u,
            surface.control_points.len(),
        ),
        (
            &surface.knots_v,
            surface.degree_v,
            surface.control_points[0].len(),
        ),
    ] {
        if knots.iter().any(|&k| {
            knots[degree] < k
                && k < knots[n]
                && knots.iter().filter(|&&x| x == k).count() > degree.saturating_sub(2)
        }) {
            return Err(refused("Transition interior C2 basis remains unproven"));
        }
    }
    let interior =
        nurbs_core::surface_linear_monotonicity::inspect_candidate(surface, max_cells / 4)?;
    if !interior.certified {
        return Err(refused(
            "Whole transition chart injectivity remains unproven",
        ));
    }
    let mut cells = interior.cells;
    let mut exact_work = 0;
    let mut seams = Vec::new();
    let mut seen = BTreeSet::new();
    let count = loops.iter().map(Vec::len).sum::<usize>();
    for pc in loops.iter().flatten() {
        if pc.edge >= source.edges.len() || !seen.insert(pc.edge) || cells == max_cells {
            return Err(refused(
                "Transition boundary has invalid/repeated edges or no remaining work",
            ));
        }
        let supports = source
            .faces
            .iter()
            .enumerate()
            .filter(|(f, _)| !selected.contains(f))
            .flat_map(|(f, face)| {
                std::iter::once(face.outer)
                    .chain(face.holes.iter().copied())
                    .flat_map(move |w| {
                        source.loops[w]
                            .coedges
                            .iter()
                            .filter(move |c| c.edge == pc.edge)
                            .map(move |c| (f, c))
                    })
            })
            .collect::<Vec<_>>();
        if supports.len() != 1 {
            return Err(refused(
                "Transition edge needs exactly one retained original support use",
            ));
        }
        let (f, old) = supports[0];
        let s = &source.faces[f].surface;
        if s.control_points
            .len()
            .checked_mul(s.control_points[0].len())
            .is_none_or(|n| n > 4096)
        {
            return Err(refused("Original support control budget exceeded"));
        }
        let budget = ((max_cells - cells) / (count - seams.len() + 1)).max(1);
        use nurbs_core::surface_g2_pcurves::{self, G2PcurveTolerance, PcurveSeam};
        let seam = PcurveSeam {
            curve: &source.edges[pc.edge].curve,
            pcurves: [&old.pcurve, &pc.pcurve],
            surfaces: [s, surface],
            reversed: [old.reversed, pc.reversed],
        };
        let tolerance = G2PcurveTolerance {
            position: tolerances[0], normal: tolerances[1], curvature: tolerances[2],
        };
        let proof = match (old.edge_interval(), pc.edge_interval()) {
            (Some(a), Some(b)) if a == b => {
                let trims = [old.trim().unwrap(), pc.trim().unwrap()];
                if trims.iter().any(|trim| trim.periodic_lift != [[0; 2]; 2]) {
                    return Err(refused("Transition seam needs an unwrapped active UV interval"));
                }
                surface_g2_pcurves::inspect_trimmed(
                    seam, a, trims.map(|trim| trim.pcurve_parameter), tolerance,
                    budget, max_exact - exact_work,
                )?
            }
            (None, None) => surface_g2_pcurves::inspect(seam, tolerance, budget, max_exact - exact_work)?,
            _ => return Err(refused("Transition and support disagree on the active seam interval")),
        };
        cells += proof.geometric.cells;
        exact_work += proof.positions.exact_work;
        if !proof.positions.proven
            || proof.geometric.decision != nurbs_core::surface_join::Decision::WithinTolerance
        {
            return Err(refused(
                "Original-pcurve G2 transition seam remains unproven",
            ));
        }
        seams.push((pc.edge, proof));
    }
    if max_cells - cells < 3 {
        return Err(refused(
            "No shared work remains for qualified transition assembly",
        ));
    }
    let replacement = replace(
        source,
        selected,
        surface,
        loops,
        reversed,
        tolerance_uv,
        max_cells - cells,
        max_exact - exact_work,
    )?;
    cells += replacement.cells;
    exact_work += replacement.exact_work;
    Ok(QualifiedCandidate {
        replacement,
        seams,
        interior,
        cells,
        exact_work,
    })
}
/// Construct the replacement from original retained support jets. Each rim use
/// must belong to a surviving face; complete original-trace G2 and chart
/// injectivity admission precede atomic region replacement and closure checks.
/// Current rim correspondence is affine isoparametric, with four sides.
pub fn replace_g2(
    source: &Model,
    selected: &[usize],
    supports: [crate::corner_close::BoundaryUse; 4],
    options: nurbs_core::corner_blend::Options,
    qualification: G2Qualification,
) -> Result<SmoothReplacement> {
    replace_g2_sides(source, selected, supports.map(|u| vec![u]), options, qualification)
}
/// Each of the four sides may consist of several root-bound original edges in
/// one support chart. Gaps, overlaps and nonidentical shared vertices refuse.
pub fn replace_g2_sides(
    source: &Model,
    selected: &[usize],
    supports: [Vec<crate::corner_close::BoundaryUse>; 4],
    options: nurbs_core::corner_blend::Options,
    qualification: G2Qualification,
) -> Result<SmoothReplacement> {
    let G2Qualification {
        tolerance_uv,
        tolerances,
        max_cells,
        max_exact,
    } = qualification;
    source.validate()?;
    let first = *selected
        .first()
        .ok_or_else(|| refused("Need selected replacement sectors"))?;
    if first >= source.faces.len()
        || supports
            .iter()
            .flatten()
            .any(|u| selected.contains(&u.face))
    {
        return Err(refused(
            "G2 support jets must come from surviving source faces",
        ));
    }
    let owners = source
        .shells
        .iter()
        .enumerate()
        .filter(|(_, s)| s.faces.iter().any(|u| u.face == first))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if owners.len() != 1 {
        return Err(refused("Replacement sectors need one shell owner"));
    }
    let prepared = crate::corner_close::prepare_sides(
        source,
        owners[0],
        supports,
        options,
        crate::corner_close::CornerBudget {
            tolerances,
            max_cells,
            max_exact,
        },
        2,
    )?;
    if max_cells - prepared.cells < 3 {
        return Err(refused("No shared work remains for corner region assembly"));
    }
    let replacement = replace(
        source,
        selected,
        &prepared.corner.surface,
        &[prepared.rim],
        prepared.reversed,
        tolerance_uv,
        max_cells - prepared.cells,
        max_exact - prepared.exact_work,
    )?;
    let cells = prepared.cells + replacement.cells;
    let exact_work = prepared.exact_work + replacement.exact_work;
    Ok(SmoothReplacement {
        replacement,
        corner: prepared.corner,
        cells,
        exact_work,
    })
}
/// The supplied loops reference existing source edges and use the replacement
/// surface chart. They must equal the complete oriented exposed boundary of
/// the selected connected region. All selected faces belong to one closed shell.
/// Internal edges are removed; original rim curves and retained surfaces survive.
/// A result requires fresh whole-model trim and continuous closure admission.
/// This does not establish global embedding, wall thickness or a radius law.
pub fn replace(
    source: &Model,
    selected: &[usize],
    surface: &Surface,
    loops: &[Vec<Coedge>],
    reversed: bool,
    tolerance_uv: f64,
    max_cells: usize,
    max_exact: u64,
) -> Result<Replacement> {
    let active_edges = source.has_active_edge_intervals();
    if active_edges {
        source.validate_active_boundary_diagnostic_inputs()?;
    } else {
        source.validate()?;
    }
    surface.validate()?;
    let chosen: BTreeSet<_> = selected.iter().copied().collect();
    if !source.persistent_naming_complete()
        || chosen.len() != selected.len()
        || !(1..=256).contains(&selected.len())
        || selected.iter().any(|&f| f >= source.faces.len())
        || !(1..=16).contains(&loops.len())
        || loops.iter().any(|l| l.len() < 2)
        || loops.iter().map(Vec::len).sum::<usize>() > 256
        || surface.periodic_u
        || surface.periodic_v
        || surface
            .control_points
            .len()
            .checked_mul(surface.control_points[0].len())
            .is_none_or(|n| n > 4096)
        || !tolerance_uv.is_finite()
        || tolerance_uv <= 0.
        || !(3..=100000).contains(&max_cells)
        || max_exact > 1000000
    {
        return Err(refused(
            "Need owned sectors, nonperiodic transition and bounded work",
        ));
    }
    let owners = source
        .shells
        .iter()
        .enumerate()
        .filter(|(_, s)| s.faces.iter().any(|u| chosen.contains(&u.face)))
        .collect::<Vec<_>>();
    if owners.len() != 1 || !owners[0].1.closed {
        return Err(refused("Selected sectors must belong to one closed shell"));
    }
    let shell = owners[0].0;
    let mut incidence: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    for &f in selected {
        let uses = source.shells[shell]
            .faces
            .iter()
            .filter(|u| u.face == f)
            .collect::<Vec<_>>();
        if uses.len() != 1 {
            return Err(refused("Selected sector needs unique shell ownership"));
        }
        let face = &source.faces[f];
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for c in &source.loops[wire].coedges {
                if source.edges[c.edge].degenerate {
                    return Err(refused(
                        "Collapsed region boundaries need separate pole planning",
                    ));
                }
                incidence
                    .entry(c.edge)
                    .or_default()
                    .push((f, c.reversed ^ uses[0].reversed));
            }
        }
    }
    let mut boundary = BTreeMap::new();
    let mut adjacent: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (&edge, uses) in &incidence {
        match uses.as_slice() {
            [(_, r)] => {
                boundary.insert(edge, *r);
            }
            [(a, ra), (b, rb)] if a != b && ra != rb => {
                adjacent.entry(*a).or_default().push(*b);
                adjacent.entry(*b).or_default().push(*a);
            }
            _ => return Err(refused("Region incidence is not an oriented manifold")),
        }
    }
    let mut seen = BTreeSet::new();
    let mut queue = vec![selected[0]];
    while let Some(f) = queue.pop() {
        if seen.insert(f) {
            queue.extend(adjacent.get(&f).into_iter().flatten().copied());
        }
    }
    if seen != chosen {
        return Err(refused("Replacement region is disconnected"));
    }
    let mut proposed = BTreeMap::new();
    for c in loops.iter().flatten() {
        c.pcurve.validate()?;
        if c.edge >= source.edges.len()
            || c.pcurve.control_points[0].len() != 2
            || proposed.insert(c.edge, c.reversed ^ reversed).is_some()
        {
            return Err(refused(
                "Replacement rim must use each existing boundary edge once",
            ));
        }
    }
    if boundary.is_empty() || proposed != boundary {
        return Err(refused(
            "Replacement rim differs from the selected region boundary",
        ));
    }
    let mut model = source.clone();
    let mut source_faces = vec![None; source.faces.len()];
    model.faces.clear();
    model.loops.clear();
    for (i, f) in source.faces.iter().enumerate() {
        if chosen.contains(&i) {
            continue;
        }
        let mut retained = f.clone();
        retained.outer = model.loops.len();
        model.loops.push(source.loops[f.outer].clone());
        retained.holes.clear();
        for &w in &f.holes {
            retained.holes.push(model.loops.len());
            model.loops.push(source.loops[w].clone());
        }
        source_faces[i] = Some(model.faces.len());
        model.faces.push(retained);
    }
    let face = model.faces.len();
    let outer = model.loops.len();
    model
        .loops
        .extend(loops.iter().map(|l| Loop { coedges: l.clone() }));
    let holes = (outer + 1..model.loops.len()).collect();
    model.faces.push(Face {
        surface: surface.clone(),
        outer,
        holes,
    });
    for s in &mut model.shells {
        s.faces = s
            .faces
            .iter()
            .filter_map(|u| {
                source_faces[u.face].map(|f| FaceUse {
                    face: f,
                    reversed: u.reversed,
                })
            })
            .collect();
    }
    model.shells[shell].faces.push(FaceUse { face, reversed });
    let mut used_edges = vec![false; source.edges.len()];
    for c in model.loops.iter().flat_map(|l| &l.coedges) {
        used_edges[c.edge] = true;
    }
    let mut used_vertices = vec![false; source.vertices.len()];
    for (i, e) in source.edges.iter().enumerate() {
        if used_edges[i] {
            for &v in &e.vertices {
                used_vertices[v] = true;
            }
        }
    }
    let mut source_vertices = vec![None; source.vertices.len()];
    model.vertices.clear();
    for (i, v) in source.vertices.iter().enumerate() {
        if used_vertices[i] {
            source_vertices[i] = Some(model.vertices.len());
            model.vertices.push(v.clone());
        }
    }
    let mut source_edges = vec![None; source.edges.len()];
    model.edges.clear();
    for (i, e) in source.edges.iter().enumerate() {
        if used_edges[i] {
            source_edges[i] = Some(model.edges.len());
            let mut e = e.clone();
            e.vertices = e.vertices.map(|v| source_vertices[v].unwrap());
            model.edges.push(e);
        }
    }
    for c in model.loops.iter_mut().flat_map(|l| &mut l.coedges) {
        c.edge = source_edges[c.edge].unwrap();
    }
    model.inherit_topology_ids(&[source]);
    if selected.len() > 1 || model.1.faces[face] != source.1.faces[selected[0]] {
        model.1.lineage.push(TopologyLineageRecord {
            operation: if selected.len() > 1 {
                "merge"
            } else {
                "modify"
            }
            .into(),
            entity_kind: "face".into(),
            parents: selected.iter().map(|&f| source.1.faces[f]).collect(),
            children: vec![model.1.faces[face]],
        });
    }
    if model.1.shells[shell] != source.1.shells[shell] {
        model.1.lineage.push(TopologyLineageRecord {
            operation: "modify".into(),
            entity_kind: "shell".into(),
            parents: vec![source.1.shells[shell]],
            children: vec![model.1.shells[shell]],
        });
    }
    for (i, b) in source.bodies.iter().enumerate() {
        if (b.outer_shell == shell || b.inner_shells.contains(&shell))
            && source.1.bodies[i] != model.1.bodies[i]
        {
            model.1.lineage.push(TopologyLineageRecord {
                operation: "modify".into(),
                entity_kind: "body".into(),
                parents: vec![source.1.bodies[i]],
                children: vec![model.1.bodies[i]],
            });
        }
    }
    model.refresh_change_set(&[source]);
    if !active_edges {
        model.validate()?;
    }
    let stage = ((max_cells - 1) / 2).min(100000);
    let trims = crate::face_domain::audit_trim_regions(&model, tolerance_uv, 10000, stage, stage)?;
    let mut cells = trims.cells + trims.domain_cells;
    if !trims.all_valid || cells >= max_cells {
        let problem = trims
            .faces
            .iter()
            .enumerate()
            .find(|(_, r)| !r.as_ref().is_some_and(|r| r.valid == Some(true)));
        let detail = problem
            .map(|(face, r)| match r {
                Some(r) => format!(
                    "face {face}: {}, loops {:?}",
                    r.reason,
                    r.loops.iter().map(|l| l.outcome()).collect::<Vec<_>>()
                ),
                None => format!("face {face}: unvisited"),
            })
            .unwrap_or_else(|| "shared work exhausted".into());
        return Err(refused(&format!(
            "Replacement trim regions remain unproven ({detail})"
        )));
    }
    let closure = if active_edges {
        crate::watertight::inspect_active_edges_with_exact(&model, max_cells - cells, max_exact)?
    } else {
        crate::watertight::inspect_with_exact(&model, max_cells - cells, max_exact)?
    };
    cells += closure.closure.agreement.cells;
    if closure.closure.status != crate::watertight::Closure::WithinTolerance
        || !model.persistent_naming_complete()
    {
        return Err(refused("Replacement closure or naming remains unproven"));
    }
    let exact_work = closure.exact.work;
    Ok(Replacement {
        model,
        face,
        source_faces,
        source_edges,
        source_vertices,
        trims,
        closure,
        cells,
        exact_work,
    })
}

#[cfg(test)]
mod active_edge_replacement_tests {
    use super::*;

    fn interval_cuboid(extend_pcurves: bool) -> (Model, usize) {
        let mut model = crate::cuboid([0.; 3], [8.; 3]).unwrap();
        let edge = 0;
        let old = &model.edges[edge].curve;
        let extend = |t: f64| old.control_points[0].iter().zip(&old.control_points[1])
            .map(|(a, b)| a + t * (b - a)).collect();
        model.edges[edge].curve =
            crate::Curve::from_polyline(vec![extend(-0.25), extend(1.75)]).unwrap();
        let range = [0.125, 0.625];
        for coedge in model.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
            if coedge.edge != edge {
                continue;
            }
            let mut pcurve = coedge.pcurve.reverse().unwrap();
            let mut uv_range = [1., 0.];
            if extend_pcurves {
                let extrapolate = |t: f64| pcurve.control_points[0].iter().zip(&pcurve.control_points[1])
                    .map(|(a, b)| a + t * (b - a)).collect();
                pcurve = crate::Curve::from_polyline(vec![extrapolate(-0.5), extrapolate(1.5)]).unwrap();
                uv_range = [0.75, 0.25];
            }
            *coedge = Coedge::new(edge, coedge.reversed, pcurve)
                .with_edge_interval(brep_topology::CoedgeTrim {
                    curve_parameter: range,
                    pcurve_parameter: uv_range,
                    periodic_lift: [[0; 2]; 2],
                })
                .unwrap();
        }
        let face = model.faces.iter().position(|face| {
            model.loops[face.outer].coedges.iter().any(|coedge| coedge.edge == edge)
        }).unwrap();
        (model, face)
    }

    #[test]
    fn transition_rim_preserves_active_world_and_descending_uv_ranges() {
        let (mut model, face) = interval_cuboid(true);
        for _ in 0..2 {
            let rim = transition_rim_from_shell(&model, 0, face).unwrap();
            assert_eq!(rim.len(), 4);
            for (i, (world, surface, uv)) in rim.iter().enumerate() {
                let next = &rim[(i+1)%rim.len()].0;
                assert_eq!(world.control_points.last(), next.control_points.first());
                let lift = nurbs_core::curve_surface_agreement::verify(
                    world, uv, surface, false, model.tolerance_mm, 1000,
                ).unwrap();
                assert_eq!(lift.status, nurbs_core::curve_surface_agreement::Status::WithinTolerance);
            }
            for entry in &mut model.shells[0].faces { entry.reversed = !entry.reversed; }
        }
    }

    #[test]
    fn cuts_owned_sectors_with_trimmed_uv_and_resews_original_support() {
        let (model, face) = interval_cuboid(true);
        let support = &model.faces[face];
        let rim = &model.loops[support.outer].coedges;
        let start = |coedge: &Coedge| {
            let vertex = model.edges[coedge.edge].vertices[usize::from(coedge.reversed)];
            let t = coedge.trim().map_or_else(|| coedge.pcurve.domain()[0], |trim| trim.pcurve_parameter[0]);
            (vertex, coedge.pcurve.evaluate(t).unwrap().point)
        };
        let [(a, uv_a), (b, uv_b)] = [start(&rim[0]), start(&rim[2])];
        let cut = crate::face_cut::Segment {
            curve: crate::Curve::from_polyline(vec![model.vertices[a].point.to_vec(), model.vertices[b].point.to_vec()]).unwrap(),
            pcurve: crate::Curve::from_polyline(vec![uv_a, uv_b]).unwrap(),
        };
        let partition = crate::face_cut::partition(&model, face, [a, b], &[cut], 1e-8, 10_000).unwrap();
        assert_eq!(partition.model.faces.len(), model.faces.len() + 1);
        assert!(partition.faces.iter().all(|&id| partition.model.faces[id].surface == support.surface));
        assert_eq!(partition.model.edges[0].curve, model.edges[0].curve);
        let orientation = model.shells[0].faces.iter().find(|entry| entry.face == face).unwrap().reversed;
        let sewn = replace(
            &partition.model, &partition.faces, &support.surface, &[rim.clone()],
            orientation, 1e-8, 10_000, 100_000,
        ).unwrap();
        assert_eq!(sewn.model.faces.len(), model.faces.len());
        assert!(sewn.closure.exact.all_equal && sewn.trims.all_valid);
        let mapped = sewn.source_edges[0].unwrap();
        assert_eq!(sewn.model.1.edges[mapped], model.1.edges[0]);
        assert_eq!(sewn.model.edges[mapped].curve, model.edges[0].curve);
        assert!(sewn.model.loops.iter().flat_map(|wire| &wire.coedges)
            .filter(|coedge| coedge.edge == mapped)
            .all(|coedge| coedge.trim().unwrap().pcurve_parameter == [0.75, 0.25]));
    }

    #[test]
    fn sews_asymmetric_active_carrier_without_changing_retained_supports() {
        let (model, face) = interval_cuboid(false);
        let edge = 0;
        let range = [0.125, 0.625];
        let rim = model.loops[model.faces[face].outer].coedges.clone();
        let orientation = model.shells[0].faces.iter().find(|entry| entry.face == face).unwrap().reversed;
        let result = replace(
            &model, &[face], &model.faces[face].surface, &[rim.clone()],
            orientation, 1e-8, 10_000, 100_000,
        ).unwrap();
        assert_eq!(result.closure.closure.status, crate::watertight::Closure::WithinTolerance);
        assert!(result.closure.exact.all_equal && result.trims.all_valid);
        let mapped_edge = result.source_edges[edge].unwrap();
        assert_eq!(result.model.edges[mapped_edge].curve, model.edges[edge].curve);
        assert_eq!(result.model.1.edges[mapped_edge], model.1.edges[edge]);
        for (source_face, mapped) in result.source_faces.iter().enumerate() {
            if let Some(mapped) = mapped {
                assert_eq!(result.model.faces[*mapped].surface, model.faces[source_face].surface);
            }
        }
        let uses = result.model.loops.iter().flat_map(|wire| &wire.coedges)
            .filter(|coedge| coedge.edge == mapped_edge).collect::<Vec<_>>();
        assert_eq!(uses.len(), 2);
        assert!(uses.iter().all(|coedge| coedge.edge_interval() == Some(range)));
        let closure = crate::watertight::inspect_active_edges_with_exact(&result.model, 10_000, 1).unwrap();
        assert!(closure.closure.agreement.cells > 0);
        assert_eq!(closure.closure.status, crate::watertight::Closure::WithinTolerance);
        let mut cracked = rim;
        let bad = cracked.iter_mut().find(|coedge| coedge.edge == edge).unwrap();
        let mut trim = bad.trim().unwrap();
        trim.curve_parameter[1] += 0.001;
        *bad = bad.clone().with_edge_interval(trim).unwrap();
        assert!(
            replace(&model, &[face], &model.faces[face].surface, &[cracked],
                orientation, 1e-8, 10_000, 100_000).is_err()
        );
    }
}

#[path = "region_replacement/radius_network.rs"]
mod radius_network;
pub use radius_network::{
    EdgeRadius, RadiusCorner, RadiusEdge, RadiusNetwork, plan_radius_network,
};
#[path = "region_replacement/trihedral_setbacks.rs"]
mod trihedral_setbacks;
pub use trihedral_setbacks::{EdgeSetback, FacePort, TrihedralSetbacks, plan_convex_corner_setbacks, plan_trihedral_setbacks};

#[path = "region_replacement/trihedral_skins.rs"]
mod trihedral_skins;
pub use trihedral_skins::{
    StripLimits, StripPatch, StripSeparation, TrihedralCorner, TrihedralStrips, build_trihedral_strips, build_trihedral_strips_with_profile, build_trihedral_strips_with_bounded_profile, build_trihedral_strips_with_matched_profile, build_trihedral_strips_with_quartic_profile,
};

#[path = "region_replacement/panel_relaxation.rs"]
mod panel_relaxation;
#[path = "region_replacement/trihedral_rim.rs"]
mod trihedral_rim;
mod convex_retained_shell;
mod shared_stop;
pub use shared_stop::{SharedStop, exact_shared_stop};
pub use convex_retained_shell::ConvexRetainedShell;
pub use trihedral_rim::{
    RimConnector, RimSupports, TrihedralRim, build_trihedral_rim, propose_convex_corner_rim, propose_convex_corner_strips, propose_convex_corner_center, propose_convex_center_panels, inspect_convex_center_rim_g2, inspect_convex_strip_supports, inspect_convex_strip_g2, ConvexEdgeStrip, partition_convex_corner_stops, PartitionedConvexStops, ConvexStopBinding, ConvexFaceCutPath, ConvexRetainedBoundary, inspect_rim_supports,
};

#[path = "region_replacement/spatial_rim.rs"]
mod spatial_rim;
pub use spatial_rim::{SpatialRimReport, inspect_spatial_rim};

#[path = "region_replacement/trihedral_collars.rs"]
mod trihedral_collars;
pub use trihedral_collars::{CollarWork, CornerCollar, CornerCollars, transition_rim_from_shell, prepare_transition_collars, prepare_trihedral_collars};

#[path = "region_replacement/central_loft.rs"]
mod central_loft;
pub use central_loft::{SewnCornerNetworkCandidate,OpenCornerNetwork,NetworkSupportBinding,
    CornerInternalG2Audit, CornerInternalJoin, QualifiedCornerInternalG2,
    CentralLoftCandidate, CentralLoftOptions, ContactReport, CornerAuditLimits, CornerBodyAudit,
    CornerSewLimits, FluxLimits, FluxReport, MaterialReport, ProjectionDiskReport,
    QualifiedSewnCorner, QualifiedG2SewnCorner, CornerCurvatureAudit, CornerCurvatureFace,
    SEWN_CORNER_CURVATURE_LIMIT, SewnCornerCandidate, StripFitReport, propose_trihedral_center, propose_trihedral_center_at_rim,
};
#[path = "region_replacement/central_graph.rs"]
mod central_graph;
#[path = "region_replacement/trihedral_graft.rs"]
mod trihedral_graft;
pub use trihedral_graft::{TrihedralGraftCandidate,propose_trihedral_graft};
pub use central_graph::{
    CentralGraph, CentralGraphInspection, GraphOptions, GraphGuide, inspect_central_graph, propose_central_graph, propose_shell_face_graph,
    propose_central_graph_guided,
    propose_central_graph_fair,
    propose_central_graph_refined,
    propose_central_graph_constrained, propose_central_graph_junction_constrained, GraphHessianAnchor,
    inspect_central_graph_correlated,
    trim_central_graph,
};

mod interior_lift;
pub use interior_lift::{InteriorLift, InteriorLiftProposal, propose_interior_lift};

mod interior_tile;
pub use interior_tile::{InteriorTile, InteriorTileLimits, InteriorTileProposal, propose_interior_tile, propose_curvature_limited_tile, certify_tile_rectangle_inside};

mod corner_patch_network;
pub use corner_patch_network::{CornerPatchNetwork,propose_corner_patch_network,propose_binary_corner_patch_network};

mod corner_patch_body;
pub use corner_patch_body::{CornerPatchBody,propose_corner_patch_body};

mod nurbs_edge_transition;
mod circular_rim_body;
pub use circular_rim_body::{
    CircularRimApplicationAudit, CircularRimChordAudit, CircularRimCurvatureAudit,
    CircularRimEmbeddingAudit, CircularRimSeamAudit, CircularRimSeamCheck,
    CircularRimVolumeAudit, CircularRimWallAudit, RootedCircularRim, inspect_circular_rim_g2_active_edges,
    inspect_circular_rim_g2_rooted_closure, sew_circular_rim_g2,
    sew_circular_rim_g2_with_active_candidate, sew_circular_rim_g2_with_roots,
};
pub use nurbs_edge_transition::{
    CircularRimPatch, NurbsEdgeTransition, RimLineContact, circular_rim_g2_patch, closed_rim_vertex_cycle,
    prepare_circular_rim_g2, propose_nurbs_edge_transition, rim_contact_line_root,
    rim_contact_on_affine_plane, rim_line_contact,
};

mod trim_contacts;
pub use trim_contacts::{ContactCut, ContactReplacement, RemovalAnchor, trim_and_replace_contacts};

mod four_edge_corner;
pub use four_edge_corner::{FourEdgeCorner, four_edge_corner_stock, propose_four_edge_corner};

#[path = "region_replacement/graph_contacts.rs"]
mod graph_contacts;
pub use graph_contacts::{GraphContactCut, trim_and_replace_graph_contacts, trim_and_replace_graph_contacts_g2};

#[path = "region_replacement/six_edge_corner.rs"]
mod six_edge_corner;
pub use six_edge_corner::{SixEdgeCorner,six_edge_corner_stock,propose_six_edge_corner};
pub use six_edge_corner::{SixEdgeGraphProof,inspect_six_edge_graph};

pub use six_edge_corner::propose_six_edge_corner_radii;
pub use six_edge_corner::{QualifiedSixEdgeBody,build_six_edge_corner_radii};

mod qualified_contacts;
pub use qualified_contacts::{ContactQualificationLimits, QualifiedContactBody, trim_and_replace_contacts_g2};
mod end_runout;
pub use end_runout::{QualifiedEndRunout, build_g2_end_runout, correct_runout_midpoints, fit_runout_midpoints, locate_affine_runout_target, locate_runout_support, runout_rim_reversed};
mod patch_set;
pub use patch_set::{
    PatchReplacement, SewPatch, SewnPatchSet, bind_trim_interfaces, oriented_trim_interface, trim_chain_vertex, sew_g2_patch_set, sew_g2_patch_set_with_graph_work,
};
pub use end_runout::{RunoutPanelField, RunoutPanelFields, inspect_runout_panels};

mod retained_patch_set;
pub use retained_patch_set::{OwnedSewPatch, OwnedPatchSet, RetainedPatchBody, trim_and_sew_g2_patch_set};

mod embedded_patch_set;
pub use embedded_patch_set::{EmbeddedPatchLimits, EmbeddedPatchBody, EmbeddedPatchFailure, GlobalPatchDiagnostic, trim_and_sew_embedded_g2_patch_set};

#[path = "region_replacement/contact_patch_body.rs"]
mod contact_patch_body;
pub use contact_patch_body::{
    ContactPatchBody, ContactPatchFailure, ContactRadiusLimits, ContactSkinCenter, sew_contact_g2_patch_set,
    sew_radius_qualified_contact_g2_patch_set,
};

#[path = "region_replacement/contact_end_normals.rs"]
mod contact_end_normals;
pub use contact_end_normals::{ContactEndNormals, EndNormalDiagnostic, EndNormalDecision, inspect_contact_end_normals};

pub use six_edge_corner::{IndependentCornerPanel, IndependentRadiusPanels, six_edge_longitudinal_body_candidate, six_edge_independent_body_candidate, six_edge_profile_panels, six_edge_radius_panels, six_edge_selected_body, six_edge_selected_radius_panels};

mod six_arm_seams;
pub use six_arm_seams::{SixArmSeamLayout, six_arm_seam_layout};

pub mod six_arm_chart;

mod planar_offset_rail;
pub use planar_offset_rail::{OffsetRailSpan, cubic_offset_rail};
mod planar_rim_sections;
pub use planar_rim_sections::{join_planar_rim_sections, planar_rim_sections};
mod planar_rim_trim;
pub use planar_rim_trim::{prepare_planar_rim_trim, RimContourTrim, RimWallTrim};
mod planar_rim_sew;
pub use planar_rim_sew::sew_planar_rim_candidate;
mod planar_rim_boundary;
mod planar_rim_injectivity;
mod planar_rim_pairs;
mod planar_rim_side;
pub use planar_rim_pairs::{screen_planar_rim_pairs, RimPairScreen};
pub use planar_rim_boundary::{audit_planar_rim_boundary, RimBoundaryAudit};

/// Verify each entire support of a bounded sewn candidate, including its interiors.
pub fn planar_rim_unverified_faces(model: &crate::Model) -> Result<Vec<usize>> {
    model.validate()?;
    let mut remaining=Vec::new();
    let mut spans=0usize;
    for (i,face) in model.faces.iter().enumerate() {
        let s=&face.surface;
        spans+=s.control_points.len();
        if spans>100_000 {return Err(refused("Rim face proof exceeds its control row budget"));}
        if planar_rim_injectivity::strip_injective(s) {continue;}
        if !nurbs_core::surface_injectivity::certify(s,64)?.proven {remaining.push(i);}
    }
    Ok(remaining)
}

mod open_rim_frame;
pub use open_rim_frame::{OpenRimFrame, RimSupport, open_rim_frame, open_rim_g2_strip};
