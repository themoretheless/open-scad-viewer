//! Arbitrarily placed ring torus versus an infinite plane. In the cylinder
//! frame the generating circle has radius rho = R + r cos(phi), z = r sin(phi).
//! The plane fixes h X = b - a z with h > 0. For each sign s, the forbidden
//! profiles h rho - s (b-a z) < 0 form at most one open circular interval.
//! They cannot overlap since 2 h rho > 0. Determine emptiness, tangencies and
//! the number of complementary arcs using exact radical signs, then round
//! the angular endpoints solely to store the geometry.
use super::{radical::*, *};
use AnalyticSsComponent as C;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug)]
pub struct TorusArc {
    pub center: [f64; 3],
    pub axis: [f64; 3],
    pub radial: [f64; 3],
    pub major: f64,
    pub minor: f64,
    /// X(phi) = x[0] + x[1] sin(phi).
    pub x: [f64; 2],
    pub side: i8,
    /// Finite, increasing, possibly unwrapped profile angles in radians.
    pub angles: [f64; 2],
    pub generators: [i8; 2],
}
impl TorusArc {
    pub(super) fn at(&self, t: f64) -> Result<[f64; 3]> {
        let [a, b] = self.angles;
        let (phi, end) = if t == 0. {
            (a, self.generators[0])
        } else if t == 1. {
            (b, self.generators[1])
        } else {
            (a + (b - a) * t, 0)
        };
        let (s, c) = phi.sin_cos();
        let r = self.minor.mul_add(c, self.major);
        let x = if end != 0 {
            r * f64::from(end)
        } else {
            self.x[1].mul_add(s, self.x[0])
        };
        if !x.is_finite()
            || !r.is_finite()
            || r <= 0.
            || x.abs() - r > path::roundoff(&[r, self.x[0], self.x[1]])
        {
            return Err(invalid("Torus arc evaluation lost its radial enclosure"));
        }
        let y = f64::from(self.side) * (r - x).max(0.).sqrt() * (r + x).max(0.).sqrt();
        let offset = add(
            mul(self.axis, self.minor * s),
            add(mul(self.radial, x), mul(cross(self.axis, self.radial), y)),
        );
        Ok(add(self.center, offset))
    }
}

#[derive(Clone, Copy)]
struct Cut {
    generator: i8,
    middle: f64,
    half: f64,
}

fn parallel(
    center: [f64; 3],
    axis: [f64; 3],
    major: f64,
    minor: &Q,
    b: &Q,
    p: &Projection,
) -> Result<Report<C>> {
    // n parallel to axis. The two parallels coalesce exactly at |z|=r.
    let z = b / &p.along;
    let height2 = sq(&z) * &p.length2;
    let chord2 = sq(minor) - height2;
    if chord2.is_negative() {
        return Ok(complete_report(vec![C::Empty]));
    }
    let mut c = v(center)?;
    for (x, d) in c.iter_mut().zip(&p.axis) {
        *x += d * &z;
    }
    let center = point(&c)?;
    if chord2.is_zero() {
        return checked_report(vec![C::TangentCircle {
            center,
            normal: axis,
            radius: major,
            multiplicity: 2,
        }]);
    }
    let half = real(&chord2)?.sqrt();
    let radii = [major - half, major + half];
    if radii[0] <= 0. || radii[0] == radii[1] {
        return Err(invalid("Torus parallels cannot be stored distinctly"));
    }
    checked_report(
        radii
            .map(|radius| C::Circle {
                center,
                normal: axis,
                radius,
            })
            .to_vec(),
    )
}

fn complement(cuts: &[Cut], parts: &mut Vec<C>, arc: &TorusArc) -> Result<()> {
    let mut span = |angles: [f64; 2], generators: [i8; 2]| -> Result<()> {
        if angles[1] <= angles[0] || !angles.iter().all(|t| t.is_finite()) {
            return Err(invalid(
                "Distinct torus section events round to one profile angle",
            ));
        }
        for side in [-1, 1] {
            parts.push(C::TorusArc(TorusArc {
                side,
                angles,
                generators,
                ..arc.clone()
            }));
        }
        Ok(())
    };
    match cuts {
        [] => span([0., TAU], [0, 0]),
        [cut] => span(
            [cut.middle + cut.half, cut.middle + TAU - cut.half],
            [cut.generator; 2],
        ),
        [a, b] => {
            let next = if b.middle <= a.middle {
                b.middle + TAU
            } else {
                b.middle
            };
            span(
                [a.middle + a.half, next - b.half],
                [a.generator, b.generator],
            )?;
            span(
                [next + b.half, a.middle + TAU - a.half],
                [b.generator, a.generator],
            )
        }
        _ => Err(invalid("Unexpected number of circular exclusions")),
    }
}

/// Complete profile-domain partition including meridians, Villarceau
/// circles, isolated support and ordinary quartic branches. Plane unbounded.
pub fn plane_torus(
    plane: Plane,
    center: [f64; 3],
    axis_dir: [f64; 3],
    major: f64,
    minor: f64,
    options: Options,
) -> Result<Report<C>> {
    options.validate()?;
    let normal = plane.normalized()?.normal;
    let axis = normalize(axis_dir)?;
    let (big, small) = (q(major)?, q(minor)?);
    if !small.is_positive() || big <= small {
        return Err(invalid("A ring torus requires major > minor > 0"));
    }
    let n = v(plane.normal)?;
    let b = q(plane.offset)? - project(&n, &v(center)?);
    let p = Projection::new(axis_dir, &n)?;
    let nn = project(&n, &n);
    if p.radial2.is_zero() {
        return parallel(center, axis, major, &small, &b, &p);
    }
    let radial = normalize(point(&p.radial)?)?;
    let tangent = cross(axis, radial);
    if b.is_zero() && p.along.is_zero() {
        return checked_report(
            [-major, major]
                .map(|t| C::Circle {
                    center: add(center, mul(tangent, t)),
                    normal,
                    radius: minor,
                })
                .to_vec(),
        );
    }
    let h = real(&p.radial2)?.sqrt();
    let a = p.station()?;
    let arc = TorusArc {
        center,
        axis,
        radial,
        major,
        minor,
        x: [real(&b)? / h, -minor * a / h],
        side: 1,
        angles: [0., TAU],
        generators: [0, 0],
    };
    let mut cuts = vec![];
    let mut parts = vec![];
    for generator in [-1i8, 1] {
        let e = if generator > 0 { -&b } else { b.clone() };
        let max = trinomial(&e, &big, &p.radial2, &small, &nn);
        if max == Less {
            return Ok(complete_report(vec![C::Empty]));
        }
        let delta = (f64::from(generator) * a).atan2(h);
        let contact = |t| -> Result<C> {
            let single = TorusArc {
                angles: [t, t],
                generators: [generator; 2],
                ..arc.clone()
            };
            Ok(C::Point {
                point: single.at(0.)?,
                contact: Contact::Tangent { multiplicity: 2 },
            })
        };
        if max == Equal {
            return checked_report(vec![contact(delta)?]);
        }
        let min = trinomial(&e, &big, &p.radial2, &(-&small), &nn);
        if min == Greater {
            continue;
        }
        let middle = delta + PI;
        let half = if min == Equal {
            parts.push(contact(middle)?);
            0.
        } else {
            // sin²(width) times the positive amplitude squared.
            let base = sq(&small) * &nn - sq(&big) * &p.radial2 - sq(&e);
            let mixed = -(twice(&e) * &big);
            let sine = render(&base, &mixed, &p.radial2)?.sqrt();
            let cosine = render(&e, &big, &p.radial2)?;
            let angle = sine.atan2(cosine);
            if !(angle > 0. && angle < PI) {
                return Err(invalid("A torus exclusion cannot be stored at this angle"));
            }
            angle
        };
        cuts.push(Cut {
            generator,
            middle,
            half,
        });
    }
    if parts.len() == 2 && b.is_zero() {
        // At double contact the quartic factors into the two Villarceau
        // circles of radius R, with centres shifted by ±r in the plane.
        let mut circles = [-minor, minor]
            .map(|d| C::Circle {
                center: add(center, mul(tangent, d)),
                normal,
                radius: major,
            })
            .to_vec();
        circles.extend(parts);
        return checked_report(circles);
    }
    complement(&cuts, &mut parts, &arc)?;
    checked_report(parts)
}
