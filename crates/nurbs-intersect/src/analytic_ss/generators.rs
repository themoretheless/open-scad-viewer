//! Nonparallel finite quadric walls by the generators of a cone.
//! Choose P in the axis plane and Q=A×P. The first cone is parameterised
//! by O+sD with D=A+tP+yQ, s ≥ 0 and y²=W(t). Because Q is orthogonal to
//! both axes, the second wall equation a s²+b s+c=0 has polynomial a(t),
//! affine b(t,y) and constant c. This works with arbitrary binary64 axes,
//! including those whose normalized directions are irrational.
use super::{
    partition::{Chart, Marks, Poly, minus, plus, product, scale, square, value},
    radical::*,
    *,
};
use AnalyticSsComponent as C;
mod polynomial;
use polynomial::*;
mod bounds;
use bounds::*;
mod output;
pub use output::GeneratorArc;

pub(super) enum Wall {
    Cone(FiniteCone),
    Cylinder(FiniteCylinder),
}
struct Geometry {
    cone: FiniteCone,
    /// Unnormalised direction basis.
    a: V,
    p: V,
    unit: Q,
    extent2: Q,
    w: Poly,
    eq: Equation,
    projection: Poly,
    offset: Q,
    other_unit: Q,
    limits: [f64; 2],
    other_cone: bool,
    slope2: Q,
    other_factor: Q,
}
impl Geometry {
    fn new(cone: FiniteCone, wall: Wall) -> Result<Self> {
        let (origin, axis, limits, bore, factor, other_cone) = match wall {
            Wall::Cone(c) => (
                c.apex,
                c.axis,
                [0., c.height],
                Q::zero(),
                q(1.)? + sq(&(q(c.radius)? / q(c.height)?)),
                true,
            ),
            Wall::Cylinder(c) => (
                c.origin,
                c.direction,
                c.height,
                sq(&q(c.radius)?),
                q(1.)?,
                false,
            ),
        };
        let axis = v(axis)?;
        let k = project(&axis, &axis);
        let shift = diff(&v(cone.apex)?, &v(origin)?);
        let offset = project(&axis, &shift);
        let dirs = Projection::new(cone.axis, &axis)?;
        if dirs.radial2.is_zero() {
            return Err(invalid("Expected nonparallel axes"));
        }
        let a = dirs.axis;
        let unit = dirs.length2;
        let p = dirs.radial;
        let n: V = std::array::from_fn(|i| {
            let (j, l) = ((i + 1) % 3, (i + 2) % 3);
            &a[j] * &p[l] - &a[l] * &p[j]
        });
        let slope2 = sq(&(q(cone.radius)? / q(cone.height)?));
        let extent2 = &unit * &slope2 / &dirs.radial2;
        let w = vec![&extent2 / &unit, Q::zero(), -q(1.)? / &unit];
        let projection = vec![dirs.along, dirs.radial2];
        let d2 = &unit * (q(1.)? + &slope2);
        let qa = Ring::base(minus(&[&k * &d2], &scale(&square(&projection), &factor)));
        let qb = Ring {
            p: minus(
                &scale(&[project(&shift, &a), project(&shift, &p)], &twice(&k)),
                &scale(&projection, &(twice(&factor) * &offset)),
            ),
            q: vec![twice(&k) * project(&shift, &n)],
        };
        let c = &k * (project(&shift, &shift) - bore) - &factor * sq(&offset);
        let delta = qb.mul(&qb, &w).sub(&qa.scale(&twice(&twice(&c))));
        Ok(Self {
            cone,
            a,
            p,
            unit,
            extent2,
            w,
            eq: Equation {
                a: qa,
                b: qb,
                c,
                delta,
            },
            projection,
            offset,
            other_unit: k,
            limits,
            other_cone,
            slope2,
            other_factor: factor,
        })
    }
    fn domain(&self) -> Vec<f64> {
        vec![0., self.cone.height, self.limits[0], self.limits[1]]
    }
}
pub(super) fn solve(cone: FiniteCone, wall: Wall, options: Options) -> Result<Report<C>> {
    let g = Geometry::new(cone, wall)?;
    let mut chart = Chart::default();
    let table = Table::new(&mut chart, &g)?;
    let bound = q(1.)? + &g.extent2;
    let Some(marks) = chart.isolate([-&bound, bound], options)? else {
        return Ok(incomplete_report(
            g.domain(),
            UnresolvedReason::BudgetExceeded,
        ));
    };
    let Some(parts) = output::components(&g, &table, &marks)? else {
        return Ok(incomplete_report(
            g.domain(),
            UnresolvedReason::TangencyOrMultipleRoot,
        ));
    };
    let mut r = checked_report(if parts.is_empty() {
        vec![C::Empty]
    } else {
        parts
    })?;
    r.boxes_visited = marks.work.max(1);
    Ok(r)
}
