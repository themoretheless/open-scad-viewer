//! Stitch a lateral pocket that interrupts the shared edge of the two walls.
use super::*;

impl IndependentProfileIntersection {
    pub fn two_wall_box_difference(
        &self,
        cutter: &Model,
        tolerance: f64,
    ) -> Result<Option<(ProfileBoundary, [f64; 2])>> {
        Ok(self
            .two_wall_pocket(cutter, tolerance)?
            .map(|p| (p.topology, p.volume_bounds)))
    }

    pub fn two_wall_pocket(
        &self,
        cutter: &Model,
        tolerance: f64,
    ) -> Result<Option<IndependentDeepPocket<'_>>> {
        if cutter.vertices.len() != 8 {
            return Ok(None);
        }
        cutter.validate()?;
        let lo = std::array::from_fn(|i| {
            cutter
                .vertices
                .iter()
                .map(|v| v.point[i])
                .fold(f64::INFINITY, f64::min)
        });
        let hi = std::array::from_fn(|i| {
            cutter
                .vertices
                .iter()
                .map(|v| v.point[i])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        if crate::cuboid(lo, hi)? != *cutter {
            return Ok(None);
        }
        let (ra, rb) = (self.vertical.radius, self.transverse.radius);
        let [start, end] = self.vertical.ends;
        if !(0. < lo[0]
            && lo[0] < ra
            && hi[0] >= ra
            && lo[1] <= -rb
            && hi[1] >= rb
            && start < lo[2]
            && hi[2] < end)
        {
            return Ok(None);
        }
        let [c, s] = &self.axis;
        let x = q(lo[0]);
        let right = q(ra);
        // All of the affected B arc is on
        // its negative-normal shore, clear of the ends of the extrusion.
        if c * q(hi[2]) - s * &x >= Q::zero()
            || c * &x + s * q(lo[2]) <= q(self.transverse.ends[0])
            || c * &right + s * q(hi[2]) >= q(self.transverse.ends[1])
        {
            return Ok(None);
        }
        let Some(stock) = self.axial_stations([lo[2], hi[2]]) else {
            return Ok(None);
        };
        let Some(ports) = super::super::independent_ports::simple_cap_ports(
            &stock,
            &self.sources[1],
        )?
        else {
            return Ok(None);
        };
        let mut t = self.topology.clone();
        let y_back = extent(&right, &q(self.vertical.weight), &x);
        let outward = super::super::independent_ports::outward;
        let mut coincident = None;
        let cross = if y_back[0] > q(rb) {
            None
        } else {
            if y_back[1] >= q(rb) {
                return Ok(None);
            }
            // At fixed x the two vertical-wall generators have constant |y|.
            // The negative shore on B gives exactly one z per generator.
            let normal = std::array::from_fn::<_, 2, _>(|i| {
                extent(&q(rb), &q(self.transverse.weight), &y_back[1 - i])[i].clone()
            });
            let height = std::array::from_fn(|i| (s * &x - &normal[1 - i]) / c);
            for level in [lo[2], hi[2]] {
                let h = q(level);
                if height[0] <= h
                    && h <= height[1]
                    && super::super::independent_ports::same_ordinate(
                        &right,
                        &q(self.vertical.weight),
                        &x,
                        &q(rb),
                        &q(self.transverse.weight),
                        &(s * &x - c * &h),
                    )
                {
                    coincident = Some(level);
                }
            }
            if coincident.is_none() && (height[0] <= q(lo[2]) || height[1] >= q(hi[2])) {
                return Ok(None);
            }
            Some((
                outward(&y_back)?,
                coincident.map(|z| [z; 2]).unwrap_or(outward(&height)?),
            ))
        };
        let mut previous = self.topology.vertices[1].point[1][1];
        for (points, z) in ports.iter().zip([lo[2], hi[2]]) {
            let [negative, positive] = points.as_slice() else {
                return Ok(None);
            };
            if coincident == Some(z) {
                if [negative, positive]
                    .iter()
                    .any(|p| p[0][0] > lo[0] || p[0][1] < lo[0])
                    || positive[1][0] <= previous
                    || negative[1][1] >= 0.
                {
                    return Ok(None);
                }
                let y = outward(&y_back)?;
                for _ in 0..2 {
                    for span in [[-y[1], -y[0]], y] {
                        t.vertices.push(Vertex {
                            point: [[lo[0]; 2], span, [z; 2]],
                        });
                    }
                }
                previous = y[1];
                continue;
            }
            if z == hi[2] {
                if let Some((y, z_cross)) = cross {
                    if [negative, positive].iter().any(|p| p[0][1] >= lo[0])
                        || (coincident != Some(lo[2]) && y[0] <= previous)
                        || positive[1][0] <= y[1]
                    {
                        return Ok(None);
                    }
                    for level in [[z; 2], z_cross] {
                        for span in [[-y[1], -y[0]], y] {
                            t.vertices.push(Vertex {
                                point: [[lo[0]; 2], span, level],
                            });
                        }
                    }
                    continue;
                }
            }
            if positive[0][0] <= lo[0]
                || negative[0][0] <= lo[0]
                || negative[1][1] >= 0.
                || positive[1][0] <= previous
            {
                return Ok(None);
            }
            previous = positive[1][1];
            t.vertices
                .extend([negative, positive].map(|p| Vertex { point: *p }));
            let n = (c * q(z) - s * &x).abs();
            if n >= q(rb) {
                return Ok(None);
            }
            let y = extent(&q(rb), &q(self.transverse.weight), &n);
            let yp = super::super::independent_ports::outward(&y)?;
            for span in [[-yp[1], -yp[0]], yp] {
                t.vertices.push(Vertex {
                    point: [[lo[0]; 2], span, [z; 2]],
                });
            }
        }
        t.edges.truncate(2);
        let mut edges = [
            ([0, 2], "deep:lower-negative-wall-edge"),
            ([6, 7], "deep:upper-wall-edge"),
            ([3, 1], "deep:lower-positive-wall-edge"),
            ([2, 3], "deep:lower-first-arc"),
            ([6, 7], "deep:upper-first-arc"),
            ([4, 2], "deep:lower-negative-second-arc"),
            ([3, 5], "deep:lower-positive-second-arc"),
            ([8, 6], "deep:upper-negative-second-arc"),
            ([7, 9], "deep:upper-positive-second-arc"),
            ([4, 5], "deep:lower-back-chord"),
            ([8, 9], "deep:upper-back-chord"),
            ([4, 8], "deep:negative-back-arc"),
            ([5, 9], "deep:positive-back-arc"),
        ];
        if cross.is_some() {
            edges[1].0 = [8, 9];
            edges[7].1 = "deep:negative-back-generator";
            edges[8].1 = "deep:positive-back-generator";
            edges[10].0 = [6, 7];
        }
        for (vertices, curve) in edges {
            t.edges.push(Edge {
                vertices,
                curve,
                degenerate: false,
            });
        }
        let wall_a = t.faces[1].surface.clone();
        let wall_b = t.faces[2].surface.clone();
        let rev_a = t.shells[0].faces[1].reversed;
        let rev_b = t.shells[0].faces[2].reversed;
        t.faces.truncate(1);
        t.loops.truncate(1);
        t.shells[0].faces.truncate(1);
        let mut faces = [
            (&wall_a, rev_a, &[1_i32, -5, -6, -3][..]),
            (&wall_a, rev_a, &[7, -4][..]),
            (&wall_b, rev_b, &[3, -8, 14, 10, 4, 11, -15, -9, 5, -2][..]),
            (&cutter.faces[0].surface, true, &[8, 6, 9, -12][..]),
            (&cutter.faces[1].surface, true, &[-11, -7, -10, 13][..]),
            (&cutter.faces[5].surface, true, &[12, 15, -13, -14][..]),
        ];
        if cross.is_some() {
            faces[1].2 = &[10, 7, 11, -4];
            faces[2].2 = &[3, -8, 14, 4, -15, -9, 5, -2];
            faces[4].2 = &[-7, 13];
            faces[5].2 = &[12, 15, -11, -13, -10, -14];
        }
        for (surface, reversed, walk) in faces {
            let mut coedges: Vec<_> = walk
                .iter()
                .map(|&n| {
                    let i = n.unsigned_abs() as usize - 1;
                    Coedge::new(i, (n < 0) ^ reversed, i)
                })
                .collect();
            if reversed {
                coedges.reverse();
            }
            t.shells[0].faces.push(FaceUse {
                face: t.faces.len(),
                reversed,
            });
            t.faces.push(Face {
                surface: surface.clone(),
                outer: t.loops.len(),
                holes: vec![],
            });
            t.loops.push(Loop { coedges });
        }
        if let Some(z) = coincident {
            // Merge only vertices proven identical by the exact conic test.
            let map = if z == lo[2] {
                [0, 1, 2, 3, 2, 3, 4, 5, 2, 3]
            } else {
                [0, 1, 2, 3, 4, 5, 6, 7, 6, 7]
            };
            let mut vertices = Vec::new();
            for (v, i) in t.vertices.iter().zip(map) {
                if i == vertices.len() {
                    vertices.push(v.clone());
                }
            }
            t.vertices = vertices;
            let mut remap = Vec::new();
            let mut kept = 0;
            t.edges.retain_mut(|e| {
                e.vertices = e.vertices.map(|v| map[v]);
                if e.vertices[0] == e.vertices[1] {
                    remap.push(None);
                    false
                } else {
                    remap.push(Some(kept));
                    kept += 1;
                    true
                }
            });
            for ring in &mut t.loops {
                ring.coedges.retain_mut(|c| {
                    if let Some(id) = remap[c.edge] {
                        c.edge = id;
                        c.pcurve = id;
                        true
                    } else {
                        false
                    }
                });
            }
        }
        t.validate_topology_with_vertices(|_| Ok(()))?;
        let Some(removed) = independent_box_intersection_volume(
            &self.sources[0],
            &self.sources[1],
            lo,
            hi,
            tolerance / 3.,
        )?
        else {
            return Ok(None);
        };
        let common = if self.volume_bounds[1] - self.volume_bounds[0] <= tolerance / 3. {
            self.volume_bounds
        } else {
            independent_profile_intersection_volume(
                &self.sources[0],
                &self.sources[1],
                tolerance / 3.,
            )?
            .ok_or_else(|| unproved("Missing common volume"))?
        };
        let result = [
            (common[0] - removed[1]).next_down(),
            (common[1] - removed[0]).next_up(),
        ];
        if removed[0] <= 0. || result[0] <= 0. || (result[1] - result[0]).next_up() > tolerance {
            return Err(unproved("Deep pocket volume not qualified"));
        }
        Ok(Some(IndependentDeepPocket {
            source: self,
            topology: t,
            volume_bounds: result,
        }))
    }
}

pub struct IndependentDeepPocket<'a> {
    source: &'a IndependentProfileIntersection,
    pub topology: ProfileBoundary,
    pub volume_bounds: [f64; 2],
}

impl IndependentDeepPocket<'_> {
    pub fn edge_point_bounds(&self, id: usize, t: f64) -> Result<[[f64; 2]; 3]> {
        if !(0.0..=1.0).contains(&t) {
            return Err(unproved("Invalid deep pocket curve parameter"));
        }
        if id < 2 {
            return self.source.edge_point_bounds(id, t);
        }
        let edge = self
            .topology
            .edges
            .get(id)
            .ok_or_else(|| unproved("Unknown deep pocket edge"))?;
        let [a, b] = edge.vertices.map(|v| self.topology.vertices[v].point);
        if t == 0. {
            return Ok(a);
        }
        if t == 1. {
            return Ok(b);
        }
        if edge.curve == "deep:upper-wall-edge" {
            return self.source.edge_interior(2, t, b[1].map(q));
        }
        let u = q(t);
        let mut point: [[Q; 2]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|j| q(a[i][j]) * (q(1.) - &u) + q(b[i][j]) * &u)
        });
        let width = |p: &Profile, span: &[Q; 2]| {
            let nearest = if span[0] <= Q::zero() && span[1] >= Q::zero() {
                Q::zero()
            } else {
                span[0].abs().min(span[1].abs())
            };
            let farthest = span[0].abs().max(span[1].abs());
            [
                extent(&q(p.radius), &q(p.weight), &farthest)[0].clone(),
                extent(&q(p.radius), &q(p.weight), &nearest)[1].clone(),
            ]
        };
        let [c, s] = &self.source.axis;
        match edge.curve {
            "deep:lower-negative-wall-edge" | "deep:lower-positive-wall-edge" => {
                let x = width(&self.source.vertical, &point[1]);
                let n = width(&self.source.transverse, &point[1]);
                point[2] = std::array::from_fn(|i| (s * &x[i] - &n[1 - i]) / c);
                point[0] = x;
            }
            "deep:lower-first-arc" | "deep:upper-first-arc" => {
                point[0] = width(&self.source.vertical, &point[1])
            }
            "deep:negative-back-arc"
            | "deep:positive-back-arc"
            | "deep:lower-negative-second-arc"
            | "deep:lower-positive-second-arc"
            | "deep:upper-negative-second-arc"
            | "deep:upper-positive-second-arc" => {
                let n = std::array::from_fn(|i| c * &point[2][i] - s * &point[0][1 - i]);
                let y = width(&self.source.transverse, &n);
                point[1] = if a[1][1] < 0. {
                    [-y[1].clone(), -y[0].clone()]
                } else {
                    y
                };
            }
            "deep:negative-back-generator"
            | "deep:positive-back-generator"
            | "deep:lower-back-chord"
            | "deep:upper-back-chord" => {}
            _ => return Err(unproved("Unknown deep pocket curve")),
        }
        let outward = super::super::independent_ports::outward;
        Ok([
            outward(&point[0])?,
            outward(&point[1])?,
            outward(&point[2])?,
        ])
    }
}
