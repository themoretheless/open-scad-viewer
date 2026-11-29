//! Exact transverse jet comparison in the common angular Bernstein basis.
use super::refused;
use crate::Model;
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};
use nurbs_core::{Result, surface::Surface};

fn exact(x: f64) -> Option<Q> {
    // Model validation guarantees finite controls.
    Q::from_float(x)
}

fn same_angular_basis(a: &Surface, b: &Surface) -> bool {
    a.degree_u == 2
        && a.knots_u == b.knots_u
        && a.control_points.len() == b.control_points.len()
        && a.weights
            .iter()
            .zip(&b.weights)
            .all(|(left, right)| left.iter().chain(right).all(|w| *w == left[0]))
}

fn match_rail(patch: &Surface, end: usize, support: &Surface, other_end: usize) -> bool {
    if support.degree_v != 1
        || support.knots_v != [0., 0., 1., 1.]
        || !same_angular_basis(support, patch)
    {
        return false;
    }
    let mut scale = None;
    for (q, s) in patch.control_points.iter().zip(&support.control_points) {
        for k in 0..3 {
            if q[4 * end][k] != s[other_end][k] {
                return false;
            }
            let i = 2 * end;
            let (Some(a), Some(b), Some(c), Some(s0), Some(s1)) = (
                exact(q[i][k]),
                exact(q[i + 1][k]),
                exact(q[i + 2][k]),
                exact(s[0][k]),
                exact(s[1][k]),
            ) else {
                return false;
            };
            if &a + &c != &b + &b {
                return false;
            }
            let d = s1 - s0;
            let e = if end == 0 { b - a } else { c - b };
            if d.is_zero() {
                if !e.is_zero() {
                    return false;
                }
            } else {
                // Quartic first derivatives have a common positive factor of four.
                let ratio = e / d;
                if ratio.is_zero()
                    || ratio.is_positive() != (end != other_end)
                    || scale.as_ref().is_some_and(|s| *s != ratio)
                {
                    return false;
                }
                scale = Some(ratio);
            }
        }
    }
    scale.is_some()
}

fn rail_end(curve: &nurbs_core::curve::Curve) -> Option<usize> {
    let [a, b] = curve.control_points.as_slice() else {
        return None;
    };
    if curve.degree != 1
        || curve.weights[0] != curve.weights[1]
        || a[1] != b[1]
        || ![0., 1.].contains(&a[1])
        || !matches!((a[0], b[0]), (0., 1.) | (1., 0.))
    {
        return None;
    }
    Some(a[1] as usize)
}

pub(super) fn verify(model: &Model, patches: &std::collections::BTreeSet<usize>) -> Result<()> {
    for &index in patches {
        let patch = &model.faces[index];
        let mut ends = [false; 2];
        for co in &model.loops[patch.outer].coedges {
            let Some(end) = rail_end(&co.pcurve) else {
                continue;
            };
            let mut adjacent = model
                .faces
                .iter()
                .enumerate()
                .filter(|(id, _)| *id != index)
                .flat_map(|(_, face)| {
                    std::iter::once(&face.outer)
                        .chain(&face.holes)
                        .flat_map(move |wire| {
                            model.loops[*wire]
                                .coedges
                                .iter()
                                .filter(|use_| use_.edge == co.edge)
                                .map(move |use_| (face, use_))
                        })
                });
            let Some((support, trace)) = adjacent.next() else {
                return Err(refused("Missing rounded rim support"));
            };
            if ends[end]
                || adjacent.next().is_some()
                || !rail_end(&trace.pcurve)
                    .is_some_and(|side| match_rail(&patch.surface, end, &support.surface, side))
            {
                return Err(refused("Rounded rim support G2 jets do not match"));
            }
            ends[end] = true;
        }
        if ends != [true, true] {
            return Err(refused("Missing rounded rim contact rails"));
        }
    }
    Ok(())
}
