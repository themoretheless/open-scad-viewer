//! Propose a revolution carrier from three cross sections. A small portion
//! of a cylinder can be badly conditioned for a global least-squares fit
//! even when each isocurve is a perfectly ordinary circular arc. The same
//! whole-patch polynomial test is applied to every proposed carrier.
use super::{AnalyticPrimitive as P, GRID, dot3, unit};
type V = [f64; 3];
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn along(o: V, v: V, t: f64) -> V {
    std::array::from_fn(|i| o[i] + v[i] * t)
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

struct Circle {
    center: V,
    normal: V,
    radius: f64,
}
fn circle(a: V, b: V, c: V) -> Option<Circle> {
    // Translate and scale first. A circle can have a very small radius
    // compared with the world coordinates of a placed assembly.
    let (u, v) = (sub(b, a), sub(c, a));
    let scale = u.iter().chain(&v).fold(0_f64, |s, t| s.max(t.abs()));
    if !scale.is_finite() || scale == 0. {
        return None;
    }
    let u = u.map(|t| t / scale);
    let v = v.map(|t| t / scale);
    let n = cross(u, v);
    let nn = dot3(n, n);
    if nn <= 1e-24 {
        return None;
    }
    let normal = unit(n)?;
    let (x, y) = (cross(n, u), cross(v, n));
    let d = std::array::from_fn(|i| 0.5 * (dot3(v, v) * x[i] + dot3(u, u) * y[i]) / nn);
    let center = along(a, d, scale);
    let radius = dot3(d, d).sqrt() * scale;
    (radius > 0. && radius.is_finite()).then_some(Circle {
        center,
        normal,
        radius,
    })
}

fn propose(points: &[V], transpose: bool, out: &mut Vec<P>) -> Option<()> {
    let at = |i: usize, j: usize| {
        points[if transpose {
            j * GRID + i
        } else {
            i * GRID + j
        }]
    };
    let ring = |j| circle(at(1, j), at(GRID / 2, j), at(GRID - 2, j));
    let [a, b, c] = [ring(1)?, ring(GRID / 2)?, ring(GRID - 2)?];
    let axis = b.normal;
    // The other parameter of a torus runs along the meridian circles.
    // Those normals rotate instead of giving a single axis.
    for n in [a.normal, c.normal] {
        if dot3(n, axis).abs() < 1. - 1e-8 {
            return None;
        }
    }
    let h = |p| dot3(sub(p, b.center), axis);
    let (lo, hi) = (h(a.center), h(c.center));
    if lo == hi {
        return None;
    }
    let slope = (c.radius - a.radius) / (hi - lo);
    out.push(P::Cylinder {
        point: b.center,
        axis,
        radius: b.radius,
    });
    if slope.is_finite() && slope != 0. {
        out.push(P::Cone {
            apex: along(b.center, axis, -b.radius / slope),
            axis: axis.map(|x| x * slope.signum()),
            half_angle: slope.abs().atan(),
        });
    }
    let section = circle([a.radius, lo, 0.], [b.radius, 0., 0.], [c.radius, hi, 0.])?;
    out.push(P::Torus {
        center: along(b.center, axis, section.center[1]),
        axis,
        major_radius: section.center[0],
        minor_radius: section.radius,
    });
    Some(())
}

pub(super) fn proposals(points: &[V]) -> Vec<P> {
    let mut out = Vec::with_capacity(6);
    for transpose in [false, true] {
        propose(points, transpose, &mut out);
    }
    out.sort_by_key(|p| match p {
        P::Cylinder { .. } => 0,
        P::Cone { .. } => 1,
        _ => 2,
    });
    out
}
