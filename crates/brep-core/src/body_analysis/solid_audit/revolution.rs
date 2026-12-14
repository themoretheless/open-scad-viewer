//! Strict separation of recognized surfaces of revolution. Fitting deviations
//! and the model tolerance consume clearance on every supporting surface.
use crate::intersections::{recognize_cone, recognize_cylinder, recognize_torus, sphere_sphere};
use crate::{Model, Result};
use nurbs_core::interval_eval::Interval as I;

type V = [I; 3];
fn sub(x: V, y: V) -> Result<V> {
    Ok([x[0].sub(y[0])?, x[1].sub(y[1])?, x[2].sub(y[2])?])
}
fn scale(x: V, factor: I) -> Result<V> {
    Ok([x[0].mul(factor)?, x[1].mul(factor)?, x[2].mul(factor)?])
}
fn dot(x: V, y: V) -> Result<I> {
    x[0].mul(y[0])?.add(x[1].mul(y[1])?)?.add(x[2].mul(y[2])?)
}
fn norm(v: V) -> Result<I> {
    let d = dot(v, v)?;
    I::new(
        d.lo.max(0.).sqrt().next_down().max(0.),
        d.hi.max(0.).sqrt().next_up(),
    )
}
fn unit(axis: [f64; 3]) -> Result<V> {
    let v = axis.map(I::point);
    scale(v, I::point(1.).div(norm(v)?)?)
}
// Chord displacement under a minimal rotation between two unoriented axes.
// Also bounds the sine of their acute angle.
fn tilt(a: V, mut b: V) -> Result<I> {
    if dot(a, b)?.hi < 0. {
        b = scale(b, I::point(-1.))?;
    }
    norm(sub(a, b)?)
}
fn distance(a: [f64; 3], b: [f64; 3]) -> Result<I> {
    norm(sub(a.map(I::point), b.map(I::point))?)
}
fn band(tol: f64, a: f64, b: f64) -> Result<I> {
    I::point(tol).add(I::point(a))?.add(I::point(b))
}

struct Frustum {
    origin: V,
    axis: V,
    h: I,
    radii: [I; 2],
    error: f64,
}

impl Frustum {
    fn read(m: &Model) -> Result<Option<Self>> {
        if let Some(c) = recognize_cylinder(m)? {
            let axis = unit(c.axis)?;
            let half = I::point(c.half_height);
            return Ok(Some(Self {
                origin: sub(c.center.map(I::point), scale(axis, half)?)?,
                axis,
                h: half.add(half)?,
                radii: [I::point(c.radius); 2],
                error: c.error,
            }));
        }
        if let Some(c) = recognize_cone(m)? {
            return Ok(Some(Self {
                origin: c.bottom.map(I::point),
                axis: unit(c.axis)?,
                h: I::point(c.height),
                radii: [c.r_bottom, c.r_top].map(I::point),
                error: c.error,
            }));
        }
        Ok(None)
    }

    /// The inner frustum is the convex hull of two disks, one possibly
    /// reduced to an apex. Test the entire disks against the cap slabs and
    /// the conical wall, including the change of radius across a tilted rim.
    fn contains(&self, other: &Self, tol: f64) -> Result<bool> {
        let margin = band(tol, self.error, other.error)?;
        let slope = self.radii[1].sub(self.radii[0])?.div(self.h)?;
        let side = margin.mul(norm([I::point(1.), slope, I::point(0.)])?)?;
        let angle = tilt(self.axis, other.axis)?;
        for (i, r) in other.radii.iter().enumerate() {
            let mut v = sub(other.origin, self.origin)?;
            if i == 1 {
                v = sub(v, scale(other.axis, I::point(0.).sub(other.h)?)?)?;
            }
            let z = dot(v, self.axis)?;
            let dz = r.mul(angle)?.hi;
            let slab = z.add(I::new(-dz, dz)?)?;
            let rho = norm(sub(v, scale(self.axis, z)?)?)?.add(*r)?;
            let radius = self.radii[0].add(slope.mul(slab)?)?;
            if slab.lo <= margin.hi
                || slab.add(margin)?.hi >= self.h.lo
                || rho.add(side)?.hi >= radius.lo
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

pub(super) fn contains(a: &Model, b: &Model, tol: f64) -> Result<Option<bool>> {
    if let Some(x) = sphere_sphere::recognize_any(a)?
        && let Some(y) = sphere_sphere::recognize_any(b)?
    {
        let extent = distance(x.center, y.center)?.add(I::point(y.radius))?;
        return Ok(Some(
            extent.add(band(tol, x.error, y.error)?)?.hi < x.radius,
        ));
    }

    if let Some(x) = recognize_torus(a)?
        && let Some(y) = recognize_torus(b)?
    {
        // A solid ring torus is the union of equal balls swept around the
        // spine circle. Pair spine points by rotating their planes, then
        // changing the major radius and translating the center. The bound
        // applies to the entire sweep, irrespective of the seam locations.
        let difference = I::point(x.major).sub(I::point(y.major))?;
        let radial = difference.lo.abs().max(difference.hi.abs());
        let rotation = tilt(unit(x.axis)?, unit(y.axis)?)?.mul(I::point(y.major.min(x.major)))?;
        let required = distance(x.center, y.center)?
            .add(rotation)?
            .add(I::point(radial))?
            .add(I::point(y.minor))?
            .add(band(tol, x.error, y.error)?)?;
        return Ok(Some(required.hi < x.minor));
    }

    if let Some(x) = Frustum::read(a)?
        && let Some(y) = Frustum::read(b)?
    {
        return x.contains(&y, tol).map(Some);
    }
    Ok(None)
}
