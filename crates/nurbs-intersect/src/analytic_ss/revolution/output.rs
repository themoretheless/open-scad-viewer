//! Convert the exact interval arrangement into evaluable signed charts.
//! A pole, an extremum or a multiple point is owned once, even when
//! opposite signs of a meridian meet there.
use super::{
    branch::{Geometry, State},
    *,
};

#[derive(Clone, Debug)]
pub struct RevolutionArc {
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub radial: [f64; 3],
    pub separation: f64,
    /// [z0, base, slope, signed radius]. For u=z-z0 the section radius
    /// is base+slope*u, or base+sign(r)√(r²-u²) when r is nonzero.
    pub profiles: [[f64; 4]; 2],
    pub heights: [f64; 2],
    pub generators: [i8; 2],
    pub zero_masks: [u8; 2],
    /// ±1 selects a transverse branch. Zero is a common meridian.
    pub side: i8,
    pub multiplicity: u32,
}
impl RevolutionArc {
    fn radius(&self, i: usize, z: f64, zero: u8) -> Result<f64> {
        let [z0, base, slope, r] = self.profiles[i];
        if zero & (1 << i) != 0 {
            return Ok(base);
        }
        let u = z - z0;
        let rho = if r == 0. {
            slope.mul_add(u, base)
        } else {
            let h = r.abs() - u.abs();
            if h < -path::roundoff(&[z, z0, r]) {
                return Err(invalid("Section station outside a circular profile"));
            }
            base + r.signum() * h.max(0.).sqrt() * (r.abs() + u.abs()).sqrt()
        };
        if rho < 0. || !rho.is_finite() {
            return Err(invalid("Invalid parallel section radius"));
        }
        Ok(rho)
    }
    pub(in super::super) fn at(&self, t: f64) -> Result<[f64; 3]> {
        let [l, h] = self.heights;
        let (z, g, mask) = if t == 0. {
            (l, self.generators[0], self.zero_masks[0])
        } else if t == 1. {
            (h, self.generators[1], self.zero_masks[1])
        } else {
            (
                l * (1. - t) + h * t,
                if self.side == 0 {
                    self.generators[0]
                } else {
                    0
                },
                0,
            )
        };
        let a = self.radius(0, z, mask)?;
        let b = self.radius(1, z, mask)?;
        let d = self.separation;
        let (x, y) = if g != 0 {
            (f64::from(g) * a, 0.)
        } else {
            let x = 0.5 * ((a - b) / d).mul_add(a + b, d);
            if !x.is_finite() || x.abs() - a > path::roundoff(&[a, b, d, x]) {
                return Err(invalid("Parallel section lost its radial enclosure"));
            }
            (
                x,
                f64::from(self.side) * (a + x).max(0.).sqrt() * (a - x).max(0.).sqrt(),
            )
        };
        Ok(add(
            add(self.origin, mul(self.axis, z)),
            add(mul(self.radial, x), mul(cross(self.axis, self.radial), y)),
        ))
    }
}

fn owns(f: &Frame, sides: [i8; 2], zero: u8) -> bool {
    (0..2).all(|i| zero & (1 << i) == 0 || sides[i] == f.profiles[i].signs()[0])
}
fn attached(f: &Frame, g: &Geometry, m: &Marks, sides: [i8; 2], zero: u8, i: usize) -> bool {
    for &s in f.profiles[0].signs() {
        if zero & 1 == 0 && s != sides[0] {
            continue;
        }
        for &t in f.profiles[1].signs() {
            if zero & 2 == 0 && t != sides[1] {
                continue;
            }
            for j in [i.checked_sub(1), Some(i)].into_iter().flatten() {
                if m.spans.get(j).is_some_and(|r| g.at(r, [s, t]).valid) {
                    return true;
                }
            }
        }
    }
    false
}
pub(super) fn emit(
    f: &Frame,
    g: &Geometry,
    m: &Marks,
    sides: [i8; 2],
    parts: &mut Vec<C>,
) -> Result<()> {
    let vertices: Vec<_> = m.vertices.iter().map(|r| g.at(r, sides)).collect();
    let intervals: Vec<_> = m.spans.iter().map(|r| g.at(r, sides)).collect();
    let height = |i: usize| render(&Q::zero(), &m.coordinates[i], &f.unit);
    let prototype = RevolutionArc {
        origin: f.origin,
        axis: f.axis,
        radial: f.radial,
        separation: f.distance,
        profiles: [
            f.profiles[0].parameters(0., sides[0], false),
            f.profiles[1].parameters(f.offset, sides[1], f.reverse),
        ],
        heights: [0.; 2],
        generators: [0; 2],
        zero_masks: [0; 2],
        side: 1,
        multiplicity: 1,
    };
    for (i, &v) in vertices.iter().enumerate() {
        if !v.valid || !owns(f, sides, v.zero) {
            continue;
        }
        let connected = attached(f, g, m, sides, v.zero, i);
        if connected && !v.tangent && !v.apex && !v.pole {
            continue;
        }
        // Interior double meridians carry their own multiplicity.
        if connected
            && v.tangent
            && v.zero == 0
            && intervals.get(i).is_some_and(|r| r.valid && r.tangent)
            && i > 0
            && intervals[i - 1].valid
            && intervals[i - 1].tangent
        {
            continue;
        }
        let z = height(i)?;
        let center = add(f.origin, mul(f.axis, z));
        let contact = if v.tangent {
            Contact::Tangent { multiplicity: 2 }
        } else {
            Contact::Boundary
        };
        if f.distance == 0. {
            let radius = prototype.radius(0, z, v.zero)?;
            parts.push(if radius == 0. {
                C::Point {
                    point: center,
                    contact,
                }
            } else if v.tangent {
                C::TangentCircle {
                    center,
                    normal: f.axis,
                    radius,
                    multiplicity: 2,
                }
            } else {
                C::Circle {
                    center,
                    normal: f.axis,
                    radius,
                }
            });
        } else {
            for &side in if v.generator == 0 {
                &[-1i8, 1][..]
            } else {
                &[0i8][..]
            } {
                let chart = RevolutionArc {
                    heights: [z, z],
                    generators: [v.generator; 2],
                    zero_masks: [v.zero; 2],
                    side,
                    ..prototype.clone()
                };
                parts.push(C::Point {
                    point: chart.at(0.)?,
                    contact: contact.clone(),
                });
            }
        }
    }
    let mut start = 0;
    while start < intervals.len() {
        let s = intervals[start];
        if !s.valid {
            start += 1;
            continue;
        }
        if f.distance == 0. {
            return Err(invalid("Unrecorded common profile interval"));
        }
        let mut end = start + 1;
        while end < intervals.len() {
            let State {
                valid,
                generator,
                tangent,
                ..
            } = intervals[end];
            let v = vertices[end];
            if !valid
                || !v.valid
                || generator != s.generator
                || tangent != s.tangent
                || v.zero != 0
                || v.generator != s.generator
            {
                break;
            }
            end += 1;
        }
        let bounds = [vertices[start], vertices[end]];
        let heights = [height(start)?, height(end)?];
        if !bounds.iter().all(|b| b.valid) || heights[0] >= heights[1] {
            return Err(invalid(
                "Parallel section events cannot be stored distinctly",
            ));
        }
        for &side in if s.generator == 0 {
            &[-1i8, 1][..]
        } else {
            &[0i8][..]
        } {
            parts.push(C::RevolutionArc(Box::new(RevolutionArc {
                heights,
                generators: bounds.map(|b| b.generator),
                zero_masks: bounds.map(|b| b.zero),
                side,
                multiplicity: if s.tangent { 2 } else { 1 },
                ..prototype.clone()
            })));
        }
        start = end;
    }
    Ok(())
}
