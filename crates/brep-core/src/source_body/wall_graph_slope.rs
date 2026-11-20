//! Secants and normals of a scalar polynomial graph occupy disjoint cones
//! when its Lipschitz constant is sufficiently small.
use num_rational::BigRational as Q;
use num_traits::{One, Signed, Zero};
use nurbs_core::surface::Surface;

pub(super) struct Graph {
    seam: Vec<Vec<f64>>,
    y_increases: bool,
    dx: Q,
    dy: Q,
}

// A single exact midpoint subdivision tightens the derivative hull.
fn bound(mut controls: Vec<Q>) -> Q {
    let mut maximum = Q::zero();
    while !controls.is_empty() {
        maximum = maximum
            .max(controls[0].abs())
            .max(controls.last().unwrap().abs());
        for j in 1..controls.len() {
            controls[j - 1] = (&controls[j - 1] + &controls[j]) / Q::from_integer(2.into());
        }
        controls.pop();
    }
    maximum
}

pub(super) fn inspect(s: &Surface, remaining: usize) -> (Option<Graph>, usize) {
    let n = s.degree_u;
    if !(1..=16).contains(&n)
        || s.degree_v != 1
        || s.control_points.len() != n + 1
        || s.control_points[0].len() != 2
        || s.periodic_u
        || s.periodic_v
    {
        return (None, 0);
    }
    let cost = 4 * (n + 1) * (n + 1);
    if cost > remaining {
        return (None, 0);
    }
    let graph = (|| {
        for (p, k) in [(n, &s.knots_u), (1, &s.knots_v)] {
            if k[..=p].iter().any(|x| *x != k[0]) || k[p + 1..].iter().any(|x| *x != k[p + 1]) {
                return None;
            }
        }
        if s.weights.iter().flatten().any(|w| *w != 1.) {
            return None;
        }
        let p = &s.control_points;
        let q = |x| Q::from_float(x).unwrap();
        let width = q(p[n][0][0]) - q(p[0][0][0]);
        let height = q(p[0][1][1]) - q(p[0][0][1]);
        if width <= Q::zero() || height.is_zero() {
            return None;
        }
        let degree = Q::from_integer(n.into());
        for (i, row) in p.iter().enumerate() {
            for j in 0..2 {
                if row[j][1] != p[0][j][1]
                    || (q(row[j][0]) - q(p[0][0][0])) * &degree
                        != &width * Q::from_integer(i.into())
                {
                    return None;
                }
            }
        }
        let dx = (0..2)
            .map(|j| {
                bound(
                    p.windows(2)
                        .map(|r| (&degree / &width) * (q(r[1][j][2]) - q(r[0][j][2])))
                        .collect(),
                )
            })
            .max()?;
        let dy = bound(
            p.iter()
                .map(|r| (q(r[1][2]) - q(r[0][2])) / &height)
                .collect(),
        );
        Some(Graph {
            seam: p.iter().map(|r| r[0].clone()).collect(),
            y_increases: height.is_positive(),
            dx,
            dy,
        })
    })();
    (graph, cost)
}

pub(super) fn excludes(a: &Graph, b: &Graph, same: bool, tolerance: f64) -> bool {
    if !same && (a.y_increases == b.y_increases || a.seam != b.seam) {
        return false;
    }
    let dx = (&a.dx).max(&b.dx);
    let dy = (&a.dy).max(&b.dy);
    let l = dx * dx + dy * dy;
    if l >= Q::one() {
        return false;
    }
    let gap = (Q::one() - &l) / (Q::one() + l);
    &gap * &gap > Q::from_float(tolerance).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secant_exclusion_requires_a_continuous_graph_and_a_strict_angle_bound() {
        let a = Graph {
            seam: vec![vec![0., 0., 0.]],
            y_increases: true,
            dx: Q::zero(),
            dy: Q::zero(),
        };
        let mut b = Graph {
            seam: a.seam.clone(),
            y_increases: false,
            dx: Q::zero(),
            dy: Q::zero(),
        };
        assert!(excludes(&a, &b, false, 1e-6));
        b.seam[0][2] = f64::EPSILON;
        assert!(!excludes(&a, &b, false, 1e-6));
        b.dx = Q::one();
        assert!(!excludes(&b, &b, true, 1e-6));
    }
}
