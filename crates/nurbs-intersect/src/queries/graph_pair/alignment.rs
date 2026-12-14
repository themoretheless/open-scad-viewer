//! Exact agreement of the two projected original clocks, allowing normalized
//! knot intervals, tensor permutations and a common positive weight scale.
use super::*;
use num_rational::BigRational as Q;
use nurbs_core::surface_injectivity::UvEquivalence;
use nurbs_numerics::exact_products::sum_sign;

#[derive(Clone, Copy)]
pub(in crate::queries) struct Alignment {
    pub(in crate::queries) mapping: UvEquivalence,
    dims: [usize; 2],
}

fn proportional_knots(a: &[f64], b: &[f64], p: usize, reverse: bool) -> Option<bool> {
    if a.len() != b.len() {
        return Some(false);
    }
    if !reverse && a == b {
        return Some(true);
    }
    let q = Q::from_float;
    let (u, v) = (q(a[p])?, q(a[a.len() - p - 1])?);
    let (mut x, mut y) = (q(b[p])?, q(b[b.len() - p - 1])?);
    if reverse {
        std::mem::swap(&mut x, &mut y);
    }
    for (i, &t) in a.iter().enumerate() {
        let index = if reverse { a.len() - 1 - i } else { i };
        if (q(t)? - &u) * (&y - &x) != (q(b[index])? - &x) * (&v - &u) {
            return Some(false);
        }
    }
    Some(true)
}

impl Alignment {
    pub(in crate::queries) fn new(a: &Surface, mapping: UvEquivalence) -> Self {
        Self {
            mapping,
            dims: [a.weights.len(), a.weights[0].len()],
        }
    }
    pub(in crate::queries) fn indices(self, i: usize, j: usize) -> [usize; 2] {
        let mut ij = [i, j];
        for (k, p) in ij.iter_mut().enumerate() {
            if [self.mapping.reverse_u, self.mapping.reverse_v][k] {
                *p = self.dims[k] - 1 - *p;
            }
        }
        if self.mapping.transpose {
            ij.swap(0, 1);
        }
        ij
    }
    fn height(self, a: &Surface, b: &Surface) -> Option<Option<usize>> {
        let [u, v] = self.indices(0, 0);
        let (w, z) = (a.weights[0][0], b.weights[u][v]);
        let mut height = None;
        for (i, row) in a.control_points.iter().enumerate() {
            for (j, p) in row.iter().enumerate() {
                let [k, l] = self.indices(i, j);
                if !sum_sign(&[(w, b.weights[k][l]), (-z, a.weights[i][j])]).is_eq() {
                    return None;
                }
                for (axis, (&x, &y)) in p.iter().zip(&b.control_points[k][l]).enumerate() {
                    if x != y {
                        if height.is_some_and(|h| h != axis) {
                            return None;
                        }
                        height = Some(axis);
                    }
                }
            }
        }
        Some(height)
    }
}

pub(in crate::queries) fn find(
    a: &Surface,
    b: &Surface,
    options: Options,
) -> Option<(Alignment, Option<usize>)> {
    if a.periodic_u || a.periodic_v || b.periodic_u || b.periodic_v {
        return None;
    }
    let dims = [a.control_points.len(), a.control_points[0].len()];
    if dims[0].saturating_mul(dims[1]) > options.max_boxes.min(4096) {
        return None;
    }
    for swap in [false, true] {
        let other = if swap {
            [(b.degree_v, &b.knots_v), (b.degree_u, &b.knots_u)]
        } else {
            [(b.degree_u, &b.knots_u), (b.degree_v, &b.knots_v)]
        };
        if [a.degree_u, a.degree_v] != other.map(|(p, _)| p) {
            continue;
        }
        for reverse_u in [false, true] {
            if !proportional_knots(&a.knots_u, other[0].1, a.degree_u, reverse_u)? {
                continue;
            }
            for reverse_v in [false, true] {
                if !proportional_knots(&a.knots_v, other[1].1, a.degree_v, reverse_v)? {
                    continue;
                }
                let aligned = Alignment::new(
                    a,
                    UvEquivalence {
                        transpose: swap,
                        reverse_u,
                        reverse_v,
                        opposite_normals: swap ^ reverse_u ^ reverse_v,
                    },
                );
                if let Some(height) = aligned.height(a, b) {
                    return Some((aligned, height));
                }
            }
        }
    }
    None
}
