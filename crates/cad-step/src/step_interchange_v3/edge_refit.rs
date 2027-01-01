//! An edge that the file leaves further from its own faces than the kernel tolerates is
//! computed again as the common curve of those two faces.
use super::*;

/// How far a vertex may lie from an authored curve that is about to be replaced.
pub(super) const REACH_MM: f64 = 0.1;

/// Turns between seams and faces for a vertex at a seam, and the last step that ends them.
const SEAM_TURNS: usize = 40;
const SEAM_MET_MM: f64 = 1e-11;

/// Share of a replaced curve over which its end bends to the vertex.
const BEND: f64 = 0.15;

/// Surfaces of the faces that meet at each edge and at each vertex.
#[derive(Default)]
pub(super) struct Neighbours {
    edges: BTreeMap<usize, Vec<usize>>,
    vertices: BTreeMap<usize, BTreeSet<usize>>,
    surfaces: BTreeMap<usize, Option<Surface>>,
    /// Vertices moved onto the tip of a cone, where a direction needs the exact point.
    tips: BTreeSet<usize>,
    /// Space curves of the seams that end at each vertex.
    seams: BTreeMap<usize, BTreeSet<usize>>,
    /// Trims proven while an edge was checked: its curve lies on that surface as it stands.
    trims: BTreeMap<usize, Vec<(Surface, Curve)>>,
}

impl Neighbours {
    pub(super) fn read(entities: &BTreeMap<usize, Entity>) -> Result<Self> {
        let mut found = Self::default();
        for id in entities.keys() {
            let Ok(("ADVANCED_FACE", [_, bounds, surface, _])) = call(entities, *id) else { continue };
            let surface = one_ref(surface, "ADVANCED_FACE surface")?;
            for bound in list(bounds, "ADVANCED_FACE bounds")? {
                let (_, bound) = call(entities, one_ref(bound, "ADVANCED_FACE bound")?)?;
                let Some(Value::Ref(wire)) = bound.get(1) else { continue };
                let ("EDGE_LOOP", [_, members]) = call(entities, *wire)? else { continue };
                for member in list(members, "EDGE_LOOP members")? {
                    let (_, member) = call(entities, one_ref(member, "EDGE_LOOP member")?)?;
                    let Some(Value::Ref(edge)) = member.get(3) else { continue };
                    found.edges.entry(*edge).or_default().push(surface);
                    if let ("EDGE_CURVE", [_, Value::Ref(start), Value::Ref(end), _, _]) = call(entities, *edge)? {
                        found.vertices.entry(*start).or_default().insert(surface);
                        found.vertices.entry(*end).or_default().insert(surface);
                    }
                }
            }
        }
        for (&edge, _) in found.edges.iter().filter(|(_, sides)| matches!(sides[..], [a, b] if a == b)) {
            let ("EDGE_CURVE", [_, Value::Ref(start), Value::Ref(end), Value::Ref(curve), _]) = call(entities, edge)? else {
                continue;
            };
            let curve = match call(entities, *curve) {
                Ok(("SURFACE_CURVE" | "SEAM_CURVE", [_, Value::Ref(inner), ..])) => *inner,
                _ => *curve,
            };
            for vertex in [start, end] {
                found.seams.entry(*vertex).or_default().insert(curve);
            }
        }
        Ok(found)
    }
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).fold(0_f64, |sum, (x, y)| sum.hypot(x - y))
}

/// The point of a line or circle beside `point`; the point itself for a curve of another form.
pub(super) fn foot(entities: &BTreeMap<usize, Entity>, curve: usize, scale: f64, point: [f64; 3]) -> Result<[f64; 3]> {
    let (origin, along) = match call(entities, curve) {
        Ok(("LINE", [_, Value::Ref(from), Value::Ref(along)])) => {
            (point3(entities, *from, scale)?, vector(entities, *along, 3, scale)?)
        }
        Ok(("CIRCLE", [_, Value::Ref(placement), radius])) => {
            let (origin, x, y) = axis2(entities, *placement, 3, scale)?;
            let part = |axis: &[f64]| (0..3).map(|k| (point[k] - origin[k]) * axis[k]).sum::<f64>();
            let (a, b) = (part(&x), part(&y));
            let share = number(radius, "CIRCLE radius")? * scale / a.hypot(b);
            return Ok(if share.is_finite() {
                std::array::from_fn(|k| origin[k] + share * (a * x[k] + b * y[k]))
            } else {
                point
            });
        }
        _ => return Ok(point),
    };
    let t = (0..3).map(|k| (point[k] - origin[k]) * along[k]).sum::<f64>() / along.iter().map(|x| x * x).sum::<f64>();
    Ok(std::array::from_fn(|k| origin[k] + t * along[k]))
}

impl DirectBuilder<'_> {
    pub(super) fn edge_reach(&self) -> f64 {
        if self.neighbours.is_some() { REACH_MM } else { self.tolerance_mm }
    }

    fn settle_limits(&self) -> nurbs_core::curve_pullback::Limits {
        nurbs_core::curve_pullback::Limits {
            // Leave room for the certified comparison, which bounds the distance from above.
            tolerance: self.tolerance_mm * 0.9,
            max_segments: 256,
            max_iterations: 32,
            agreement_cells: 100_000,
        }
    }

    /// A face surface whose chart is regular near `curve`; nothing for an unreadable one.
    fn carrier(&mut self, sid: usize, curve: &Curve) -> Result<Option<Surface>> {
        let (entities, scale) = (self.entities, self.scale);
        let Some(neighbours) = &mut self.neighbours else { return Ok(None) };
        let known = neighbours
            .surfaces
            .entry(sid)
            .or_insert_with(|| read_spline_surface(entities, sid, scale, None, true).ok());
        let Some(surface) = known.clone() else { return Ok(None) };
        if let [("SPHERICAL_SURFACE", args)] = components(entities, sid)?.as_slice() {
            let placement = one_ref(&args[1], "sphere placement")?;
            return Ok(Some(sphere_frame::beside_curve(entities, placement, scale, &surface, curve)?.unwrap_or(surface)));
        }
        Ok(Some(surface))
    }

    pub(super) fn note_refit(&mut self, entity: usize, action: &'static str) {
        self.trim_repairs.push(crate::TrimRepair { entity, curve: None, action, chart_origin: None, agreement_cells: 0 });
    }

    fn cone_tip(&self, sid: usize) -> Result<Option<[f64; 3]>> {
        let parts = components(self.entities, sid)?;
        let [("CONICAL_SURFACE", [_, placement, radius, angle])] = parts.as_slice() else { return Ok(None) };
        let slope = number(angle, "cone semi-angle")?.tan();
        if slope.abs() <= 1e-12 {
            return Ok(None);
        }
        let (origin, x, y) = axis2(self.entities, one_ref(placement, "cone placement")?, 3, self.scale)?;
        let height = -number(radius, "cone radius")? * self.scale / slope;
        let axis = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
        Ok(Some(std::array::from_fn(|k| origin[k] + height * axis[k])))
    }

    /// The vertex itself when it lies on all its faces, or the point nearest to them.
    pub(super) fn settled_vertex(&mut self, id: usize, point: [f64; 3]) -> Result<[f64; 3]> {
        let Some(around) = self.neighbours.as_ref().and_then(|n| n.vertices.get(&id)).cloned() else {
            return Ok(point);
        };
        for &sid in &around {
            if let Some(tip) = self.cone_tip(sid)?
                && apart(point, tip) <= self.tolerance_mm
            {
                if let Some(neighbours) = &mut self.neighbours {
                    neighbours.tips.insert(id);
                }
                return Ok(tip);
            }
        }
        let beside = Curve::from_polyline(vec![point.to_vec(), point.iter().map(|x| x + 1e-3).collect()])?;
        let mut surfaces = Vec::with_capacity(around.len());
        for sid in around {
            let Some(surface) = self.carrier(sid, &beside)? else { return Ok(point) };
            surfaces.push(surface);
        }
        let seams = self.neighbours.as_ref().and_then(|n| n.seams.get(&id)).cloned().unwrap_or_default();
        let mut settled = point;
        // A vertex beside a seam would lean the seam edge out of the chart of its face, so it
        // goes in turns to the seams and to the faces until both agree.
        for _ in 0..SEAM_TURNS {
            let before = settled;
            for &seam in &seams {
                settled = foot(self.entities, seam, self.scale, settled)?;
            }
            let on_seams = settled;
            match nurbs_core::curve_pullback::settle_point(settled, &surfaces, self.settle_limits())? {
                Some(on_faces) => settled = on_faces,
                None if on_seams == point => return Ok(point),
                None => break,
            }
            if seams.is_empty() || apart(before, settled) <= SEAM_MET_MM {
                break;
            }
        }
        if apart(point, settled) > REACH_MM {
            return Ok(point);
        }
        self.note_refit(id, "refitVertex");
        Ok(settled)
    }

    /// The trim of an unchanged edge on exactly this surface, when checking the edge proved it.
    pub(super) fn proven_trim(&self, id: usize, surface: &Surface) -> Option<Curve> {
        let trims = self.neighbours.as_ref()?.trims.get(&id)?;
        trims.iter().find(|(on, _)| on == surface).map(|(_, trim)| trim.clone())
    }

    /// The curve itself when it follows both faces and ends at its vertices, or their common
    /// curve between those vertices.
    pub(super) fn settled_edge(&mut self, id: usize, curve: Curve, ends: [[f64; 3]; 2]) -> Result<Curve> {
        let Some(&[left, right]) = self.neighbours.as_ref().and_then(|n| n.edges.get(&id)).map(Vec::as_slice) else {
            return Ok(curve);
        };
        if left == right {
            return Ok(curve);
        }
        let (Some(first), Some(second)) = (self.carrier(left, &curve)?, self.carrier(right, &curve)?) else {
            return Ok(curve);
        };
        let misses = |c: &Curve| -> Result<[Vec<f64>; 2]> {
            let [a, b] = c.domain();
            let gap = |t: f64, end: [f64; 3]| -> Result<Vec<f64>> {
                Ok(end.iter().zip(c.evaluate(t)?.point).map(|(x, y)| x - y).collect())
            };
            Ok([gap(a, ends[0])?, gap(b, ends[1])?])
        };
        let at_tip = match call(self.entities, id)? {
            ("EDGE_CURVE", [_, Value::Ref(start), Value::Ref(end), ..]) => {
                self.neighbours.as_ref().is_some_and(|n| n.tips.contains(start) || n.tips.contains(end))
            }
            _ => false,
        };
        let reach = if at_tip { 0. } else { self.tolerance_mm };
        let ends_meet =
            misses(&curve)?.iter().all(|d| d.iter().fold(0_f64, |sum, x| sum.hypot(*x)) <= reach);
        // A straight edge through the tip of a cone projects badly there while it lies on
        // the cone exactly, so the certified comparison decides, not the projection.
        let proven = |s: &Surface| direct_edge_pcurve(&curve, s, false, self.tolerance_mm).ok();
        let trims = proven(&first).and_then(|on_first| Some([on_first, proven(&second)?]));
        let follows = trims.is_some();
        if ends_meet && let Some([on_first, on_second]) = trims {
            if let Some(neighbours) = &mut self.neighbours {
                neighbours.trims.insert(id, vec![(first, on_first), (second, on_second)]);
            }
            return Ok(curve);
        }
        let mut result = if follows {
            curve.clone()
        } else {
            nurbs_core::curve_pullback::settle_between(&curve, [&first, &second], self.settle_limits())?
        };
        let [at_start, at_end] = misses(&result)?;
        let [a, b] = result.domain();
        let degree = result.degree;
        for (i, p) in result.control_points.iter_mut().enumerate() {
            let knots = &result.knots[i + 1..=i + degree];
            let share = (knots.iter().sum::<f64>() / degree as f64 - a) / (b - a);
            let bend = |from_end: f64| (1. - from_end / BEND).max(0.).powi(2);
            for k in 0..3 {
                p[k] += at_start[k] * bend(share) + at_end[k] * bend(1. - share);
            }
        }
        self.note_refit(id, "refitEdge");
        Ok(result)
    }
}
