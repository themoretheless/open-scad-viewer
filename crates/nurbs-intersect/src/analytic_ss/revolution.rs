//! Sections of parallel surfaces of revolution. At station t along the
//! unnormalised first axis, each section consists of one or two circles
//! with radii A ± √W(t). The triangle inequalities are sums of at most
//! four signed radicals. The exact one-dimensional sign arrangement also
//! resolves isolated touches, coincident meridians and finite end caps.
use super::{
    partition::{self as poly, Chart, Four, Marks, Poly},
    radical::*,
    *,
};
use AnalyticSsComponent as C;
mod branch;
mod output;
pub use output::RevolutionArc;

#[derive(Clone, Copy, Debug)]
pub struct RingTorus {
    pub center: [f64; 3],
    pub axis: [f64; 3],
    pub major: f64,
    pub minor: f64,
}
impl RingTorus {
    pub(super) fn validate(&self) -> Result<()> {
        normalize(self.axis)?;
        v(self.center)?;
        if !self.major.is_finite()
            || !self.minor.is_finite()
            || self.major <= self.minor
            || self.minor <= 0.
        {
            return Err(invalid("Expected a ring torus with major > minor > 0"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Profile {
    Round { major: f64, minor: f64 },
    Cone { radius: f64, height: f64 },
    Cylinder { radius: f64, heights: [f64; 2] },
}
impl From<RingTorus> for Profile {
    fn from(t: RingTorus) -> Self {
        Self::Round {
            major: t.major,
            minor: t.minor,
        }
    }
}
impl From<FiniteCone> for Profile {
    fn from(t: FiniteCone) -> Self {
        Self::Cone {
            radius: t.radius,
            height: t.height,
        }
    }
}
impl From<FiniteCylinder> for Profile {
    fn from(t: FiniteCylinder) -> Self {
        Self::Cylinder {
            radius: t.radius,
            heights: t.height,
        }
    }
}
impl Profile {
    fn signs(self) -> &'static [i8] {
        if matches!(self,Self::Round{major,..} if major>0.) {
            &[-1, 1]
        } else {
            &[1]
        }
    }
    fn bound(self) -> f64 {
        match self {
            Self::Round { minor, .. } => minor,
            Self::Cone { height, .. } => height,
            Self::Cylinder {
                heights: [l, h], ..
            } => l.abs().max(h.abs()),
        }
    }
    fn base(self) -> f64 {
        match self {
            Self::Round { major, .. } => major,
            Self::Cone { .. } => 0.,
            Self::Cylinder { radius, .. } => radius,
        }
    }
    fn parameters(self, z: f64, sign: i8, reverse: bool) -> [f64; 4] {
        match self {
            Self::Round { major, minor } => [z, major, 0., f64::from(sign) * minor],
            Self::Cone { radius, height } => [
                z,
                0.,
                if reverse {
                    -radius / height
                } else {
                    radius / height
                },
                0.,
            ],
            Self::Cylinder { radius, .. } => [z, radius, 0., 0.],
        }
    }
}
fn empty() -> Result<Report<C>> {
    Ok(complete_report(vec![C::Empty]))
}
fn unsupported() -> Result<Report<C>> {
    Ok(incomplete_report(
        vec![],
        UnresolvedReason::UnsupportedSurface,
    ))
}

/// Intersect the entire sphere with the closed finite cone wall.
pub fn cone_sphere(
    cone: FiniteCone,
    center: [f64; 3],
    radius: f64,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    cone_pair::validate(cone)?;
    if !radius.is_finite() || radius <= 0. {
        return Err(invalid("Expected a positive sphere radius"));
    }
    solve(
        cone.apex,
        cone.axis,
        cone.into(),
        center,
        cone.axis,
        Profile::Round {
            major: 0.,
            minor: radius,
        },
        options,
    )
}
/// Intersect the entire sphere and ring torus for any relative placement.
pub fn sphere_torus(
    center: [f64; 3],
    radius: f64,
    torus: RingTorus,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    torus.validate()?;
    if !radius.is_finite() || radius <= 0. {
        return Err(invalid("Expected a positive sphere radius"));
    }
    // A sphere centred on the generating circle, with the tube
    // radius, kisses the entire meridian. Keep that circle uncut.
    let radial = diff(&v(center)?, &v(torus.center)?);
    if radius == torus.minor
        && project(&radial, &radial) == sq(&q(torus.major)?)
        && project(&radial, &v(torus.axis)?).is_zero()
    {
        return checked_report(vec![C::TangentCircle {
            center,
            normal: normalize(cross(normalize(torus.axis)?, normalize(point(&radial)?)?))?,
            radius,
            multiplicity: 2,
        }]);
    }
    solve(
        torus.center,
        torus.axis,
        torus.into(),
        center,
        torus.axis,
        Profile::Round {
            major: 0.,
            minor: radius,
        },
        options,
    )
}
/// Closed finite side domains. Skew axes require a separate quadric chart.
pub fn cone_cylinder(
    cone: FiniteCone,
    cylinder: FiniteCylinder,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    cone_pair::validate(cone)?;
    cylinder_pair::validate(&cylinder)?;
    let directions = Projection::new(cone.axis, &v(cylinder.direction)?)?;
    if !directions.radial2.is_zero() {
        return generators::solve(cone, generators::Wall::Cylinder(cylinder), options);
    }
    solve(
        cone.apex,
        cone.axis,
        cone.into(),
        cylinder.origin,
        cylinder.direction,
        cylinder.into(),
        options,
    )
}
pub fn cylinder_torus(
    cylinder: FiniteCylinder,
    torus: RingTorus,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    torus.validate()?;
    cylinder_pair::validate(&cylinder)?;
    solve(
        torus.center,
        torus.axis,
        torus.into(),
        cylinder.origin,
        cylinder.direction,
        cylinder.into(),
        options,
    )
}
pub fn cone_torus(cone: FiniteCone, torus: RingTorus, options: Options) -> Result<Report<C>> {
    options.validate()?;
    torus.validate()?;
    cone_pair::validate(cone)?;
    solve(
        torus.center,
        torus.axis,
        torus.into(),
        cone.apex,
        cone.axis,
        cone.into(),
        options,
    )
}
/// Oriented ring tori. The older orientation-free query can only prove
/// exclusions independent of the two missing axis directions.
pub fn oriented_tori(first: RingTorus, second: RingTorus, options: Options) -> Result<Report<C>> {
    options.validate()?;
    first.validate()?;
    second.validate()?;
    if matches!(
        torus_torus(
            first.center,
            first.major,
            first.minor,
            second.center,
            second.major,
            second.minor,
            options
        )?
        .components
        .as_slice(),
        [C::Empty]
    ) {
        return empty();
    }
    solve(
        first.center,
        first.axis,
        first.into(),
        second.center,
        second.axis,
        second.into(),
        options,
    )
}

struct Frame {
    origin: [f64; 3],
    axis: [f64; 3],
    radial: [f64; 3],
    distance: f64,
    unit: Q,
    offset: f64,
    reverse: bool,
    profiles: [Profile; 2],
}
fn solve(
    origin: [f64; 3],
    axis: [f64; 3],
    first: Profile,
    other: [f64; 3],
    direction: [f64; 3],
    second: Profile,
    options: Options,
) -> Result<Report<C>> {
    let delta = diff(&v(other)?, &v(origin)?);
    let dirs = Projection::new(axis, &v(direction)?)?;
    if !dirs.radial2.is_zero() {
        return unsupported();
    }
    let p = Projection::new(axis, &delta)?;
    let axis = normalize(axis)?;
    if delta.iter().all(Zero::is_zero)
        && let (Profile::Round { major, minor }, Profile::Round { major: b, minor: r }) =
            (first, second)
        && major == b
        && minor == r
    {
        return checked_report(vec![C::CoincidentTorus(RingTorus {
            center: origin,
            axis,
            major,
            minor,
        })]);
    }
    let reverse = dirs.along.is_negative();
    let unit = &p.length2;
    let frame = Frame {
        origin,
        axis,
        radial: if p.radial2.is_zero() {
            [0.; 3]
        } else {
            normalize(point(&p.radial)?)?
        },
        distance: real(&p.radial2)?.sqrt(),
        unit: unit.clone(),
        offset: p.station()?,
        reverse,
        profiles: [first, second],
    };
    let mut chart = Chart::default();
    let profiles = [
        branch::Section::new(&mut chart, first, Q::zero(), unit, false)?,
        branch::Section::new(&mut chart, second, p.scale(), unit, reverse)?,
    ];
    let geometry = branch::Geometry::new(&mut chart, profiles, p.radial2)?;
    // The first support includes its own end events, and this rational
    // interval strictly contains it even for a non-unit binary64 axis.
    let bound = q(1.)? + sq(&q(first.bound())?) / unit;
    let Some(marks) = chart.isolate([-&bound, bound], options)? else {
        return Ok(incomplete_report(vec![], UnresolvedReason::BudgetExceeded));
    };
    let mut parts = vec![];
    for &s in first.signs() {
        for &t in second.signs() {
            output::emit(&frame, &geometry, &marks, [s, t], &mut parts)?;
        }
    }
    if parts.is_empty() {
        parts.push(C::Empty);
    }
    let mut result = checked_report(parts)?;
    result.boxes_visited = marks.work.max(1);
    Ok(result)
}
