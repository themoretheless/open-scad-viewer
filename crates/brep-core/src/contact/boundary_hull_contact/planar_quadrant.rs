//! Certify an exact coplanar partition bounded by a wedge.
use super::{Certificate, Model, full_use};

/// Two common straight edges bound a wedge containing one trim. The other
/// trim avoids its open interior, which connects to the unbounded exterior.
pub(crate) fn certify_partition(model: &Model, faces: [usize; 2]) -> Option<Certificate> {
    use cad_predicates::Sign;
    let certainty = faces.map(|i| &model.faces[i]);
    if !certainty.iter().all(|f| crate::face_domain::affine_support(&f.surface)) {
        return None;
    }
    let axis = (0..3).find(|&k| {
        let level = certainty[0].surface.control_points[0][0][k];
        certainty.iter().all(|f| f.surface.control_points.iter().flatten().all(|p| p[k] == level))
    })?;
    let axes = [[1, 2], [0, 2], [0, 1]][axis];
    let uses = certainty.map(|f| {
        std::iter::once(f.outer).chain(f.holes.iter().copied())
            .flat_map(|wire| &model.loops[wire].coedges)
            .collect::<Vec<_>>()
    });
    if uses.iter().flatten().any(|c| !full_use(model, c)) {
        return None;
    }
    let shared = uses[0].iter()
        .filter(|a| uses[1].iter().any(|b| a.edge == b.edge))
        .map(|c| c.edge)
        .collect::<std::collections::BTreeSet<_>>();
    let edges: [usize; 2] = shared.into_iter().collect::<Vec<_>>().try_into().ok()?;
    let line = |edge: usize| {
        let e = &model.edges[edge];
        if e.degenerate || e.curve.degree != 1 || e.curve.control_points.len() != 2 {
            return None;
        }
        super::edge_ends(model, edge)
            .filter(|p| *p == e.vertices.map(|v| model.vertices[v].point))
    };
    let lines = [line(edges[0])?, line(edges[1])?];
    let side = |i: usize, p: &[f64]| {
        crate::shared_boundary::orient(&[&lines[i][0], &lines[i][1], p], Some(axes))
    };
    let inward = [side(0, &lines[1][0])?, side(1, &lines[0][0])?];
    if inward.contains(&Sign::Zero)
        || side(0, &lines[1][1])? != inward[0]
        || side(1, &lines[0][1])? != inward[1]
    {
        return None;
    }

    let shared_vertices = edges.map(|e| model.edges[e].vertices);
    let mut inside = [true; 2];
    let mut outside = [true; 2];
    for (face, coedges) in uses.iter().enumerate() {
        for c in coedges.iter().filter(|c| !edges.contains(&c.edge)) {
            let e = &model.edges[c.edge];
            let curve = &e.curve;
            // With a single Bézier span, one strictly inside pole makes its
            // entire open arc strictly inside the corresponding half-plane.
            if e.degenerate || curve.periodic || curve.control_points.len() != curve.degree + 1
                || curve.weights.iter().any(|&w| !(w > 0.))
            {
                return None;
            }
            let ends = super::edge_ends(model, c.edge)?;
            if ends != e.vertices.map(|v| model.vertices[v].point) {
                return None;
            }
            let mut avoids = false;
            for i in 0..2 {
                let signs = curve.control_points.iter()
                    .map(|p| side(i, p)).collect::<Option<Vec<_>>>()?;
                inside[face] &= signs.contains(&inward[i])
                    && signs.iter().all(|s| *s == Sign::Zero || *s == inward[i])
                    && [signs[0], *signs.last()?].iter().zip(e.vertices).all(|(s, v)| {
                        *s != Sign::Zero || shared_vertices[i].contains(&v)
                    });
                avoids |= !signs.contains(&inward[i]);
            }
            outside[face] &= avoids;
        }
    }
    if !(inside[0] && outside[1] || inside[1] && outside[0]) {
        return None;
    }
    let enclosure = std::array::from_fn(|k| {
        lines.iter().flatten().map(|p| p[k]).fold(
            [f64::INFINITY, f64::NEG_INFINITY],
            |[lo, hi], value| [lo.min(value), hi.max(value)],
        )
    });
    Some(Certificate {
        faces,
        contact_enclosure: enclosure,
        edges: edges.to_vec(),
        vertex: None,
        joined_proof: None,
        polar_join: None,
        source_join: None,
    })
}
