//! Exact contact proof for rational patches with a common monotone height law.
use crate::{Coedge, Error, Model, Result, Surface};
use cad_predicates::{BezierIdentity, Sign};
use std::collections::BTreeSet;

fn clamped_span(knots: &[f64], degree: usize, count: usize) -> bool {
    count == degree + 1
        && degree > 0
        && knots[..count].iter().all(|&k| k == knots[0])
        && knots[count..].iter().all(|&k| k == knots[count])
}

fn edge_row(surface: &Surface, coedge: &Coedge) -> Option<usize> {
    let count = surface.control_points.len();
    let columns = surface.control_points[0].len();
    let p = &coedge.pcurve;
    let [a, b] = p.control_points.as_slice() else {
        return None;
    };
    if coedge.trim().is_some()
        || p.degree != 1
        || p.periodic
        || a[0] != b[0]
        || surface.periodic_u
        || surface.periodic_v
        || !clamped_span(&surface.knots_u, surface.degree_u, count)
        || !clamped_span(&surface.knots_v, surface.degree_v, columns)
        || !surface
            .weights
            .iter()
            .all(|row| row[0] > 0. && row.iter().all(|w| *w == row[0]))
    {
        return None;
    }
    let v0 = surface.knots_v[surface.degree_v];
    let v1 = surface.knots_v[columns];
    if !((a[1] == v0 && b[1] == v1) || (a[1] == v1 && b[1] == v0)) {
        return None;
    }
    if a[0] == surface.knots_u[surface.degree_u] {
        Some(0)
    } else if a[0] == surface.knots_u[count] {
        Some(count - 1)
    } else {
        None
    }
}

fn side(surface: &Surface, seam: usize, boundary: &[Vec<f64>]) -> Option<Sign> {
    let mut sign = None;
    for (row, poles) in surface.control_points.iter().enumerate() {
        if row == seam {
            continue;
        }
        for p in poles {
            for q in boundary {
                let orientation = crate::shared_boundary::orient(&[&[0.; 3], q, p], Some([0, 1]))?;
                if orientation == Sign::Zero || sign.is_some_and(|old| old != orientation) {
                    return None;
                }
                sign = Some(orientation);
            }
        }
    }
    sign
}

/// Where heights are equal, both surfaces have the same normalized V.
/// At that V the common row defines a ray from the origin. Each angular
/// control row is strictly on its assigned side for every V because
/// every cross product of the two Bernstein control sets has that sign.
fn confined(surfaces: [&Surface; 2], coedges: [&Coedge; 2]) -> bool {
    let [a, b] = surfaces;
    let (Some(ra), Some(rb)) = (edge_row(a, coedges[0]), edge_row(b, coedges[1])) else {
        return false;
    };
    let boundary = &a.control_points[ra];
    if a.degree_v != b.degree_v
        || boundary != &b.control_points[rb]
        || !boundary.windows(2).all(|w| w[0][2] <= w[1][2])
        || boundary[0][2] == boundary[boundary.len() - 1][2]
        || !surfaces.iter().all(|s| {
            s.control_points
                .iter()
                .all(|row| row.iter().zip(boundary).all(|(p, q)| p[2] == q[2]))
        })
    {
        return false;
    }
    matches!(
        (side(a, ra, boundary), side(b, rb, boundary)),
        (Some(Sign::Negative), Some(Sign::Positive)) | (Some(Sign::Positive), Some(Sign::Negative))
    )
}

/// Prove contact only on a common full edge of compatible original patches,
/// including when other trim uses on their faces have active intervals.
pub fn inspect_shared_height_seams(model: &Model) -> Result<Vec<([usize; 2], usize)>> {
    if model.faces.len() > 64 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Shared height seam audit needs at most 64 faces",
        ));
    }
    let agreement = crate::boundary_agreement::verify_exact_active_edges(model, 1_000_000)?;
    let mut owners = vec![Vec::new(); model.edges.len()];
    for use_ in &agreement.uses {
        if use_
            .decision
            .as_ref()
            .is_some_and(|d| d.outcome == BezierIdentity::Equal)
        {
            owners[use_.edge].push(use_);
        }
    }
    let mut results = Vec::new();
    for (edge, uses) in owners.iter().enumerate() {
        let [a, b] = uses.as_slice() else { continue };
        if a.face != b.face
            && !model.edges[edge].degenerate
            && confined(
                [&model.faces[a.face].surface, &model.faces[b.face].surface],
                [
                    &model.loops[a.wire].coedges[a.coedge],
                    &model.loops[b.wire].coedges[b.coedge],
                ],
            )
        {
            results.push(([a.face.min(b.face), a.face.max(b.face)], edge));
        }
    }
    Ok(results)
}

/// A height row on one side of a shared transition seam reaches the
/// neighboring transition only at the authored endpoint of that seam.
pub fn inspect_shared_height_vertices(model: &Model) -> Result<Vec<([usize; 2], usize)>> {
    let seams = inspect_shared_height_seams(model)?;
    let rows = super::inspect_height_rows(model)?;
    let mut contacts = BTreeSet::new();
    for row in &rows {
        for &(pair, seam) in &seams {
            if !pair.contains(&row.other) || pair.contains(&row.face) {
                continue;
            }
            let neighbor = pair[usize::from(pair[0] == row.other)];
            let surface = &model.faces[neighbor].surface;
            if !surface
                .control_points
                .iter()
                .flatten()
                .all(|p| row.sign * (p[2] - row.height) <= 0.)
            {
                continue;
            }
            let Some(seam_ends) = super::edge_ends(model, seam) else {
                continue;
            };
            let Some(row_ends) = super::edge_ends(model, row.edge) else {
                continue;
            };
            let at_height: Vec<_> = seam_ends
                .iter()
                .enumerate()
                .filter(|(_, p)| p[2] == row.height)
                .collect();
            let [(end, point)] = at_height.as_slice() else {
                continue;
            };
            let vertex = model.edges[seam].vertices[*end];
            if model.vertices[vertex].point == **point
                && model.edges[row.edge]
                    .vertices
                    .iter()
                    .zip(row_ends)
                    .any(|(&v, p)| v == vertex && p == **point)
            {
                contacts.insert(([row.face.min(neighbor), row.face.max(neighbor)], vertex));
            }
        }
    }
    Ok(contacts.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_height_and_opposite_angular_rows_are_both_required() {
        let patch = |side: f64| Surface {
            degree_u: 1,
            degree_v: 2,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            control_points: [0., side]
                .into_iter()
                .map(|y| vec![vec![2., y, 0.], vec![2.5, y, 0.], vec![3., y, 1.]])
                .collect(),
            weights: vec![vec![1.; 3], vec![2.; 3]],
            periodic_u: false,
            periodic_v: false,
        };
        let a = patch(-1.);
        let mut b = patch(1.);
        let full = Coedge::new(0, false, crate::line(vec![0., 0.], vec![0., 1.]));
        let short = Coedge::new(0, false, crate::line(vec![0., 0.], vec![0., 0.5]));
        assert!(confined([&a, &b], [&full, &full]));
        assert!(!confined([&a, &b], [&full, &short]));
        assert!(!confined([&a, &a], [&full, &full]));
        b.control_points[1][1][2] = 0.5;
        assert!(!confined([&a, &b], [&full, &full]));
    }
}
