//! Subdivide shared source edges once before cutting adjacent support faces.
use super::{invalid, unproven};
use crate::{Model, edge_partition, face_crossings};
use nurbs_core::Result;
use std::collections::{BTreeMap, BTreeSet};
pub struct SectionFace {
    pub source_face: usize,
    pub faces: [usize; 2],
    pub endpoints: [usize; 2],
    pub edges: Vec<usize>,
}
pub struct AutomaticNetwork {
    /// All sectors remain; no material has been removed or capped.
    pub model: Model,
    pub sections: Vec<SectionFace>,
    pub boundary_coverage: Vec<(usize, face_crossings::Report)>,
    /// Original edge, retained root ordinal and shared saved vertex.
    pub root_vertices: Vec<(usize, usize, usize)>,
    pub cells: usize,
    pub exact_work: u64,
}
/// One private transaction over adjacent original faces and one actual cutter.
/// The union of original outer edges is queried once. Every incident face uses
/// the SAME root vertex; roots are never rediscovered on rounded child edges.
/// Each requested face must have two retained roots and an admitted section.
pub fn partition_ruled_network(
    source: &Model,
    faces: &[usize],
    cutter: &Model,
    cutter_face: usize,
    tolerance_uv: f64,
    max_cells: usize,
    max_exact: u64,
) -> Result<AutomaticNetwork> {
    source.validate()?;
    cutter.validate()?;
    if !(1..=256).contains(&faces.len())
        || !(8..=100000).contains(&max_cells)
        || max_exact > 1000000
        || !tolerance_uv.is_finite()
        || tolerance_uv <= 0.
        || cutter_face >= cutter.faces.len()
    {
        return Err(invalid(
            "Need bounded original face network and actual cutter",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut edges = BTreeSet::new();
    let mut by_face = Vec::new();
    for &face in faces {
        if face >= source.faces.len() || !seen.insert(face) {
            return Err(invalid("Section faces must be distinct original faces"));
        }
        let ring = &source.loops[source.faces[face].outer].coedges;
        let owned = ring.iter().map(|c| c.edge).collect::<BTreeSet<_>>();
        if !(3..=256).contains(&ring.len()) || owned.len() != ring.len() {
            return Err(unproven("Section needs distinct bounded outer edges"));
        }
        edges.extend(owned.iter().copied());
        by_face.push(owned);
    }
    if edges.len() > 4096 {
        return Err(invalid("Original section-edge union exceeds its bound"));
    }
    let mut model = source.clone();
    let mut cells = 0;
    let mut exact_work = 0;
    let mut root_vertices = Vec::new();
    let mut boundary_coverage = Vec::new();
    let mut roots = BTreeMap::new();
    for edge in edges {
        if cells == max_cells {
            return Err(unproven("Shared network boundary work exhausted"));
        }
        let split = edge_partition::partition_all_at_face(
            &model,
            edge,
            cutter,
            cutter_face,
            tolerance_uv,
            max_cells - cells,
        )?;
        cells += split.cells;
        let mut owned = Vec::new();
        for (ordinal, (&index, &vertex)) in split
            .coverage
            .eligible
            .iter()
            .zip(&split.vertices)
            .enumerate()
        {
            owned.push((vertex, split.coverage.roots[index].root.position_bounds));
            root_vertices.push((edge, ordinal, vertex));
        }
        roots.insert(edge, owned);
        boundary_coverage.push((edge, split.coverage));
        model = split.model;
    }
    let mut sections = Vec::new();
    for (&face, edges) in faces.iter().zip(by_face) {
        let owned = edges
            .iter()
            .flat_map(|edge| roots[edge].iter().copied())
            .collect::<Vec<_>>();
        let (cut, endpoints, stage_cells) = super::automatic_partition::partition_prebound(
            &model,
            face,
            cutter,
            cutter_face,
            &owned,
            crate::face_cut::CutLimits {
                tolerance_uv,
                max_cells: max_cells - cells,
                max_exact: max_exact - exact_work,
            },
        )?;
        cells += stage_cells;
        exact_work += cut.exact_work;
        sections.push(SectionFace {
            source_face: face,
            faces: cut.faces,
            endpoints,
            edges: cut.edges,
        });
        model = cut.model;
    }
    model.refresh_change_set(&[source]);
    Ok(AutomaticNetwork {
        model,
        sections,
        boundary_coverage,
        root_vertices,
        cells,
        exact_work,
    })
}

/// A private cut of all original shell faces incident to one corner.
pub struct CornerSection {
    pub network: AutomaticNetwork,
    pub corner_sectors: Vec<usize>,
    pub rim_vertices: Vec<usize>,
}

/// Section the whole corner fan with a common cutter. Select the material
/// sectors by their original vertex, and require one closed rim before the
/// resulting sectors can be used by a replacement builder.
pub fn partition_corner_fan(
    source: &Model,
    shell: usize,
    vertex: usize,
    cutter: &Model,
    cutter_face: usize,
    limits: super::CutLimits,
) -> Result<CornerSection> {
    source.validate()?;
    let shell = source.shells.get(shell).filter(|shell| shell.closed)
        .ok_or_else(|| invalid("Corner section requires a closed original shell"))?;
    let edges_of = |model: &Model, face: usize| {
        let f = &model.faces[face];
        std::iter::once(f.outer).chain(f.holes.iter().copied()).flat_map(|w|
            model.loops[w].coedges.iter().map(|c| c.edge)).collect::<Vec<_>>()
    };
    let contains_corner = |model: &Model, face: usize| {
        edges_of(model, face).iter().any(|&e| model.edges[e].vertices.contains(&vertex))
    };
    let faces = shell.faces.iter().map(|f| f.face)
        .filter(|&f| contains_corner(source, f)).collect::<Vec<_>>();
    if faces.len() < 3 {
        return Err(invalid("Expected at least three original corner supports"));
    }
    let network = partition_ruled_network(
        source, &faces, cutter, cutter_face,
        limits.tolerance_uv, limits.max_cells, limits.max_exact,
    )?;
    let mut corner_sectors = Vec::with_capacity(faces.len());
    let mut incidents = BTreeMap::<usize, usize>::new();
    let mut rim = BTreeSet::new();
    for section in &network.sections {
        let [a, b] = section.faces;
        let sector = match [a, b].map(|f| contains_corner(&network.model, f)) {
            [true, false] => a,
            [false, true] => b,
            _ => return Err(unproven("Section does not separate the corner on each support")),
        };
        corner_sectors.push(sector);
        rim.extend(section.edges.iter().copied());
        for edge in edges_of(&network.model, sector) {
            *incidents.entry(edge).or_default() += 1;
        }
    }
    if incidents.iter().any(|(e, n)| *n != if rim.contains(e) { 1 } else { 2 })
        || rim.iter().any(|e| !incidents.contains_key(e))
    {
        return Err(unproven("Cut edges do not bound precisely the corner sectors"));
    }
    let rim_vertices = crate::region_replacement::closed_rim_vertex_cycle(
        rim.into_iter().map(|edge| network.model.edges[edge].vertices),
    ).map_err(|_| unproven("Corner cut does not have one simple closed rim"))?;
    Ok(CornerSection { network, corner_sectors, rim_vertices })
}
