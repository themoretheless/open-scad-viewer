//! Pairwise Boolean by surface arrangement (ADR 0013).
//!
//! The edges of each solid are intersected with the faces of the other; every cut face is
//! filled again along the resulting curve, and the parts on the wanted side are kept. All
//! decisions are exact signs of the input coordinates (see [`exact`]), so the pieces always
//! close; only the coordinates of new vertices are rounded. The cost grows with the
//! number of faces that meet, not with their product.
use super::{Budget, Operation};
use crate::pause::pause;
use crate::{Mesh, Result, cross, sub};
use rustc_hash::FxHashMap;
mod clean;
mod crossings;
mod exact;
mod fill;
#[cfg(test)]
mod tests;

pub(super) type Triangle = [usize; 3];
/// Why the arrangement gives the pair back; the caller keeps its own refusal.
#[derive(Debug, Clone, Copy)]
pub(super) struct Broken(pub &'static str);

struct Surface {
    points: Vec<super::Point>,
    triangles: Vec<Triangle>,
}
impl Surface {
    fn new(mesh: &Mesh) -> Self {
        Self {
            points: mesh.positions.as_chunks::<3>().0.to_vec(),
            triangles: mesh.indices.as_chunks::<3>().0.to_vec(),
        }
    }
}

/// Distance between places that differ only by the rounding of a transformation, in the unit cube.
const ROUNDING: f64 = 1e-12;

/// Gives coordinates that differ only by rounding one value in both operands, so that faces
/// meant to touch do touch: 0.1 + 0.2 is not 0.3.
fn snap(surfaces: &mut [Surface; 2]) {
    // Whole vertices first: the operands may be turned and share no level.
    let mut corners = super::operation::Vertices::new(ROUNDING);
    for p in surfaces.iter_mut().flat_map(|s| &mut s.points) {
        let id = corners.insert(*p);
        *p = corners.points[id];
    }
    for k in 0..3 {
        let mut levels: Vec<(f64, usize)> = surfaces
            .iter()
            .enumerate()
            .flat_map(|(own, s)| s.points.iter().map(move |p| (p[k], own)))
            .collect();
        levels.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // The value that most vertices of the first operand have stands for its level: a solid
        // that grows step by step stays where it is.
        let (lowest, common): (Vec<f64>, Vec<f64>) = levels
            .chunk_by(|a, b| b.0 - a.0 <= ROUNDING)
            .filter_map(|level| {
                let same = level
                    .chunk_by(|a, b| a == b)
                    .max_by_key(|same| (same[0].1 == 0, same.len()))?;
                Some((level[0].0, same[0].0))
            })
            .unzip();
        for p in surfaces.iter_mut().flat_map(|s| &mut s.points) {
            p[k] = common[lowest.partition_point(|&x| x <= p[k]) - 1];
        }
    }
}

/// Faces of one operand that lie on the wanted side of the other.
struct Kept {
    inside: bool,
    flip: bool,
}

/// The kept rings of a cut face as cycles of vertices, the face on their left.
fn rings(
    next: &FxHashMap<usize, usize>,
    starts: &[usize],
) -> std::result::Result<Vec<Vec<usize>>, Broken> {
    let mut seen = rustc_hash::FxHashSet::default();
    let mut rings = Vec::new();
    for &start in starts {
        if !seen.insert(start) {
            continue;
        }
        let mut ring = vec![start];
        let mut at = start;
        loop {
            at = *next
                .get(&at)
                .ok_or(Broken("the border of a cut face is open"))?;
            if at == start {
                break;
            }
            if !seen.insert(at) {
                return Err(Broken("the border of a cut face branches"));
            }
            ring.push(at);
        }
        rings.push(ring);
    }
    Ok(rings)
}

/// Directed border pieces of one cut face. Vertices of the operand start at `offset`.
fn border(
    t: Triangle,
    offset: usize,
    cuts: &crossings::Cuts,
    inside: bool,
    segments: &[[usize; 2]],
) -> std::result::Result<Vec<Vec<usize>>, Broken> {
    let mut next = FxHashMap::default();
    let mut starts = Vec::new();
    let mut add = |from: usize, to: usize| {
        starts.push(from);
        match next.insert(from, to) {
            None => Ok(()),
            Some(_) => Err(Broken("the border of a cut face branches")),
        }
    };
    for k in 0..3 {
        let (from, to) = (t[k], t[(k + 1) % 3]);
        let mut at = offset + from;
        let mut here = cuts.inside[from];
        let list = cuts
            .edges
            .get(&crossings::edge(from, to))
            .map_or(&[][..], Vec::as_slice);
        let mut step = |c: &crossings::Crossing| {
            if (c.exits == (from < to)) != here {
                return Err(Broken("crossings of an edge are out of order"));
            }
            if here == inside {
                add(at, c.vertex)?;
            }
            (at, here) = (c.vertex, !here);
            Ok(())
        };
        if from < to {
            list.iter().try_for_each(&mut step)?;
        } else {
            list.iter().rev().try_for_each(&mut step)?;
        }
        if here == inside {
            add(at, offset + to)?;
        }
    }
    for &[from, to] in segments {
        if inside {
            add(to, from)?
        } else {
            add(from, to)?
        }
    }
    rings(&next, &starts)
}

/// Projection along the dominant axis of the face, keeping its turn.
fn flatten(points: &[super::Point], t: Triangle) -> [usize; 2] {
    let p = t.map(|v| points[v]);
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let axis = (0..3)
        .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
        .unwrap_or(2);
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    if n[axis] >= 0. { [u, v] } else { [v, u] }
}

/// The result and the tag of the input face behind each triangle, or why the pair is given back.
pub(super) async fn boolean(
    a: &Mesh,
    b: &Mesh,
    tags: [&[u32]; 2],
    operation: Operation,
    eps: f64,
    budget: &mut Budget,
) -> Result<std::result::Result<(Mesh, Vec<u32>), Broken>> {
    let mut spent = Ok(());
    let mut work = |amount: usize| {
        budget.tick(amount).map_err(|e| {
            spent = Err(e);
            Broken("work budget")
        })
    };
    let result = pieces(a, b, tags, operation, eps, &mut work).await;
    spent?;
    Ok(result)
}

/// Cut faces filled between two pauses.
const FILLED: usize = 512;

async fn pieces(
    a: &Mesh,
    b: &Mesh,
    tags: [&[u32]; 2],
    operation: Operation,
    eps: f64,
    work: &mut dyn FnMut(usize) -> std::result::Result<(), Broken>,
) -> std::result::Result<(Mesh, Vec<u32>), Broken> {
    let mut surfaces = [Surface::new(a), Surface::new(b)];
    snap(&mut surfaces);
    // The second solid grows where touching solids must join or coincident faces must
    // disappear, and shrinks where contact alone is no common volume.
    let grows = operation != Operation::Intersection;
    let sides = [
        crossings::Side::new(&surfaces[0], None),
        crossings::Side::new(&surfaces[1], Some(grows)),
    ];
    let arrangement = crossings::arrange(&sides, eps, work).await?;
    let keep = match operation {
        Operation::Union => [(false, false), (false, false)],
        Operation::Intersection => [(true, false), (true, false)],
        Operation::Difference => [(false, false), (true, true)],
    }
    .map(|(inside, flip)| Kept { inside, flip });
    let offsets = [0, surfaces[0].points.len()];
    let mut soup = clean::Soup {
        points: surfaces[0].points.clone(),
        triangles: vec![],
        tags: vec![],
    };
    soup.points.extend_from_slice(&surfaces[1].points);
    soup.points.extend_from_slice(&arrangement.points);
    for own in 0..2 {
        let mut segments = FxHashMap::<usize, Vec<[usize; 2]>>::default();
        for (pair, [from, to]) in &arrangement.segments {
            segments.entry(pair[own]).or_default().push(if own == 0 {
                [*from, *to]
            } else {
                [*to, *from]
            });
        }
        let cuts = &arrangement.cuts[own];
        let mut filled = 0;
        for (i, &t) in surfaces[own].triangles.iter().enumerate() {
            let inner = segments.get(&i).map_or(&[][..], Vec::as_slice);
            let whole = inner.is_empty()
                && (0..3).all(|k| {
                    !cuts
                        .edges
                        .contains_key(&crossings::edge(t[k], t[(k + 1) % 3]))
                });
            let first = soup.triangles.len();
            if whole {
                if cuts.inside[t[0]] == keep[own].inside {
                    soup.triangles.push(t.map(|v| v + offsets[own]));
                }
            } else {
                filled += 1;
                if filled % FILLED == 0 {
                    pause().await;
                }
                let rings = border(t, offsets[own], cuts, keep[own].inside, inner)?;
                let axes = flatten(&surfaces[own].points, t);
                let mut ids = Vec::new();
                let mut flat = Vec::new();
                let local = rings
                    .into_iter()
                    .map(|ring| {
                        ring.into_iter()
                            .map(|v| {
                                ids.push(v);
                                flat.push(axes.map(|k| soup.points[v][k]));
                                ids.len() - 1
                            })
                            .collect()
                    })
                    .collect();
                work(16 * ids.len() + 1)?;
                soup.triangles.extend(
                    fill::fill(&flat, local, eps)?
                        .iter()
                        .map(|t| t.map(|v| ids[v])),
                );
            }
            if keep[own].flip {
                soup.triangles[first..]
                    .iter_mut()
                    .for_each(|t| t.swap(1, 2));
            }
            soup.tags.resize(soup.triangles.len(), tags[own][i]);
        }
    }
    pause().await;
    let soup = clean::clean(soup, eps)?;
    pause().await;
    let mut remap = vec![usize::MAX; soup.points.len()];
    let mut mesh = Mesh {
        positions: vec![],
        indices: vec![],
        uv: None,
    };
    for v in soup.triangles.iter().flatten() {
        if remap[*v] == usize::MAX {
            remap[*v] = mesh.positions.len() / 3;
            mesh.positions.extend(soup.points[*v]);
        }
        mesh.indices.push(remap[*v]);
    }
    Ok((mesh, soup.tags))
}
