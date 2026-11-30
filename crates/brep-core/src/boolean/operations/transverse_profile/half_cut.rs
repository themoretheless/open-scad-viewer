//! Cut the retained profile boundary at its common reflection plane.
use super::*;
use std::collections::BTreeMap;

impl TransverseProfileSolid {
    fn section_port(&self, curve: &str, level: f64) -> Result<[[f64; 2]; 3]> {
        let a = &self.vertical;
        let b = &self.transverse;
        let width = |p: &Profile| -> Result<[f64; 2]> {
            if level == 0. {
                return Ok([p.radius; 2]);
            }
            let [l, h] = extent(&q(p.radius), &q(p.weight), &q(level.abs()));
            Ok([
                l.to_f64()
                    .ok_or_else(|| unproved("Invalid section extent"))?
                    .next_down(),
                h.to_f64()
                    .ok_or_else(|| unproved("Invalid section extent"))?
                    .next_up(),
            ])
        };
        let x = width(a)?;
        let z = width(b)?;
        let neg = |p: [f64; 2]| [-p[1], -p[0]];
        let (x, z) = match curve {
            "wall-cap:+x" => (x, [a.ends[0]; 2]),
            "wall-cap:-x" => (neg(x), [a.ends[0]; 2]),
            "wall-roof:+x" => (x, z),
            "wall-roof:-x" => (neg(x), z),
            "top-rim:+x" => (x, [a.ends[1]; 2]),
            "top-rim:-x" => (neg(x), [a.ends[1]; 2]),
            "right-end:upper" => ([b.ends[1]; 2], z),
            "right-end:lower" => ([b.ends[1]; 2], neg(z)),
            "left-end:upper" => ([b.ends[0]; 2], z),
            "left-end:lower" => ([b.ends[0]; 2], neg(z)),
            _ => return Err(unproved("Unresolved profile rim at section plane")),
        };
        Ok([x, [level; 2], z])
    }

    pub fn subtract_symmetry_box(
        &self,
        material: ProfileMaterial,
        cutter: &Model,
        tolerance: f64,
    ) -> Result<Option<ProfileMaterialBody>> {
        if cutter.vertices.len() != 8 {
            return Ok(None);
        }
        let mut lo = std::array::from_fn(|i| {
            cutter
                .vertices
                .iter()
                .map(|v| v.point[i])
                .fold(f64::INFINITY, f64::min)
        });
        let mut hi = std::array::from_fn(|i| {
            cutter
                .vertices
                .iter()
                .map(|v| v.point[i])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        let mut slope = 0.;
        if crate::cuboid(lo, hi)? != *cutter {
            // Test the shear proposed by the lower edges of the two x ends.
            let bottom = |x| {
                cutter
                    .vertices
                    .iter()
                    .filter(|v| v.point[0] == x)
                    .map(|v| v.point[1])
                    .fold(f64::INFINITY, f64::min)
            };
            slope = (bottom(hi[0]) - bottom(lo[0])) / (hi[0] - lo[0]);
            if !slope.is_finite()
                || slope == 0.
                || self.transverse.ends[0] != -self.transverse.ends[1]
            {
                return Ok(None);
            }
            let ordinates: Vec<_> = cutter
                .vertices
                .iter()
                .map(|v| q(v.point[1]) - q(slope) * q(v.point[0]))
                .collect();
            if ordinates.iter().min() != Some(&q(0.)) {
                return Ok(None);
            }
            lo[1] = 0.;
            hi[1] = ordinates
                .iter()
                .max()
                .unwrap()
                .to_f64()
                .ok_or_else(|| unproved("Box shear overflow"))?;
            let map = [
                [1., 0., 0., 0.],
                [slope, 1., 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ];
            if crate::transform::affine(&crate::cuboid(lo, hi)?, map)? != *cutter {
                return Ok(None);
            }
        }
        let excursion = (slope.abs() * lo[0].abs().max(hi[0].abs())).next_up();
        let r = self.vertical.radius.max(self.transverse.radius);
        if lo[0] >= self.transverse.ends[0].min(-r)
            || hi[0] <= self.transverse.ends[1].max(r)
            || lo[2] >= self.vertical.ends[0].min(-r)
            || hi[2] <= self.vertical.ends[1].max(r)
            || self.topology.vertices.iter().any(|v| {
                let y = v.point[1];
                y[0] <= (lo[1].abs() + excursion).next_up()
                    && y[1] >= -(lo[1].abs() + excursion).next_up()
            })
            || hi[1] <= (r + excursion).next_up()
        {
            return Ok(None);
        }
        let cap = cutter
            .faces
            .iter()
            .find(|f| {
                f.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| q(p[1]) == q(lo[1]) + q(slope) * q(p[0]))
            })
            .ok_or_else(|| unproved("Missing cutter plane"))?;
        let mut selected = self.select_material(material, tolerance)?;
        let input = &selected.topology;
        let mut out = input.clone();
        out.edges.clear();
        out.vertices.clear();
        out.faces.clear();
        out.loops.clear();
        out.shells.clear();
        out.bodies.clear();
        let mut vertices = BTreeMap::new();
        let mut edges = BTreeMap::new();
        for shell in &input.shells {
            let mut faces = Vec::new();
            let mut cap_links = BTreeMap::new();
            for face_use in &shell.faces {
                let face = &input.faces[face_use.face];
                let mut walk = Vec::new();
                for c in &input.loops[face.outer].coedges {
                    let edge = &input.edges[c.edge];
                    let points = edge.vertices.map(|v| input.vertices[v].point);
                    if points.iter().any(|p| p[1][0] <= lo[1] && p[1][1] >= lo[1]) {
                        return Err(unproved("Ambiguous plane endpoint"));
                    }
                    let keep = points.map(|p| p[1][1] < lo[1]);
                    if keep == [false, false] {
                        continue;
                    }
                    let mut ends = [0; 2];
                    for i in 0..2 {
                        let (key, p) = if keep[i] {
                            ((false, edge.vertices[i]), points[i])
                        } else {
                            (
                                (true, c.edge),
                                if slope == 0. {
                                    self.section_port(edge.curve, lo[1])?
                                } else {
                                    self.inclined_port(edge.curve, slope)?
                                },
                            )
                        };
                        ends[i] = *vertices.entry(key).or_insert_with(|| {
                            out.vertices.push(Vertex { point: p });
                            out.vertices.len() - 1
                        });
                    }
                    let id = *edges.entry(c.edge).or_insert_with(|| {
                        out.edges.push(Edge {
                            curve: edge.curve,
                            vertices: ends,
                            degenerate: false,
                        });
                        out.edges.len() - 1
                    });
                    if c.reversed {
                        ends.reverse()
                    }
                    walk.push((Coedge::new(id, c.reversed, id), ends));
                }
                if walk.is_empty() {
                    continue;
                }
                let mut coedges = Vec::new();
                for (i, (c, ends)) in walk.iter().enumerate() {
                    coedges.push(c.clone());
                    let next = walk[(i + 1) % walk.len()].1[0];
                    if ends[1] != next {
                        let id = out.edges.len();
                        out.edges.push(Edge {
                            vertices: [ends[1], next],
                            curve: "symmetry-plane:section",
                            degenerate: false,
                        });
                        coedges.push(Coedge::new(id, false, id));
                        let reversed = !face_use.reversed;
                        let (start, end) = if reversed {
                            (next, ends[1])
                        } else {
                            (ends[1], next)
                        };
                        if cap_links.insert(start, (end, id, reversed)).is_some() {
                            return Err(unproved("Branching cap section"));
                        }
                    }
                }
                faces.push(FaceUse {
                    face: out.faces.len(),
                    reversed: face_use.reversed,
                });
                out.faces.push(Face {
                    surface: face.surface.clone(),
                    outer: out.loops.len(),
                    holes: vec![],
                });
                out.loops.push(Loop { coedges });
            }
            let Some((&start, _)) = cap_links.first_key_value() else {
                return Err(unproved("Missing symmetry section"));
            };
            let mut current = start;
            let mut coedges = Vec::new();
            loop {
                let (end, id, reversed) = cap_links
                    .remove(&current)
                    .ok_or_else(|| unproved("Open symmetry section"))?;
                coedges.push(Coedge::new(id, reversed, id));
                current = end;
                if current == start {
                    break;
                }
            }
            if !cap_links.is_empty() {
                return Err(unproved("Multiple cap boundaries per component"));
            }
            // Cutter's lower face points out of the removed box. The remaining
            // solid uses its opposite orientation.
            let cutter_id = cutter
                .faces
                .iter()
                .position(|f| std::ptr::eq(f, cap))
                .unwrap();
            let reversed = !cutter.shells[0]
                .faces
                .iter()
                .find(|u| u.face == cutter_id)
                .unwrap()
                .reversed;
            if reversed {
                coedges.reverse();
                for c in &mut coedges {
                    c.reversed = !c.reversed;
                }
            }
            faces.push(FaceUse {
                face: out.faces.len(),
                reversed,
            });
            out.faces.push(Face {
                surface: cap.surface.clone(),
                outer: out.loops.len(),
                holes: vec![],
            });
            out.loops.push(Loop { coedges });
            out.bodies.push(Body {
                outer_shell: out.shells.len(),
                inner_shells: vec![],
            });
            out.shells.push(Shell {
                faces,
                closed: true,
            });
        }
        if !out.bodies.is_empty() {
            out.validate_topology_with_vertices(|_| Ok(()))?;
        }
        selected.topology = out;
        selected.volume_bounds = selected.volume_bounds.map(|v| v * 0.5);
        if lo[1] != 0. && material.bits() != 0 {
            let slab = self.slice_volume(material, lo[1], tolerance / 4.)?;
            let [low, high] = selected.volume_bounds;
            selected.volume_bounds = if lo[1] > 0. {
                [(low + slab[0]).next_down(), (high + slab[1]).next_up()]
            } else {
                [(low - slab[1]).next_down(), (high - slab[0]).next_up()]
            };
            let [l, h] = selected.volume_bounds;
            if l <= 0. || (h - l).next_up() > tolerance {
                return Err(unproved("Section volume outside tolerance"));
            }
        }
        Ok(Some(selected))
    }
}
