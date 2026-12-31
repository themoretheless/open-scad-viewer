//! Sections that a rational curve gives exactly.
use super::*;

impl Section<'_> {
    /// The section of a plane with a surface whose rulings share one point is
    /// the projective image of any curve crossing those rulings.
    pub(super) fn exact(&self, planes: [Option<PlaneFrame>; 2]) -> Option<Curve> {
        let (plane, ruled) = match planes {
            [Some(plane), None] => (plane.equation(), 1),
            [None, Some(plane)] => (plane.equation(), 0),
            _ => return None,
        };
        let (center, axis) = center(&self.carriers[ruled].surface)?;
        if ruled == 1 {
            return image(self.old, plane, center);
        }
        let surface = &self.carriers[0].surface;
        let across = 1 - axis;
        let rail = surface
            .iso(
                [turns::SurfaceAxis::U, turns::SurfaceAxis::V][axis],
                domains(surface)[axis][0],
            )
            .ok()?;
        let (from, to) = (
            self.stations.first()?.uv[0][across],
            self.stations.last()?.uv[0][across],
        );
        // An end next to a knot would leave a piece too short for a direction.
        let [low, high] = rail.domain();
        let settled = |x: f64| {
            (rail.knots.iter().copied())
                .find(|k| (k - x).abs() <= 1e-5 * (high - low))
                .unwrap_or(x)
        };
        let (from, to) = (settled(from), settled(to));
        if from == to {
            return None;
        }
        let mut rail = rail.trim(from.min(to), from.max(to)).ok()?;
        if from > to {
            rail = rail.reverse().ok()?;
        }
        // On the clock of the edge.
        let ([a, b], [c, d]) = (rail.domain(), self.old.domain());
        for knot in &mut rail.knots {
            let x = (*knot - a) / (b - a);
            *knot = if x == 1. { d } else { c + x * (d - c) };
        }
        image(&rail, plane, center)
    }

    pub(super) fn follows(&self, curve: &Curve, ends: [V3; 2], tolerance: f64) -> Result<bool> {
        let [a, b] = curve.domain();
        let reaches =
            |t: f64, p: V3| Ok::<_, Error>(dist(at(&curve.evaluate(t)?.point), p) <= tolerance);
        if !reaches(a, ends[0])? || !reaches(b, ends[1])? {
            return Ok(false);
        }
        for i in 0..=16 {
            let t = if i == 16 {
                b
            } else {
                a + (b - a) * f64::from(i) / 16.
            };
            let p = at(&curve.evaluate(t)?.point);
            for (side, carrier) in self.carriers.iter().enumerate() {
                let Ok([uv, _]) = carrier.foot(p, [0.; 3], self.known(t, side)) else {
                    return Ok(false);
                };
                if dist(carrier.jet(uv)?[0], p) > tolerance {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}
