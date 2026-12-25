//! IGES 508 loop records: variable-width members, missing UV recovery and
//! correspondence verification against the owning face surface.
use super::*;

/// Variable-width IGES 508 loop members: five base fields plus two fields
/// for every parameter curve. K may be zero (no authored UV curve).
pub(super) fn loop_member_spans(v: &[String], de: usize) -> Result<Vec<usize>> {
    let n = u(v, 1, "loop member count")?;
    if n > MAX_TOPOLOGY {
        return Err(refuse(format!("IGES loop DE {de} exceeds member budget")));
    }
    let mut spans = Vec::with_capacity(n);
    let mut at = 2usize;
    for _ in 0..n {
        if at + 5 > v.len() {
            return Err(refuse(format!("Truncated IGES loop DE {de} member")));
        }
        let count = u(v, at + 4, "loop pcurve count")?;
        if count > 64 {
            return Err(refuse(format!(
                "IGES loop DE {de} pcurve count exceeds 64"
            )));
        }
        let width = 5 + 2 * count;
        if at + width > v.len() {
            return Err(refuse(format!("Truncated IGES loop DE {de} pcurves")));
        }
        spans.push(at);
        at += width;
    }
    if at != v.len() {
        return Err(refuse("Trailing IGES loop parameters"));
    }
    Ok(spans)
}

/// Reference targets owned by a variable-width IGES 508 loop record.
pub(super) fn loop_reference_targets(v: &[String], de: usize) -> Result<Vec<(usize, &'static str)>> {
    let mut refs = Vec::new();
    for at in loop_member_spans(v, de)? {
        refs.push((u(v, at + 1, "loop edge list")?, "loop edge list"));
        let count = u(v, at + 4, "loop pcurve count")?;
        for curve in 0..count {
            let iso = u(v, at + 5 + 2 * curve, "loop isoparametric flag")?;
            if iso > 1 {
                return Err(refuse(format!("Invalid IGES loop DE {de} isoparametric flag")));
            }
            refs.push((u(v, at + 6 + 2 * curve, "loop pcurve")?, "loop pcurve"));
        }
    }
    Ok(refs)
}

impl Builder<'_> {
    pub(super) fn build_edge_loops(
        &mut self,
        edge_lists: &BTreeMap<(usize, usize), usize>,
        vertex_lists: &BTreeMap<usize, Vec<usize>>,
    ) -> Result<BTreeMap<usize, usize>> {
        let mut loop_map = BTreeMap::new();
        for (de, e) in self.entities_of_type(508) {
            let v = &e.values;
            let spans = loop_member_spans(v, de)?;
            let mut coedges = Vec::with_capacity(spans.len());
            for (member, at) in spans.into_iter().enumerate() {
                let (coedge, candidates) = self.edge_loop_member(v, at, edge_lists, vertex_lists, de)?;
                coedges.push(coedge);
                if let Some(candidates) = candidates {
                    self.pending_pcurves.insert((self.loops.len(), member), candidates);
                }
            }
            let index = self.loops.len();
            self.loops.push(Loop { coedges });
            self.loop_de.push(de);
            loop_map.insert(de, index);
        }
        Ok(loop_map)
    }

    /// Parses one loop member. Returns the coedge and, when the member has no
    /// unique explicit UV curve, the candidate list for resolution against the
    /// owning face surface (empty means the UV curve must be recovered).
    fn edge_loop_member(
        &mut self,
        v: &[String],
        at: usize,
        edge_lists: &BTreeMap<(usize, usize), usize>,
        vertex_lists: &BTreeMap<usize, Vec<usize>>,
        de: usize,
    ) -> Result<(Coedge, Option<Vec<Curve>>)> {
        let kind = u(v, at, "loop member type")?;
        if kind > 1 {
            return Err(refuse(format!(
                "Unknown IGES loop DE {de} member type {kind}"
            )));
        }
        let el = u(v, at + 1, "loop edge list")?;
        let ei = u(v, at + 2, "loop edge index")?;
        let orientation = u(v, at + 3, "loop orientation")?;
        if orientation > 1 {
            return Err(refuse(format!("Invalid IGES loop DE {de} orientation")));
        }
        let reversed = orientation == 0;
        let count = u(v, at + 4, "loop pcurve count")?;
        let mut curves = Vec::with_capacity(count);
        for curve in 0..count {
            let iso = u(v, at + 5 + 2 * curve, "loop pcurve isoparametric")?;
            if iso > 1 {
                return Err(refuse(format!(
                    "Invalid IGES loop DE {de} isoparametric flag"
                )));
            }
            curves.push(self.curve(u(v, at + 6 + 2 * curve, "loop pcurve")?, 2)?);
        }
        if kind == 1 {
            // Vertex-only member: a pole represented by a point and a
            // collapsed pcurve at the chart pole. Synthesize the degenerate
            // edge that closes the face loop topologically.
            if curves.len() != 1 {
                return Err(refuse(format!(
                    "IGES loop DE {de} pole member requires exactly one pcurve"
                )));
            }
            let vertex = list_vertex(vertex_lists, el, ei)
                .ok_or_else(|| refuse("Invalid IGES loop vertex-list reference"))?;
            let point = self.vertices[vertex].point;
            let curve = Curve::from_polyline(vec![point.to_vec(), point.to_vec()])?;
            let edge = self.edges.len();
            self.edges.push(Edge {
                degenerate: true,
                vertices: [vertex, vertex],
                curve,
            });
            self.edge_de.push(el);
            return Ok((Coedge::new(edge, reversed, curves.remove(0)), None));
        }
        let edge = *edge_lists
            .get(&(el, ei))
            .ok_or_else(|| refuse("Invalid IGES edge-list reference"))?;
        let placeholder = || {
            Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.]])
        };
        match curves.len() {
            1 => Ok((Coedge::new(edge, reversed, curves.remove(0)), None)),
            0 => Ok((
                Coedge::new(edge, reversed, placeholder()?),
                Some(Vec::new()),
            )),
            _ => {
                let first = curves[0].clone();
                Ok((Coedge::new(edge, reversed, first), Some(curves)))
            }
        }
    }

    /// IGES pole vertices are often written a few ulps off the exact surface
    /// pole. Snap degenerate pole edges to the surface evaluation so the
    /// exact collapse requirement in model validation holds.
    pub(super) fn snap_degenerate_poles(
        &mut self,
        loops: &[usize],
        surface: &Surface,
        tolerance: f64,
    ) -> Result<()> {
        for &loop_index in loops {
            let coedges = self
                .loops
                .get(loop_index)
                .map(|face_loop| face_loop.coedges.clone())
                .ok_or_else(|| refuse("Missing IGES face loop"))?;
            for coedge in coedges {
                let edge = self
                    .edges
                    .get(coedge.edge)
                    .ok_or_else(|| refuse("Invalid IGES edge-list reference"))?;
                if !edge.degenerate || edge.vertices[0] != edge.vertices[1] {
                    continue;
                }
                let domain = coedge.pcurve.domain();
                let uv = coedge.pcurve.evaluate(domain[0])?.point;
                let pole = surface.evaluate(uv[0], uv[1])?.point;
                let vertex = edge.vertices[0];
                let gap = (0..3)
                    .map(|axis| (self.vertices[vertex].point[axis] - pole[axis]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                if !gap.is_finite() || gap > tolerance {
                    return Err(refuse("IGES pole vertex does not match the surface pole"));
                }
                self.vertices[vertex].point = pole;
                self.edges[coedge.edge].curve =
                    Curve::from_polyline(vec![pole.to_vec(), pole.to_vec()])?;
            }
        }
        Ok(())
    }

    /// Resolves missing or ambiguous loop pcurves against the face surface:
    /// projected edges are certified by the full correspondence verifier, and
    /// multiple authored UV curves must leave exactly one matching candidate.
    pub(super) fn resolve_loop_pcurves(
        &mut self,
        loop_index: usize,
        surface: &Surface,
        work: &mut usize,
    ) -> Result<()> {
        let members = self
            .pending_pcurves
            .keys()
            .filter(|(loop_de, _)| *loop_de == loop_index)
            .map(|(_, member)| *member)
            .collect::<Vec<_>>();
        for member in members {
            let candidates = self
                .pending_pcurves
                .remove(&(loop_index, member))
                .unwrap_or_default();
            let (edge_index, reversed) = {
                let coedge = self
                    .loops
                    .get(loop_index)
                    .and_then(|face_loop| face_loop.coedges.get(member))
                    .ok_or_else(|| refuse("Missing IGES loop member"))?;
                (coedge.edge, coedge.reversed)
            };
            let edge_curve = self
                .edges
                .get(edge_index)
                .ok_or_else(|| refuse("Invalid IGES edge-list reference"))?
                .curve
                .clone();
            let pcurve = if candidates.is_empty() {
                let report = nurbs_core::curve_pullback::project(
                    &edge_curve,
                    surface,
                    nurbs_core::curve_pullback::Limits {
                        tolerance: self.merge_tolerance_mm.max(IMPORT_TOLERANCE_MM),
                        max_segments: 256,
                        max_iterations: 32,
                        agreement_cells: 100_000,
                    },
                )
                .map_err(|error| {
                    refuse(format!(
                        "IGES loop DE {} missing pcurve recovery failed: {}",
                        self.loop_de[loop_index], error.message
                    ))
                })?;
                let spent = report.agreement_cells.saturating_add(1);
                graph_work(work, spent.min(MAX_GRAPH_WORK.saturating_sub(*work)))?;
                if !report.within_tolerance {
                    return Err(refuse(
                        "IGES loop missing pcurve could not be certified",
                    ));
                }
                let pcurve = report
                    .pcurve
                    .ok_or_else(|| refuse("IGES loop certified pullback has no pcurve"))?;
                if reversed {
                    pcurve.reverse()?
                } else {
                    pcurve
                }
            } else {
                let mut matching = Vec::new();
                for candidate in candidates {
                    let mut probe = *work;
                    if verify_correspondence(
                        &self.edges[edge_index],
                        &candidate,
                        surface,
                        reversed,
                        &mut probe,
                    )
                    .is_ok()
                    {
                        *work = probe;
                        matching.push(candidate);
                    }
                }
                if matching.is_empty() {
                    return Err(refuse(
                        "IGES loop pcurve does not match its face surface",
                    ));
                }
                if matching.len() > 1 {
                    return Err(refuse("IGES loop pcurve is ambiguous on its face surface"));
                }
                matching.remove(0)
            };
            // The final `verify_face_loops` pass checks the selected pcurve
            // after chart clamping and pole snapping, so a second full proof
            // here would only duplicate that work.
            self.loops[loop_index].coedges[member].pcurve = pcurve;
        }
        Ok(())
    }

    pub(super) fn verify_face_loops(&self, loops: &[usize], surface: &Surface, work: &mut usize) -> Result<()> {
        for loop_index in loops {
            let face_loop = self
                .loops
                .get(*loop_index)
                .ok_or_else(|| refuse("Missing IGES face loop"))?;
            for coedge in &face_loop.coedges {
                let edge = self
                    .edges
                    .get(coedge.edge)
                    .ok_or_else(|| refuse("Invalid IGES edge-list reference"))?;
                verify_correspondence(edge, &coedge.pcurve, surface, coedge.reversed, work)?;
            }
        }
        Ok(())
    }

}
