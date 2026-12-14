//! Congruent rings follow the same radial map on faces, shared edge curves
//! and vertices. End circles stay on the original support when a cap slides.
use super::*;
mod tube;

pub(super) struct Profile {
    origin: V,
    axis: V,
    h: f64,
    r: [f64; 2],
    bore: f64,
    caps: [Option<usize>; 2],
    sides: Vec<usize>,
    pub(super) error: f64,
}

impl Profile {
    pub(super) fn from_model(m: &Model) -> Result<Option<Self>> {
        if let Some(c) = recognize_cylinder(m)? {
            return Ok(Some(Self {
                origin: sub(c.center, mul(c.axis, c.half_height)),
                axis: c.axis,
                h: 2. * c.half_height,
                r: [c.radius; 2],
                bore: 0.,
                caps: c.caps.map(Some),
                sides: c.sides.to_vec(),
                error: c.error,
            }));
        }
        if let Some(c) = recognize_cone(m)? {
            return Ok(Some(Self {
                origin: c.bottom,
                axis: c.axis,
                h: c.height,
                r: [c.r_bottom, c.r_top],
                bore: 0.,
                caps: c.caps,
                sides: c.sides.to_vec(),
                error: c.error,
            }));
        }
        if let Some((outer, bore, h, origin, axis, _)) = recognize_analytic_tube(m) {
            let mut caps = [None; 2];
            let mut sides = vec![];
            for (i, f) in m.faces.iter().enumerate() {
                if f.holes.is_empty() {
                    sides.push(i);
                    continue;
                }
                let p = &f.surface.control_points[0][0];
                let z = dot(sub([p[0], p[1], p[2]], origin), axis);
                let k = usize::from(z > h / 2.);
                if (z - k as f64 * h).abs() > m.tolerance_mm || caps[k].replace(i).is_some() {
                    return Err(reject("Unresolved annular cap"));
                }
            }
            if caps.contains(&None) {
                return Err(reject("Missing annular cap"));
            }
            return Ok(Some(Self {
                origin,
                axis,
                h,
                r: [outer; 2],
                bore,
                caps,
                sides,
                // The tube recognizer certifies each control within its
                // scale-dependent tolerance, not exact equality.
                error: crate::analytic_features::tube_tolerance(outer, h),
            }));
        }
        Ok(None)
    }

    fn support(
        &self,
        z: &mut [f64; 2],
        r: &mut [f64; 2],
        action: CarrierChange,
        tol: f64,
    ) -> Result<V> {
        if self.bore != 0. {
            return Err(reject(
                "Use concentric wall offset to change a hollow cylindrical support",
            ));
        }
        let slope = (self.r[1] - self.r[0]) / self.h;
        let (delta, shift) = match action {
            CarrierChange::Frustum { radii_mm } => {
                *r = radii_mm;
                return Ok([0.; 3]);
            }
            CarrierChange::Offset { distance_mm: d } => (d * slope.hypot(1.), [0.; 3]),
            CarrierChange::Translate { vector_mm: v } => {
                let t = dot(v, self.axis);
                if norm(cross(v, self.axis)) > tol.min(1e-11 * norm(v).max(1.)) {
                    return Err(reject("The translated support must remain coaxial"));
                }
                if (slope * t).abs() <= tol {
                    return Err(reject("The translation is tangent to the support"));
                }
                (-slope * t, mul(self.axis, t))
            }
            _ => return Err(reject("Specify two station radii for an axial support")),
        };
        // The parallel generatrix crosses the axis at a new height if the
        // source has an apex. Do not introduce a second cap there.
        for i in 0..2 {
            if self.caps[i].is_some() {
                r[i] += delta
            } else {
                z[i] -= delta / slope
            }
        }
        Ok(shift)
    }

    pub(super) fn apply(
        &self,
        out: &mut Model,
        face: usize,
        action: CarrierChange,
    ) -> Result<Change> {
        if self.bore > 0. && self.sides.contains(&face) {
            return self.change_tube(out, face, action);
        }
        let mut z = [0., self.h];
        let mut r = self.r;
        let tol = out.tolerance_mm;
        let (driven, shift, kind) = if let Some(i) = self.caps.iter().position(|x| *x == Some(face))
        {
            let d = match action {
                CarrierChange::Offset { distance_mm: d } => {
                    if i == 0 {
                        -d
                    } else {
                        d
                    }
                }
                CarrierChange::Translate { vector_mm: v } => dot(v, self.axis),
                CarrierChange::Cap { point_mm: p } => dot(sub(p, self.origin), self.axis) - z[i],
                _ => return Err(reject("Use a parallel replacement plane for a cap")),
            };
            if !check_range(d) || d.abs() <= tol {
                return Err(reject("The displacement does not move the cap plane"));
            }
            z[i] += d;
            r[i] += (self.r[1] - self.r[0]) * d / self.h;
            (vec![face], mul(self.axis, d), "cap")
        } else {
            let v = self.support(&mut z, &mut r, action, tol)?;
            (
                self.sides.clone(),
                v,
                if r[0] == r[1] { "cylinder" } else { "cone" },
            )
        };
        let height = z[1] - z[0];
        if !check_range(height)
            || height <= 8. * tol
            || (0..2).any(|i| {
                !check_range(r[i])
                    || if self.caps[i].is_none() {
                        r[i] != 0.
                    } else {
                        r[i] <= self.bore + 8. * tol
                    }
            })
        {
            return Err(reject(
                "The change would consume a cap, cross an apex or invert a wall",
            ));
        }
        let dest = add(self.origin, mul(self.axis, z[0]));
        map_controls(out, |p| {
            let d = sub(p, self.origin);
            let h = dot(d, self.axis);
            let q = h / self.h;
            if !q.is_finite() || h < -tol || h > self.h + tol {
                return Err(reject("An edge pole lies beyond its axial station"));
            }
            // Keep both stations exact, even after a large rigid translation.
            let q = if h.abs() <= tol {
                0.
            } else if (h - self.h).abs() <= tol {
                1.
            } else {
                q
            };
            let old = (1. - q) * self.r[0] + q * self.r[1];
            let new = (1. - q) * r[0] + q * r[1];
            let center = add(dest, mul(self.axis, height * q));
            let radial = sub(d, mul(self.axis, h));
            if old == 0. {
                if norm(radial) > tol {
                    return Err(reject("A pole misses the axis"));
                }
                return Ok(center);
            }
            Ok(add(center, mul(radial, new / old)))
        })?;
        let fit = Self::from_model(out)?
            .ok_or_else(|| reject("Could not verify the reconstructed end rings"))?;
        let (mut recovered, mut position) = (fit.r, fit.origin);
        if dot(self.axis, fit.axis) < 0. {
            recovered.swap(0, 1);
            position = add(position, mul(fit.axis, fit.h))
        }
        let error = fit
            .error
            .max(dist(position, dest))
            .max((recovered[0] - r[0]).abs())
            .max((recovered[1] - r[1]).abs())
            .max((self.bore - fit.bore).abs())
            .max((height - fit.h).abs())
            .max(norm(cross(self.axis, fit.axis)) * height);
        let volume = |[a, b]: [f64; 2], h: f64| {
            PI * h * ((a * a + a * b + b * b) / 3. - self.bore * self.bore)
        };
        Ok(Change {
            kind,
            driven,
            radii: [self.r.to_vec(), r.to_vec()],
            volume: [volume(self.r, self.h), volume(r, height)],
            shift,
            error,
        })
    }
}
