//! Geometry returned by implicit analytic sections. The branch sign and
//! partition endpoints are part of the representation, so a caller never
//! needs to guess which square root belongs to the requested trace.
use super::*;
use std::f64::consts::TAU;

#[derive(Clone, Debug)]
pub struct AxialArc {
    /// Local frame with right-handed Y = axis × radial.
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub radial: [f64; 3],
    /// Radius r(z) = radius[0] + radius[1] z.
    pub radius: [f64; 2],
    /// X(z) in ascending powers of local height.
    pub x: [f64; 3],
    /// Y(z) = side sqrt((r(z) − X(z))(r(z) + X(z))).
    pub side: i8,
    pub heights: [f64; 2],
    /// Exact contacts with the negative or positive X generator. Zero
    /// denotes an ordinary endpoint clipped by the finite side domain.
    pub generators: [i8; 2],
}
impl AxialArc {
    pub(super) fn at(&self, t: f64) -> Result<[f64; 3]> {
        let [lo, hi] = self.heights;
        let (z, end) = if t == 0. {
            (lo, self.generators[0])
        } else if t == 1. {
            (hi, self.generators[1])
        } else {
            (lo * (1. - t) + hi * t, 0)
        };
        let r = self.radius[1].mul_add(z, self.radius[0]);
        let mut x = self.x[2].mul_add(z, self.x[1]).mul_add(z, self.x[0]);
        if end != 0 {
            x = r * f64::from(end);
        }
        if !x.is_finite()
            || !r.is_finite()
            || r < 0.
            || x.abs() - r > roundoff(&[r, x, self.x[0], self.x[1] * z, self.x[2] * z * z])
        {
            return Err(invalid("Axial trace evaluation lost its radial enclosure"));
        }
        let y = f64::from(self.side) * (r - x).max(0.).sqrt() * (r + x).max(0.).sqrt();
        let offset = add(
            mul(self.axis, z),
            add(mul(self.radial, x), mul(cross(self.axis, self.radial), y)),
        );
        Ok(add(self.origin, offset))
    }
}
pub(super) fn roundoff(values: &[f64]) -> f64 {
    128. * f64::EPSILON * values.iter().map(|v| v.abs()).fold(0., f64::max)
}
fn basis(normal: [f64; 3]) -> Result<[[f64; 3]; 2]> {
    let n = normalize(normal)?;
    let reference = if n[0].abs() <= 0.75 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let u = normalize(cross(n, reference))?;
    Ok([u, cross(n, u)])
}
impl AnalyticSsComponent {
    /// Sample the complete two-dimensional domain of a common band.
    /// The second parameter has no effect on one-dimensional traces.
    pub fn evaluate_at(&self, t: f64, station: f64) -> Result<[f64; 3]> {
        if !t.is_finite() || !station.is_finite() {
            return Err(invalid("Section parameters must be finite"));
        }
        if let Self::InfiniteLine { origin, direction } = self {
            return finite(add(*origin, mul(*direction, t)));
        }
        if let Self::CoincidentPlane { origin, normal } = self {
            let [u, v] = basis(*normal)?;
            return finite(add(*origin, add(mul(u, t), mul(v, station))));
        }
        if !(0. ..=1.).contains(&t) || !(0. ..=1.).contains(&station) {
            return Err(invalid("Section coordinates must be between zero and one"));
        }
        if let Self::CoincidentSphere { center, radius } = self {
            let z = station.mul_add(2., -1.);
            let r = radius * ((1. + z) * (1. - z)).sqrt();
            return Self::Circle {
                center: add(*center, [0., 0., z * radius]),
                normal: [0., 0., 1.],
                radius: r,
            }
            .evaluate(t);
        }
        if let Self::CoincidentTorus(ring) = self {
            let (s, c) = if station == 1. {
                (0., 1.)
            } else {
                (station * TAU).sin_cos()
            };
            return Self::Circle {
                center: add(ring.center, mul(ring.axis, s * ring.minor)),
                normal: ring.axis,
                radius: ring.major + c * ring.minor,
            }
            .evaluate(t);
        }
        if let Self::CoincidentBand {
            origin,
            axis,
            heights,
            radii,
        } = self
        {
            let blend = |pair: [f64; 2]| pair[0] * (1. - station) + pair[1] * station;
            let center = add(*origin, mul(*axis, blend(*heights)));
            return Self::Circle {
                center,
                normal: *axis,
                radius: blend(*radii),
            }
            .evaluate(t);
        }
        self.evaluate(t)
    }
    /// Evaluate the rounded section representation on its closed unit clock.
    /// A complete report may contain several charts of one connected locus.
    pub fn evaluate(&self, t: f64) -> Result<[f64; 3]> {
        if matches!(self, Self::InfiniteLine { .. }) {
            return self.evaluate_at(t, 0.);
        }
        if !(0. ..=1.).contains(&t) {
            return Err(invalid("Section fraction must be between zero and one"));
        }
        let ellipse = |center, major, minor| {
            let (s, c) = if t == 1. {
                (0., 1.)
            } else {
                (t * TAU).sin_cos()
            };
            add(center, add(mul(major, c), mul(minor, s)))
        };
        let p = match self {
            Self::Point { point, .. } => *point,
            Self::Line { start, end } | Self::TangentLine { start, end, .. } => {
                add(mul(*start, 1. - t), mul(*end, t))
            }
            Self::Circle {
                center,
                normal,
                radius,
            }
            | Self::TangentCircle {
                center,
                normal,
                radius,
                ..
            } => {
                let [u, v] = basis(*normal)?;
                ellipse(*center, mul(u, *radius), mul(v, *radius))
            }
            Self::Ellipse {
                center,
                major,
                minor,
            } => ellipse(*center, *major, *minor),
            Self::AxialArc(arc) => arc.at(t)?,
            Self::GeneratorArc(arc) => arc.at(t)?,
            Self::RevolutionArc(arc) => arc.at(t)?,
            Self::TorusArc(arc) => arc.at(t)?,
            Self::CrossedCylinderArc(arc) => arc.at(t)?,
            Self::InfiniteLine { .. }
            | Self::CoincidentPlane { .. }
            | Self::CoincidentSphere { .. }
            | Self::CoincidentTorus(_)
            | Self::CoincidentBand { .. } => {
                return Err(invalid("A common surface needs both section parameters"));
            }
            Self::Empty => return Err(invalid("An empty section has no points")),
        };
        finite(p)
    }
}
fn finite(p: [f64; 3]) -> Result<[f64; 3]> {
    if !p.iter().all(|x| x.is_finite()) {
        return Err(invalid("Section evaluation produced a non-finite point"));
    }
    Ok(p)
}
