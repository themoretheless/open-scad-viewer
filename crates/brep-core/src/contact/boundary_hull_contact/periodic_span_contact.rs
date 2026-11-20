//! A native span cover can localize periodic carrier contact to an owned edge
//! even when the control hull of the complete carrier wraps around the other face.
use super::{Certificate, Model, contact_controls, edge_ends, full_use};
use cad_predicates::Sign;

pub(crate) fn certify(
    model: &Model,
    faces: [usize; 2],
    budget: usize,
) -> (Option<Certificate>, usize) {
    let periodic = faces.map(|id| {
        let s = &model.faces[id].surface;
        s.periodic_u || s.periodic_v
    });
    let (wall, other) = match periodic {
        [true, false] => (faces[0], faces[1]),
        [false, true] => (faces[1], faces[0]),
        _ => return (None, 0),
    };
    let edges = |id: usize| {
        let face = &model.faces[id];
        std::iter::once(face.outer)
            .chain(face.holes.iter().copied())
            .flat_map(|id| &model.loops[id].coedges)
    };
    let shared = edges(wall).find(|c| {
        full_use(model, c) && edges(other).any(|d| c.edge == d.edge && full_use(model, d))
    });
    let Some(shared) = shared else {
        return (None, 0);
    };
    let edge = shared.edge;
    let curve = &model.edges[edge].curve;
    if curve.degree != 1 || curve.control_points.len() != 2 || model.edges[edge].degenerate {
        return (None, 0);
    }
    let Some([a, b]) = edge_ends(model, edge) else {
        return (None, 0);
    };
    if a == b {
        return (None, 0);
    }

    let wall = &model.faces[wall].surface;
    let other_hull = contact_controls(model, other);
    if other_hull.len() > 16 || (wall.degree_u + 1) * (wall.degree_v + 1) > 16 {
        return (None, 0);
    }
    let mut cells = 0;
    for u in wall.degree_u..wall.control_points.len() {
        if wall.knots_u[u] == wall.knots_u[u + 1] {
            continue;
        }
        for v in wall.degree_v..wall.control_points[0].len() {
            if wall.knots_v[v] == wall.knots_v[v + 1] {
                continue;
            }
            if cells == budget {
                return (None, cells);
            }
            cells += 1;
            let span: Vec<_> = wall.control_points[u - wall.degree_u..=u]
                .iter()
                .flat_map(|row| row[v - wall.degree_v..=v].iter().map(Vec::as_slice))
                .collect();
            let hulls = [span.as_slice(), other_hull.as_slice()];
            let (separated, used) =
                crate::control_hull_separation::inspect_poles(hulls, (budget - cells).min(32));
            cells += used;
            if separated {
                continue;
            }
            let mut confined = false;
            for &candidate in hulls.into_iter().flatten() {
                if cells == budget {
                    break;
                }
                cells += 1;
                if edge_plane_confines(hulls, [&a, &b, candidate]) {
                    confined = true;
                    break;
                }
            }
            if !confined {
                return (None, cells);
            }
        }
    }
    (
        Some(Certificate {
            faces,
            contact_enclosure: std::array::from_fn(|k| [a[k].min(b[k]), a[k].max(b[k])]),
            edges: vec![edge],
            vertex: None,
            joined_proof: None,
            polar_join: None,
            source_join: None,
        }),
        cells,
    )
}

fn edge_plane_confines(hulls: [&[&[f64]]; 2], [a, b, c]: [&[f64]; 3]) -> bool {
    let mut side = [None, None];
    let mut confined = [true; 2];
    for (i, hull) in hulls.into_iter().enumerate() {
        for &point in hull {
            let Some(sign) = crate::shared_boundary::orient(&[a, b, c, point], None) else {
                return false;
            };
            if sign == Sign::Zero {
                confined[i] &= (0..3)
                    .all(|k| a[k].min(b[k]) <= point[k] && point[k] <= a[k].max(b[k]))
                    && [[0, 1], [0, 2], [1, 2]].into_iter().all(|axes| {
                        crate::shared_boundary::orient(&[a, b, point], Some(axes))
                            == Some(Sign::Zero)
                    });
            } else if side[i]
                .replace(sign)
                .is_some_and(|previous| previous != sign)
            {
                return false;
            }
        }
    }
    (confined[0] || confined[1]) && side[0] != side[1]
}
