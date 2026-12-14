use super::*;

impl<'m> Tracer<'m> {
    /// The exit of the curve from a trimmed region, between the inside point
    /// `inside` and the predicted parameters `ga` / `gb` just outside: the
    /// crossing of the trim edge's 3D curve with the other surface.
    pub(super) fn exit(
        &self,
        inside: TracePoint,
        ga: [f64; 2],
        gb: [f64; 2],
    ) -> Result<BoundaryHit> {
        let lo = inside;
        let hi = TracePoint {
            p: inside.p,
            a: ga,
            b: gb,
        };
        // Which chart was left, and through which coedge.
        let left_a = !self.a.inside(hi.a);
        let left_b = !self.b.inside(hi.b);
        if left_a && left_b {
            return Err(unsupported(
                "Tolerant Boolean: the intersection leaves both faces at one point (edge/edge contact)",
            ));
        }
        let (chart, operand, from, to) = if left_a {
            (&self.a, 0usize, lo.a, hi.a)
        } else {
            (&self.b, 1usize, lo.b, hi.b)
        };
        let Some((li, ci, local)) = chart.crossing(from, to) else {
            return Err(unsupported(
                "Tolerant Boolean: could not locate the trim edge the intersection leaves through",
            ));
        };
        let sampled = &chart.coedges[li][ci];
        let edge = sampled.edge;
        let c = sampled.curve_parameter;
        let p = sampled.pcurve_parameter;
        let t0 = if sampled.reversed {
            c[1] + local * (c[0] - c[1])
        } else {
            c[0] + local * (c[1] - c[0])
        };
        // Refine: edge curve C(t) meets the other surface S(s,r).
        let curve = &chart.model.edges[edge].curve;
        let trim_domain = [c[0].min(c[1]), c[0].max(c[1])];
        let other = if left_a { &self.b } else { &self.a };
        let mut t = t0;
        let mut uv = if left_a { hi.b } else { hi.a };
        let mut converged = false;
        for _ in 0..50 {
            let ce = curve.evaluate(t.clamp(trim_domain[0], trim_domain[1]))?;
            let cp = ce.point;
            let cp = [cp[0], cp[1], cp[2]];
            let j = other.jet(uv)?;
            let r = sub(cp, j.p);
            if norm(r) <= CONVERGE * self.scale {
                converged = true;
                break;
            }
            // Tangent of the edge by finite difference (rational curves).
            let dt = 1e-6 * (trim_domain[1] - trim_domain[0]);
            let cq = curve
                .evaluate((t + dt).clamp(trim_domain[0], trim_domain[1]))?
                .point;
            let cm = curve
                .evaluate((t - dt).clamp(trim_domain[0], trim_domain[1]))?
                .point;
            let tangent = scale(
                sub([cq[0], cq[1], cq[2]], [cm[0], cm[1], cm[2]]),
                1. / (2. * dt),
            );
            let cols = [tangent, scale(j.du, -1.), scale(j.dv, -1.)];
            let mut m = [[0.; 3]; 3];
            for i in 0..3 {
                for (k, c) in cols.iter().enumerate() {
                    m[i][k] = c[i];
                }
            }
            let Some(x) = solve_small(m, scale(r, -1.)) else {
                break;
            };
            t = (t + x[0]).clamp(trim_domain[0], trim_domain[1]);
            uv = other.clamp([uv[0] + x[1], uv[1] + x[2]]);
        }
        if !converged {
            return Err(unsupported(
                "Tolerant Boolean: boundary hit did not converge on the trim edge",
            ));
        }
        // Newton can stall a few parameters next to an original vertex. Snap
        // only after evaluating the exact vertex against the other surface;
        // a merely nearby crossing remains an ordinary interior edge hit. The
        // full-edge endpoint must also belong to this coedge's authored trim.
        let domain = curve.domain();
        let vertex_epsilon = 1e-4 * (domain[1] - domain[0]);
        let endpoint = if (t - domain[0]).abs() <= vertex_epsilon {
            Some(domain[0])
        } else if (t - domain[1]).abs() <= vertex_epsilon {
            Some(domain[1])
        } else {
            None
        };
        let mut original_vertex = None;
        if let Some(endpoint) = endpoint {
            let exact = curve.evaluate(endpoint)?.point;
            let residual = norm(sub([exact[0], exact[1], exact[2]], other.jet(uv)?.p));
            if residual <= 1e-4 * self.scale
                && trim_domain[0] <= endpoint
                && endpoint <= trim_domain[1]
            {
                t = endpoint;
                original_vertex = Some(
                    chart.model.edges[edge].vertices[if endpoint == domain[0] { 0 } else { 1 }],
                );
            }
        }
        if !other.inside(uv) || other.boundary_distance(uv) < 1e-6 {
            return Err(unsupported(
                "Tolerant Boolean: the intersection leaves a face at another face's boundary",
            ));
        }
        let point3 = curve.evaluate(t)?.point;
        let point = [point3[0], point3[1], point3[2]];
        // UV on the left chart: C and P share one coedge-local parameter;
        // reversal applies only to the independently represented 3D curve.
        let local = if sampled.reversed {
            (c[1] - t) / (c[1] - c[0])
        } else {
            (t - c[0]) / (c[1] - c[0])
        };
        let q = p[0] + local * (p[1] - p[0]);
        let coedge_uv = {
            let wire = std::iter::once(&chart.model.faces[chart.face].outer)
                .chain(&chart.model.faces[chart.face].holes)
                .nth(li)
                .copied()
                .unwrap();
            let coedge: &Coedge = &chart.model.loops[wire].coedges[ci];
            pcurve_point(&coedge.pcurve, q)?
        };
        let (a, b) = if left_a {
            (coedge_uv, uv)
        } else {
            (uv, coedge_uv)
        };
        Ok(BoundaryHit {
            operand,
            edge,
            t,
            original_vertex,
            point,
            a,
            b,
        })
    }
}
