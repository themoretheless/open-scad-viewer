use super::*;
#[derive(Clone, Debug)]
pub struct SurfacePoint {
    pub uv: [f64; 2],
    pub point: [f64; 3],
    /// Zero for spatial paths without an auxiliary plane. The paired query
    /// measures agreement between the two actual world paths separately.
    pub plane_residual: f64,
}

#[derive(Clone, Debug)]
pub enum SurfaceTrace {
    /// Retained UV path with optional scalar contact multiplicity. Fraction
    /// follows the original knot clock. The carrier defines the spatial path.
    Pcurve {
        surface: Surface,
        plane: Option<Plane>,
        uv_curve: Curve,
        multiplicity: Option<u32>,
    },
    /// A ruled trace linear in U, parameterized by original V.
    RuledU {
        surface: Surface,
        plane: Plane,
        v_interval: [f64; 2],
    },
    /// Affine line in the surface's original parameter coordinates.
    Line {
        surface: Surface,
        plane: Plane,
        start: [f64; 2],
        end: [f64; 2],
    },
    /// A retained ruled rational surface and plane define v(u) exactly as a
    /// procedural trace. This avoids replacing a conic with fitted samples.
    /// This variant is linear in V; RuledU retains the transposed case.
    Ruled {
        surface: Surface,
        plane: Plane,
        u_interval: [f64; 2],
    },
}
impl SurfaceTrace {
    /// Ordered rational pieces on the original [0,1] trace-fraction domain.
    /// Knot-crossing endpoints remain independent numerical values: this API
    /// does not reconcile them or grant permission to sew topology.
    pub fn to_curve_segments(&self) -> Result<Vec<Curve>> {
        self.evaluate(0.)?;
        self.evaluate(1.)?;
        match self {
            Self::Pcurve {
                surface, uv_curve, ..
            } => {
                if let Some(mut pieces) =
                    nurbs_core::editing::exact_projective::lift_pcurve_to_surface(
                        surface,
                        uv_curve,
                        cad_predicates::MAX_WORK,
                    )?
                    .pieces
                {
                    let [a, b] = uv_curve.domain();
                    for piece in &mut pieces {
                        for t in &mut piece.knots {
                            *t = (*t - a) / (b - a);
                        }
                        piece.validate()?;
                    }
                    if pieces.is_empty()
                        || pieces.first().is_none_or(|c| c.domain()[0] != 0.)
                        || pieces.last().is_none_or(|c| c.domain()[1] != 1.)
                        || pieces
                            .windows(2)
                            .any(|p| p[0].domain()[1] != p[1].domain()[0])
                    {
                        return Err(invalid(
                            "Lifted pcurve lost a knot interval during normalization",
                        ));
                    }
                    return Ok(pieces);
                }
            }
            Self::Ruled {
                surface,
                plane,
                u_interval,
            } => return ruled_segments(surface, *plane, *u_interval),
            Self::RuledU {
                surface,
                plane,
                v_interval,
            } => return ruled_segments(&transpose_surface(surface), *plane, *v_interval),
            _ => (),
        }
        if let Self::Line {
            surface,
            plane,
            start,
            end,
        } = self
            && start[0] != end[0]
            && start[1] != end[1]
        {
            if surface.degree_u + surface.degree_v > 25 {
                return Err(invalid(
                    "UV diagonal conversion requires result degree at most 25",
                ));
            }
            return diagonal_segments(surface, *plane, *start, *end);
        }
        let mut curve = self.to_curve()?;
        let [lo, hi] = curve.domain();
        for knot in &mut curve.knots {
            *knot = (*knot - lo) / (hi - lo);
        }
        curve.validate()?;
        Ok(vec![curve])
    }
    /// Algebraic conversion of supported retained traces, never sample fitting.
    /// Floating-point coefficient arithmetic is numerical, not certified exact.
    /// Fraction maps linearly to the returned curve's active knot domain.
    pub fn to_curve(&self) -> Result<Curve> {
        let start_point = self.evaluate(0.)?.point;
        let end_point = self.evaluate(1.)?.point;
        match self {
            Self::Pcurve {
                surface,
                plane,
                uv_curve,
                ..
            } => super::affine::lift_pcurve(surface, *plane, uv_curve),
            Self::RuledU {
                surface,
                plane,
                v_interval,
            } => Self::Ruled {
                surface: transpose_surface(surface),
                plane: *plane,
                u_interval: *v_interval,
            }
            .to_curve(),
            Self::Line {
                surface,
                plane,
                start,
                end,
            } => line_curve(surface, plane, start, end, start_point, end_point),
            Self::Ruled {
                surface,
                plane,
                u_interval,
            } => {
                let degree = surface.degree_u;
                if degree > 12 || u_interval[0] == u_interval[1] {
                    return Err(invalid(
                        "Trace conversion requires nonzero interval and result degree at most 25",
                    ));
                }
                let domain = surface_domain(surface);
                let lo = u_interval[0].min(u_interval[1]);
                let hi = u_interval[0].max(u_interval[1]);
                let piece = surface.trim([lo, hi, domain[2], domain[3]])?;
                if piece.control_points.len() != degree + 1 {
                    let mut breaks: Vec<f64> = piece
                        .knots_u
                        .iter()
                        .copied()
                        .filter(|u| *u >= lo && *u <= hi)
                        .collect();
                    breaks.dedup();
                    let result_degree = 2 * degree;
                    if (breaks.len() - 1) * result_degree + 1 > 256 {
                        return Err(invalid("Converted trace exceeds 256 control points"));
                    }
                    let mut result: Option<Curve> = None;
                    for span in breaks.windows(2) {
                        let segment = Self::Ruled {
                            surface: piece.trim([span[0], span[1], domain[2], domain[3]])?,
                            plane: *plane,
                            u_interval: [span[0], span[1]],
                        }
                        .to_curve()?;
                        if let Some(joined) = &mut result {
                            append_elevated_span(joined, &segment, result_degree)?;
                        } else {
                            result = Some(segment);
                        }
                    }
                    let mut curve = result.ok_or_else(|| invalid("Trace has no nonzero spans"))?;
                    let scale = curve.weights.iter().copied().fold(0., f64::max);
                    for weight in &mut curve.weights {
                        *weight /= scale;
                    }
                    curve.validate()?;
                    return if u_interval[0] > u_interval[1] {
                        curve.reverse()
                    } else {
                        Ok(curve)
                    };
                }
                let plane = plane.normalized()?;
                let scale = piece.weights.iter().flatten().copied().fold(0., f64::max);
                let homogeneous = (0..=degree)
                    .map(|i| {
                        std::array::from_fn::<_, 2, _>(|j| {
                            let w = piece.weights[i][j] / scale;
                            [
                                piece.control_points[i][j][0] * w,
                                piece.control_points[i][j][1] * w,
                                piece.control_points[i][j][2] * w,
                                w,
                            ]
                        })
                    })
                    .collect::<Vec<_>>();
                let values = homogeneous
                    .iter()
                    .map(|row| {
                        row.map(|h| dot(plane.normal, [h[0], h[1], h[2]]) - plane.offset * h[3])
                    })
                    .collect::<Vec<_>>();
                if values.iter().flatten().any(|v| !v.is_finite()) {
                    return Err(invalid("Nonfinite ruled boundary residual"));
                }
                admit_ruled_parameter_bounds(ruled_boundary_bounds(&piece, plane))?;
                let binomial = |n: usize, k: usize| {
                    (0..k).fold(1_f64, |value, i| value * (n - i) as f64 / (i + 1) as f64)
                };
                let mut controls = vec![[0.; 4]; 2 * degree + 1];
                for i in 0..=degree {
                    for j in 0..=degree {
                        let factor =
                            binomial(degree, i) * binomial(degree, j) / binomial(2 * degree, i + j);
                        for axis in 0..4 {
                            controls[i + j][axis] += factor
                                * (homogeneous[i][1][axis] * values[j][0]
                                    - homogeneous[i][0][axis] * values[j][1]);
                        }
                    }
                }
                let sign = if controls.iter().all(|h| h[3] > 0.) {
                    1.
                } else if controls.iter().all(|h| h[3] < 0.) {
                    -1.
                } else {
                    return Err(invalid(
                        "Converted trace has no positive-weight representation in this basis",
                    ));
                };
                let scale = controls.iter().map(|h| h[3].abs()).fold(0., f64::max);
                let curve = Curve {
                    degree: 2 * degree,
                    knots: [vec![lo; 2 * degree + 1], vec![hi; 2 * degree + 1]].concat(),
                    control_points: controls
                        .iter()
                        .map(|h| (0..3).map(|i| h[i] / h[3]).collect())
                        .collect(),
                    weights: controls.iter().map(|h| sign * h[3] / scale).collect(),
                    periodic: false,
                };
                curve.validate()?;
                if u_interval[0] > u_interval[1] {
                    curve.reverse()
                } else {
                    Ok(curve)
                }
            }
        }
    }
    /// `fraction` is in [0,1]. The source surface remains authoritative.
    pub fn evaluate(&self, fraction: f64) -> Result<SurfacePoint> {
        if !fraction.is_finite() || !(0. ..=1.).contains(&fraction) {
            return Err(invalid("Trace fraction must be in [0,1]"));
        }
        if let Self::RuledU {
            surface,
            plane,
            v_interval,
        } = self
        {
            surface.validate()?;
            let mut point = Self::Ruled {
                surface: transpose_surface(surface),
                plane: *plane,
                u_interval: *v_interval,
            }
            .evaluate(fraction)?;
            point.uv.swap(0, 1);
            return Ok(point);
        }
        let (surface, plane) = match self {
            Self::Pcurve { surface, plane, .. } => (surface, *plane),
            Self::Line { surface, plane, .. }
            | Self::Ruled { surface, plane, .. }
            | Self::RuledU { surface, plane, .. } => (surface, Some(*plane)),
        };
        surface.validate()?;
        let plane = plane.map(Plane::normalized).transpose()?;
        // Explicit endpoints preserve both ends even when subtraction
        // loses the smaller parameter. Convex interpolation avoids overflow.
        let at = |a: f64, b: f64| {
            if fraction == 0. {
                a
            } else if fraction == 1. {
                b
            } else {
                let delta = b - a;
                if delta.is_finite() {
                    (a + fraction * delta).clamp(a.min(b), a.max(b))
                } else {
                    a * (1. - fraction) + b * fraction
                }
            }
        };
        let uv = match self {
            Self::RuledU { .. } => unreachable!("Handled above"),
            Self::Pcurve {
                uv_curve,
                multiplicity,
                ..
            } => {
                uv_curve.validate()?;
                if uv_curve.control_points[0].len() != 2
                    || multiplicity.is_some_and(|m| !(1..=25).contains(&m))
                {
                    return Err(invalid("Expected a 2D pcurve and a valid section order"));
                }
                let [a, b] = uv_curve.domain();
                let t = at(a, b);
                let value = uv_curve.evaluate_validated(t)?.point;
                let domain = surface_domain(surface);
                if (0..2).any(|i| {
                    !value[i].is_finite()
                        || value[i] < domain[2 * i]
                        || value[i] > domain[2 * i + 1]
                }) {
                    return Err(invalid("Pcurve left the source domain"));
                }
                [value[0], value[1]]
            }
            Self::Line { start, end, .. } => {
                let domain = surface_domain(surface);
                if ![start, end].iter().all(|uv| {
                    (0..2).all(|axis| {
                        uv[axis].is_finite()
                            && uv[axis] >= domain[axis * 2]
                            && uv[axis] <= domain[axis * 2 + 1]
                    })
                }) {
                    return Err(invalid(
                        "Line trace endpoints must lie in the source domain",
                    ));
                }
                std::array::from_fn(|i| at(start[i], end[i]))
            }
            Self::Ruled {
                surface: source,
                u_interval,
                ..
            } => {
                if source.degree_v != 1 || source.control_points[0].len() != 2 {
                    return Err(invalid("Ruled trace requires a surface linear in V"));
                }
                let domain = surface_domain(source);
                if !u_interval
                    .iter()
                    .all(|u| u.is_finite() && *u >= domain[0] && *u <= domain[1])
                {
                    return Err(invalid(
                        "Ruled trace interval must lie in the source domain",
                    ));
                }
                let u = at(u_interval[0], u_interval[1]);
                let bottom = source.evaluate(u, domain[2])?.point;
                let top = source.evaluate(u, domain[3])?.point;
                // Linear interpolation occurs in homogeneous coordinates.
                // Both boundary weights must use the same normalization.
                let basis = nurbs_core::curve::basis(
                    source.degree_u,
                    &source.knots_u,
                    source.control_points.len(),
                    u,
                    source.periodic_u,
                )?;
                let scale = source.weights.iter().flatten().copied().fold(0., f64::max);
                let weights: [f64; 2] = std::array::from_fn(|column| {
                    basis
                        .basis
                        .iter()
                        .zip(&source.weights)
                        .map(|(b, w)| b * (w[column] / scale))
                        .sum()
                });
                let plane = plane.ok_or_else(|| invalid("Missing ruled trace plane"))?;
                let a = weights[0] * plane.distance(bottom);
                let b = weights[1] * plane.distance(top);
                let denominator = a - b;
                if !denominator.is_finite() || denominator == 0. {
                    return Err(invalid("Singular ruled intersection trace"));
                }
                let v = domain[2] + a / denominator * (domain[3] - domain[2]);
                if v < domain[2] || v > domain[3] {
                    return Err(invalid("Ruled trace left the source domain"));
                }
                [u, v]
            }
        };
        let point = surface.evaluate(uv[0], uv[1])?.point;
        Ok(SurfacePoint {
            uv,
            point,
            plane_residual: plane.map_or(0., |p| p.distance(point).abs()),
        })
    }
}

/// Restrict a surface to a straight segment in its native UV chart.
fn line_curve(
    surface: &Surface,
    plane: &Plane,
    start: &[f64; 2],
    end: &[f64; 2],
    start_point: [f64; 3],
    end_point: [f64; 3],
) -> Result<Curve> {
    let (axis, constant, range) = if start[1] == end[1] && start[0] != end[0] {
        (nurbs_core::surface::Axis::V, start[1], [start[0], end[0]])
    } else if start[0] == end[0] && start[1] != end[1] {
        (nurbs_core::surface::Axis::U, start[0], [start[1], end[1]])
    } else {
        if affine_frame(surface).is_some() || start == end {
            return Curve::from_polyline(vec![start_point.to_vec(), end_point.to_vec()]);
        }
        let degree = surface.degree_u + surface.degree_v;
        if degree > 25 {
            return Err(invalid(
                "UV diagonal conversion requires result degree at most 25",
            ));
        }
        let piece = surface.trim([
            start[0].min(end[0]),
            start[0].max(end[0]),
            start[1].min(end[1]),
            start[1].max(end[1]),
        ])?;
        let p = piece.degree_u;
        let q = piece.degree_v;
        if piece.control_points.len() != p + 1 || piece.control_points[0].len() != q + 1 {
            return diagonal_multispan(surface, *plane, *start, *end);
        }
        // Restrict the homogeneous tensor product to u(t), v(t).
        // B_i^p(t) B_j^q(t) = C(p,i) C(q,j) / C(p+q,i+j) B_(i+j)^(p+q)(t).
        let binomial = |n: usize, k: usize| {
            (0..k).fold(1_f64, |value, i| value * (n - i) as f64 / (i + 1) as f64)
        };
        let scale = piece.weights.iter().flatten().copied().fold(0., f64::max);
        let mut controls = vec![[0.; 4]; degree + 1];
        for i in 0..=p {
            for j in 0..=q {
                let u = if start[0] > end[0] { p - i } else { i };
                let v = if start[1] > end[1] { q - j } else { j };
                let factor = binomial(p, i) * binomial(q, j) / binomial(degree, i + j);
                let weight = factor * (piece.weights[u][v] / scale);
                for axis in 0..3 {
                    controls[i + j][axis] += weight * piece.control_points[u][v][axis];
                }
                controls[i + j][3] += weight;
            }
        }
        let curve = Curve {
            degree,
            knots: [vec![0.; degree + 1], vec![1.; degree + 1]].concat(),
            control_points: controls
                .iter()
                .enumerate()
                .map(|(index, h)| {
                    // At either end the tensor basis has exactly one
                    // nonzero term. Copy its Cartesian coefficient;
                    // a redundant multiply/divide introduces drift.
                    if index == 0 || index == degree {
                        let last = index == degree;
                        let u = if (start[0] > end[0]) != last { p } else { 0 };
                        let v = if (start[1] > end[1]) != last { q } else { 0 };
                        piece.control_points[u][v].clone()
                    } else {
                        (0..3).map(|axis| h[axis] / h[3]).collect()
                    }
                })
                .collect(),
            weights: controls.iter().map(|h| h[3]).collect(),
            periodic: false,
        };
        curve.validate()?;
        return Ok(curve);
    };
    let curve = surface
        .iso(axis, constant)?
        .trim(range[0].min(range[1]), range[0].max(range[1]))?;
    if range[0] > range[1] {
        curve.reverse()
    } else {
        Ok(curve)
    }
}
