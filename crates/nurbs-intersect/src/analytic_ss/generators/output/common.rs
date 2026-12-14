//! At a=b=c=0 the entire generator lies on the other infinite wall.
//! Its finite interval is the intersection of two signed axial ranges.
//! The other branch -b/a uses the removable limit at its attachment.
use super::*;
impl Trace<'_> {
    pub(super) fn generator_limit(&self, i: usize, w: &Q) -> Result<f64> {
        let f = &self.g.eq;
        let t = &self.marks.coordinates[i];
        let u = self.arc.hemisphere;
        let a = value(&[f.a.p[1].clone(), twice(&f.a.p[2])], t);
        let b = if w.is_zero() {
            if !f.b.q[0].is_zero() {
                return Err(invalid("Unbounded generator attachment"));
            }
            real(&f.b.p[1])?
        } else {
            // y'=-t/(U y). Rationalise 1/y before rounding.
            let mixed = -&f.b.q[0] * t / (&self.g.unit * w);
            render(&f.b.p[1], &if u < 0 { -mixed } else { mixed }, w)?
        };
        let z = -b / real(&a)? * root(&self.g.unit)?;
        if z < 0. || !z.is_finite() {
            return Err(invalid("Invalid common generator limit"));
        }
        Ok(z)
    }
    pub(super) fn add_generator(&self, i: usize, parts: &mut Vec<C>) -> Result<()> {
        let g = self.g;
        let (x, y, _) = self.values(i)?;
        let dir = self.arc.direction(x, y);
        let forward = self.marks.vertices[i][self.table.axial] == Greater;
        let ratio2 = (q(1.)? + &g.slope2) / &g.other_factor;
        let base = &g.offset / &g.other_unit;
        let [low, high] = if forward {
            g.limits
        } else {
            [g.limits[1], g.limits[0]]
        };
        let lo = q(low)?;
        let hi = q(high)?;
        let h = q(g.cone.height)?;
        let cmp = |z: &Q, cap: &Q| {
            let t = if forward { z.clone() } else { -z };
            let side = trinomial(&(-cap), &base, &g.other_unit, &t, &ratio2);
            if forward { side } else { side.reverse() }
        };
        let at_start = cmp(&Q::zero(), &hi);
        let at_end = cmp(&h, &lo);
        if at_start == Greater || at_end == Less {
            return Ok(());
        }
        let from = |cap: &Q| -> Result<f64> {
            Ok(render(cap, &(-&base), &g.other_unit)? / root(&ratio2)?
                * if forward { 1. } else { -1. })
        };
        let l = if cmp(&Q::zero(), &lo) == Less {
            from(&lo)?
        } else {
            0.
        };
        let h = if cmp(&h, &hi) == Greater {
            from(&hi)?
        } else {
            g.cone.height
        };
        let start = add(self.arc.apex, mul(dir, l));
        let end = add(self.arc.apex, mul(dir, h));
        let tangent = self.marks.vertices[i][self.table.w] == Equal && g.eq.b.q[0].is_zero();
        if at_start == Equal {
            return Ok(());
        } // already owned by the apex
        if at_end == Equal {
            parts.push(C::Point {
                point: end,
                contact: if tangent {
                    Contact::Tangent { multiplicity: 2 }
                } else {
                    Contact::Boundary
                },
            });
        } else if h <= l || start == end {
            return Err(invalid("Collapsed finite common generator"));
        } else if tangent {
            parts.push(C::TangentLine {
                start,
                end,
                multiplicity: 2,
            });
        } else {
            parts.push(C::Line { start, end });
        }
        Ok(())
    }
}
