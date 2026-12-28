//! A face split by several straight cuts whose ends may lie on any of its
//! wires. A cut between two wires joins them, a cut between two places of
//! one wire divides it; only the final wires have to bound regions.
use super::*;

/// A cut through more holes than this is better drawn as a region.
const CUTS: usize = 16;

/// Where a vertex stands on the wires of the face.
fn place(m: &Model, f: &Face, vertex: usize) -> Result<[f64; 2]> {
    let mut found = None;
    for wire in std::iter::once(&f.outer).chain(&f.holes) {
        for coedge in &m.loops[*wire].coedges {
            if m.edges[coedge.edge].vertices[usize::from(coedge.reversed)] != vertex {
                continue;
            }
            if found.is_some() {
                return Err(refused(format!(
                    "Vertex {vertex} occurs more than once on the boundary of the face"
                )));
            }
            let curves = active_coedge_pcurves(&f.surface, coedge)?;
            let first = curves
                .first()
                .ok_or_else(|| refused("Empty owner interval"))?;
            found = Some(start(first)?);
        }
    }
    found.ok_or_else(|| {
        refused(format!(
            "Vertex {vertex} is not on the boundary of the face"
        ))
    })
}

/// Pass every wire of the face through one cut.
fn thread(
    m: &Model,
    wires: &mut Vec<Vec<Coedge>>,
    ends: [usize; 2],
    edge: usize,
    [forward, back]: [Curve; 2],
) -> Result<()> {
    let find = |vertex: usize| {
        wires.iter().enumerate().find_map(|(w, wire)| {
            wire.iter()
                .position(|c| m.edges[c.edge].vertices[usize::from(c.reversed)] == vertex)
                .map(|i| (w, i))
        })
    };
    let [Some((a, i)), Some((b, j))] = ends.map(find) else {
        return Err(refused("A cut has lost its end"));
    };
    let there = Coedge::new(edge, false, forward);
    let again = Coedge::new(edge, true, back);
    let mut first = std::mem::take(&mut wires[a]);
    first.rotate_left(i);
    if a == b {
        let count = first.len();
        let mut second = first.split_off((j + count - i) % count);
        first.push(again);
        second.push(there);
        wires[a] = first;
        wires.push(second);
    } else {
        let mut second = std::mem::take(&mut wires[b]);
        second.rotate_left(j);
        first.push(there);
        first.append(&mut second);
        first.push(again);
        wires[a] = first;
        wires.remove(b);
    }
    Ok(())
}

fn curves(surface: &Surface, wire: &[Coedge]) -> Result<Vec<Curve>> {
    let mut out = vec![];
    for coedge in wire {
        out.extend(active_coedge_pcurves(surface, coedge)?);
    }
    Ok(out)
}

/// The outer wire of every region with its holes; the region that keeps the
/// first edge of the original outer wire comes first.
fn regions(
    surface: &Surface,
    wires: Vec<Vec<Coedge>>,
    old_edges: usize,
    first_edge: usize,
) -> Result<Vec<Vec<Vec<Coedge>>>> {
    let mut found: Vec<Vec<Vec<Coedge>>> = vec![];
    let mut rims = vec![];
    let mut holes = vec![];
    for wire in wires {
        let mut own = BTreeSet::new();
        if !wire.iter().all(|c| own.insert(c.edge)) {
            return Err(refused(
                "The cuts do not divide the face: both sides of a cut belong to one region",
            ));
        }
        let rim = curves(surface, &wire)?;
        // One wire is certified as an outer one, so a hole needs to be read
        // backwards.
        match profile::certify(std::slice::from_ref(&rim), 1e-10) {
            Ok(_) => {
                found.push(vec![wire]);
                rims.push(rim);
            }
            Err(error) => {
                let back = (rim.iter().rev())
                    .map(Curve::reverse)
                    .collect::<Result<Vec<_>>>()?;
                profile::certify(&[back], 1e-10).map_err(|_| error)?;
                holes.push(wire);
            }
        }
    }
    for wire in holes {
        // An old edge belongs to this wire only, so a point inside it lies
        // on no outer wire. The point proposes the region; the regions
        // themselves are proven afterwards.
        let old = wire
            .iter()
            .find(|c| c.edge < old_edges)
            .ok_or_else(|| refused("A hole consists of cuts only"))?;
        let curve = active_coedge_pcurves(surface, old)?.swap_remove(0);
        let [lo, hi] = curve.domain();
        let p: [f64; 2] = (curve.evaluate(0.5 * (lo + hi))?.point.as_slice())
            .try_into()
            .map_err(|_| refused("Expected a UV point"))?;
        let around = profile::certify_point_winding(&rims, p)?.windings;
        let mut owners = around.iter().enumerate().filter(|(_, w)| **w != 0);
        match (owners.next(), owners.next()) {
            (Some((k, 1)), None) => found[k].push(wire),
            _ => {
                return Err(refused(
                    "A hole cannot be assigned uniquely to a split region",
                ));
            }
        }
    }
    if found.len() < 2 {
        return Err(refused("The cuts do not divide the face"));
    }
    let main = found
        .iter()
        .position(|r| r[0].iter().any(|c| c.edge == first_edge))
        .unwrap_or(0);
    let main = found.remove(main);
    found.insert(0, main);
    Ok(found)
}

/// Split a face by straight UV cuts between pairs of its vertices, which may
/// lie on the outer wire or on holes. Together the cuts must divide the
/// face. New faces follow the existing ones and new edges follow the cuts.
pub fn split_face_along_cuts(source: &Model, face: usize, cuts: &[[usize; 2]]) -> Result<Model> {
    if cuts.is_empty() || cuts.len() > CUTS {
        return Err(refused(format!("Give from 1 to {CUTS} cuts")));
    }
    validate_staged(source)?;
    let rings = chart_boundary(source, face)?;
    let f = &source.faces[face];
    if let &[[a, b]] = cuts {
        let outer = |v| position(source, f, v).is_ok();
        if outer(a) && outer(b) {
            return split_face_at_vertices(source, face, [a, b]);
        }
    }
    let mut ends = BTreeSet::new();
    if !cuts.iter().flatten().all(|&v| ends.insert(v)) {
        return Err(refused("Every cut needs two vertices of its own"));
    }
    let mut wires: Vec<_> = std::iter::once(&f.outer)
        .chain(&f.holes)
        .map(|&w| source.loops[w].coedges.clone())
        .collect();
    let first_edge = wires[0][0].edge;
    let mut m = source.clone();
    let mut lines: Vec<[Curve; 2]> = vec![];
    for &[a, b] in cuts {
        let (curve, sides) = cut(
            &f.surface,
            place(source, f, a)?,
            place(source, f, b)?,
            source.tolerance_mm,
        )?;
        profile::check_open_cut(&rings, &sides[0])?;
        for line in &lines {
            profile::check_open_cut(&[line.to_vec()], &sides[0])?;
            profile::check_open_cut(&[sides.to_vec()], &line[0])?;
        }
        m.edges.push(Edge {
            degenerate: false,
            vertices: [a, b],
            curve,
        });
        thread(&m, &mut wires, [a, b], m.edges.len() - 1, sides.clone())?;
        lines.push(sides);
    }
    let regions = regions(&f.surface, wires, source.edges.len(), first_edge)?;
    let kept = install(source, &mut m, face, regions);
    let children: Vec<usize> = std::iter::once(face)
        .chain(source.faces.len()..m.faces.len())
        .collect();
    for &child in &children {
        chart_boundary(&m, child)?;
    }
    name(source, &mut m, face, &children, &kept)?;
    validate_staged(&m)?;
    Ok(m)
}

/// Write the regions into the model. Returns the old number of every wire
/// that has not changed.
fn install(
    source: &Model,
    m: &mut Model,
    face: usize,
    regions: Vec<Vec<Vec<Coedge>>>,
) -> Vec<Option<usize>> {
    let mut faces = source.faces.clone();
    let mut loops = vec![];
    let mut kept = vec![];
    for (k, f) in faces.iter_mut().enumerate() {
        if k == face {
            continue;
        }
        for wire in std::iter::once(&mut f.outer).chain(&mut f.holes) {
            kept.push(Some(*wire));
            loops.push(source.loops[*wire].clone());
            *wire = loops.len() - 1;
        }
    }
    let old = &source.faces[face];
    for (k, region) in regions.into_iter().enumerate() {
        let start = loops.len();
        for coedges in region {
            kept.push(
                std::iter::once(&old.outer)
                    .chain(&old.holes)
                    .copied()
                    .find(|&w| source.loops[w].coedges == coedges),
            );
            loops.push(Loop { coedges });
        }
        let part = Face {
            surface: old.surface.clone(),
            outer: start,
            holes: (start + 1..loops.len()).collect(),
        };
        if k == 0 {
            faces[face] = part;
            continue;
        }
        let number = faces.len();
        faces.push(part);
        for shell in &mut m.shells {
            if let Some(at) = shell.faces.iter().position(|u| u.face == face) {
                let reversed = shell.faces[at].reversed;
                shell.faces.push(FaceUse {
                    face: number,
                    reversed,
                });
            }
        }
    }
    m.faces = faces;
    m.loops = loops;
    kept
}

fn name(
    source: &Model,
    m: &mut Model,
    face: usize,
    children: &[usize],
    kept: &[Option<usize>],
) -> Result<()> {
    let old = source.edges.len();
    m.rebuild_topology_ids();
    retain_metadata(m, source);
    m.1.edges[..old].copy_from_slice(&source.1.edges);
    for id in &mut m.1.edges[old..] {
        *id = occurrence(source, face, *id, "cut");
    }
    for (id, before) in m.1.loops.iter_mut().zip(kept) {
        if let Some(w) = before {
            *id = source.1.loops[*w];
        }
    }
    for (k, id) in m.1.faces.iter_mut().enumerate() {
        if children.contains(&k) {
            *id = occurrence(source, face, *id, "face");
        } else {
            *id = source.1.faces[k];
        }
    }
    let parents = vec![source.1.faces[face]];
    let mut names: Vec<_> = children.iter().map(|&k| m.1.faces[k]).collect();
    m.1.lineage
        .extend(face_lineage(parents.clone(), names.clone()));
    m.refresh_change_set(&[source]);
    names.sort_unstable();
    let split = m.1.change_set.changes.iter().any(|c| {
        let mut found = c.children.clone();
        found.sort_unstable();
        c.kind == crate::ChangeKind::Split && c.parents == parents && found == names
    });
    if split {
        Ok(())
    } else {
        Err(refused("Split faces require an acyclic ownership relation"))
    }
}
