//! Intersect a plane with a finite cylinder or a one-nappe cone. Write a
//! point as O + z e + X u + Y v, where u points along the radial part of
//! the plane normal. The two feasibility conditions h r(z) ± (b−a z) >= 0
//! are affine in height. Testing both on the two original caps partitions
//! the entire wall, including near-parallel, apex and isolated rim events.
use super::{radical::*, *};
use AnalyticSsComponent as C;

struct Section {
    origin: [f64; 3],
    axis: [f64; 3],
    height: [f64; 2],
    radius: f64,
    cone: bool,
    b: Q,
    p: Projection,
}
fn empty() -> Report<C> {
    complete_report(vec![C::Empty])
}
fn boundary(point: [f64; 3]) -> Result<Report<C>> {
    checked_report(vec![C::Point {
        point,
        contact: Contact::Boundary,
    }])
}

impl Section {
    fn slope(&self) -> Result<Q> {
        if self.cone {
            Ok(q(self.radius)? / q(self.height[1])?)
        } else {
            Ok(Q::zero())
        }
    }
    fn radius_at(&self, z: f64) -> f64 {
        if self.cone {
            self.radius * (z / self.height[1])
        } else {
            self.radius
        }
    }
    fn axial(&self, z: f64) -> [f64; 3] {
        add(self.origin, mul(self.axis, z))
    }
    fn parallel(&self) -> Result<Report<C>> {
        let k = &self.b / &self.p.along;
        let [lo, hi] = self.height;
        if binomial(&(-q(lo)?), &k, &self.p.length2) == Less
            || binomial(&(-q(hi)?), &k, &self.p.length2) == Greater
        {
            return Ok(empty());
        }
        if k.is_zero() && self.cone {
            return boundary(self.origin);
        }
        let z = render(&Q::zero(), &k, &self.p.length2)?;
        let mut c = v(self.origin)?;
        for (x, u) in c.iter_mut().zip(&self.p.axis) {
            *x += u * &k;
        }
        let radius = self.radius_at(z);
        if radius <= 0. {
            return Err(invalid("A positive cone parallel collapsed at the apex"));
        }
        checked_report(vec![C::Circle {
            center: point(&c)?,
            normal: self.axis,
            radius,
        }])
    }
    /// A plane through a cone apex or parallel to the cylinder generators.
    fn generators(&self, radial: [f64; 3]) -> Result<Report<C>> {
        let [lo, hi] = self.height;
        let h2 = &self.p.radial2;
        let x2 = if self.cone {
            sq(&self.p.along) * sq(&q(hi)?) / (&self.p.length2 * h2)
        } else {
            sq(&self.b) / h2
        };
        let y2 = sq(&q(self.radius)?) - &x2;
        if y2.is_negative() {
            return if self.cone {
                boundary(self.origin)
            } else {
                Ok(empty())
            };
        }
        let x = if self.cone {
            -self.p.station()? * hi
        } else {
            real(&self.b)?
        } / real(h2)?.sqrt();
        let segment = |y: f64| {
            let lateral = add(mul(radial, x), mul(cross(self.axis, radial), y));
            let start = if self.cone {
                self.origin
            } else {
                add(self.axial(lo), lateral)
            };
            (start, add(self.axial(hi), lateral))
        };
        if y2.is_zero() {
            let (start, end) = segment(0.);
            return checked_report(vec![C::TangentLine {
                start,
                end,
                multiplicity: 2,
            }]);
        }
        let y = real(&y2)?.sqrt();
        checked_report(
            [-y, y]
                .map(|d| {
                    let (start, end) = segment(d);
                    C::Line { start, end }
                })
                .to_vec(),
        )
    }
    fn cap_sign(&self, i: usize, s: i8) -> Result<Ordering> {
        let radius = q(if i == 0 && self.cone { 0. } else { self.radius })?;
        let t = q(f64::from(s))?;
        let k = self.p.scale() * q(self.height[i])? * &t;
        Ok(trinomial(
            &(-&self.b * t),
            &radius,
            &self.p.radial2,
            &k,
            &self.p.length2,
        ))
    }
    fn level(&self, s: i8) -> Result<f64> {
        let t = q(f64::from(s))?;
        let h2 = &self.p.radial2;
        let u = &self.p.length2;
        let offset = if self.cone {
            Q::zero()
        } else {
            -&t * q(self.radius)?
        };
        let num = render(&self.b, &offset, h2)?;
        let den = render(&self.p.scale(), &(&t * self.slope()?), &(h2 / u))? * real(u)?.sqrt();
        let z = num / den;
        if !z.is_finite() {
            return Err(invalid("The profile intersection has no finite station"));
        }
        Ok(z)
    }
    fn clipped(&self, radial: [f64; 3]) -> Result<Report<C>> {
        let mut heights = self.height;
        let mut generators = [0i8; 2];
        let mut isolated = None;
        for s in [-1i8, 1] {
            let ends = [self.cap_sign(0, s)?, self.cap_sign(1, s)?];
            if ends == [Less, Less] {
                return Ok(empty());
            }
            for i in 0..2 {
                if ends[i] == Equal {
                    generators[i] = s;
                    if ends[1 - i] == Less {
                        isolated = Some(i);
                    }
                } else if ends[i] == Less && ends[1 - i] == Greater {
                    heights[i] = self.level(s)?;
                    generators[i] = s;
                }
            }
        }
        if let Some(i) = isolated {
            let z = self.height[i];
            return boundary(add(
                self.axial(z),
                mul(radial, f64::from(generators[i]) * self.radius_at(z)),
            ));
        }
        if !self.cone && !generators.contains(&0) {
            // The full ellipse has semi-major radius r/|n_hat · e|.
            // Avoid cancellation of two nearly identical axial stations.
            let k = &self.b / &self.p.along;
            let mut c = v(self.origin)?;
            for (x, u) in c.iter_mut().zip(&self.p.axis) {
                *x += u * &k;
            }
            let dz = -self.radius * real(&self.p.radial2)?.sqrt() / self.p.station()?;
            return checked_report(vec![C::Ellipse {
                center: point(&c)?,
                major: add(mul(radial, self.radius), mul(self.axis, dz)),
                minor: mul(cross(self.axis, radial), self.radius),
            }]);
        }
        let [lo, hi] = heights;
        if lo >= hi || (self.cone && lo <= 0.) {
            return Err(invalid(
                "Distinct plane section events collapsed at storage precision",
            ));
        }
        if !generators.contains(&0) {
            // For a closed conic the two extrema are opposite generators.
            // At the midpoint the squared transverse radius is r(lo) r(hi).
            let [x, y] = heights.map(|z| self.radius_at(z));
            let a = f64::from(generators[0]) * x;
            let b = f64::from(generators[1]) * y;
            let center = add(
                self.axial(lo * 0.5 + hi * 0.5),
                mul(radial, a * 0.5 + b * 0.5),
            );
            let major = add(
                mul(self.axis, hi * 0.5 - lo * 0.5),
                mul(radial, b * 0.5 - a * 0.5),
            );
            let minor = mul(cross(self.axis, radial), x.sqrt() * y.sqrt());
            return checked_report(vec![C::Ellipse {
                center,
                major,
                minor,
            }]);
        }
        let h = real(&self.p.radial2)?.sqrt();
        let x = [real(&self.b)? / h, -self.p.station()? / h, 0.];
        let radius = if self.cone {
            [0., real(&self.slope()?)?]
        } else {
            [self.radius, 0.]
        };
        checked_report(
            [-1, 1]
                .map(|side| {
                    C::AxialArc(AxialArc {
                        origin: self.origin,
                        axis: self.axis,
                        radial,
                        radius,
                        x,
                        side,
                        heights,
                        generators,
                    })
                })
                .to_vec(),
        )
    }
    fn run(&self) -> Result<Report<C>> {
        if self.p.radial2.is_zero() {
            return self.parallel();
        }
        let radial = normalize(point(&self.p.radial)?)?;
        if (self.cone && self.b.is_zero()) || (!self.cone && self.p.along.is_zero()) {
            return self.generators(radial);
        }
        self.clipped(radial)
    }
}
fn section(
    plane: Plane,
    origin: [f64; 3],
    direction: [f64; 3],
    radius: f64,
    height: [f64; 2],
    cone: bool,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    plane.normalized()?;
    if !radius.is_finite()
        || radius <= 0.
        || !height.iter().all(|t| t.is_finite())
        || height[0] >= height[1]
    {
        return Err(invalid(
            "Finite side requires a positive radius and ordered heights",
        ));
    }
    let n = v(plane.normal)?;
    let b = q(plane.offset)? - project(&n, &v(origin)?);
    Section {
        origin,
        axis: normalize(direction)?,
        height,
        radius,
        cone,
        b,
        p: Projection::new(direction, &n)?,
    }
    .run()
}

/// A finite cylindrical wall, with both heights relative to the axis origin.
pub fn plane_cylinder(
    plane: Plane,
    origin: [f64; 3],
    direction: [f64; 3],
    radius: f64,
    height: [f64; 2],
    options: Options,
) -> Result<Report<C>> {
    section(plane, origin, direction, radius, height, false, options)
}
/// Cone side from its apex to a circular base at positive height.
pub fn plane_cone(
    plane: Plane,
    apex: [f64; 3],
    direction: [f64; 3],
    radius: f64,
    height: f64,
    options: Options,
) -> Result<Report<C>> {
    section(plane, apex, direction, radius, [0., height], true, options)
}
