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
    let shared = edges(wall).filter(|c| full_use(model, c)).find_map(|c| {
        edges(other).find(|d| c.edge == d.edge && full_use(model, d))
    });
    let Some(shared) = shared else {
        return (None, 0);
    };
    let edge = shared.edge;
    let curve = &model.edges[edge].curve;
    if model.edges[edge].degenerate {
        return (None, 0);
    }
    let Some([a, b]) = edge_ends(model, edge) else {
        return (None, 0);
    };
    if a == b {
        return (None, 0);
    }
    let mut cells = 0;
    let shore = if curve.degree == 1 && curve.control_points.len() == 2 {
        None
    } else {
        let Some(shore) = curved_shore(model, other, shared, budget, &mut cells) else {
            return (None, cells);
        };
        Some(shore)
    };

    let wall = &model.faces[wall].surface;
    let other_hull = contact_controls(model, other);
    if other_hull.len() > 16 || (wall.degree_u + 1) * (wall.degree_v + 1) > 16 {
        return (None, cells);
    }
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
            if let Some((plane, inward)) = shore {
                if cells == budget {
                    return (None, cells);
                }
                cells += 1;
                if span.iter().all(|point| {
                    crate::shared_boundary::orient(&[plane[0], plane[1], plane[2], point], None)
                        .is_some_and(|sign| sign != inward)
                }) {
                    continue;
                }
            }
            let hulls = [span.as_slice(), other_hull.as_slice()];
            let (separated, used) =
                crate::control_hull_separation::inspect_poles(hulls, (budget - cells).min(32));
            cells += used;
            if separated {
                continue;
            }
            if shore.is_some() {
                return (None, cells);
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
            contact_enclosure: std::array::from_fn(|axis| {
                curve.control_points.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], pole| {
                    [lo.min(pole[axis]), hi.max(pole[axis])]
                })
            }),
            edges: vec![edge],
            vertex: None,
            joined_proof: None,
            polar_join: None,
            source_join: None,
        }),
        cells,
    )
}

// A one-sided clamped surface reaches the plane only on its natural shore.
// An exact lift of the complete shore binds every possible planar contact
// there to the shared original edge, including curved edges.
fn curved_shore<'a>(
    model: &'a Model,
    face: usize,
    use_: &crate::Coedge,
    budget: usize,
    cells: &mut usize,
) -> Option<([&'a [f64]; 3], Sign)> {
    let curve = &model.edges[use_.edge].curve;
    let [a, b, c] = curve.control_points.as_slice() else { return None };
    if curve.degree != 2 || curve.periodic || ![[0, 1], [0, 2], [1, 2]].into_iter().any(|axes| {
        crate::shared_boundary::orient(&[a, b, c], Some(axes))
            .is_some_and(|sign| sign != Sign::Zero)
    }) || *cells == budget {
        return None;
    }
    *cells += 1;
    let surface = &model.faces[face].surface;
    let counts = [surface.control_points.len(), surface.control_points[0].len()];
    let knots = [&surface.knots_u, &surface.knots_v];
    let degrees = [surface.degree_u, surface.degree_v];
    if counts[0].saturating_mul(counts[1]) > 16
        || (0..2).any(|axis| {
            let (n, d, k) = (counts[axis], degrees[axis], knots[axis]);
            d == 0 || n != d + 1
                || !k[..=d].iter().all(|&value| value == k[d])
                || !k[n..].iter().all(|&value| value == k[n])
        })
    {
        return None;
    }
    let pcurve = &use_.pcurve;
    if pcurve.periodic || pcurve.degree != 1 || pcurve.control_points.len() != 2 {
        return None;
    }
    let (fixed, shore) = (0..2).find_map(|axis| {
        let level = pcurve.control_points[0][axis];
        if pcurve.control_points[1][axis] != level {
            return None;
        }
        let other = 1 - axis;
        let domain = [knots[other][degrees[other]], knots[other][counts[other]]];
        let mut extent = [pcurve.control_points[0][other], pcurve.control_points[1][other]];
        extent.sort_by(f64::total_cmp);
        if extent != domain {
            return None;
        }
        if level == knots[axis][degrees[axis]] {
            Some((axis, 0))
        } else if level == knots[axis][counts[axis]] {
            Some((axis, counts[axis] - 1))
        } else {
            None
        }
    })?;
    let mut inward = None;
    for (u, row) in surface.control_points.iter().enumerate() {
        for (v, pole) in row.iter().enumerate() {
            let sign = crate::shared_boundary::orient(&[a, b, c, pole], None)?;
            if [u, v][fixed] == shore {
                if sign != Sign::Zero { return None; }
            } else if sign == Sign::Zero || inward.replace(sign).is_some_and(|side| side != sign) {
                return None;
            }
        }
    }
    let proof = nurbs_core::curve_surface_agreement::verify_exact(
        curve, pcurve, surface, use_.reversed, 20_000,
    ).ok()??;
    if proof.outcome != cad_predicates::BezierIdentity::Equal {
        return None;
    }
    Some(([a, b, c], inward?))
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
