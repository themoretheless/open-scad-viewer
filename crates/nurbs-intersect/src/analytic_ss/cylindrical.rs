//! Cylindrical wall versus sphere. With the origin at the axial projection
//! of the sphere centre and the X direction towards that centre, a section
//! satisfies 2 d X = z² + r² + d² − s². Its real domain is precisely
//! s² − (d+r)² <= z² <= s² − (d−r)². Compare both limits to both caps
//! before rounding any height, also when the axis length is irrational.
use super::{radical::*, *};
use AnalyticSsComponent as C;

struct Range<'a> {
    p: &'a Projection,
    base: Q,
    mixed: Q,
    caps: [Q; 2],
}

#[derive(Clone, Copy)]
struct Root {
    sign: i8,      // sign of local height
    generator: i8, // sign of X, zero only for an ordinary cap
    z: f64,
}
impl Range<'_> {
    fn root(&self, generator: i8) -> Result<Option<Root>> {
        let b = if generator > 0 {
            self.mixed.clone()
        } else {
            -&self.mixed
        };
        let u = &self.p.radial2;
        let side = binomial(&self.base, &b, u);
        if side == Less {
            return Ok(None);
        }
        let z = render(&self.base, &b, u)?.sqrt();
        Ok(Some(Root {
            sign: if side == Equal { 0 } else { 1 },
            z,
            generator,
        }))
    }
    /// Compare the exact local station of an authored cap to a root.
    fn compare(&self, i: usize, root: Root) -> Ordering {
        let cap = &self.caps[i];
        let k = -self.p.scale();
        let a = &self.p.length2;
        let side = binomial(cap, &k, a);
        let other = root.sign.cmp(&0);
        if side != other || side == Equal {
            return side.cmp(&other);
        }
        let b = if root.generator > 0 {
            -&self.mixed
        } else {
            self.mixed.clone()
        };
        let order = trinomial(
            &(sq(cap) + sq(&k) * a - &self.base),
            &(twice(cap) * &k),
            a,
            &b,
            &self.p.radial2,
        );
        if side == Less { order.reverse() } else { order }
    }
    fn includes(&self, root: Root) -> bool {
        self.compare(0, root) != Greater && self.compare(1, root) != Less
    }
    fn cap(&self, i: usize) -> Result<Root> {
        let z = render(&self.caps[i], &(-self.p.scale()), &self.p.length2)?;
        Ok(Root {
            sign: 0,
            generator: 0,
            z,
        })
    }
    fn clip(&self, mut lo: Root, mut hi: Root) -> Result<Option<[Root; 2]>> {
        match self.compare(0, hi) {
            Greater => return Ok(None),
            Equal => return Ok(Some([hi, hi])),
            Less => {}
        }
        match self.compare(1, lo) {
            Less => return Ok(None),
            Equal => return Ok(Some([lo, lo])),
            Greater => {}
        }
        if self.compare(0, lo) == Greater {
            lo = self.cap(0)?;
        }
        if self.compare(1, hi) == Less {
            hi = self.cap(1)?;
        }
        if lo.z >= hi.z {
            return Err(invalid(
                "Distinct cylinder section events round to the same station",
            ));
        }
        Ok(Some([lo, hi]))
    }
}
impl Root {
    fn neg(self) -> Self {
        Self {
            sign: -self.sign,
            z: -self.z,
            ..self
        }
    }
}

/// Complete side-wall section over the closed height interval. End disks are
/// separate faces. Empty wall sections alone never classify closed solids.
pub fn cylinder_sphere(
    cyl_origin: [f64; 3],
    cyl_dir: [f64; 3],
    cyl_radius: f64,
    cyl_height: [f64; 2],
    sphere_center: [f64; 3],
    sphere_radius: f64,
    options: Options,
) -> Result<Report<AnalyticSsComponent>> {
    options.validate()?;
    let axis = normalize(cyl_dir)?;
    let [lo, hi] = cyl_height;
    let (r, s) = (q(cyl_radius)?, q(sphere_radius)?);
    if !r.is_positive() || !s.is_positive() || lo >= hi {
        return Err(invalid(
            "Positive radii and increasing cylinder heights required",
        ));
    }
    let o = v(cyl_origin)?;
    let p = Projection::new(cyl_dir, &diff(&v(sphere_center)?, &o))?;
    let range = Range {
        p: &p,
        base: sq(&s) - sq(&r) - &p.radial2,
        mixed: twice(&r),
        caps: [q(lo)?, q(hi)?],
    };
    let empty = || complete_report(vec![C::Empty]);
    let Some(outer) = range.root(1)? else {
        return Ok(empty());
    };
    let center = p.foot(&o)?;
    let mut parts = vec![];
    if p.radial2.is_zero() {
        if outer.sign == 0 {
            if range.includes(outer) {
                parts.push(C::TangentCircle {
                    center,
                    normal: axis,
                    radius: cyl_radius,
                    multiplicity: 2,
                });
            }
        } else {
            for event in [outer.neg(), outer] {
                if range.includes(event) {
                    parts.push(C::Circle {
                        center: add(center, mul(axis, event.z)),
                        normal: axis,
                        radius: cyl_radius,
                    });
                }
            }
            if let [C::Circle { center: a, .. }, C::Circle { center: b, .. }] = parts.as_slice() {
                if a == b {
                    return Err(invalid("Distinct coaxial circles collapse at this scale"));
                }
            }
        }
    } else {
        let radial = normalize(point(&p.radial)?)?;
        let d = real(&p.radial2)?.sqrt();
        let x0 = real(&(-&range.base))? / (2. * d);
        let arc = AxialArc {
            origin: center,
            axis,
            radial,
            radius: [cyl_radius, 0.],
            x: [x0, 0., 0.5 / d],
            side: 1,
            heights: [0., 0.],
            generators: [0, 0],
        };
        let tangent = |g: f64| C::Point {
            point: add(center, mul(radial, g * cyl_radius)),
            contact: Contact::Tangent { multiplicity: 2 },
        };
        if outer.sign == 0 {
            if range.includes(outer) {
                parts.push(tangent(1.));
            }
        } else {
            let inner = range.root(-1)?;
            let intervals = if let Some(low) = inner {
                if low.sign == 0 && range.includes(low) {
                    parts.push(tangent(-1.));
                }
                vec![[outer.neg(), low.neg()], [low, outer]]
            } else {
                vec![[outer.neg(), outer]]
            };
            for [a, b] in intervals {
                let Some([a, b]) = range.clip(a, b)? else {
                    continue;
                };
                if a.z == b.z {
                    if a.sign != 0 {
                        let point = add(
                            add(center, mul(axis, a.z)),
                            mul(radial, cyl_radius * f64::from(a.generator)),
                        );
                        parts.push(C::Point {
                            point,
                            contact: Contact::Boundary,
                        });
                    }
                    continue;
                }
                for side in [-1, 1] {
                    parts.push(C::AxialArc(AxialArc {
                        side,
                        heights: [a.z, b.z],
                        generators: [a.generator, b.generator],
                        ..arc.clone()
                    }));
                }
            }
        }
    }
    if parts.is_empty() {
        return Ok(empty());
    }
    checked_report(parts)
}
