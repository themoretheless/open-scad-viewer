//! Original-carrier incidence for an axis-plane cut with a single cap wire.
use super::*;
mod slab;
mod walls;
mod crossing;
mod caps;
use brep_topology as topo;

#[derive(Clone, Debug)]
pub enum PlaneCutVertex {
    Original(usize),
    Port(usize),
    LineEnd { segment:usize,end:usize },
}
#[derive(Clone, Debug)]
pub enum PlaneCutEdge {
    Original(usize),
    Section(usize),
    CommonLine(usize),
}
#[derive(Clone, Debug)]
pub enum PlaneCutPcurve {
    /// Original traversal clipped to the endpoints of its retained edge.
    Original { wire: usize, usage: usize },
    /// Face-local equation from the section arc, traversed as indicated.
    Wall { arc: usize, reversed: bool },
    /// The same world trace expressed in the affine plane coordinates.
    Cap { arc: usize, reversed: bool },
    Line { segment:usize, reversed:bool },
}

pub type Topology = topo::Model<PlaneCutEdge, Surface, PlaneCutPcurve, PlaneCutVertex>;
#[derive(Clone)]
pub struct PlaneCutBoundary {
    axis: usize,
    level: f64,
    above: bool,
    source: QualifiedClosedSolid,
    cycle: PlaneSectionCycle,
    upper: Option<(f64, PlaneSectionCycle)>,
    topology: Topology,
}
impl PlaneCutBoundary {
    /// Regularized intersection or subtraction of an axis-aligned stock box.
    /// None means this boundary needs further face subdivision. An empty
    /// vector is a proved empty material result.
    pub fn boolean_box(
        &self,
        min: [f64; 3],
        max: [f64; 3],
        difference: bool,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<Vec<Self>>> {
        if !(0..3).all(|k| min[k].is_finite() && max[k].is_finite() && min[k] < max[k])
            || !tolerance.is_finite()
            || tolerance <= 0.
            || !(1..=100_000).contains(&max_cells)
        {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Invalid stock box or cut limits",
            ));
        }
        let [mut lo, mut hi] = crate::boolean_support::bounds(self.source.model());
        let k = self.axis;
        if self.above {
            lo[k] = lo[k].max(self.level);
        } else {
            hi[k] = hi[k].min(self.level);
        }
        if let Some((level, _)) = &self.upper {
            hi[k] = hi[k].min(*level);
        }
        if (0..3).any(|i| min[i] >= hi[i] || max[i] <= lo[i]) {
            return Ok(Some(if difference {
                vec![self.clone()]
            } else {
                vec![]
            }));
        }
        if (0..3).any(|i| i != k && (min[i] > lo[i] || max[i] < hi[i])) {
            return Ok(None);
        }
        let a = min[k].max(lo[k]);
        let b = max[k].min(hi[k]);
        let intervals = if difference {
            vec![[lo[k], a], [b, hi[k]]]
        } else {
            vec![[a, b]]
        };
        let count = intervals.iter().filter(|d| d[0] < d[1]).count();
        if count > max_cells {
            return Ok(None);
        }
        let max_cells = max_cells / count.max(1);
        let mut parts = Vec::new();
        let [base_lo, base_hi] = crate::boolean_support::bounds(self.source.model());
        for [start, end] in intervals {
            if start >= end {
                continue;
            }
            if [start, end] == [lo[k], hi[k]] {
                parts.push(self.clone());
                continue;
            }
            let make = |level, above, budget| {
                let cap = if self.upper.is_some() {
                    &self.topology.faces[0]
                } else {
                    self.topology.faces.last().unwrap()
                };
                let mut plane = cap.surface.clone();
                for p in plane.control_points.iter_mut().flatten() {
                    p[k] = level;
                }
                self.source
                    .ruled_plane_cut_boundary(&plane, above, tolerance, budget)
            };
            let both = start > base_lo[k] && end < base_hi[k];
            if both && max_cells < 2 {
                return Ok(None);
            }
            let result = if both {
                let Some(lower) = make(start, true, max_cells / 2)? else {
                    return Ok(None);
                };
                let Some(upper) = make(end, false, max_cells - max_cells / 2)? else {
                    return Ok(None);
                };
                slab::join(lower, upper)?
            } else if start > base_lo[k] {
                make(start, true, max_cells)?
            } else {
                make(end, false, max_cells)?
            };
            let Some(body) = result else { return Ok(None) };
            parts.push(body);
        }
        Ok(Some(parts))
    }
    pub fn upper_cycle(&self) -> Option<(f64, &PlaneSectionCycle)> {
        self.upper.as_ref().map(|(v, c)| (*v, c))
    }
    pub fn volume_bounds(&self, mut limits: VolumeLimits) -> Result<VolumeReport> {
        if let Some((upper, _)) = &self.upper {
            limits.axis = (self.axis + 1) % 3;
            limits.origin = 0.;
            return self
                .source
                .slab_volume_bounds(limits, self.axis, [self.level, *upper]);
        }
        limits.axis = self.axis;
        limits.origin = self.level;
        self.source.half_space_volume_bounds(limits, self.above)
    }
    pub fn source(&self) -> &QualifiedClosedSolid {
        &self.source
    }
    pub fn cycle(&self) -> &PlaneSectionCycle {
        &self.cycle
    }
    pub fn topology(&self) -> &Topology {
        &self.topology
    }
}

fn ports(edges: &[topo::Edge<PlaneCutEdge>], c: &topo::Coedge<PlaneCutPcurve>) -> [usize; 2] {
    let mut p = edges[c.edge].vertices;
    if c.reversed {
        p.reverse();
    }
    p
}

impl QualifiedClosedSolid {
    pub fn ruled_plane_slab_boundary(
        &self,
        planes: [&Surface; 2],
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<PlaneCutBoundary>> {
        if max_cells < 2 {
            return Ok(None);
        }
        let Some(lower) =
            self.ruled_plane_cut_boundary(planes[0], true, tolerance, max_cells / 2)?
        else {
            return Ok(None);
        };
        let Some(upper) =
            self.ruled_plane_cut_boundary(planes[1], false, tolerance, max_cells - max_cells / 2)?
        else {
            return Ok(None);
        };
        if lower.axis != upper.axis || lower.level >= upper.level {
            return Ok(None);
        }
        slab::join(lower, upper)
    }
    pub fn ruled_plane_cut_boundary(
        &self,
        plane: &Surface,
        above: bool,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<PlaneCutBoundary>> {
        let m = self.model();
        if m.shells.len() != 1 || m.bodies.len() != 1 || m.faces.iter().any(|f| !f.holes.is_empty())
        {
            return Ok(None);
        }
        let Some(mut cycles) = self.ruled_plane_section_cycles(plane, tolerance, max_cells)? else {
            return Ok(None);
        };
        if cycles.len() != 1 {
            return Ok(None);
        }
        let cycle = cycles.pop().unwrap();
        let Some(axis) = (0..3).find(|&k| {
            plane
                .control_points
                .iter()
                .flatten()
                .all(|p| p[k] == plane.control_points[0][0][k])
        }) else {
            return Ok(None);
        };
        let level = plane.control_points[0][0][axis];
        let p = &plane.control_points[0][0];
        let u = &plane.control_points.last().unwrap()[0];
        let v = plane.control_points[0].last().unwrap();
        // The root census validated an affine coordinate rectangle. Use the
        // ordering of its two nonconstant coordinates for cap orientation.
        let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
        let normal_positive = if u[j] != p[j] && v[k] != p[k] {
            (u[j] > p[j]) == (v[k] > p[k])
        } else if u[k] != p[k] && v[j] != p[j] {
            (u[k] > p[k]) != (v[j] > p[j])
        } else {
            return Ok(None);
        };
        let cap_reversed = normal_positive == above;
        let mut out = Topology {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm: m.tolerance_mm,
        };
        let mut original = vec![None; m.vertices.len()];
        for (i, v) in m.vertices.iter().enumerate() {
            if v.point[axis] == level {
                return Ok(None);
            }
            if (v.point[axis] > level) == above {
                original[i] = Some(out.vertices.len());
                out.vertices.push(topo::Vertex {
                    point: PlaneCutVertex::Original(i),
                });
            }
        }
        let mut on_edge = BTreeMap::new();
        let mut on_face = BTreeMap::new();
        let mut cut_vertices = Vec::new();
        for (i, arc) in cycle.arcs.iter().enumerate() {
            let v = out.vertices.len();
            if on_edge.insert(arc.start.edge, v).is_some() || on_face.insert(arc.face, i).is_some() {
                return Ok(None);
            }
            cut_vertices.push(v);
            out.vertices.push(topo::Vertex {
                point: PlaneCutVertex::Port(i),
            });
        }
        let mut edges = vec![None; m.edges.len()];
        for (i, e) in m.edges.iter().enumerate() {
            let keep = e.vertices.map(|v| original[v]);
            let endpoints = match (keep, on_edge.get(&i)) {
                ([Some(a), Some(b)], None) => [a, b],
                ([Some(a), None], Some(&b)) => [a, b],
                ([None, Some(b)], Some(&a)) => [a, b],
                ([None, None], None) => continue,
                _ => return Ok(None),
            };
            edges[i] = Some(out.edges.len());
            out.edges.push(topo::Edge {
                vertices: endpoints,
                degenerate: e.degenerate,
                curve: PlaneCutEdge::Original(i),
            });
        }
        let n = cut_vertices.len();
        let first_cut = out.edges.len();
        for i in 0..n {
            out.edges.push(topo::Edge {
                vertices: [cut_vertices[i], cut_vertices[(i + 1) % n]],
                degenerate: false,
                curve: PlaneCutEdge::Section(i),
            });
        }
        let mut uses = Vec::new();
        let mut cap = vec![];
        for usage in &m.shells[0].faces {
            let f = &m.faces[usage.face];
            let mut wire = Vec::new();
            for (i, c) in m.loops[f.outer].coedges.iter().enumerate() {
                let Some(edge) = edges[c.edge] else { continue };
                if c.trim().is_some() {
                    return Ok(None);
                }
                wire.push(topo::Coedge::new(
                    edge,
                    c.reversed,
                    PlaneCutPcurve::Original {
                        wire: f.outer,
                        usage: i,
                    },
                ));
            }
            if wire.is_empty() {
                continue;
            }
            if let Some(&i) = on_face.get(&usage.face) {
                let cut = first_cut + i;
                let gap = (0..wire.len()).find(|&j| {
                    ports(&out.edges, &wire[j])[1]
                        != ports(&out.edges, &wire[(j + 1) % wire.len()])[0]
                });
                let Some(gap) = gap else { return Ok(None) };
                let from = ports(&out.edges, &wire[gap])[1];
                let to = ports(&out.edges, &wire[(gap + 1) % wire.len()])[0];
                let reversed = if out.edges[cut].vertices == [from, to] {
                    false
                } else if out.edges[cut].vertices == [to, from] {
                    true
                } else {
                    return Ok(None);
                };
                wire.insert(
                    gap + 1,
                    topo::Coedge::new(cut, reversed, PlaneCutPcurve::Wall { arc: i, reversed }),
                );
                let reversed = !(reversed ^ usage.reversed ^ cap_reversed);
                cap.push(topo::Coedge::new(
                    cut,
                    reversed,
                    PlaneCutPcurve::Cap { arc: i, reversed },
                ));
            }
            uses.push(topo::FaceUse {
                face: out.faces.len(),
                reversed: usage.reversed,
            });
            out.faces.push(topo::Face {
                surface: f.surface.clone(),
                outer: out.loops.len(),
                holes: vec![],
            });
            out.loops.push(topo::Loop { coedges: wire });
        }
        if cap.len() != n {
            return Ok(None);
        }
        cap.sort_by_key(|c| c.edge);
        if cap[0].reversed {
            cap.reverse();
        }
        uses.push(topo::FaceUse {
            face: out.faces.len(),
            reversed: cap_reversed,
        });
        out.faces.push(topo::Face {
            surface: plane.clone(),
            outer: out.loops.len(),
            holes: vec![],
        });
        out.loops.push(topo::Loop { coedges: cap });
        out.shells.push(topo::Shell {
            faces: uses,
            closed: true,
        });
        out.bodies.push(topo::Body {
            outer_shell: 0,
            inner_shells: vec![],
        });
        out.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(Some(PlaneCutBoundary {
            axis,
            level,
            above,
            source: self.clone(),
            cycle,
            upper: None,
            topology: out,
        }))
    }
}

#[cfg(feature = "codec")]
mod codec {
    use super::*;
    use value_codec::{Serialize, Value, json};

    impl Serialize for PlaneCutVertex {
        fn to_value(&self) -> Value {
            match self {
                Self::Original(i) => json!({"sourceVertex":i}),
                Self::LineEnd{segment,end} => json!({"segment":segment,"end":end}),
                Self::Port(i) => json!({"sectionPort":i}),
            }
        }
    }
    impl Serialize for PlaneCutEdge {
        fn to_value(&self) -> Value {
            match self {
                Self::Original(i) => json!({"sourceEdge":i}),
                Self::CommonLine(i) => json!({"commonLine":i}),
                Self::Section(i) => json!({"sectionArc":i}),
            }
        }
    }
    impl Serialize for PlaneCutPcurve {
        fn to_value(&self) -> Value {
            match self {
                Self::Original { wire, usage } => json!({"sourceLoop":wire,"sourceUse":usage}),
                Self::Wall { arc, reversed } => json!({"wallArc":arc,"reversed":reversed}),
                Self::Line{segment,reversed} => json!({"commonLine":segment,"reversed":reversed}),
                Self::Cap { arc, reversed } => json!({"capArc":arc,"reversed":reversed}),
            }
        }
    }
    impl Serialize for PlaneSectionArc {
        fn to_value(&self) -> Value {
            let arc = self;
            let port = &arc.start;
                json!({
                    "sourceFace":arc.face,"rulingAxis":arc.ruling_axis,"faceUvBounds":arc.face_uv,
                    "heightBernstein":arc.height_coefficients.each_ref().map(|row| row.iter().map(ToString::to_string).collect::<Vec<_>>()),
                    "start":{"sourceEdge":port.edge,"edgePolynomial":port.clock.polynomial().iter().map(ToString::to_string).collect::<Vec<_>>(),
                        "isolator":port.clock.isolating_interval().each_ref().map(ToString::to_string),
                        "worldBounds":port.root.position_bounds,"capUvBounds":port.root.uv_bounds}
                })
        }
    }
    impl Serialize for PlaneCutBoundary {
        fn to_value(&self) -> Value {
            let arcs:Vec<_>=self.cycle.arcs.iter().chain(self.upper.iter().flat_map(|(_,cycle)|cycle.arcs.iter())).map(Serialize::to_value).collect();
            let mut model = json!({"representation":"algebraicTrim","source":self.source.model(),"axis":self.axis,
                "level":self.level,"above":self.above,"arcs":arcs,"topology":self.topology});
            if let Some((level, _)) = &self.upper {
                model["upperLevel"] = json!(level);
                model["upperArcStart"] = json!(self.cycle.arcs.len());
            }
            model
        }
    }
}
