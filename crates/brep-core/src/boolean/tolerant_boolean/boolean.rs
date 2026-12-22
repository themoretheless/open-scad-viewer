use super::*;

pub(super) fn fit(points: &[TracePoint], a: &Chart<'_>, b: &Chart<'_>) -> Result<Fitted> {
    // Consecutive samples closer than the convergence band (a boundary hit
    // reached by creeping, a closing duplicate) would make the chord
    // parameters coincide; keep the first of each such pair.
    let mut points: Vec<TracePoint> = points.to_vec();
    let mut i = 1;
    while i < points.len() {
        if dist(points[i].p, points[i - 1].p) < 1e-9 {
            let last = i + 1 == points.len();
            // Keep the endpoints themselves: drop the interior neighbour.
            points.remove(if last { i - 1 } else { i });
        } else {
            i += 1;
        }
    }
    let points = &points[..];
    let p3: Vec<[f64; 3]> = points.iter().map(|p| p.p).collect();
    let params = chord_parameters(&p3);
    let spans = interpolate_chain(points, &params)?;
    // Deviation between samples: the 3D curve against both surfaces through
    // the pcurves, at the validator's own sampling density and finer.
    let mut deviation: f64 = 0.;
    use nurbs_core::curve::CurveSampler;
    for span in &spans {
        let spatial = CurveSampler::new(&span.curve)?;
        let first = CurveSampler::new(&span.pcurve_a)?;
        let second = CurveSampler::new(&span.pcurve_b)?;
        let checks = (span.curve.control_points.len() * 3).max(16);
        for i in 0..=checks {
            let t = i as f64 / checks as f64;
            let c = spatial.point3(t)?;
            let ua = first.point2(t)?;
            let ub = second.point2(t)?;
            deviation = deviation
                .max(dist(c, a.point(ua)?))
                .max(dist(c, b.point(ub)?));
        }
    }
    Ok(Fitted { spans, deviation })
}

// ---------------------------------------------------------------------------
// Boolean
// ---------------------------------------------------------------------------

/// Prove that a planar-faced polyhedron clears a canonical torus. Its control
/// hull is bounded by an AABB in the torus frame; the meridian distance from
/// that box to the ring centre is a conservative lower bound for every point.
pub(crate) fn polyhedron_clears_torus(polyhedron: &Model, torus_model: &Model) -> Result<bool> {
    if polyhedron.edges.iter().any(|edge| edge.curve.degree != 1)
        || polyhedron
            .faces
            .iter()
            .any(|face| face.surface.degree_u != 1 || face.surface.degree_v != 1)
    {
        return Ok(false);
    }
    let Some(torus) = crate::intersections::recognize_torus(torus_model)? else {
        return Ok(false);
    };
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in polyhedron
        .faces
        .iter()
        .flat_map(|face| face.surface.control_points.iter().flatten())
    {
        let d = sub([p[0], p[1], p[2]], torus.center);
        let local = [
            dot(d, torus.frame[0]),
            dot(d, torus.frame[1]),
            dot(d, torus.axis),
        ];
        for k in 0..3 {
            lo[k] = lo[k].min(local[k]);
            hi[k] = hi[k].max(local[k]);
        }
    }
    let distance_to_zero = |axis: usize| {
        if lo[axis] <= 0. && hi[axis] >= 0. {
            0.
        } else {
            lo[axis].abs().min(hi[axis].abs())
        }
    };
    let rho_min = distance_to_zero(0).hypot(distance_to_zero(1));
    let rho_max = lo[0]
        .abs()
        .max(hi[0].abs())
        .hypot(lo[1].abs().max(hi[1].abs()));
    let radial = if rho_min <= torus.major && rho_max >= torus.major {
        0.
    } else {
        (rho_min - torus.major)
            .abs()
            .min((rho_max - torus.major).abs())
    };
    let clearance = radial.hypot(distance_to_zero(2));
    let scale = lo
        .iter()
        .chain(hi.iter())
        .fold(1f64, |scale, v| scale.max(v.abs()))
        + torus.major
        + torus.minor;
    let band = polyhedron.tolerance_mm + torus.error + 64. * f64::EPSILON * scale;
    Ok(clearance > torus.minor + band)
}

struct Traced {
    fa: usize,
    fb: usize,
    chain: Chain,
    fitted: Fitted,
}

fn trace_face_pairs(
    a: &Model,
    b: &Model,
    solid_a: &Solid<'_>,
    solid_b: &Solid<'_>,
    scale: f64,
    limit: f64,
) -> Result<Vec<Traced>> {
    let step0 = scale * 0.02;
    let mut traced: Vec<Traced> = Vec::new();
    // Coincident patches require a common-chart arrangement. A numerical
    // seed on such a pair is not evidence of a one-dimensional SSI branch.
    let routing = crate::operations::route_face_pairs(a, b)?;
    if let Some((fa, fb, _)) = routing.near_coincident.first() {
        return Err(unsupported(format!(
            "Near-coincident faces {fa} and {fb} need tolerance arbitration before SSI"
        )));
    }
    if let Some((fa, fb, _)) = routing.coincident.first() {
        return Err(unsupported(format!(
            "A coincident carrier on faces {fa} and {fb} needs a common UV arrangement before SSI"
        )));
    }
    for (fa, fb) in routing.marching {
        let mut step = step0;
        let mut best: Option<Vec<(Chain, Fitted)>> = None;
        // Trim sampling is independent of the march step. Reuse both charts
        // while refining instead of rebuilding their dense boundaries.
        let mut tracer = Tracer {
            a: solid_a.charts[fa].clone(),
            b: solid_b.charts[fb].clone(),
            scale,
            step,
        };
        let seeds = tracer.project_seeds(12)?;
        for _ in 0..4 {
            tracer.step = step;
            let chains = tracer.trace_seeds(&seeds)?;
            if limit < TOLERANT_FLOOR && !chains.is_empty() {
                return Err(unsupported(format!(
                    "Traced intersection curves need a result tolerance of at least \
                     {TOLERANT_FLOOR:e} mm; the operands allow {limit:e} mm"
                )));
            }
            let mut fitted = Vec::with_capacity(chains.len());
            let mut worst: f64 = 0.;
            for chain in chains {
                let mut pts = chain.points;
                if let Some(h) = chain.start {
                    pts.insert(
                        0,
                        TracePoint {
                            p: h.point,
                            a: h.a,
                            b: h.b,
                        },
                    );
                }
                if let Some(h) = chain.end {
                    pts.push(TracePoint {
                        p: h.point,
                        a: h.a,
                        b: h.b,
                    });
                }
                if chain.closed {
                    pts.push(pts[0]);
                }
                let f = fit(&pts, &tracer.a, &tracer.b)?;
                worst = worst.max(f.deviation);
                fitted.push((
                    Chain {
                        points: pts,
                        ..chain
                    },
                    f,
                ));
            }
            best = Some(fitted);
            if worst <= TARGET {
                break;
            }
            step *= 0.5;
        }
        for (chain, fitted) in best.unwrap() {
            traced.push(Traced {
                fa,
                fb,
                chain,
                fitted,
            });
        }
    }
    Ok(traced)
}

/// Tolerant Boolean of two closed single-shell solids. The result's
/// `tolerance_mm` is the achieved deviation of the intersection curves.
pub fn boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    boolean_within(a, b, operation, CEILING)
}

/// [`boolean`] for a caller that accepts no result tolerance above `limit`.
/// A traced result never reports less than [`TOLERANT_FLOOR`], so below it the
/// first intersection curve already decides the refusal.
/// Emits every face of operand `o` through the chart arrangement.
fn emit_operand_faces(
    asm: &mut Assembler<'_>,
    o: usize,
    model: &Model,
    pieces: &[Vec<(usize, Curve)>],
    other: &Solid<'_>,
) -> Result<()> {
    let want = asm.want_inside[o];
    for (face, (_, face_pieces)) in model.faces.iter().zip(pieces.iter()).enumerate() {
        let reversed = face_reversed(model, face);
        let mut chart = ChartVertices::default();
        let mut list: Vec<Piece<EKey>> = Vec::new();
        for loop_pieces in asm.boundary_loops(o, face)? {
            for (ka, kb, pcurve, key, rev) in loop_pieces {
                let ua = pcurve_point(&pcurve, 0.)?;
                let ub = pcurve_point(&pcurve, 1.)?;
                let ia = chart.index(asm.chart_key(ka), ua);
                let ib = chart.index(asm.chart_key(kb), ub);
                list.push(Piece {
                    v: [ia, ib],
                    pcurve,
                    key,
                    reversed: rev,
                });
            }
        }
        for (k, pcurve) in face_pieces {
            let mut pcurve = pcurve.clone();
            let ends = asm.net[*k].ends;
            let n = pcurve.control_points.len();
            let ua = pcurve_point(&pcurve, 0.)?;
            let ub = pcurve_point(&pcurve, 1.)?;
            let ia = chart.index(asm.chart_key(ends[0]), ua);
            let ib = chart.index(asm.chart_key(ends[1]), ub);
            pcurve.control_points[0] = chart.uvs[ia].to_vec();
            pcurve.control_points[n - 1] = chart.uvs[ib].to_vec();
            list.push(Piece {
                v: [ia, ib],
                pcurve,
                key: EKey::Net(*k),
                reversed: false,
            });
        }
        let keep = |p: [f64; 3]| -> Result<bool> { Ok(other.contains(p)? == want) };
        asm.emit_chart(o, face, reversed, list, chart.len(), &keep)?;
    }
    Ok(())
}

pub(crate) fn boolean_within(
    a: &Model,
    b: &Model,
    operation: &str,
    limit: f64,
) -> Result<Model> {
    a.validate()?;
    b.validate()?;
    if !matches!(operation, "union" | "difference" | "intersection") {
        return Err(unsupported(
            "Tolerant Boolean admits union, difference or intersection",
        ));
    }
    for (name, m) in [("first", a), ("second", b)] {
        if m.bodies.len() != 1 || m.shells.len() != 1 || !m.bodies[0].inner_shells.is_empty() {
            return Err(unsupported(format!(
                "Tolerant Boolean needs single-shell solid operands; the {name} operand is not one"
            )));
        }
    }
    if polyhedron_clears_torus(a, b)? || polyhedron_clears_torus(b, a)? {
        return imprint_pipeline::regularized_empty_algebra(
            a,
            b,
            operation,
            SpatialRelation::Disjoint,
        );
    }
    let solid_a = Solid::new(a)?;
    let solid_b = Solid::new(b)?;
    let scale = solid_a.scale.max(solid_b.scale);
    let traced = trace_face_pairs(a, b, &solid_a, &solid_b, scale, limit)?;
    let tolerance = traced
        .iter()
        .map(|t| t.fitted.deviation)
        .fold(1e-7, f64::max)
        * 2.;
    if tolerance > CEILING {
        return Err(unsupported(format!(
            "Tolerant Boolean: intersection curves could not be fitted within {CEILING} mm \
             (achieved {:.2e} mm)",
            tolerance / 2.
        )));
    }
    // A tolerant result never poses as exact: even a fit far inside the
    // operands' tolerance is reported at the tolerant floor, which callers
    // use to tell the two apart.
    let tolerance = tolerance
        .max(a.tolerance_mm)
        .max(b.tolerance_mm)
        .max(TOLERANT_FLOOR);

    if traced.is_empty() {
        let relation = if solid_b.contains(a.vertices[0].point)? {
            SpatialRelation::BContainsA
        } else if solid_a.contains(b.vertices[0].point)? {
            SpatialRelation::AContainsB
        } else {
            SpatialRelation::Disjoint
        };
        return imprint_pipeline::regularized_empty_algebra(a, b, operation, relation);
    }

    // Network: hit vertices shared through (operand, edge, t), chains as
    // network edges (closed chains split in two at a midpoint vertex).
    let mut asm = Assembler::new(a, b, operation)?;
    let hit_vertex = |asm: &mut Assembler, h: &BoundaryHit| -> VKey {
        // Only the tracer may grant original-vertex identity, after checking
        // the exact endpoint residual and the active coedge trim.
        if let Some(vertex) = h.original_vertex {
            return VKey::Orig(h.operand, vertex);
        }
        if let Some(id) = asm.split_at(h.operand, h.edge, h.t, 1e-7) {
            return VKey::Special(id);
        }
        let id = asm.special(h.point);
        asm.attach_edge(id, h.operand, h.edge, h.t);
        VKey::Special(id)
    };
    // Per face: (net edge, pcurve on that face).
    let mut pieces_a: Vec<Vec<(usize, Curve)>> = vec![Vec::new(); a.faces.len()];
    let mut pieces_b: Vec<Vec<(usize, Curve)>> = vec![Vec::new(); b.faces.len()];
    for t in traced {
        let chain = t.chain;
        let (mut start, end) = if chain.closed {
            let v = VKey::Special(asm.special(chain.points[0].p));
            (v, v)
        } else {
            let (Some(start), Some(end)) = (chain.start, chain.end) else {
                return Err(unsupported(
                    "Tolerant Boolean: open intersection chain without boundary hits",
                ));
            };
            (hit_vertex(&mut asm, &start), hit_vertex(&mut asm, &end))
        };
        let count = t.fitted.spans.len();
        if chain.closed && count < 2 {
            return Err(unsupported(
                "Tolerant Boolean: a closed chain requires two edges",
            ));
        }
        for (i, span) in t.fitted.spans.into_iter().enumerate() {
            let next = if i + 1 == count {
                end
            } else {
                let cp = span
                    .curve
                    .control_points
                    .last()
                    .ok_or_else(|| unsupported("Empty fitted chain"))?;
                VKey::Special(asm.special([cp[0], cp[1], cp[2]]))
            };
            let k = asm.push_net([start, next], span.curve);
            pieces_a[t.fa].push((k, span.pcurve_a));
            pieces_b[t.fb].push((k, span.pcurve_b));
            start = next;
        }
    }

    emit_operand_faces(&mut asm, 0, a, &pieces_a, &solid_b)?;
    emit_operand_faces(&mut asm, 1, b, &pieces_b, &solid_a)?;
    asm.finish(tolerance)
}
