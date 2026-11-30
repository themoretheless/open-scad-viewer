//! Material patches of the two-port intersection and its complementary cells.
use super::*;
use std::collections::BTreeMap;

impl IndependentProfileIntersection {
    pub fn select_material(
        &self,
        material: ProfileMaterial,
        tolerance: f64,
    ) -> Result<ProfileMaterialBody> {
        let volume_bounds = super::super::material::selected_volume(
            &self.vertical,
            &self.transverse,
            self.volume_bounds,
            material,
            tolerance,
            |t| {
                independent_profile_intersection_volume(&self.sources[0], &self.sources[1], t)?
                    .ok_or_else(|| unproved("Cannot refine common material"))
            },
        )?;
        if material == ProfileMaterial::COMMON {
            return Ok(ProfileMaterialBody {
                material,
                volume_bounds,
                topology: self.topology.clone(),
            });
        }
        let mut topology = ProfileBoundary {
            tolerance_mm: self.topology.tolerance_mm,
            vertices: vec![],
            edges: vec![],
            faces: vec![],
            loops: vec![],
            shells: vec![],
            bodies: vec![],
        };
        let mask = material.bits();
        if mask == 3 {
            self.append_cell(1, &mut topology)?;
            self.append_cell(2, &mut topology)?;
        } else if mask != 0 {
            self.append_cell(mask, &mut topology)?;
        }
        if mask != 0 {
            topology.validate_topology_with_vertices(|_| Ok(()))?;
        }
        Ok(ProfileMaterialBody {
            material,
            topology,
            volume_bounds,
        })
    }
    fn append_cell(&self, mask: u8, out: &mut ProfileBoundary) -> Result<()> {
        let [a, b] = &self.sources;
        let pa = &self.vertical;
        let pb = &self.transverse;
        let [c, s] = &self.axis;
        let point = |p: [Q; 3]| -> Result<[[f64; 2]; 3]> {
            let mut v = [[0.; 2]; 3];
            for (i, x) in p.into_iter().enumerate() {
                v[i] = super::super::independent_ports::outward(&[x.clone(), x])?;
            }
            Ok(v)
        };
        let mut points: Vec<_> = self.topology.vertices.iter().map(|p| p.point).collect();
        // A's seam lies on its negative-x generator, clear of the common patch.
        for z in pa.ends {
            points.push(point([-q(pa.radius), q(0.), q(z)])?)
        }
        // B's negative-normal generator lies below A's lower cap throughout A.
        for u in pb.ends {
            points.push(point([
                c * q(u) + s * q(pb.radius),
                q(0.),
                s * q(u) - c * q(pb.radius),
            ])?)
        }
        let edges = [
            ([0, 1], self.topology.edges[0].curve),
            ([0, 1], self.topology.edges[1].curve),
            ([0, 1], self.topology.edges[2].curve),
            ([1, 2], "independent:first-lower-rim:positive-y"),
            ([2, 0], "independent:first-lower-rim:negative-y"),
            ([2, 3], "independent:first-seam"),
            ([3, 3], "independent:first-upper-rim"),
            ([4, 4], "independent:second-lower-rim"),
            ([4, 5], "independent:second-seam"),
            ([5, 5], "independent:second-upper-rim"),
        ];
        let mut vertices = BTreeMap::new();
        let mut ids = BTreeMap::new();
        let mut faces = Vec::new();
        let mut patch =
            |source: &Model, id: usize, inside: u8, outside: u8, wires: &[&[i32]]| -> Result<()> {
                let keep = mask & inside != 0;
                if keep == (mask & outside != 0) {
                    return Ok(());
                }
                let rev = source.shells[0]
                    .faces
                    .iter()
                    .find(|u| u.face == id)
                    .ok_or_else(|| unproved("Missing cylinder face use"))?
                    .reversed;
                let outer = out.loops.len();
                for wire in wires {
                    let mut coedges = Vec::new();
                    for &signed in *wire {
                        let index = signed.unsigned_abs() as usize - 1;
                        let edge = *ids.entry(index).or_insert_with(|| {
                            let (ends, curve) = edges[index];
                            let ends = ends.map(|v| {
                                *vertices.entry(v).or_insert_with(|| {
                                    out.vertices.push(Vertex { point: points[v] });
                                    out.vertices.len() - 1
                                })
                            });
                            out.edges.push(Edge {
                                vertices: ends,
                                curve,
                                degenerate: false,
                            });
                            out.edges.len() - 1
                        });
                        coedges.push(Coedge::new(edge, (signed < 0) ^ rev, edge));
                    }
                    if rev {
                        coedges.reverse()
                    }
                    out.loops.push(Loop { coedges });
                }
                faces.push(FaceUse {
                    face: out.faces.len(),
                    reversed: rev ^ !keep,
                });
                out.faces.push(Face {
                    outer,
                    holes: (outer + 1..out.loops.len()).collect(),
                    surface: source.faces[id].surface.clone(),
                });
                Ok(())
            };
        let far = |p: &Profile| (0..3).find(|&i| i != p.cap && i != p.wall).unwrap();
        patch(a, pa.cap, 4, 2, &[&[-1, 2]])?;
        patch(a, pa.wall, 4, 2, &[&[1, -3]])?;
        patch(b, pb.wall, 4, 1, &[&[3, -2]])?;
        patch(a, pa.cap, 1, 0, &[&[-5, -4, -2]])?;
        patch(a, pa.wall, 1, 0, &[&[3, 4, 6, -7, -6, 5]])?;
        patch(a, far(pa), 1, 0, &[&[7]])?;
        patch(b, pb.wall, 2, 0, &[&[8, 9, -10, -9], &[2, -3]])?;
        patch(b, pb.cap, 2, 0, &[&[-8]])?;
        patch(b, far(pb), 2, 0, &[&[10]])?;
        out.bodies.push(Body {
            outer_shell: out.shells.len(),
            inner_shells: vec![],
        });
        out.shells.push(Shell {
            closed: true,
            faces,
        });
        Ok(())
    }
}

impl IndependentProfileIntersection {
    /// Evaluate a retained material edge in its stored world-curve direction.
    pub fn material_curve_bounds(&self, curve: &str, clock: f64) -> Result<[[f64; 2]; 3]> {
        if let Some(id) = self.topology.edges.iter().position(|e| e.curve == curve) {
            return self.edge_point_bounds(id, clock);
        }
        if !(0.0..=1.0).contains(&clock) {
            return Err(unproved("Invalid profile rim clock"));
        }
        let t = q(clock);
        let fixed = |x: Q| [x.clone(), x];
        let neg = |a: [Q; 2]| [-a[1].clone(), -a[0].clone()];
        let lerp = |a: Q, b: Q, t: &Q| a * (q(1.) - t) + b * t;
        let width = |p: &Profile, y: &[Q; 2]| {
            let min = y[0].abs().min(y[1].abs());
            let max = y[0].abs().max(y[1].abs());
            [
                extent(&q(p.radius), &q(p.weight), &max)[0].clone(),
                extent(&q(p.radius), &q(p.weight), &min)[1].clone(),
            ]
        };
        // Walk the rational disk rim once counterclockwise from (+r,0).
        let rim = |p: &Profile| {
            let quarter = (4. * clock).floor().min(3.) as usize;
            let f = &t * q(4.) - q(quarter as f64);
            let y = fixed(q(p.radius) * if quarter % 2 == 0 { f } else { q(1.) - f });
            let x = width(p, &y);
            (
                if quarter == 1 || quarter == 2 {
                    neg(x)
                } else {
                    x
                },
                if quarter >= 2 { neg(y) } else { y },
            )
        };
        let pa = &self.vertical;
        let pb = &self.transverse;
        let p = match curve {
            "independent:first-upper-rim" => {
                let (x, y) = rim(pa);
                [neg(x), neg(y), fixed(q(pa.ends[1]))]
            }
            "independent:first-seam" => [
                fixed(q(-pa.radius)),
                fixed(q(0.)),
                fixed(lerp(q(pa.ends[0]), q(pa.ends[1]), &t)),
            ],
            "independent:first-lower-rim:positive-y" | "independent:first-lower-rim:negative-y" => {
                let reflected = curve.ends_with("negative-y");
                let f = if reflected { q(1.) - &t } else { t.clone() };
                let port = self.topology.vertices[1].point[1].map(q);
                let y = if f <= q(0.5) {
                    port.map(|p| lerp(p, q(pa.radius), &(&f * q(2.))))
                } else {
                    fixed(q(pa.radius) * (q(2.) - &f * q(2.)))
                };
                let x = width(pa, &y);
                [
                    if f > q(0.5) { neg(x) } else { x },
                    if reflected { neg(y) } else { y },
                    fixed(q(pa.ends[0])),
                ]
            }
            "independent:second-seam"
            | "independent:second-lower-rim"
            | "independent:second-upper-rim" => {
                let (u, n, y) = if curve.ends_with("seam") {
                    (
                        lerp(q(pb.ends[0]), q(pb.ends[1]), &t),
                        fixed(q(-pb.radius)),
                        fixed(q(0.)),
                    )
                } else {
                    let (x, y) = rim(pb);
                    (
                        q(pb.ends[usize::from(curve.ends_with("upper-rim"))]),
                        neg(x),
                        y,
                    )
                };
                let [c, s] = &self.axis;
                [
                    std::array::from_fn(|i| c * &u - s * &n[1 - i]),
                    y,
                    std::array::from_fn(|i| s * &u + c * &n[i]),
                ]
            }
            _ => return Err(unproved("Unknown independent material curve")),
        };
        let mut out = [[0.; 2]; 3];
        for (i, v) in p.into_iter().enumerate() {
            out[i] = super::super::independent_ports::outward(&v)?
        }
        Ok(out)
    }
}

impl IndependentProfileIntersection {
    /// A full-width axial box acts only on A's end planes. For material
    /// contained in A, clipping A before selecting cells is exactly equivalent.
    pub fn clip_axial_box(
        &self,
        material: ProfileMaterial,
        cutter: &Model,
        operation: &str,
        tolerance: f64,
    ) -> Result<Option<(Model, ProfileMaterialBody)>> {
        if material.bits() & !ProfileMaterial::VERTICAL.bits() != 0 {
            return Ok(None);
        }
        let Some([lo, hi]) = self.full_width_stations(cutter)? else {
            return Ok(None);
        };
        let profile = &self.vertical;
        let [start, end] = profile.ends;
        let stations = match operation {
            "intersection" => [start.max(lo), end.min(hi)],
            "difference" if lo <= start && hi > start => [hi, end],
            "difference" if hi >= end && lo < end => [start, lo],
            "difference" if lo >= end || hi <= start => [start, end],
            _ => return Ok(None),
        };
        if stations[0] >= stations[1] {
            return Ok(Some((
                self.sources[0].clone(),
                self.select_material(ProfileMaterial::from_bits(0)?, tolerance)?,
            )));
        }
        if stations == profile.ends {
            return Ok(Some((
                self.sources[0].clone(),
                self.select_material(material, tolerance)?,
            )));
        }
        let Some(shortened) = self.axial_stations(stations) else {
            return Ok(None);
        };
        let Some(next) =
            intersect_independent_profiles(&shortened, &self.sources[1], tolerance / 4.)?
        else {
            return Ok(None);
        };
        Ok(Some((
            shortened,
            next.select_material(material, tolerance)?,
        )))
    }
    fn full_width_stations(&self, cutter: &Model) -> Result<Option<[f64; 2]>> {
        full_width_stations(cutter,self.vertical.radius)
    }
    pub(super) fn axial_stations(&self,stations:[f64;2])->Option<Model> {
        axial_stations(&self.sources[0],self.vertical.ends,stations)
    }
}

pub(in super::super) fn full_width_stations(
    cutter: &Model,
    radius: f64,
) -> Result<Option<[f64; 2]>> {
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

    if crate::cuboid(lo, hi)? != *cutter || (0..2).any(|i| lo[i] > -radius || hi[i] < radius) {
        return Ok(None);
    }
    Ok(Some([lo[2], hi[2]]))
}
pub(in super::super) fn axial_stations(
    source: &Model,
    ends: [f64; 2],
    stations: [f64; 2],
) -> Option<Model> {
    let [start, end] = ends;
    let mut shortened = source.clone();
    let topology = &mut *shortened;
    // The qualified linear extrusion has two axial control stations.
    // Assign exact heights to every carrier, edge and vertex together.
    for p in topology
        .vertices
        .iter_mut()
        .map(|v| v.point.as_mut_slice())
        .chain(
            topology
                .edges
                .iter_mut()
                .flat_map(|e| e.curve.control_points.iter_mut().map(Vec::as_mut_slice)),
        )
        .chain(topology.faces.iter_mut().flat_map(|f| {
            f.surface
                .control_points
                .iter_mut()
                .flatten()
                .map(Vec::as_mut_slice)
        }))
    {
        if p[2] == start {
            p[2] = stations[0]
        } else if p[2] == end {
            p[2] = stations[1]
        } else {
            return None;
        }
    }
    Some(shortened)
}

/// The component bounds follow the order of the returned bodies (upper, lower).
pub struct IndependentAxialSplit<'a> {
    original: &'a IndependentProfileIntersection,
    at_cut: IndependentProfileIntersection,
    above: IndependentProfileIntersection,
    pub topology: ProfileBoundary,
    pub volume_bounds: [f64; 2],
    pub component_bounds: [[f64; 2]; 2],
}
impl IndependentProfileIntersection {
    fn append_axial_layer(
        &self,
        topology: &mut ProfileBoundary,
        lower: &Model,
        at_cut: &Self,
    ) -> Result<()> {
        let v = topology.vertices.len();
        topology.vertices.extend(
            self.topology
                .vertices
                .iter()
                .chain(&at_cut.topology.vertices)
                .cloned(),
        );
        let e = topology.edges.len();
        for (ends, curve) in [
            ([0, 1], self.topology.edges[0].curve),
            ([0, 1], self.topology.edges[1].curve),
            ([2, 3], "independent:layer-top-first-rim"),
            ([2, 3], "independent:layer-top-second-rim"),
            ([0, 2], "independent:layer-wall-wall:negative-y"),
            ([1, 3], "independent:layer-wall-wall:positive-y"),
        ] {
            topology.edges.push(Edge {
                vertices: ends.map(|id| v + id),
                curve,
                degenerate: false,
            })
        }
        let top = (0..3)
            .find(|&i| i != self.vertical.cap && i != self.vertical.wall)
            .unwrap();
        let mut faces = Vec::new();
        for (source, id, walk) in [
            (lower, self.vertical.cap, &[-1_i32, 2][..]),
            (lower, top, &[3, -4][..]),
            (lower, self.vertical.wall, &[1, 6, -3, -5][..]),
            (&self.sources[1], self.transverse.wall, &[-2, 5, 4, -6][..]),
        ] {
            let reversed = source.shells[0]
                .faces
                .iter()
                .find(|u| u.face == id)
                .ok_or_else(|| unproved("Missing layer carrier"))?
                .reversed;
            let mut coedges = walk
                .iter()
                .map(|&n| {
                    let i = e + n.unsigned_abs() as usize - 1;
                    Coedge::new(i, (n < 0) ^ reversed, i)
                })
                .collect::<Vec<_>>();
            if reversed {
                coedges.reverse()
            }
            faces.push(FaceUse {
                face: topology.faces.len(),
                reversed,
            });
            topology.faces.push(Face {
                surface: source.faces[id].surface.clone(),
                outer: topology.loops.len(),
                holes: vec![],
            });
            topology.loops.push(Loop { coedges });
        }
        topology.bodies.push(Body {
            outer_shell: topology.shells.len(),
            inner_shells: vec![],
        });
        topology.shells.push(Shell {
            closed: true,
            faces,
        });
        Ok(())
    }

    /// Assemble the retained components above and between independent axial gaps.
    /// Component order is the upper tail followed by bounded layers from bottom to top.
    pub fn split_common_axial_boxes(
        &self,
        cutters: &[Model],
        tolerance: f64,
    ) -> Result<Option<(ProfileBoundary, Vec<[f64; 2]>, [f64; 2])>> {
        if cutters.is_empty() || !tolerance.is_finite() || tolerance <= 0. {
            return Ok(None);
        }
        let mut gaps = Vec::with_capacity(cutters.len());
        for cutter in cutters {
            let Some(stations) = self.full_width_stations(cutter)? else {
                return Ok(None);
            };
            gaps.push(stations);
        }
        gaps.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut merged: Vec<[f64; 2]> = Vec::new();
        for gap in gaps {
            if let Some(last) = merged.last_mut() {
                if gap[0] <= last[1] {
                    last[1] = last[1].max(gap[1]);
                    continue;
                }
            }
            merged.push(gap);
        }
        let share = tolerance / (merged.len() + 1) as f64;
        let mut sections = Vec::new();
        let mut layers = Vec::new();
        let mut bounds = Vec::new();
        let end = self.vertical.ends[1];
        for [lo, hi] in merged {
            let base = sections.last().unwrap_or(self);
            let start = base.vertical.ends[0];
            if !(start < lo && lo < hi && hi < end) {
                return Ok(None);
            }
            let (Some(layer), Some(top), Some(tail)) = (
                self.axial_stations([start, lo]),
                self.axial_stations([lo, end]),
                self.axial_stations([hi, end]),
            ) else {
                return Ok(None);
            };
            let second = &self.sources[1];
            let Some(top) = intersect_independent_profiles(&top, second, share)? else {
                return Ok(None);
            };
            if base.topology.vertices[1].point[1][1] >= top.topology.vertices[1].point[1][0] {
                return Ok(None);
            }
            let Some(volume) = independent_profile_intersection_volume(&layer, second, share)?
            else {
                return Ok(None);
            };
            if volume[0] <= 0. {
                return Ok(None);
            }
            let Some(tail) = intersect_independent_profiles(&tail, second, share)? else {
                return Ok(None);
            };
            layers.push((layer, top));
            bounds.push(volume);
            sections.push(tail);
        }
        let tail = sections.last().unwrap();
        let mut topology = tail.topology.clone();
        for ((layer, top), base) in layers.iter().zip(std::iter::once(self).chain(&sections)) {
            base.append_axial_layer(&mut topology, layer, top)?;
        }
        topology.validate_topology_with_vertices(|_| Ok(()))?;
        bounds.insert(0, tail.volume_bounds);
        let total = bounds.iter().fold([0_f64; 2], |[lo, hi], b| {
            [(lo + b[0]).next_down(), (hi + b[1]).next_up()]
        });
        if (total[1] - total[0]).next_up() > tolerance {
            return Err(unproved("Axial component volume tolerance exceeded"));
        }
        Ok(Some((topology, bounds, total)))
    }
    pub fn split_common_axial_box(
        &self,
        cutter: &Model,
        tolerance: f64,
    ) -> Result<Option<IndependentAxialSplit<'_>>> {
        if !tolerance.is_finite() || tolerance <= 0. {
            return Err(unproved("Invalid axial split tolerance"));
        }
        let Some([lo, hi]) = self.full_width_stations(cutter)? else {
            return Ok(None);
        };
        let [start, end] = self.vertical.ends;
        if !(start < lo && lo < hi && hi < end) {
            return Ok(None);
        }
        let (Some(lower), Some(at_cut), Some(upper)) = (
            self.axial_stations([start, lo]),
            self.axial_stations([lo, end]),
            self.axial_stations([hi, end]),
        ) else {
            return Ok(None);
        };
        let second = &self.sources[1];
        let Some(above) = intersect_independent_profiles(&upper, second, tolerance / 3.)? else {
            return Ok(None);
        };
        // Each cap census has one positive-y crossing on the lower right
        // shore, and its reflection. The other shores never cross either
        // cap. Along this continuous shore the two level sets therefore
        // bound exactly the intervening y interval, even if z has extrema.
        let Some(at_cut) = intersect_independent_profiles(&at_cut, second, tolerance / 3.)? else {
            return Ok(None);
        };
        if self.topology.vertices[1].point[1][1] >= at_cut.topology.vertices[1].point[1][0] {
            return Ok(None);
        }
        let Some(lower_volume) =
            independent_profile_intersection_volume(&lower, second, tolerance / 3.)?
        else {
            return Ok(None);
        };
        let component_bounds = [above.volume_bounds, lower_volume];
        let volume_bounds = [
            (component_bounds[0][0] + lower_volume[0]).next_down(),
            (component_bounds[0][1] + lower_volume[1]).next_up(),
        ];
        if lower_volume[0] <= 0. || (volume_bounds[1] - volume_bounds[0]).next_up() > tolerance {
            return Err(unproved("Axial split volume not qualified"));
        }
        let mut topology = above.topology.clone();
        self.append_axial_layer(&mut topology, &lower, &at_cut)?;
        topology.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(Some(IndependentAxialSplit {
            original: self,
            at_cut,
            above,
            topology,
            component_bounds,
            volume_bounds,
        }))
    }
}

impl IndependentAxialSplit<'_> {
    /// Within the stock, touching or overlapping full-width cuts remove one axial interval.
    pub fn merged_axial_cutter(&self, next: &Model) -> Result<Option<Model>> {
        let Some([lo, hi]) = self.original.full_width_stations(next)? else {
            return Ok(None);
        };
        let gap_lo = self.at_cut.vertical.ends[0];
        let gap_hi = self.above.vertical.ends[0];
        if hi < gap_lo || lo > gap_hi {
            return Ok(None);
        }
        let radius = self.original.vertical.radius;
        crate::cuboid(
            [-radius, -radius, lo.min(gap_lo)],
            [radius, radius, hi.max(gap_hi)],
        )
        .map(Some)
    }
    /// Evaluate the oriented edge in its own component's world coordinates.
    pub fn edge_point_bounds(&self, edge: usize, t: f64) -> Result<[[f64; 2]; 3]> {
        if !(0.0..=1.0).contains(&t) || edge >= self.topology.edges.len() {
            return Err(unproved("Invalid split edge parameter"));
        }
        match edge {
            0..=2 => return self.above.edge_point_bounds(edge, t),
            3..=4 => return self.original.edge_point_bounds(edge - 3, t),
            5..=6 => return self.at_cut.edge_point_bounds(edge - 5, t),
            _ => {}
        }
        let ends = self.topology.edges[edge].vertices;
        if t == 0. || t == 1. {
            return Ok(self.topology.vertices[ends[usize::from(t == 1.)]].point);
        }
        // The two short wall intersections lie on reflected lower-right shores.
        let start = self.original.topology.vertices[1].point[1].map(q);
        let end = self.at_cut.topology.vertices[1].point[1].map(q);
        let t = q(t);
        let y: [Q; 2] = std::array::from_fn(|i| &start[i] * (q(1.) - &t) + &end[i] * &t);
        let width = |profile: &Profile| {
            std::array::from_fn::<_, 2, _>(|i| {
                extent(&q(profile.radius), &q(profile.weight), &y[1 - i])[i].clone()
            })
        };
        let x = width(&self.original.vertical);
        let n = width(&self.original.transverse);
        let [c, s] = &self.original.axis;
        let z = std::array::from_fn(|i| (s * &x[i] - &n[1 - i]) / c);
        let y = if edge == 7 {
            [-y[1].clone(), -y[0].clone()]
        } else {
            y
        };
        let bounds = super::super::independent_ports::outward;
        Ok([bounds(&x)?, bounds(&y)?, bounds(&z)?])
    }
}

impl IndependentProfileIntersection {
    /// Cut a right-hand pocket in the first wall when every point of the pocket
    /// clears the side and both caps of the tilted stock.
    pub fn side_box_difference(
        &self,
        cutter: &Model,
        tolerance: f64,
    ) -> Result<Option<(ProfileBoundary, [f64; 2])>> {
        if let Some(pocket)=self.side_box_pocket(cutter,tolerance)? {
            return Ok(Some((pocket.topology,pocket.volume_bounds)));
        }
        self.two_wall_box_difference(cutter,tolerance)
    }

    pub fn side_box_pocket(
        &self,
        cutter: &Model,
        tolerance: f64,
    ) -> Result<Option<IndependentSidePocket<'_>>> {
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
        let ra = self.vertical.radius;
        if !(0. < lo[0]
            && lo[0] < ra
            && ra <= hi[0]
            && self.vertical.ends[0] < lo[2]
            && hi[2] < self.vertical.ends[1])
        {
            return Ok(None);
        }
        // The profile is symmetric in x and y, hence extent at the cutting
        // x-coordinate bounds both endpoints of the chord.
        let y = extent(&q(ra), &q(self.vertical.weight), &q(lo[0]));
        if q(lo[1]) > -&y[1] || q(hi[1]) < y[1] || y[1] >= q(self.transverse.radius) {
            return Ok(None);
        }
        let [c, s] = &self.axis;
        let n0 = c * q(lo[2]) - s * q(ra);
        let n1 = c * q(hi[2]) - s * q(lo[0]);
        let inside = extent(
            &q(self.transverse.radius),
            &q(self.transverse.weight),
            &y[1],
        );
        if n0.abs().max(n1.abs()) >= inside[0]
            || c * q(lo[0]) + s * q(lo[2]) <= q(self.transverse.ends[0])
            || c * q(ra) + s * q(hi[2]) >= q(self.transverse.ends[1])
        {
            return Ok(None);
        }
        let remove = independent_box_intersection_volume(
            &self.sources[0],
            &self.sources[1],
            lo,
            hi,
            tolerance / 3.,
        )?
        .ok_or_else(|| unproved("Unqualified side pocket"))?;
        let common = if self.volume_bounds[1] - self.volume_bounds[0] <= tolerance / 3. {
            self.volume_bounds
        } else {
            independent_profile_intersection_volume(
                &self.sources[0],
                &self.sources[1],
                tolerance / 3.,
            )?
            .ok_or_else(|| unproved("Unqualified common volume"))?
        };
        let volume = [
            (common[0] - remove[1]).next_down(),
            (common[1] - remove[0]).next_up(),
        ];
        if remove[0] <= 0. || volume[0] <= 0. || (volume[1] - volume[0]).next_up() > tolerance {
            return Err(unproved("Side pocket volume not qualified"));
        }
        let mut t = self.topology.clone();
        let v = t.vertices.len();
        let yp = super::super::independent_ports::outward(&y)?;
        for z in [lo[2], hi[2]] {
            for span in [[-yp[1], -yp[0]], yp] {
                t.vertices.push(Vertex {
                    point: [[lo[0]; 2], span, [z; 2]],
                });
            }
        }
        let e = t.edges.len();
        for (ends, curve) in [
            ([0, 1], "notch:lower-arc"),
            ([0, 1], "notch:lower-chord"),
            ([2, 3], "notch:upper-arc"),
            ([2, 3], "notch:upper-chord"),
            ([0, 2], "notch:negative-generator"),
            ([1, 3], "notch:positive-generator"),
        ] {
            t.edges.push(Edge {
                vertices: ends.map(|i| i + v),
                curve,
                degenerate: false,
            });
        }
        let mut ring = |walk: &[i32], reversed: bool| {
            let mut coedges: Vec<_> = walk
                .iter()
                .map(|&n| {
                    let idx = e + n.unsigned_abs() as usize - 1;
                    Coedge::new(idx, (n < 0) ^ reversed, idx)
                })
                .collect();
            if reversed {
                coedges.reverse();
            }
            let id = t.loops.len();
            t.loops.push(Loop { coedges });
            id
        };
        let wall = 1; // common boundary carrier order: lower cap, first wall, second wall.
        let wall_rev = t.shells[0]
            .faces
            .iter()
            .find(|f| f.face == wall)
            .unwrap()
            .reversed;
        t.faces[wall].holes.push(ring(&[-1, 5, 3, -6], wall_rev));
        for (carrier, walk) in [
            (0, &[1, -2][..]),
            (1, &[-3, 4][..]),
            (5, &[2, 6, -4, -5][..]),
        ] {
            let outer = ring(walk, true);
            t.shells[0].faces.push(FaceUse {
                face: t.faces.len(),
                reversed: true,
            });
            t.faces.push(Face {
                surface: cutter.faces[carrier].surface.clone(),
                outer,
                holes: vec![],
            });
        }
        t.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(Some(IndependentSidePocket {
            source: self,
            topology: t,
            volume_bounds: volume,
        }))
    }
}

pub struct IndependentSidePocket<'a> {
    source: &'a IndependentProfileIntersection,
    pub topology: ProfileBoundary,
    pub volume_bounds: [f64; 2],
}

impl IndependentSidePocket<'_> {
    /// Enclose the world-space point in the stored direction of the trim edge.
    pub fn edge_point_bounds(&self, edge: usize, t: f64) -> Result<[[f64; 2]; 3]> {
        if !(0.0..=1.0).contains(&t) {
            return Err(unproved("Invalid pocket curve parameter"));
        }
        if edge < self.source.topology.edges.len() {
            return self.source.edge_point_bounds(edge, t);
        }
        let edge = self
            .topology
            .edges
            .get(edge)
            .ok_or_else(|| unproved("Unknown pocket edge"))?;
        let [a, b] = edge.vertices.map(|i| self.topology.vertices[i].point);
        if t == 0. {
            return Ok(a);
        }
        if t == 1. {
            return Ok(b);
        }
        let u = q(t);
        let mut spans: [[Q; 2]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|j| q(a[i][j]) * (q(1.) - &u) + q(b[i][j]) * &u)
        });
        if matches!(edge.curve, "notch:lower-arc" | "notch:upper-arc") {
            let [lo, hi] = &spans[1];
            let nearest = if lo <= &Q::zero() && hi >= &Q::zero() {
                Q::zero()
            } else {
                lo.abs().min(hi.abs())
            };
            let farthest = lo.abs().max(hi.abs());
            let p = &self.source.vertical;
            spans[0] = [
                extent(&q(p.radius), &q(p.weight), &farthest)[0].clone(),
                extent(&q(p.radius), &q(p.weight), &nearest)[1].clone(),
            ];
        }
        let outward = super::super::independent_ports::outward;
        Ok([
            outward(&spans[0])?,
            outward(&spans[1])?,
            outward(&spans[2])?,
        ])
    }
}
