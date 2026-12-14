//! Linear systems and radical planes over the original rational input.
//! The squared chord height is evaluated before rounding the centre. This
//! retains very small circles at grazing contact and avoids overflow in
//! nearly parallel planes or concentric spheres.
use super::{radical::*, *};
use AnalyticSsComponent as C;

fn unit(delta: &V) -> Result<[f64; 3]> {
    let largest = delta.iter().map(Signed::abs).max().unwrap_or_default();
    if largest.is_zero() {
        return Err(invalid("Expected a nonzero exact direction"));
    }
    normalize(point(&delta.each_ref().map(|x| x / &largest))?)
}
fn radius2(value: f64) -> Result<Q> {
    if !value.is_finite() || value <= 0. {
        return Err(invalid("Sphere radius must be finite and positive"));
    }
    Ok(sq(&q(value)?))
}
fn round_section(center: V, normal: &V, chord2: Q) -> Result<Report<C>> {
    if chord2.is_negative() {
        return Ok(complete_report(vec![C::Empty]));
    }
    let center = point(&center)?;
    if chord2.is_zero() {
        return checked_report(vec![C::Point {
            point: center,
            contact: Contact::Tangent { multiplicity: 2 },
        }]);
    }
    checked_report(vec![C::Circle {
        center,
        normal: unit(normal)?,
        radius: root(&chord2)?,
    }])
}
/// Infinite planes, including a two-dimensional common plane. The origin
/// is the point of the intersection closest to the world origin.
pub fn plane_plane(a: Plane, b: Plane, options: Options) -> Result<Report<C>> {
    options.validate()?;
    let (n, m) = (v(a.normal)?, v(b.normal)?);
    let (h, k) = (q(a.offset)?, q(b.offset)?);
    let (aa, ab, bb) = (project(&n, &n), project(&n, &m), project(&m, &m));
    if aa.is_zero() || bb.is_zero() {
        return Err(invalid("A plane requires a nonzero normal"));
    }
    let det = &aa * &bb - sq(&ab);
    if det.is_zero() {
        if &aa * k != &ab * &h {
            return Ok(complete_report(vec![C::Empty]));
        }
        let origin = point(&n.each_ref().map(|x| x * &h / &aa))?;
        return checked_report(vec![C::CoincidentPlane {
            origin,
            normal: unit(&n)?,
        }]);
    }
    let u = (&h * &bb - &k * &ab) / &det;
    let w = (&k * &aa - &h * &ab) / det;
    let origin = point(&std::array::from_fn(|i| &n[i] * &u + &m[i] * &w))?;
    let direction = unit(&std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        &n[j] * &m[k] - &n[k] * &m[j]
    }))?;
    checked_report(vec![C::InfiniteLine { origin, direction }])
}

/// Circle, double point or empty intersection with the infinite plane.
pub fn plane_sphere(
    plane: Plane,
    center: [f64; 3],
    radius: f64,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    let (n, c) = (v(plane.normal)?, v(center)?);
    let nn = project(&n, &n);
    if nn.is_zero() {
        return Err(invalid("A plane requires a nonzero normal"));
    }
    let h = q(plane.offset)? - project(&c, &n);
    let foot = std::array::from_fn(|i| &c[i] + &n[i] * &h / &nn);
    round_section(foot, &n, radius2(radius)? - sq(&h) / nn)
}

/// Radical plane of two spheres. Identical spheres retain a common chart.
pub fn sphere_sphere(
    a_center: [f64; 3],
    a_radius: f64,
    b_center: [f64; 3],
    b_radius: f64,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    let (a, b) = (v(a_center)?, v(b_center)?);
    let (r, s) = (radius2(a_radius)?, radius2(b_radius)?);
    let n = diff(&b, &a);
    let d = project(&n, &n);
    if d.is_zero() {
        return if r == s {
            checked_report(vec![C::CoincidentSphere {
                center: a_center,
                radius: a_radius,
            }])
        } else {
            Ok(complete_report(vec![C::Empty]))
        };
    }
    let t = (&r - &s + &d) / twice(&d);
    let foot = std::array::from_fn(|i| &a[i] + &n[i] * &t);
    round_section(foot, &n, r - sq(&t) * d)
}
