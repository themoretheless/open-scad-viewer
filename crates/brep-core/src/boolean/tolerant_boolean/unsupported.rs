use super::*;

pub(super) fn unsupported(message: impl Into<String>) -> Error {
    Error::new("BREP_UNSUPPORTED_OPERATION", message)
}
pub(super) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(super) fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(super) fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(super) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(super) fn norm(a: [f64; 3]) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}
pub(super) fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let n = norm(a);
    (n > 0.).then(|| scale(a, 1. / n))
}
pub(super) fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    norm(sub(a, b))
}

// ---------------------------------------------------------------------------
// Surface access
// ---------------------------------------------------------------------------

pub(super) struct Jet {
    pub(super) p: [f64; 3],
    pub(super) du: [f64; 3],
    pub(super) dv: [f64; 3],
}

#[derive(Clone)]
pub(super) struct CoedgeSamples {
    pub(super) samples: Vec<[f64; 2]>,
    pub(super) edge: usize,
    pub(super) reversed: bool,
    pub(super) curve_parameter: [f64; 2],
    pub(super) pcurve_parameter: [f64; 2],
}
type CoedgeLoops = Vec<Vec<CoedgeSamples>>;

/// Trimmed face with its UV domain, dense boundary polygons and per-coedge
/// samples for locating boundary crossings.
#[derive(Clone)]
pub(super) struct Chart<'m> {
    pub(super) model: &'m Model,
    pub(super) face: usize,
    pub(super) domain: [[f64; 2]; 2],
    weight_scale: f64,
    /// Parameters where the two-sided first derivative does not exist.
    breaks: [Vec<f64>; 2],
    /// Hull of the entire rational patch, also encloses every trimmed region.
    hull: [[f64; 2]; 3],
    /// Sampled loops (outer first) in UV.
    pub(super) polygons: Vec<Vec<[f64; 2]>>,
    /// For every loop, for every coedge: UV samples along the coedge
    /// (DENSE + 1 points) and the coedge's edge / reversed flag.
    pub(super) coedges: CoedgeLoops,
}

impl<'m> Chart<'m> {
    pub(super) fn new(model: &'m Model, face: usize) -> Result<Self> {
        let f = &model.faces[face];
        let s = &f.surface;
        // A chart is immutable. Validate once at its boundary instead of
        // revalidating the complete control net at every Newton iteration.
        s.validate()?;
        let weight_scale = s.weights.iter().flatten().copied().fold(0., f64::max);
        let domain = [
            [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
            [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
        ];
        let knots = |k: &[f64], degree: usize, periodic: bool, range: [f64; 2]| {
            k.chunk_by(|a, b| a == b)
                .filter(|group| group.len() >= degree && (periodic || !range.contains(&group[0])))
                .map(|group| group[0])
                .collect()
        };
        let breaks = [
            knots(&s.knots_u, s.degree_u, s.periodic_u, domain[0]),
            knots(&s.knots_v, s.degree_v, s.periodic_v, domain[1]),
        ];
        let mut hull = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        for cp in s.control_points.iter().flatten() {
            for axis in 0..3 {
                hull[axis][0] = hull[axis][0].min(cp[axis]);
                hull[axis][1] = hull[axis][1].max(cp[axis]);
            }
        }
        let mut polygons = Vec::new();
        let mut coedges = Vec::new();
        for &wire in std::iter::once(&f.outer).chain(&f.holes) {
            let mut polygon = Vec::new();
            let mut list = Vec::new();
            for coedge in &model.loops[wire].coedges {
                let (c, [a, b]) = coedge.trim().map_or(
                    (
                        model.edges[coedge.edge].curve.domain(),
                        coedge.pcurve.domain(),
                    ),
                    |trim| (trim.curve_parameter, trim.pcurve_parameter),
                );
                let mut samples = Vec::with_capacity(DENSE + 1);
                for i in 0..=DENSE {
                    let t = (a + (b - a) * i as f64 / DENSE as f64).min(b);
                    samples.push(pcurve_point(&coedge.pcurve, t)?);
                }
                polygon.extend(samples[..DENSE].iter().copied());
                list.push(CoedgeSamples {
                    samples,
                    edge: coedge.edge,
                    reversed: coedge.reversed,
                    curve_parameter: c,
                    pcurve_parameter: [a, b],
                });
            }
            polygons.push(polygon);
            coedges.push(list);
        }
        Ok(Self {
            model,
            face,
            domain,
            weight_scale,
            breaks,
            hull,
            polygons,
            coedges,
        })
    }
    fn surface(&self) -> &'m Surface {
        &self.model.faces[self.face].surface
    }
    pub(super) fn clamp(&self, uv: [f64; 2]) -> [f64; 2] {
        [
            uv[0].clamp(self.domain[0][0], self.domain[0][1]),
            uv[1].clamp(self.domain[1][0], self.domain[1][1]),
        ]
    }
    pub(super) fn jet(&self, uv: [f64; 2]) -> Result<Jet> {
        let uv = self.clamp(uv);
        // The lighter first-order evaluator returns a one-sided derivative
        // at a C0 knot. Keep the public two-sided derivative requirement.
        if self.breaks[0].contains(&uv[0]) || self.breaks[1].contains(&uv[1]) {
            return Err(unsupported(
                "Tolerant Boolean: surface derivative undefined at a traced point",
            ));
        }
        let (p, du, dv) = self.surface().evaluate_first_validated_with(
            self.domain[0],
            self.domain[1],
            self.weight_scale,
            uv[0],
            uv[1],
        )?;
        Ok(Jet { p, du, dv })
    }

    /// Outward-rounded slab test. Include the residual allowed at a Newton
    /// root. Unrepresentable bounds defer to the full ray test.
    pub(super) fn ray_misses(&self, origin: [f64; 3], dir: [f64; 3], pad: f64) -> Result<bool> {
        use nurbs_core::interval_eval::Interval;
        let mut lo: f64 = 0.;
        let mut hi: f64 = f64::INFINITY;
        for axis in 0..3 {
            let [a, b] = self.hull[axis];
            let s = Interval::new(a, b)?
                .add(Interval::new(-pad, pad)?)?
                .sub(Interval::new(origin[axis], origin[axis])?)?;
            if dir[axis] == 0. {
                if !s.contains(0.) {
                    return Ok(true);
                }
                continue;
            }
            let slab = s.div_signed(Interval::new(dir[axis], dir[axis])?)?;
            lo = lo.max(slab.lo);
            hi = hi.min(slab.hi);
            if lo > hi {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn point(&self, uv: [f64; 2]) -> Result<[f64; 3]> {
        let uv = self.clamp(uv);
        self.surface().evaluate_point_validated_with(
            self.domain[0],
            self.domain[1],
            self.weight_scale,
            uv[0],
            uv[1],
        )
    }
    /// Signed containment in the trimmed region: winding parity over the
    /// sampled loops.
    pub(super) fn inside(&self, uv: [f64; 2]) -> bool {
        let mut crossings = 0usize;
        for polygon in &self.polygons {
            for i in 0..polygon.len() {
                let a = polygon[i];
                let b = polygon[(i + 1) % polygon.len()];
                if (a[1] > uv[1]) != (b[1] > uv[1]) {
                    let x = a[0] + (uv[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                    if x > uv[0] {
                        crossings += 1;
                    }
                }
            }
        }
        crossings % 2 == 1
    }
    /// Distance from a UV point to the nearest boundary sample segment.
    pub(super) fn boundary_distance(&self, uv: [f64; 2]) -> f64 {
        let mut best = f64::INFINITY;
        for polygon in &self.polygons {
            for i in 0..polygon.len() {
                let a = polygon[i];
                let b = polygon[(i + 1) % polygon.len()];
                best = best.min(segment_distance(a, b, uv));
            }
        }
        best
    }
    /// The coedge whose sampled polyline the UV segment `from -> to`
    /// crosses first: (loop, coedge index, coedge-local parameter in [0, 1]).
    pub(super) fn crossing(&self, from: [f64; 2], to: [f64; 2]) -> Option<(usize, usize, f64)> {
        let mut best: Option<(f64, (usize, usize, f64))> = None;
        for (li, list) in self.coedges.iter().enumerate() {
            for (ci, coedge) in list.iter().enumerate() {
                for k in 0..DENSE {
                    let (a, b) = (coedge.samples[k], coedge.samples[k + 1]);
                    if let Some((s, u)) = segments_intersect(from, to, a, b) {
                        let local = (k as f64 + u) / DENSE as f64;
                        if best.map(|(bs, _)| s < bs).unwrap_or(true) {
                            best = Some((s, (li, ci, local)));
                        }
                    }
                }
            }
        }
        best.map(|(_, hit)| hit)
    }
}

pub(super) fn segment_distance(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 > 0. {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0., 1.)
    } else {
        0.
    };
    let q = [a[0] + t * d[0], a[1] + t * d[1]];
    (q[0] - p[0]).hypot(q[1] - p[1])
}

/// Parameters (s along p->q, u along a->b) of a proper crossing.
pub(super) fn segments_intersect(
    p: [f64; 2],
    q: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
) -> Option<(f64, f64)> {
    let r = [q[0] - p[0], q[1] - p[1]];
    let d = [b[0] - a[0], b[1] - a[1]];
    let den = r[0] * d[1] - r[1] * d[0];
    if den.abs() < 1e-18 {
        return None;
    }
    let w = [a[0] - p[0], a[1] - p[1]];
    let s = (w[0] * d[1] - w[1] * d[0]) / den;
    let u = (w[0] * r[1] - w[1] * r[0]) / den;
    ((-1e-9..=1. + 1e-9).contains(&s) && (-1e-9..=1. + 1e-9).contains(&u))
        .then(|| (s.clamp(0., 1.), u.clamp(0., 1.)))
}

/// Solve a small dense linear system by Gaussian elimination with partial
/// pivoting; `None` when singular.
#[cfg(test)]
pub(super) fn solve(mut m: Vec<Vec<f64>>, mut rhs: Vec<f64>) -> Option<Vec<f64>> {
    let n = rhs.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[pivot][col].abs() < 1e-300 {
            return None;
        }
        m.swap(col, pivot);
        rhs.swap(col, pivot);
        for row in col + 1..n {
            let f = m[row][col] / m[col][col];
            if f == 0. {
                continue;
            }
            for k in col..n {
                m[row][k] -= f * m[col][k];
            }
            rhs[row] -= f * rhs[col];
        }
    }
    let mut x = vec![0.; n];
    for row in (0..n).rev() {
        let mut acc = rhs[row];
        for k in row + 1..n {
            acc -= m[row][k] * x[k];
        }
        if m[row][row].abs() < 1e-300 {
            return None;
        }
        x[row] = acc / m[row][row];
    }
    Some(x)
}

/// Allocation-free counterpart for the 3x3 and 4x4 Newton systems in the hot
/// surface-tracing loop. The arithmetic and pivot choices match `solve`.
pub(super) fn solve_small<const N: usize>(
    mut m: [[f64; N]; N],
    mut rhs: [f64; N],
) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[pivot][col].abs() < 1e-300 {
            return None;
        }
        m.swap(col, pivot);
        rhs.swap(col, pivot);
        for row in col + 1..N {
            let f = m[row][col] / m[col][col];
            if f == 0. {
                continue;
            }
            for k in col..N {
                m[row][k] -= f * m[col][k];
            }
            rhs[row] -= f * rhs[col];
        }
    }
    let mut x = [0.; N];
    for row in (0..N).rev() {
        let mut acc = rhs[row];
        for k in row + 1..N {
            acc -= m[row][k] * x[k];
        }
        if m[row][row].abs() < 1e-300 {
            return None;
        }
        x[row] = acc / m[row][row];
    }
    Some(x)
}

// ---------------------------------------------------------------------------
// Surface/surface tracing
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub(super) struct TracePoint {
    pub(super) p: [f64; 3],
    pub(super) a: [f64; 2],
    pub(super) b: [f64; 2],
}

/// Where an open chain ends: on a trim boundary of operand `operand`, at
/// (edge, edge parameter), with the UV on the other face.
#[derive(Clone, Copy, Debug)]
pub(super) struct BoundaryHit {
    pub(super) operand: usize,
    pub(super) edge: usize,
    pub(super) t: f64,
    /// Set only when the tracer evaluated this exact original vertex on the
    /// other surface and the endpoint belongs to the active coedge trim.
    pub(super) original_vertex: Option<usize>,
    pub(super) point: [f64; 3],
    pub(super) a: [f64; 2],
    pub(super) b: [f64; 2],
}

pub(super) struct Chain {
    pub(super) points: Vec<TracePoint>,
    pub(super) closed: bool,
    pub(super) start: Option<BoundaryHit>,
    pub(super) end: Option<BoundaryHit>,
}

pub(super) struct Tracer<'m> {
    pub(super) a: Chart<'m>,
    pub(super) b: Chart<'m>,
    pub(super) scale: f64,
    pub(super) step: f64,
}
