//! Exact signed functional and inverse chart of a recognized rectangular plane.
//! A fitted normal can be useful for a broad phase, but cannot prove equality.
use crate::Model;
use num_rational::BigRational as Q;
use num_traits::Zero;

pub(super) type P = [Q; 3];
pub(super) fn point(p: &[f64]) -> Option<P> {
    Some([
        Q::from_float(p[0])?,
        Q::from_float(p[1])?,
        Q::from_float(p[2])?,
    ])
}
pub(super) fn delta(p: &P, o: &P) -> P {
    std::array::from_fn(|i| &p[i] - &o[i])
}
pub(super) fn dot(a: &P, b: &P) -> Q {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(super) struct Equation {
    origin: P,
    normal: P,
    axes: Option<[P; 2]>,
}
impl Equation {
    pub(super) fn new(model: &Model) -> Option<Self> {
        Self::chart(&model.faces.first()?.surface)
    }
    pub(super) fn chart(s: &nurbs_core::surface::Surface) -> Option<Self> {
        if s.degree_u != 1 || s.degree_v != 1 || s.weights != [[1., 1.], [1., 1.]] {
            return None;
        }
        let p = &s.control_points;
        let origin = point(&p[0][0])?;
        let a = delta(&point(&p[1][0])?, &origin);
        let b = delta(&point(&p[0][1])?, &origin);
        let d = delta(&point(&p[1][1])?, &origin);
        if !dot(&a, &b).is_zero() || delta(&d, &b) != a {
            return None;
        }
        let normal = std::array::from_fn(|i| {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            &a[j] * &b[k] - &a[k] * &b[j]
        });
        (!dot(&normal, &normal).is_zero()).then_some(Self {
            origin,
            normal,
            axes: Some([a, b]),
        })
    }
    pub(super) fn eval(&self, p: &[f64]) -> Option<Q> {
        Some(dot(&self.normal, &delta(&point(p)?, &self.origin)))
    }

    pub(super) fn at(origin: P, normal: P) -> Option<Self> {
        (!dot(&normal, &normal).is_zero()).then_some(Self {
            origin,
            normal,
            axes: None,
        })
    }
    pub(super) fn project(&self, p: &P) -> P {
        let distance = dot(&self.normal, &delta(p, &self.origin)) / dot(&self.normal, &self.normal);
        std::array::from_fn(|i| &p[i] - &distance * &self.normal[i])
    }
    pub(super) fn uv(&self, p: &P) -> Option<[Q; 2]> {
        let axes = self.axes.as_ref()?;
        let d = delta(p, &self.origin);
        Some(std::array::from_fn(|i| {
            dot(&d, &axes[i]) / dot(&axes[i], &axes[i])
        }))
    }
}
