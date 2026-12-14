//! Finite parallel cylinders. Compare the stations of the second wall
//! in the first axial frame even for an antiparallel direction. The
//! transverse chord is formed from the exact squared lengths.
use super::{radical::*, *};
use AnalyticSsComponent as C;

pub(super) fn validate(c: &FiniteCylinder) -> Result<()> {
    normalize(c.direction)?;
    if !(c.radius.is_finite() && c.radius > 0. && c.height[0] < c.height[1])
        || !c.origin.iter().chain(&c.height).all(|x| x.is_finite())
    {
        return Err(invalid(
            "Expected a finite cylinder with increasing heights",
        ));
    }
    Ok(())
}

/// Intersect closed cylindrical side walls. Height coordinates are signed
/// distances along each unit axis, independently of direction-vector length.
pub fn cylinder_cylinder(
    a: FiniteCylinder,
    b: FiniteCylinder,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    validate(&a)?;
    validate(&b)?;
    let o = v(a.origin)?;
    let delta = diff(&v(b.origin)?, &o);
    let dirs = Projection::new(a.direction, &v(b.direction)?)?;
    if !dirs.radial2.is_zero() {
        return super::crossed::solve(a, b, options);
    }
    parallel(a, b, &delta, dirs.along.is_negative())
}

fn parallel(a: FiniteCylinder, b: FiniteCylinder, delta: &V, opposite: bool) -> Result<Report<C>> {
    let p = Projection::new(a.direction, delta)?;
    let axis = normalize(a.direction)?;
    let ah = a.height;
    let bh = if opposite {
        [-b.height[1], -b.height[0]]
    } else {
        b.height
    };
    let compare = |i: usize, j: usize| -> Result<Ordering> {
        Ok(binomial(&(q(bh[i])? - q(ah[j])?), &p.scale(), &p.length2))
    };
    let (first, last) = (compare(0, 1)?, compare(1, 0)?);
    if first == Greater || last == Less {
        return Ok(complete_report(vec![C::Empty]));
    }
    let z = |i: usize| render(&q(bh[i])?, &p.scale(), &p.length2);
    let lo = if compare(0, 0)? == Greater {
        z(0)?
    } else {
        ah[0]
    };
    let hi = if compare(1, 1)? == Less { z(1)? } else { ah[1] };
    let single = first == Equal || last == Equal;
    if !single && lo >= hi {
        return Err(invalid(
            "A positive cylinder band collapsed at storage precision",
        ));
    }
    let center = |z| add(a.origin, mul(axis, z));
    let radius = a.radius;
    if p.radial2.is_zero() {
        return if radius != b.radius {
            Ok(complete_report(vec![C::Empty]))
        } else if single {
            checked_report(vec![C::Circle {
                center: center(lo),
                normal: axis,
                radius,
            }])
        } else {
            checked_report(vec![C::CoincidentBand {
                origin: a.origin,
                axis,
                heights: [lo, hi],
                radii: [radius; 2],
            }])
        };
    }
    let r2 = sq(&q(radius)?);
    let u = (&r2 - sq(&q(b.radius)?) + &p.radial2) / twice(&p.radial2);
    let y2 = &r2 - sq(&u) * &p.radial2;
    if y2.is_negative() {
        return Ok(complete_report(vec![C::Empty]));
    }
    let foot = point(&std::array::from_fn(|i| &p.radial[i] * &u))?;
    let perp = cross(axis, normalize(point(&p.radial)?)?);
    let segment = |y: f64| {
        let offset = add(foot, mul(perp, y));
        let start = add(center(lo), offset);
        if single {
            let contact = if y2.is_zero() {
                Contact::Tangent { multiplicity: 2 }
            } else {
                Contact::Boundary
            };
            C::Point {
                point: start,
                contact,
            }
        } else {
            let end = add(center(hi), offset);
            if y2.is_zero() {
                C::TangentLine {
                    start,
                    end,
                    multiplicity: 2,
                }
            } else {
                C::Line { start, end }
            }
        }
    };
    if y2.is_zero() {
        return checked_report(vec![segment(0.)]);
    }
    let y = real(&y2)?.sqrt();
    let pair = [segment(-y), segment(y)];
    if pair[0].evaluate(0.)? == pair[1].evaluate(0.)? {
        return Err(invalid(
            "Two cylinder generators coincide at storage precision",
        ));
    }
    checked_report(pair.to_vec())
}
