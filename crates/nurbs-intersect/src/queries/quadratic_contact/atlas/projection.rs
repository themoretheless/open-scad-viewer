//! If all differences are parallel to D then equality in space requires
//! equality after projection along D. A certificate for the first chart's
//! projected map therefore rules out *all* off-diagonal intersections.
//!
//! In coordinates dual to the two projected corner chords, all U derivatives
//! have a strictly positive first coordinate and all V derivatives a strictly
//! positive second coordinate. Their slope intervals give a positive cross
//! product even at independent sites. Integrate along a U edge then a V edge
//! of the rectangle between any two parameters to prove global injectivity.
use super::*;

fn dot(u: &Vector, v: &Vector) -> Q {
    u.iter().zip(v).map(|(a, b)| a * b).sum()
}
fn cross(u: &Vector, v: &Vector) -> Vector {
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        &u[j] * &v[k] - &u[k] * &v[j]
    })
}

fn point(piece: &Piece, u: &Q, v: &Q) -> Option<Vector> {
    let w = piece.h[3].eval(u, v);
    if w.is_positive() {
        Some(std::array::from_fn(|i| piece.h[i].eval(u, v) / &w))
    } else {
        None
    }
}

fn axes(a: &[Piece], dir: &Vector) -> Option<([Vector; 2], i8)> {
    let (lo, hi) = (Q::zero(), Q::one());
    let x = point(a.first()?, &lo, &lo)?;
    let chord = |u: &Q, v: &Q| {
        let p = a
            .iter()
            .find(|p| p.rect[0].contains(u) && p.rect[1].contains(v))?;
        let y = point(p, u, v)?;
        Some(std::array::from_fn(|i| &y[i] - &x[i]))
    };
    let u: Vector = chord(&hi, &lo)?;
    let v: Vector = chord(&lo, &hi)?;
    let mut axes = [cross(&v, dir), cross(dir, &u)];
    let det = dot(&u, &axes[0]);
    if det.is_zero() {
        return None;
    }
    if det.is_negative() {
        for x in axes.iter_mut().flatten() {
            *x = -&*x;
        }
    }
    Some((axes, if det.is_negative() { -1 } else { 1 }))
}

pub(super) fn linear(h: &[Grid; 4], n: &Vector) -> Grid {
    let mut g = Grid::zero(0, 0);
    for (x, k) in h.iter().zip(n) {
        g.add_scaled(x, k);
    }
    g.compact()
}

#[derive(Default)]
struct Cone(Option<[Q; 2]>);

impl Cone {
    fn include(&mut self, major: &Grid, minor: &Grid, rect: &Rect) -> Option<()> {
        let degree = std::array::from_fn(|i| major.size()[i].max(minor.size()[i]) - 1);
        let den = major.controls(rect, degree);
        let num = minor.controls(rect, degree);
        for (d, n) in den.into_iter().flatten().zip(num.into_iter().flatten()) {
            if !d.is_positive() {
                return None;
            }
            let slope = n / d;
            let [lo, hi] = self.0.get_or_insert_with(|| [slope.clone(), slope.clone()]);
            if slope < *lo {
                *lo = slope;
            } else if slope > *hi {
                *hi = slope;
            }
        }
        Some(())
    }
}

pub(super) fn prove(a: &[Piece], dir: &Vector, work: &mut Work) -> Option<i8> {
    let (axes,sign) = axes(a, dir)?;
    let mut cones = [Cone::default(), Cone::default()];
    for p in a {
        let w = &p.h[3];
        let projected = axes.each_ref().map(|n| linear(&p.h, n));
        for (axis, cone) in cones.iter_mut().enumerate() {
            let dw = w.derivative(axis);
            let derivative = projected
                .each_ref()
                .map(|x| x.derivative(axis).mul(w).minus(&x.mul(&dw)));
            let degree: [usize; 2] =
                std::array::from_fn(|i| derivative[0].size()[i].max(derivative[1].size()[i]));
            work.charge(degree[0] * degree[1])?;
            cone.include(&derivative[axis], &derivative[1 - axis], &p.rect)?;
        }
    }
    let [Cone(u), Cone(v)] = cones;
    let v = v?;
    for x in u? {
        if v.iter().any(|y| &x * y >= Q::one()) {
            return None;
        }
    }
    Some(sign)
}
