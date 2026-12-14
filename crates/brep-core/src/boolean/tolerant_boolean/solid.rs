use super::*;

// ---------------------------------------------------------------------------
// Point in solid by ray parity against exact surfaces
// ---------------------------------------------------------------------------

pub(super) struct Solid<'m> {
    pub(super) charts: Vec<Chart<'m>>,
    pub(super) scale: f64,
    analytic: Option<Analytic>,
    tolerance: f64,
}

impl<'m> Solid<'m> {
    pub(super) fn new(model: &'m Model) -> Result<Self> {
        let charts = (0..model.faces.len())
            .map(|f| Chart::new(model, f))
            .collect::<Result<Vec<_>>>()?;
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in &model.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(v.point[k]);
                hi[k] = hi[k].max(v.point[k]);
            }
        }
        Ok(Self {
            charts,
            analytic: Analytic::recognize(model)?,
            tolerance: model.tolerance_mm,
            scale: dist(lo, hi).max(1.),
        })
    }

    /// Ray/surface crossings along `origin + λ dir` on one chart: the λ of
    /// every converged crossing inside the trimmed region.
    fn ray_hits(
        &self,
        chart: &Chart<'m>,
        origin: [f64; 3],
        dir: [f64; 3],
    ) -> Result<Option<Vec<f64>>> {
        let mut hits: Vec<f64> = Vec::new();
        if chart
            .ray_misses(origin, dir, 1e-9 * self.scale)
            .unwrap_or(false)
        {
            return Ok(Some(hits));
        }
        let n = 6;
        for i in 0..n {
            for j in 0..n {
                let mut uv = [
                    chart.domain[0][0]
                        + (chart.domain[0][1] - chart.domain[0][0]) * (i as f64 + 0.5) / n as f64,
                    chart.domain[1][0]
                        + (chart.domain[1][1] - chart.domain[1][0]) * (j as f64 + 0.5) / n as f64,
                ];
                let mut lambda = 0.;
                let mut ok = false;
                for _ in 0..40 {
                    let jt = chart.jet(uv)?;
                    let r = sub(jt.p, add(origin, scale(dir, lambda)));
                    if norm(r) <= 1e-10 * self.scale {
                        ok = true;
                        break;
                    }
                    let cols = [jt.du, jt.dv, scale(dir, -1.)];
                    let mut m = [[0.; 3]; 3];
                    for a in 0..3 {
                        for (k, c) in cols.iter().enumerate() {
                            m[a][k] = c[a];
                        }
                    }
                    let Some(x) = solve_small(m, scale(r, -1.)) else {
                        break;
                    };
                    let next = [uv[0] + x[0], uv[1] + x[1]];
                    // Diverging outside the domain: give up on this seed.
                    let clamped = chart.clamp(next);
                    if dist([next[0], next[1], 0.], [clamped[0], clamped[1], 0.]) > 0.5 {
                        break;
                    }
                    uv = clamped;
                    lambda += x[2];
                }
                if !ok || lambda <= 1e-9 * self.scale {
                    continue;
                }
                if !chart.inside(uv) {
                    continue;
                }
                if chart.boundary_distance(uv) < 1e-6 {
                    // Grazing a trim edge: this direction is not decidable.
                    return Ok(None);
                }
                let jt = chart.jet(uv)?;
                let normal = cross(jt.du, jt.dv);
                if dot(normal, dir).abs() < 1e-6 * norm(normal) {
                    return Ok(None);
                }
                if !hits.iter().any(|h| (h - lambda).abs() <= 1e-8 * self.scale) {
                    hits.push(lambda);
                }
            }
        }
        Ok(Some(hits))
    }

    /// Parity along three fixed directions; the verdicts must agree, which
    /// also rejects points lying on the boundary itself.
    #[expect(
        clippy::approx_constant,
        reason = "ray directions intentionally use varied decimal fixtures"
    )]
    pub(super) fn contains(&self, p: [f64; 3]) -> Result<bool> {
        if let Some(analytic) = &self.analytic
            && let Some(inside) = analytic.classify(p, self.scale, self.tolerance)
        {
            return Ok(inside);
        }
        let directions = [
            [0.3141592, 0.7182818, 0.6180340],
            [-0.5772157, 0.4142136, 0.7071068],
            [0.8660254, -0.2360680, 0.4472136],
        ];
        let mut verdicts = Vec::new();
        'dirs: for d in directions {
            let dir = unit(d).unwrap();
            let mut parity = 0usize;
            for chart in &self.charts {
                let Some(hits) = self.ray_hits(chart, p, dir)? else {
                    continue 'dirs;
                };
                parity += hits.len();
            }
            verdicts.push(parity % 2 == 1);
        }
        match verdicts.as_slice() {
            [] => Err(unsupported(
                "Tolerant Boolean: point classification is undecidable (rays graze trim edges)",
            )),
            [first, rest @ ..] if rest.iter().all(|v| v == first) => Ok(*first),
            _ => Err(unsupported(
                "Tolerant Boolean: point classification is inconsistent (sample on a boundary)",
            )),
        }
    }
}

/// Fast classification only for *whole*, structurally recognized shells.
/// Never infer the material of a trimmed or multi-shell solid from a face fit.
/// The signed gap must be stable outside both the fit and roundoff bands.
enum Analytic {
    Planes(
        Vec<crate::boolean::box_sphere_boolean::box_face::BoxFace>,
        f64,
    ),
    Ball([f64; 3], f64, f64),
    Ring(crate::intersections::CanonicalTorus),
    Drum(crate::intersections::CanonicalCylinder),
    Cone(crate::intersections::CanonicalCone),
}

impl Analytic {
    fn recognize(m: &Model) -> Result<Option<Self>> {
        use crate::intersections as geometry;
        if m.bodies.len() != 1
            || m.shells.len() != 1
            || !m.shells[0].closed
            || !m.bodies[0].inner_shells.is_empty()
        {
            return Ok(None);
        }
        Ok(match m.faces.len() {
            5 => geometry::recognize_cone(m)?.map(Self::Cone),
            6 if m
                .faces
                .iter()
                .all(|face| face.surface.degree_u == 1 && face.surface.degree_v == 1) =>
            {
                crate::boolean::box_sphere_boolean::box_face::recognize_box(m)?
                    .map(|b| Self::Planes(b.faces, b.error))
            }
            6 => {
                if let Some(c) = geometry::recognize_cylinder(m)? {
                    Some(Self::Drum(c))
                } else {
                    geometry::recognize_cone(m)?.map(Self::Cone)
                }
            }
            8 => geometry::sphere_sphere::recognize_any(m)?
                .map(|s| Self::Ball(s.center, s.radius, s.error)),
            16 => geometry::recognize_torus(m)?.map(Self::Ring),
            _ => None,
        })
    }
    fn classify(&self, p: [f64; 3], extent: f64, tolerance: f64) -> Option<bool> {
        let meridian = |center, axis| {
            let v = sub(p, center);
            let h = dot(v, axis);
            (norm(sub(v, scale(axis, h))), h)
        };
        let (gap, error) = match self {
            Self::Planes(faces, e) => (
                faces
                    .iter()
                    .map(|f| dot(f.outward, sub(p, f.origin)))
                    .fold(f64::NEG_INFINITY, f64::max),
                *e,
            ),
            Self::Ball(center, r, e) => (dist(p, *center) - r, *e),
            Self::Ring(t) => {
                let (r, z) = meridian(t.center, t.axis);
                ((r - t.major).hypot(z) - t.minor, t.error)
            }
            Self::Drum(c) => {
                let (r, z) = meridian(c.center, c.axis);
                ((r - c.radius).max(z.abs() - c.half_height), c.error)
            }
            Self::Cone(c) => {
                let (r, z) = meridian(c.bottom, c.axis);
                let side = (r - c.r_bottom - c.slope * z) / c.slope.hypot(1.);
                (side.max(-z).max(z - c.height), c.error)
            }
        };
        let roundoff = 512. * f64::EPSILON * (norm(p) + extent);
        let band = tolerance + 64. * error + roundoff;
        (gap.is_finite() && gap.abs() > band).then_some(gap < 0.)
    }
}
