//! Finite one-nappe cones. Coincident bands and apex points remain
//! distinguishable from empty, transverse and double-generator sections.
use super::{radical::*, *};
use AnalyticSsComponent as C;
mod parallel;
fn empty() -> Result<Report<C>> {
    Ok(complete_report(vec![C::Empty]))
}
fn boundary(point: [f64; 3]) -> Result<Report<C>> {
    checked_report(vec![C::Point {
        point,
        contact: Contact::Boundary,
    }])
}
pub(super) fn validate(c: FiniteCone) -> Result<()> {
    normalize(c.axis)?;
    if !c.apex.iter().all(|x| x.is_finite())
        || !c.radius.is_finite()
        || !c.height.is_finite()
        || c.radius <= 0.
        || c.height <= 0.
    {
        return Err(invalid(
            "Cone parameters must be finite with positive height and radius",
        ));
    }
    Ok(())
}
/// At a common apex the two unit direction-sphere constraints are planes.
/// Their radical line cuts the unit sphere in zero, one or two points.
fn common_apex(a: FiniteCone, b: FiniteCone) -> Result<Report<C>> {
    let (av, bv) = (v(a.axis)?, v(b.axis)?);
    let (u, w, c) = (project(&av, &av), project(&bv, &bv), project(&av, &bv));
    let length =
        |cone: FiniteCone| -> Result<Q> { Ok(sq(&q(cone.height)?) + sq(&q(cone.radius)?)) };
    let (la, lb) = (length(a)?, length(b)?);
    let x = &u * sq(&q(a.height)?) / &la;
    let y = &w * sq(&q(b.height)?) / &lb;
    let det = &u * &w - sq(&c);
    let h = &det - &w * &x - &u * &y;
    let mixed = twice(&c);
    let xy = &x * &y;
    let side = binomial(&h, &mixed, &xy);
    if side == Less {
        return boundary(a.apex);
    }
    let coeff = |a: &Q, b: &Q, l: &Q, m: &Q| -> Result<f64> {
        Ok(render(a, &(-b), &(m / l))? * real(l)?.sqrt() / real(&det)?)
    };
    let base = add(
        mul(a.axis, coeff(&w, &c, &x, &y)?),
        mul(b.axis, coeff(&u, &c, &y, &x)?),
    );
    let end = |d| {
        add(
            a.apex,
            mul(d, a.height.hypot(a.radius).min(b.height.hypot(b.radius))),
        )
    };
    if side == Equal {
        return checked_report(vec![C::TangentLine {
            start: a.apex,
            end: end(base),
            multiplicity: 2,
        }]);
    }
    let normal = normalize(cross(normalize(a.axis)?, normalize(b.axis)?))?;
    let fraction = (render(&h, &mixed, &xy)? / real(&det)?).sqrt();
    checked_report(
        [-fraction, fraction]
            .map(|s| C::Line {
                start: a.apex,
                end: end(add(base, mul(normal, s))),
            })
            .to_vec(),
    )
}

/// Closed side domains of two finite cones, including the apex and rim.
pub fn cone_cone(a: FiniteCone, b: FiniteCone, options: Options) -> Result<Report<C>> {
    options.validate()?;
    validate(a)?;
    validate(b)?;
    let dirs = Projection::new(a.axis, &v(b.axis)?)?;
    let delta = diff(&v(b.apex)?, &v(a.apex)?);
    if dirs.radial2.is_zero() {
        return parallel::solve(a, b, &delta, dirs.along.is_negative());
    }
    if a.apex == b.apex {
        return common_apex(a, b);
    }
    let la = sq(&q(a.radius)?) + sq(&q(a.height)?);
    let lb = sq(&q(b.radius)?) + sq(&q(b.height)?);
    if binomial(
        &(project(&delta, &delta) - &la - &lb),
        &q(-2.)?,
        &(&la * &lb),
    ) == Greater
    {
        return empty();
    }
    generators::solve(a, generators::Wall::Cone(b), options)
}
