//! Broad phase for a sewn rim. Strictly separated positive rational support
//! hulls cannot intersect. Pairs left over need trimmed-face contact tests.
use super::refused;
use crate::Model;
use nurbs_core::Result;
use std::collections::BTreeSet;

pub struct RimPairScreen {
    pub total: usize,
    /// Contacts confined to one common topological vertex (face A, face B, vertex).
    pub vertex_contacts: Vec<[usize; 3]>,
    pub edge_contacts: Vec<[usize; 3]>,
    pub pending: Vec<[usize; 2]>,
}

pub fn screen_planar_rim_pairs(model: &Model, max_pairs: usize) -> Result<RimPairScreen> {
    model.validate()?;
    let n = model.faces.len();
    let total = n
        .checked_mul(n.saturating_sub(1))
        .map(|v| v / 2)
        .filter(|&v| v <= max_pairs)
        .ok_or_else(|| refused("Rim pair budget exceeded"))?;
    // Integer normals avoid trigonometric rounding. Both families include
    // diagonals between the two horizontal axes; z is bounded separately.
    let directions: Vec<_> = (-8..=8)
        .map(|k| (8., f64::from(k)))
        .chain((-7..=7).map(|k| (f64::from(k), 8.)))
        .collect();
    let mut bounds = Vec::with_capacity(n);
    let mut vertex_sets = Vec::with_capacity(n);
    let mut boxes = Vec::with_capacity(n);
    for face in &model.faces {
        let vertices: BTreeSet<_> = std::iter::once(face.outer)
            .chain(face.holes.iter().copied())
            .flat_map(|w| &model.loops[w].coedges)
            .flat_map(|c| model.edges[c.edge].vertices)
            .collect();
        vertex_sets.push(vertices);
        let mut bbox = [(f64::INFINITY, f64::NEG_INFINITY); 3];
        let s = &face.surface;
        if !s.weights.iter().flatten().all(|w| w.is_finite() && *w > 0.) {
            return Err(refused("Rim separation requires positive control weights"));
        }
        let mut intervals = vec![(f64::INFINITY, f64::NEG_INFINITY); directions.len() + 1];
        for p in s.control_points.iter().flatten() {
            for (k, range) in bbox.iter_mut().enumerate() {
                range.0 = range.0.min(p[k]);
                range.1 = range.1.max(p[k]);
            }
            intervals[0].0 = intervals[0].0.min(p[2]);
            intervals[0].1 = intervals[0].1.max(p[2]);
            for (&(a, b), range) in directions.iter().zip(&mut intervals[1..]) {
                let y = b * p[1];
                let lo = p[0].mul_add(a, y.next_down()).next_down();
                let hi = p[0].mul_add(a, y.next_up()).next_up();
                if !lo.is_finite() || !hi.is_finite() {
                    *range = (f64::NEG_INFINITY, f64::INFINITY);
                } else {
                    range.0 = range.0.min(lo);
                    range.1 = range.1.max(hi);
                }
            }
        }
        bounds.push(intervals);
        boxes.push(bbox);
    }
    super::audit_planar_rim_boundary(model)?;
    let mut edge_contacts = Vec::new();
    let mut vertex_contacts = Vec::new();
    let mut pending = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let separated = bounds[i]
                .iter()
                .zip(&bounds[j])
                .any(|(a, b)| a.1 < b.0 || b.1 < a.0);
            if !separated {
                let mut common = vertex_sets[i].intersection(&vertex_sets[j]);
                if let Some(&v) = common.next() {
                    if common.next().is_none() {
                        let q = &model.vertices[v].point;
                        let axes: Vec<_> = (0..3)
                            .filter(|&k| {
                                let (a, b) = (boxes[i][k], boxes[j][k]);
                                (a.1 == q[k] && b.0 == q[k]) || (b.1 == q[k] && a.0 == q[k])
                            })
                            .collect();
                        // A convex combination on an extremal plane uses only poles
                        // on that plane. Intersect all such plane restrictions.
                        if !axes.is_empty()
                            && [i, j].into_iter().all(|f| {
                                let mut surviving = model.faces[f]
                                    .surface
                                    .control_points
                                    .iter()
                                    .flatten()
                                    .filter(|p| axes.iter().all(|&k| p[k] == q[k]));
                                surviving.next().is_some_and(|p| p.as_slice() == q)
                                    && surviving.all(|p| p.as_slice() == q)
                            })
                        {
                            vertex_contacts.push([i, j, v]);
                            continue;
                        }
                    }
                }
                let side = [(i, j), (j, i)].into_iter().find_map(|(f, g)| {
                    (0..3).find_map(|axis| {
                        let (a, b) = (boxes[f][axis], boxes[g][axis]);
                        [(a.0, b.1, true), (a.1, b.0, false)].into_iter().find_map(
                            |(level, other, above)| {
                                if level != other {
                                    return None;
                                }
                                super::planar_rim_side::owned_side(model, f, g, axis, level, above)
                            },
                        )
                    })
                });
                if let Some(edge) =
                    side.or_else(|| super::planar_rim_side::radial_edge(model, i, j))
                {
                    edge_contacts.push([i, j, edge]);
                } else {
                    pending.push([i, j]);
                }
            }
        }
    }
    Ok(RimPairScreen {
        total,
        vertex_contacts,
        edge_contacts,
        pending,
    })
}
