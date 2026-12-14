use super::*;

impl<'m> Tracer<'m> {
    /// Gauss-Newton on `Pa(u,v) - Pb(s,t) = 0` (4 unknowns, 3 residuals,
    /// minimum-norm update), from a start; returns the converged point.
    pub(super) fn project(&self, mut ua: [f64; 2], mut ub: [f64; 2]) -> Result<Option<TracePoint>> {
        for _ in 0..40 {
            let ja = self.a.jet(ua)?;
            let jb = self.b.jet(ub)?;
            let r = sub(ja.p, jb.p);
            if norm(r) <= CONVERGE * self.scale {
                return Ok(Some(TracePoint {
                    p: ja.p,
                    a: self.a.clamp(ua),
                    b: self.b.clamp(ub),
                }));
            }
            // J = [du_a dv_a -du_b -dv_b] (3x4); minimum-norm step solves
            // (J J^T) y = -r, x = J^T y.
            let cols = [ja.du, ja.dv, scale(jb.du, -1.), scale(jb.dv, -1.)];
            let mut jjt = [[0.; 3]; 3];
            for i in 0..3 {
                for j in 0..3 {
                    jjt[i][j] = cols.iter().map(|c| c[i] * c[j]).sum();
                }
            }
            let Some(y) = solve_small(jjt, [-r[0], -r[1], -r[2]]) else {
                return Ok(None);
            };
            let x: [f64; 4] =
                std::array::from_fn(|i| cols[i][0] * y[0] + cols[i][1] * y[1] + cols[i][2] * y[2]);
            let next_a = self.a.clamp([ua[0] + x[0], ua[1] + x[1]]);
            let next_b = self.b.clamp([ub[0] + x[2], ub[1] + x[3]]);
            if next_a == ua && next_b == ub {
                return Ok(None);
            }
            ua = next_a;
            ub = next_b;
        }
        Ok(None)
    }

    /// Unit march direction at a point, or `None` when the surfaces are
    /// tangential there.
    pub(super) fn direction(&self, pt: &TracePoint) -> Result<Option<[f64; 3]>> {
        let ja = self.a.jet(pt.a)?;
        let jb = self.b.jet(pt.b)?;
        let na = unit(cross(ja.du, ja.dv));
        let nb = unit(cross(jb.du, jb.dv));
        let (Some(na), Some(nb)) = (na, nb) else {
            return Ok(None);
        };
        let d = cross(na, nb);
        if norm(d) < 1e-3 {
            return Ok(None);
        }
        Ok(unit(d))
    }

    /// Corrector: the intersection point on the plane through `target`
    /// perpendicular to `dir`, from the predicted parameters.
    pub(super) fn correct(
        &self,
        ua: [f64; 2],
        ub: [f64; 2],
        target: [f64; 3],
        dir: [f64; 3],
    ) -> Result<Option<TracePoint>> {
        let (mut ua, mut ub) = (ua, ub);
        for _ in 0..40 {
            let ja = self.a.jet(ua)?;
            let jb = self.b.jet(ub)?;
            let r = sub(ja.p, jb.p);
            let plane = dot(sub(ja.p, target), dir);
            if norm(r) <= CONVERGE * self.scale && plane.abs() <= CONVERGE * self.scale {
                return Ok(Some(TracePoint {
                    p: ja.p,
                    a: self.a.clamp(ua),
                    b: self.b.clamp(ub),
                }));
            }
            // 4x4 system: rows = residual components + plane constraint.
            let cols = [ja.du, ja.dv, scale(jb.du, -1.), scale(jb.dv, -1.)];
            let mut m = [[0.; 4]; 4];
            for i in 0..3 {
                for (j, c) in cols.iter().enumerate() {
                    m[i][j] = c[i];
                }
            }
            m[3] = [dot(ja.du, dir), dot(ja.dv, dir), 0., 0.];
            let rhs = [-r[0], -r[1], -r[2], -plane];
            let Some(x) = solve_small(m, rhs) else {
                return Ok(None);
            };
            ua = self.a.clamp([ua[0] + x[0], ua[1] + x[1]]);
            ub = self.b.clamp([ub[0] + x[2], ub[1] + x[3]]);
        }
        Ok(None)
    }

    fn inside_both(&self, pt: &TracePoint) -> bool {
        self.a.inside(pt.a) && self.b.inside(pt.b)
    }

    /// March from `start` in the sense of `sign`. Returns the points after
    /// the start and the boundary hit when the chain leaves a region.
    fn march(
        &self,
        start: TracePoint,
        sign: f64,
        closed: &mut bool,
    ) -> Result<(Vec<TracePoint>, Option<BoundaryHit>)> {
        let mut out = Vec::new();
        let mut current = start;
        let Some(mut dir) = self.direction(&current)? else {
            return Err(unsupported(
                "Tolerant Boolean: surfaces are tangential along the intersection",
            ));
        };
        dir = scale(dir, sign);
        let mut h = self.step;
        let mut arc = 0.;
        while out.len() < MAX_POINTS {
            let target = add(current.p, scale(dir, h));
            let (ja, jb) = (self.a.jet(current.a)?, self.b.jet(current.b)?);
            // Predictor in UV: least-squares of the tangent onto each chart.
            let guess = |j: &Jet, uv: [f64; 2]| -> [f64; 2] {
                let g = [
                    [dot(j.du, j.du), dot(j.du, j.dv)],
                    [dot(j.du, j.dv), dot(j.dv, j.dv)],
                ];
                let rhs = [dot(j.du, dir) * h, dot(j.dv, dir) * h];
                let det = g[0][0] * g[1][1] - g[0][1] * g[1][0];
                if det.abs() < 1e-300 {
                    return uv;
                }
                [
                    uv[0] + (rhs[0] * g[1][1] - rhs[1] * g[0][1]) / det,
                    uv[1] + (g[0][0] * rhs[1] - g[1][0] * rhs[0]) / det,
                ]
            };
            let (ga, gb) = (guess(&ja, current.a), guess(&jb, current.b));
            // The predicted step leaves a trimmed region (possibly the
            // parameter domain itself): creep up to the boundary, then hand
            // over to the exact edge/surface refinement.
            if !self.a.inside(ga) || !self.b.inside(gb) {
                if h > self.step * 1e-3 {
                    h *= 0.5;
                    continue;
                }
                let hit = self.exit(current, ga, gb)?;
                return Ok((out, Some(hit)));
            }
            let next = self.correct(ga, gb, target, dir)?;
            let Some(next) = next else {
                h *= 0.5;
                if h < 1e-9 * self.scale {
                    return Err(unsupported(
                        "Tolerant Boolean: intersection march failed to converge",
                    ));
                }
                continue;
            };
            let Some(next_dir) = self.direction(&next)? else {
                return Err(unsupported(
                    "Tolerant Boolean: surfaces are tangential along the intersection",
                ));
            };
            let next_dir = if dot(next_dir, dir) < 0. {
                scale(next_dir, -1.)
            } else {
                next_dir
            };
            let turn = dot(next_dir, dir).clamp(-1., 1.).acos();
            if turn > MAX_TURN && h > 1e-7 * self.scale {
                h *= 0.5;
                continue;
            }
            // The corrected point landed outside a region although the
            // prediction was inside: creep as above.
            if !self.inside_both(&next) {
                if h > self.step * 1e-3 {
                    h *= 0.5;
                    continue;
                }
                let hit = self.exit(current, next.a, next.b)?;
                return Ok((out, Some(hit)));
            }
            arc += dist(current.p, next.p);
            // Closing: back near the start after a full turn.
            if out.len() >= 4 && dist(next.p, start.p) < 1.5 * h && arc > 6. * h {
                *closed = true;
                return Ok((out, None));
            }
            out.push(next);
            current = next;
            dir = next_dir;
            if turn < MAX_TURN * 0.3 {
                h = (h * 1.5).min(self.step);
            }
        }
        Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Tolerant Boolean: intersection trace exceeded its point budget",
        ))
    }

    /// From an intersection point on a trim edge, the point half a step
    /// along the curve that lies clear inside both regions, if either sense
    /// leads there.
    fn step_inside(&self, pt: &TracePoint) -> Result<Option<TracePoint>> {
        let Some(dir) = self.direction(pt)? else {
            return Ok(None);
        };
        for sign in [1., -1.] {
            let d = scale(dir, sign);
            let mut h = self.step * 0.5;
            for _ in 0..6 {
                let target = add(pt.p, scale(d, h));
                let (ja, jb) = (self.a.jet(pt.a)?, self.b.jet(pt.b)?);
                let guess = |j: &Jet, uv: [f64; 2]| -> [f64; 2] {
                    let g = [
                        [dot(j.du, j.du), dot(j.du, j.dv)],
                        [dot(j.du, j.dv), dot(j.dv, j.dv)],
                    ];
                    let rhs = [dot(j.du, d) * h, dot(j.dv, d) * h];
                    let det = g[0][0] * g[1][1] - g[0][1] * g[1][0];
                    if det.abs() < 1e-300 {
                        return uv;
                    }
                    [
                        uv[0] + (rhs[0] * g[1][1] - rhs[1] * g[0][1]) / det,
                        uv[1] + (g[0][0] * rhs[1] - g[1][0] * rhs[0]) / det,
                    ]
                };
                let (ga, gb) = (guess(&ja, pt.a), guess(&jb, pt.b));
                if self.a.inside(ga)
                    && self.b.inside(gb)
                    && let Some(next) = self.correct(ga, gb, target, d)?
                    && self.inside_both(&next)
                    && self.a.boundary_distance(next.a) >= 1e-4
                    && self.b.boundary_distance(next.b) >= 1e-4
                {
                    return Ok(Some(next));
                }
                h *= 0.5;
            }
        }
        Ok(None)
    }

    /// Whether a failed seed is an isolated transverse contact at an active
    /// trim corner. A coincident boundary ending at that corner must remain a
    /// refusal: every edge lying on the other surface has a tangent in that
    /// surface's tangent plane. Regular tangencies fail the direction check.
    pub(super) fn isolated_transverse_vertex_contact(&self, pt: &TracePoint) -> Result<bool> {
        if self.direction(pt)?.is_none() {
            return Ok(false);
        }
        let mut corner = false;
        for (chart, other, other_uv) in [(&self.a, &self.b, pt.b), (&self.b, &self.a, pt.a)] {
            let other_normal = unit(cross(other.jet(other_uv)?.du, other.jet(other_uv)?.dv));
            for sampled in chart.coedges.iter().flatten() {
                let curve = &chart.model.edges[sampled.edge].curve;
                let c = sampled.curve_parameter;
                for (end, inward) in [(0usize, 1.), (1usize, -1.)] {
                    let endpoint = curve.evaluate(c[end])?.point;
                    let endpoint = [endpoint[0], endpoint[1], endpoint[2]];
                    if dist(endpoint, pt.p) > 1e-4 * self.scale {
                        continue;
                    }
                    corner = true;
                    let near = curve
                        .evaluate(c[end] + inward * (c[1] - c[0]) * 1e-6)?
                        .point;
                    let tangent = unit(sub([near[0], near[1], near[2]], endpoint));
                    let (Some(tangent), Some(normal)) = (tangent, other_normal) else {
                        return Ok(false);
                    };
                    if dot(tangent, normal).abs() <= 1e-3 {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(corner)
    }

    #[cfg(test)]
    pub(super) fn trace_all(&self, seeds_per_axis: usize) -> Result<Vec<Chain>> {
        self.trace_seeds(&self.project_seeds(seeds_per_axis)?)
    }

    /// Only the march and coverage depend on step size. Retain all converged
    /// projections in seed order when retrying at a smaller step.
    pub(super) fn project_seeds(&self, seeds_per_axis: usize) -> Result<Vec<TracePoint>> {
        let mut seeds = Vec::new();
        let grid = |d: [[f64; 2]; 2], i: usize, j: usize| -> [f64; 2] {
            [
                d[0][0] + (d[0][1] - d[0][0]) * (i as f64 + 0.5) / seeds_per_axis as f64,
                d[1][0] + (d[1][1] - d[1][0]) * (j as f64 + 0.5) / seeds_per_axis as f64,
            ]
        };
        // Coarse samples of b for the nearest-point start.
        let mut b_samples = Vec::new();
        for i in 0..seeds_per_axis {
            for j in 0..seeds_per_axis {
                let uv = grid(self.b.domain, i, j);
                b_samples.push((uv, self.b.point(uv)?));
            }
        }
        for i in 0..seeds_per_axis {
            for j in 0..seeds_per_axis {
                let ua = grid(self.a.domain, i, j);
                if !self.a.inside(ua) {
                    continue;
                }
                let pa = self.a.point(ua)?;
                let ub = b_samples
                    .iter()
                    .min_by(|x, y| dist(x.1, pa).total_cmp(&dist(y.1, pa)))
                    .map(|s| s.0)
                    .unwrap();
                let Some(pt) = self.project(ua, ub)? else {
                    continue;
                };
                if !self.inside_both(&pt) {
                    continue;
                }
                seeds.push(pt);
            }
        }
        Ok(seeds)
    }

    pub(super) fn trace_seeds(&self, seeds: &[TracePoint]) -> Result<Vec<Chain>> {
        let mut chains: Vec<Chain> = Vec::new();
        let mut covered: Vec<[f64; 3]> = Vec::new();
        let mut grazing = 0usize;
        for &pt in seeds {
            let pt =
                if self.a.boundary_distance(pt.a) < 1e-4 || self.b.boundary_distance(pt.b) < 1e-4 {
                    // Newton slid this seed onto a trim edge (a clamped seam
                    // crossing is a valid intersection point). Step along the
                    // curve into the regions and trace from there. An isolated
                    // contact at an existing corner has no arc on this face
                    // pair; other failed exits remain fail-closed because they
                    // may be a coincident boundary this path cannot author.
                    match self.step_inside(&pt)? {
                        Some(inner) => inner,
                        None => {
                            if !self.isolated_transverse_vertex_contact(&pt)? {
                                grazing += 1;
                            }
                            continue;
                        }
                    }
                } else {
                    pt
                };
            if covered.iter().any(|c| dist(*c, pt.p) < 2. * self.step) {
                continue;
            }
            let mut closed = false;
            let (forward, end) = self.march(pt, 1., &mut closed)?;
            let (backward, start) = if closed {
                (Vec::new(), None)
            } else {
                let mut c2 = false;
                self.march(pt, -1., &mut c2)?
            };
            let mut points: Vec<TracePoint> = backward.into_iter().rev().collect();
            points.push(pt);
            points.extend(forward);
            for p in &points {
                covered.push(p.p);
            }
            chains.push(Chain {
                points,
                closed,
                start,
                end,
            });
        }
        if chains.is_empty() && grazing > 0 {
            return Err(unsupported(format!(
                "Tolerant Boolean: the surfaces of face {} (first operand) and face {} (second \
                 operand) meet along an existing trim edge (coincident boundaries); such contact \
                 is not regularized numerically",
                self.a.face, self.b.face
            )));
        }
        Ok(chains)
    }
}
