//! Material segments on the common line of two coordinate section planes.
use super::*;
use nurbs_core::interval_eval::Interval;

#[derive(Clone, Debug)]
pub struct PlaneLineEndpoint {
    pub face: usize,
    pub uv: [[f64; 2]; 2],
    pub world: [[f64; 2]; 3],
}

impl QualifiedClosedSolid {
    /// Ordered inside intervals, each with certified endpoints on the original
    /// trimmed faces. Tangencies, unresolved roots and trim-edge hits return None.
    pub fn section_line_material(
        &self,
        axes: [usize; 2],
        levels: [f64; 2],
        cells: usize,
        domain_cells: usize,
    ) -> Result<Option<Vec<[PlaneLineEndpoint; 2]>>> {
        if axes[0] >= 3
            || axes[1] >= 3
            || axes[0] == axes[1]
            || !levels.iter().all(|x| x.is_finite())
        {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Expected two distinct finite coordinate planes",
            ));
        }
        let free = 3 - axes[0] - axes[1];
        let [lo, hi] = crate::boolean_support::bounds(self.model());
        // Positive rational weights enclose the entire source in its control
        // hull. The ray therefore starts in known exterior material parity.
        let start = lo[free] - (hi[free] - lo[free]).max(1.);
        if !start.is_finite() || start >= lo[free] {
            return Ok(None);
        }
        let mut origin = [0.; 3];
        origin[free] = start;
        origin[axes[0]] = levels[0];
        origin[axes[1]] = levels[1];
        let mut direction = [0.; 3];
        direction[free] = 1.;
        let report = crate::ray_parity::classify_ray(
            self.model(),
            origin,
            direction,
            self.policy.tolerance_uv,
            cells,
            domain_cells,
        )?;
        if report.parity != Some(false) {
            return Ok(None);
        }
        let mut intervals = Vec::new();
        for pair in report.crossings.chunks_exact(2) {
            let endpoint = |root: &crate::ray_parity::Crossing| -> Result<PlaneLineEndpoint> {
                let mut world = origin.map(|v| [v, v]);
                let t = Interval::new(root.parameter[0], root.parameter[1])?
                    .add(Interval::point(start))?;
                world[free] = [t.lo, t.hi];
                Ok(PlaneLineEndpoint {
                    face: root.face,
                    uv: root.uv,
                    world,
                })
            };
            intervals.push([endpoint(&pair[0])?, endpoint(&pair[1])?]);
        }
        Ok(Some(intervals))
    }
}

#[derive(Clone, Debug)]
pub struct SectionLinePort {
    pub endpoint: PlaneLineEndpoint,
    /// [cycle, arc] on each plane, in caller order.
    pub incidence: [[usize; 2]; 2],
}

#[derive(Clone, Debug)]
pub struct SectionLineNetwork {
    axes: [usize; 2],
    levels: [f64; 2],
    pub cycles: [Vec<PlaneSectionCycle>; 2],
    pub segments: Vec<[SectionLinePort; 2]>,
}

impl QualifiedClosedSolid {
    /// Identify both traces meeting each endpoint using the original face
    /// and its native UV chart. Both complete plane censuses must agree.
    pub fn section_line_network(
        &self,
        planes: [&Surface; 2],
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<SectionLineNetwork>> {
        if !(3..=100_000).contains(&max_cells) {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Invalid section network budget",
            ));
        }
        let mut groups = [Vec::new(), Vec::new()];
        let mut axes = [0; 2];
        let mut levels = [0.; 2];
        let budget = max_cells / 3;
        for i in 0..2 {
            let plane = planes[i];
            let Some(cycles) = self.ruled_plane_section_cycles(plane, tolerance, budget)? else {
                return Ok(None);
            };
            let Some(axis) = (0..3).find(|&k| {
                plane
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[k] == plane.control_points[0][0][k])
            }) else {
                return Ok(None);
            };
            groups[i] = cycles;
            axes[i] = axis;
            levels[i] = plane.control_points[0][0][axis];
        }
        if axes[0] == axes[1] {
            return Ok(None);
        }
        let Some(intervals) =
            self.section_line_material(axes, levels, max_cells - 2 * budget, max_cells)?
        else {
            return Ok(None);
        };
        let mut segments = Vec::new();
        let mut remaining = max_cells;
        for pair in intervals {
            let mut ports = Vec::new();
            for endpoint in pair {
                let mut incidence = [[0; 2]; 2];
                for (i, cycles) in groups.iter().enumerate() {
                    let mut found = None;
                    for (cycle_id, cycle) in cycles.iter().enumerate() {
                        for (arc_id, arc) in cycle.arcs.iter().enumerate() {
                            let Some(next) = remaining.checked_sub(1) else {
                                return Ok(None);
                            };
                            remaining = next;
                            if arc.face != endpoint.face {
                                continue;
                            }
                            let axis = 1 - arc.ruling_axis;
                            let [a, b] = arc.face_uv.map(|uv| uv[axis]);
                            let [lo, hi] = endpoint.uv[axis];
                            if hi < a[0].min(b[0]) || lo > a[1].max(b[1]) {
                                continue;
                            }
                            if found.replace([cycle_id, arc_id]).is_some() {
                                return Ok(None);
                            }
                        }
                    }
                    let Some(id) = found else { return Ok(None) };
                    incidence[i] = id;
                }
                ports.push(SectionLinePort {
                    endpoint,
                    incidence,
                });
            }
            let [first, last] = ports
                .try_into()
                .expect("two endpoints per material interval");
            segments.push([first, last]);
        }
        Ok(Some(SectionLineNetwork {
            axes,
            levels,
            cycles: groups,
            segments,
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SectionTraceVertex {
    SourcePort {
        plane: usize,
        cycle: usize,
        port: usize,
    },
    CommonLine {
        segment: usize,
        end: usize,
    },
}

#[derive(Clone, Debug)]
pub struct RetainedSectionTrace {
    pub plane: usize,
    pub cycle: usize,
    pub arc: usize,
    pub vertices: [SectionTraceVertex; 2],
}

impl SectionLineNetwork {
    /// World and owning-face UV enclosures for both vertices of a clipped trace.
    /// The exit port uses the current face's chart, even when the adjacent arc
    /// describes the same physical vertex using a different parameterization.
    pub fn trace_endpoints(&self, trace: &RetainedSectionTrace) -> Option<[PlaneLineEndpoint; 2]> {
        let cycle = self.cycles.get(trace.plane)?.get(trace.cycle)?;
        let arc = cycle.arcs.get(trace.arc)?;
        let next = (trace.arc + 1) % cycle.arcs.len();
        let endpoint = |index: usize| match trace.vertices[index] {
            SectionTraceVertex::SourcePort { plane, cycle: id, port }
                if plane == trace.plane && id == trace.cycle => {
                if port != [trace.arc, next][index] {
                    return None;
                }
                Some(PlaneLineEndpoint {
                    face: arc.face,
                    uv: arc.face_uv[index],
                    world: cycle.arcs.get(port)?.start.root.position_bounds,
                })
            }
            SectionTraceVertex::CommonLine { segment, end } => {
                let root = self.segments.get(segment)?.get(end)?;
                (root.incidence[trace.plane] == [trace.cycle, trace.arc] && root.endpoint.face == arc.face)
                    .then(|| root.endpoint.clone())
            }
            _ => None,
        };
        Some([endpoint(0)?, endpoint(1)?])
    }

    pub(super) fn coordinate_axes(&self)->[usize;2]{self.axes}
    pub(super) fn coordinate_levels(&self)->[f64;2]{self.levels}
    /// Split the directed section arcs at certified common-line roots and
    /// retain precisely the portions inside the other half-space.
    pub fn retained_traces(&self, above: [bool; 2]) -> Option<Vec<RetainedSectionTrace>> {
        let mut splits =
            BTreeMap::<(usize, usize, usize), Vec<(SectionTraceVertex, [[f64; 2]; 2])>>::new();
        for (segment, ends) in self.segments.iter().enumerate() {
            for (end, port) in ends.iter().enumerate() {
                for (plane, &[cycle, arc]) in port.incidence.iter().enumerate() {
                    splits.entry((plane, cycle, arc)).or_default().push((
                        SectionTraceVertex::CommonLine { segment, end },
                        port.endpoint.uv,
                    ));
                }
            }
        }
        let mut traces = Vec::new();
        for (plane, group) in self.cycles.iter().enumerate() {
            let other = 1 - plane;
            let inside = |port: &PlaneSectionPort| {
                let [lo, hi] = port.root.position_bounds[self.axes[other]];
                if lo > self.levels[other] {
                    Some(above[other])
                } else if hi < self.levels[other] {
                    Some(!above[other])
                } else {
                    None
                }
            };
            for (cycle, c) in group.iter().enumerate() {
                for (arc, a) in c.arcs.iter().enumerate() {
                    let next = (arc + 1) % c.arcs.len();
                    let original = |port| SectionTraceVertex::SourcePort { plane, cycle, port };
                    let mut previous = original(arc);
                    let mut keep = inside(&a.start)?;
                    let mut cuts = splits.remove(&(plane, cycle, arc)).unwrap_or_default();
                    if !cuts.is_empty() {
                        // A section is a profile graph or a single ruling.
                        // On a ruling the ruling coordinate supplies the clock.
                        let mut k = 1 - a.ruling_axis;
                        let [start, end] = a.face_uv;
                        if start[k][1] >= end[k][0] && end[k][1] >= start[k][0] {
                            // Equal-height rows imply a constant-profile ruling.
                            if a.height_coefficients[0] != a.height_coefficients[1] {
                                return None;
                            }
                            k = a.ruling_axis;
                        }
                        let forward = start[k][1] < end[k][0];
                        if !forward && end[k][1] >= start[k][0] {
                            return None;
                        }
                        cuts.sort_by(|a, b| a.1[k][0].total_cmp(&b.1[k][0]));
                        if !forward {
                            cuts.reverse();
                        }
                        let mut before = start[k];
                        for (_, uv) in &cuts {
                            if if forward {
                                before[1] >= uv[k][0]
                            } else {
                                before[0] <= uv[k][1]
                            } {
                                return None;
                            }
                            before = uv[k];
                        }
                        if if forward {
                            before[1] >= end[k][0]
                        } else {
                            before[0] <= end[k][1]
                        } {
                            return None;
                        }
                    }
                    for (vertex, _) in cuts {
                        if keep {
                            traces.push(RetainedSectionTrace {
                                plane,
                                cycle,
                                arc,
                                vertices: [previous, vertex],
                            });
                        }
                        previous = vertex;
                        keep = !keep;
                    }
                    if keep != inside(&c.arcs[next].start)? {
                        return None;
                    }
                    if keep {
                        traces.push(RetainedSectionTrace {
                            plane,
                            cycle,
                            arc,
                            vertices: [previous, original(next)],
                        });
                    }
                }
            }
        }
        splits.is_empty().then_some(traces)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionWireEdge {
    Trace(usize),
    CommonLine(usize),
}

#[derive(Clone, Debug)]
pub struct SectionCapWires {
    pub traces: Vec<RetainedSectionTrace>,
    /// Directed edge uses in each closed boundary, grouped by plane.
    pub wires: [Vec<Vec<(SectionWireEdge, bool)>>; 2],
}

impl SectionLineNetwork {
    pub fn trimmed_cap_wires(&self, above: [bool; 2]) -> Option<SectionCapWires> {
        let traces = self.retained_traces(above)?;
        let mut wires = [Vec::new(), Vec::new()];
        for (plane, result) in wires.iter_mut().enumerate() {
            let mut edges = Vec::new();
            for (i, t) in traces.iter().enumerate().filter(|(_, t)| t.plane == plane) {
                edges.push((SectionWireEdge::Trace(i), t.vertices));
            }
            for i in 0..self.segments.len() {
                edges.push((
                    SectionWireEdge::CommonLine(i),
                    [0, 1].map(|end| SectionTraceVertex::CommonLine { segment: i, end }),
                ));
            }
            let mut incident = BTreeMap::<_, Vec<usize>>::new();
            for (id, (_, ends)) in edges.iter().enumerate() {
                for v in ends {
                    incident.entry(*v).or_default().push(id);
                }
            }
            if incident.values().any(|uses| uses.len() != 2) {
                return None;
            }
            let mut used = vec![false; edges.len()];
            for start in 0..edges.len() {
                if used[start] {
                    continue;
                }
                let mut id = start;
                let first = edges[start].1[0];
                let mut vertex = first;
                let mut wire = Vec::new();
                loop {
                    if used[id] {
                        return None;
                    }
                    used[id] = true;
                    let (edge, [a, b]) = edges[id];
                    let reversed = vertex != a;
                    if reversed && vertex != b {
                        return None;
                    }
                    wire.push((edge, reversed));
                    vertex = if reversed { a } else { b };
                    if vertex == first {
                        break;
                    }
                    let uses = &incident[&vertex];
                    id = if uses[0] == id { uses[1] } else { uses[0] };
                }
                result.push(wire);
            }
        }
        Some(SectionCapWires { traces, wires })
    }
}
