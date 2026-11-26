//! Close disjoint planar section loops on their incident wall components.
use super::*;

// Each admitted transverse arc is a graph over its profile interval or
// a constant-profile ruling. Bound the entire trace on the original chart.
type Bounds = [[f64; 2]; 3];

pub(super) fn arc_bounds(body: &QualifiedClosedSolid, arc: &PlaneSectionArc) -> Result<Bounds> {
    let s = &body.model().faces[arc.face].surface;
    let axis = 1 - arc.ruling_axis;
    let mut domain = crate::boolean_robustness::surface_uv_domains(s);
    let [start, end] = arc.face_uv.map(|uv| uv[axis]);
    domain[axis] = [start[0].min(end[0]), start[1].max(end[1])];
    let image = nurbs_core::surface_distance::rectangle_bounds(s, domain)?;
    Ok([image[0], image[1], image[2]])
}

fn disjoint(a: &Bounds, b: &Bounds) -> bool {
    (0..3).any(|k| a[k][1] < b[k][0] || b[k][1] < a[k][0])
}

// Move the query away from vertex ordinates inside a certified empty box.
// An arc wholly to the right of the ray origin contributes odd parity
// exactly when its endpoints are on opposite sides of the ray line.
fn contains(
    ports: &[Bounds],
    bounds: &[Bounds],
    point: &Bounds,
    x: usize,
    y: usize,
) -> Option<bool> {
    let mut probe = *point;
    let mut height = point[y][1];
    let mut vertices: Vec<_> = ports.iter().map(|p| p[y]).collect();
    vertices.sort_by(|a, b| a[0].total_cmp(&b[0]));
    for [lo, hi] in vertices {
        if lo > height {
            break;
        }
        if hi >= height {
            height = hi.next_up();
        }
    }
    probe[y][1] = height;
    let mut odd = false;
    for (i, b) in bounds.iter().enumerate() {
        if !disjoint(b, &probe) {
            return None;
        }
        if b[y][0] > height || b[y][1] < height || b[x][1] < point[x][0] {
            continue;
        }
        if b[x][0] <= point[x][1] {
            return None;
        }
        let high = |j: usize| ports[j][y][0] > height;
        odd ^= high(i) != high((i + 1) % bounds.len());
    }
    Some(odd)
}

impl QualifiedClosedSolid {
    /// Closed material shells for a transverse cut with certified cap nesting.
    /// The returned cycles own all section trace indices.
    pub fn ruled_plane_closed_regions(
        &self,
        plane: &Surface,
        above: bool,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<(Topology, Vec<PlaneSectionCycle>)>> {
        let Some((mut out, cycles)) =
            self.ruled_plane_wall_fragments(plane, above, tolerance, max_cells)?
        else {
            return Ok(None);
        };
        if self
            .attach_caps(&mut out, &cycles, plane, above, 0, max_cells)?
            .is_none()
        {
            return Ok(None);
        }
        close_shells(&mut out)?;
        Ok(Some((out, cycles)))
    }

    /// Intersect two transverse parallel half-spaces with the same original
    /// body. Indices before upper_cycle_start belong to the lower plane.
    pub fn ruled_plane_slab_regions(
        &self,
        planes: [&Surface; 2],
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<(Topology, Vec<PlaneSectionCycle>, usize)>> {
        self.two_plane_regions(planes, [true, false], true, tolerance, max_cells)
    }

    /// Intersect coordinate half-spaces on different axes when their section
    /// boundaries can be separated on the original faces.
    pub fn ruled_transverse_plane_regions(
        &self,
        planes: [&Surface; 2],
        above: [bool; 2],
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<(Topology, Vec<PlaneSectionCycle>, usize)>> {
        self.two_plane_regions(planes, above, false, tolerance, max_cells)
    }

    fn two_plane_regions(
        &self,
        planes: [&Surface; 2],
        above: [bool; 2],
        parallel: bool,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<(Topology, Vec<PlaneSectionCycle>, usize)>> {
        if max_cells > 100_000 {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Invalid section root limits",
            ));
        }
        if max_cells < 2 {
            return Ok(None);
        }
        let mut cycles = Vec::new();
        let mut levels = [0.; 2];
        let mut axes = [0; 2];
        let mut groups = Vec::new();
        for (i, plane) in planes.iter().enumerate() {
            let budget = if i == 0 {
                max_cells / 2
            } else {
                max_cells - max_cells / 2
            };
            let Some(group) = self.ruled_plane_section_cycles(plane, tolerance, budget)? else {
                return Ok(None);
            };
            if group.is_empty() {
                return Ok(None);
            }
            let Some(axis) = (0..3).find(|&k| {
                plane
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[k] == plane.control_points[0][0][k])
            }) else {
                return Ok(None);
            };
            axes[i] = axis;
            levels[i] = plane.control_points[0][0][axis];
            groups.push(group);
        }
        if parallel != (axes[0] == axes[1]) || (parallel && levels[0] >= levels[1]) {
            return Ok(None);
        }
        let cuts = [0, 1].map(|i| {
            (
                axes[i],
                if above[i] {
                    [levels[i], f64::INFINITY]
                } else {
                    [f64::NEG_INFINITY, levels[i]]
                },
            )
        });
        let mut split = 0;
        let mut common_line_empty = None;
        for (i, group) in groups.into_iter().enumerate() {
            let other = 1 - i;
            if i == 1 {
                split = cycles.len();
            }
            for cycle in group {
                if !parallel {
                    let mut bounds = [f64::INFINITY, f64::NEG_INFINITY];
                    for arc in &cycle.arcs {
                        let [lo, hi] = arc_bounds(self, arc)?[axes[other]];
                        bounds = [bounds[0].min(lo), bounds[1].max(hi)];
                    }
                    let side = if bounds[0] > levels[other] {
                        true
                    } else if bounds[1] < levels[other] {
                        false
                    } else {
                        // A loose whole-arc hull may straddle the other plane.
                        // An empty common line proves that no connected contour
                        // can change side, so one isolated port suffices.
                        if common_line_empty.is_none() {
                            common_line_empty = self
                                .section_line_material(axes, levels, max_cells, max_cells)?
                                .map(|segments| segments.is_empty());
                        }
                        if common_line_empty != Some(true) {
                            return Ok(None);
                        }
                        let [lo, hi] = cycle.arcs[0].start.root.position_bounds[axes[other]];
                        if lo <= levels[other] && levels[other] <= hi {
                            return Ok(None);
                        }
                        lo > levels[other]
                    };
                    if side != above[other] {
                        continue;
                    }
                }
                cycles.push(cycle);
            }
        }
        let Some(mut out) = self.section_wall_fragments(&cuts, &cycles)? else {
            return Ok(None);
        };
        let (lower, upper) = cycles.split_at(split);
        let offset = lower.iter().map(|c| c.arcs.len()).sum();
        if self
            .attach_caps(&mut out, lower, planes[0], above[0], 0, max_cells / 2)?
            .is_none()
            || self
                .attach_caps(
                    &mut out,
                    upper,
                    planes[1],
                    above[1],
                    offset,
                    max_cells - max_cells / 2,
                )?
                .is_none()
        {
            return Ok(None);
        }
        close_shells(&mut out)?;
        Ok(Some((out, cycles, split)))
    }

    fn attach_caps(
        &self,
        out: &mut Topology,
        cycles: &[PlaneSectionCycle],
        plane: &Surface,
        above: bool,
        mut offset: usize,
        max_cells: usize,
    ) -> Result<Option<()>> {
        let p = &plane.control_points[0][0];
        let u = &plane.control_points.last().unwrap()[0];
        let v = plane.control_points[0].last().unwrap();
        let Some(axis) = (0..3).find(|&k| u[k] == p[k] && v[k] == p[k]) else {
            return Ok(None);
        };
        let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
        let arcs: Vec<Vec<Bounds>> = cycles
            .iter()
            .map(|c| c.arcs.iter().map(|a| arc_bounds(self, a)).collect())
            .collect::<Result<_>>()?;
        let ports: Vec<Vec<_>> = cycles
            .iter()
            .map(|c| {
                c.arcs
                    .iter()
                    .map(|a| a.start.root.position_bounds)
                    .collect()
            })
            .collect();
        let Some(ancestors) = loop_nesting(&ports, &arcs, j, k, max_cells) else {
            return Ok(None);
        };
        let positive = if u[j] != p[j] && v[k] != p[k] {
            (u[j] > p[j]) == (v[k] > p[k])
        } else if u[k] != p[k] && v[j] != p[j] {
            (u[k] > p[k]) != (v[j] > p[j])
        } else {
            return Ok(None);
        };
        let reversed = above == positive;
        let mut coedges = BTreeMap::new();
        for (shell, s) in out.shells.iter().enumerate() {
            for f in &s.faces {
                for c in &out.loops[out.faces[f.face].outer].coedges {
                    if let PlaneCutPcurve::Wall { arc, .. } = c.pcurve {
                        let r = !(c.reversed ^ f.reversed ^ reversed);
                        if coedges
                            .insert(
                                arc,
                                (
                                    shell,
                                    topo::Coedge::new(
                                        c.edge,
                                        r,
                                        PlaneCutPcurve::Cap { arc, reversed: r },
                                    ),
                                ),
                            )
                            .is_some()
                        {
                            return Ok(None);
                        }
                    }
                }
            }
        }
        let mut wires = Vec::new();
        for cycle in cycles {
            let mut wire = Vec::new();
            let Some(&(shell, _)) = coedges.get(&offset) else {
                return Ok(None);
            };
            for _ in &cycle.arcs {
                let Some((s, c)) = coedges.remove(&offset) else {
                    return Ok(None);
                };
                if s != shell {
                    return Ok(None);
                }
                wire.push(c);
                offset += 1;
            }
            if wire[0].reversed {
                wire.reverse()
            }
            wires.push((shell, out.loops.len()));
            out.loops.push(topo::Loop { coedges: wire });
        }
        let mut joins = vec![Vec::new(); out.shells.len()];
        for (i, &(shell, outer)) in wires.iter().enumerate() {
            if ancestors[i].len() % 2 != 0 {
                continue;
            }
            let mut holes = Vec::new();
            for (child, parents) in ancestors.iter().enumerate() {
                if parents.len() == ancestors[i].len() + 1 && parents.contains(&i) {
                    let inner = wires[child].0;
                    if shell != inner {
                        joins[shell].push(inner);
                        joins[inner].push(shell);
                    }
                    holes.push(wires[child].1);
                }
            }
            out.shells[shell].faces.push(topo::FaceUse {
                face: out.faces.len(),
                reversed,
            });
            out.faces.push(topo::Face {
                surface: plane.clone(),
                outer,
                holes,
            });
        }
        // An annular cap can join formerly disconnected wall patches.
        let mut patches: Vec<_> = std::mem::take(&mut out.shells)
            .into_iter()
            .map(Some)
            .collect();
        for i in 0..patches.len() {
            let Some(mut shell) = patches[i].take() else {
                continue;
            };
            let mut pending = vec![i];
            while let Some(id) = pending.pop() {
                for &neighbor in &joins[id] {
                    if let Some(part) = patches[neighbor].take() {
                        shell.faces.extend(part.faces);
                        pending.push(neighbor);
                    }
                }
            }
            out.shells.push(shell);
        }
        Ok(Some(()))
    }
}

fn close_shells(out: &mut Topology) -> Result<()> {
    for (i, shell) in out.shells.iter_mut().enumerate() {
        shell.closed = true;
        out.bodies.push(topo::Body {
            outer_shell: i,
            inner_shells: vec![],
        });
    }
    out.validate_topology_with_vertices(|_| Ok(()))
}

pub(super) fn loop_nesting(
    ports: &[Vec<Bounds>],
    arcs: &[Vec<Bounds>],
    j: usize,
    k: usize,
    max_cells: usize,
) -> Option<Vec<Vec<usize>>> {
    let boxes: Vec<Bounds> = arcs
        .iter()
        .map(|row| {
            let mut hull = row[0];
            for b in &row[1..] {
                for k in 0..3 {
                    hull[k][0] = hull[k][0].min(b[k][0]);
                    hull[k][1] = hull[k][1].max(b[k][1]);
                }
            }
            hull
        })
        .collect();
    let mut ancestors = vec![Vec::new(); ports.len()];
    let mut remaining = max_cells;
    for i in 0..ports.len() {
        for other in 0..i {
            let Some(rest) = remaining.checked_sub(1) else {
                return None;
            };
            remaining = rest;
            if disjoint(&boxes[i], &boxes[other]) {
                continue;
            }
            for (child, parent) in [(i, other), (other, i)] {
                let Some(rest) = remaining.checked_sub(ports[child].len() + ports[parent].len())
                else {
                    return None;
                };
                remaining = rest;
                if ports[child].iter().any(|a| disjoint(a, &boxes[parent])) {
                    continue;
                }
                let probe = &ports[child][0];
                let Some(inside) = contains(&ports[parent], &arcs[parent], probe, j, k)
                    .or_else(|| contains(&ports[parent], &arcs[parent], probe, k, j))
                else {
                    return None;
                };
                if inside {
                    ancestors[child].push(parent);
                }
            }
        }
    }
    Some(ancestors)
}
