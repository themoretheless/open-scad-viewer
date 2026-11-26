//! Sew trimmed faces by original edge intervals and shared algebraic endpoints.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
pub enum MixedShellVertex {
    Source(usize),
    Target(usize),
    Station { wall: usize, opposite: bool },
    Oval { opposite: bool, index: usize },
}
#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
pub enum MixedShellCurve {
    Original { operand: usize, edge: usize },
    Arc { opposite: bool },
    Oval { opposite: bool, index: usize },
}
#[derive(Clone, Copy, Debug)]
pub struct MixedShellSegment {
    pub curve: MixedShellCurve,
    pub nodes: [MixedShellVertex; 2],
}
pub struct MixedTrimmedShellFace {
    pub operand: usize,
    pub face: usize,
    pub loops: Vec<Vec<MixedShellSegment>>,
}
pub struct MixedTrimmedShell {
    pub faces: Vec<MixedTrimmedShellFace>,
    pub components: Vec<Vec<usize>>,
    pub union_outer_component: Option<usize>,
    pub edge_count: usize,
    pub vertex_count: usize,
}

fn flip(walk: &mut [MixedShellSegment]) {
    walk.reverse();
    for e in walk {
        e.nodes.swap(0, 1);
    }
}
fn vertex(id: usize) -> MixedShellVertex {
    MixedShellVertex::Target(id)
}
fn station(wall: usize, opposite: bool) -> MixedShellVertex {
    MixedShellVertex::Station { wall, opposite }
}
fn arc(opposite: bool, first: usize, reversed: bool) -> MixedShellSegment {
    let start = first ^ usize::from(reversed);
    MixedShellSegment {
        curve: MixedShellCurve::Arc { opposite },
        nodes: [station(start, opposite), station(1 - start, opposite)],
    }
}
fn oval_edge(opposite: bool, i: usize, n: usize, rev: bool) -> MixedShellSegment {
    let mut nodes = [i, (i + 1) % n].map(|index| MixedShellVertex::Oval { opposite, index });
    if rev {
        nodes.swap(0, 1);
    }
    MixedShellSegment {
        curve: MixedShellCurve::Oval { opposite, index: i },
        nodes,
    }
}
fn oval_loop(opposite: bool, n: usize, rev: bool) -> Vec<MixedShellSegment> {
    let mut out = (0..n)
        .map(|i| oval_edge(opposite, i, n, false))
        .collect::<Vec<_>>();
    if rev {
        flip(&mut out);
    }
    out
}

impl MixedWallCapAssembly<'_> {
    pub fn sew_intersection_shell(
        &self,
        primary: &MixedDaughterFaces<'_>,
        cap: &MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedTrimmedShell> {
        self.sew_slab_material(primary,cap,target,directions,limits,false)
    }

    pub fn sew_target_difference_shell(
        &self,
        primary: &MixedDaughterFaces<'_>,
        cap: &MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedTrimmedShell> {
        self.sew_slab_material(primary,cap,target,directions,limits,true)
    }

    pub fn sew_source_difference_shell(
        &self, primary: &MixedDaughterFaces<'_>, cap: &MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64;3]], limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedTrimmedShell> {
        use MixedShellVertex::Source;
        let caps = [self.primary_face,self.opposite_ports[0].face];
        let mut faces = self.sew_intersection_shell(primary,cap,target,directions,limits)?.faces;
        faces.retain(|f|f.operand==1 && caps.contains(&f.face));
        let mut sections = BTreeMap::new();
        for f in &mut faces {
            for w in &mut f.loops {
                flip(w);
                for e in w {
                    if let MixedShellCurve::Original{operand:1,edge} = e.curve {
                        let [a,b] = e.nodes;
                        if sections.insert((a.min(b),a.max(b)),edge).is_some() {
                            return Err(unproven("Ambiguous cap rim source"));
                        }
                    }
                }
            }
        }
        let source_face = |id, mut loops: Vec<Vec<MixedShellSegment>>| -> Result<_> {
            let mut uses=self.source_model.shells.iter().flat_map(|s| &s.faces).filter(|f|f.face==id);
            let fu=uses.next().filter(|_|uses.next().is_none()).ok_or_else(||unproven("Missing exterior face orientation"))?;
            if fu.reversed { for w in &mut loops {flip(w);} }
            Ok(MixedTrimmedShellFace{operand:0,face:id,loops})
        };
        let exterior=self.exterior_roof_regions(cap,target,directions,limits)?;
        let wall_for = |edge| {
            let mut ids=self.walls.iter().enumerate().filter(|(_,w)|w.stations.crossings[w.branch_station].edges[0]==edge);
            ids.next().filter(|_|ids.next().is_none()).map(|(i,_)|i)
        };
        for (side,(arr,selected)) in exterior.iter().enumerate() {
            let opposite=side==1;
            let rim=arr.contours.rim();
            let walls=[wall_for(rim.ports[0].edge),wall_for(rim.ports[1].edge)];
            let [Some(first),Some(last)]=walls else{return Err(unproven("Roof rim lacks matching wall stations"));};
            if first==last {return Err(unproven("Roof ports share a wall"));}
            for (region,_) in arr.faces.iter().zip(selected).filter(|(_,keep)|**keep) {
                let loops=std::iter::once(&region.outer).chain(&region.holes).map(|w|w.iter().map(|u|match u.edge {
                    MixedBoundaryEdge::OpenArc => arc(opposite,first,u.reversed),
                    MixedBoundaryEdge::Oval(k) => oval_edge(opposite,k,arr.contours.interior().edges().len(),u.reversed),
                    MixedBoundaryEdge::Rim{walk,fragment} => {
                        let f=&rim.walks[walk][fragment];
                        MixedShellSegment{curve:MixedShellCurve::Original{operand:0,edge:f.edge},nodes:f.ends.map(|v|match v {
                            MixedRimNode::Vertex(id)=>Source(id),
                            MixedRimNode::Port(end)=>station([first,last][end],opposite),
                        })}
                    }
                }).collect()).collect();
                faces.push(source_face(self.source_face,loops)?);
            }
        }
        for patch in self.exterior_planar_walls(1e-9,4096)? {
            let opposite=patch.cap_face==caps[1];
            let surface=&self.target_model.faces[patch.cap_face].surface;
            let axis=(0..3).find(|&k|surface.control_points.iter().flatten().all(|p|p[k]==surface.control_points[0][0][k])).unwrap();
            let node=|v|->Result<MixedShellVertex>{match v {
                ExteriorWallNode::Vertex(id)=>Ok(Source(id)),
                ExteriorWallNode::Crossing{edge,..}=>{
                    if let Some(w)=wall_for(edge){return Ok(station(w,opposite));}
                    let curve=&self.source_model.edges[edge].curve;
                    let mut point=curve.control_points[0].clone();
                    if !(0..3).filter(|&k|k!=axis).all(|k|curve.control_points.iter().all(|p|p[k]==point[k])) {
                        return Err(unproven("Cap station lacks a vertical corner edge"));
                    }
                    point[axis]=surface.control_points[0][0][axis];
                    let mut ids=self.target_model.vertices.iter().enumerate().filter(|(_,v)|v.point.as_slice()==point.as_slice());
                    ids.next().filter(|_|ids.next().is_none()).map(|(id,_)|vertex(id)).ok_or_else(||unproven("Missing slab corner at original wall cut"))
                }
            }};
            let mut w=Vec::new();
            for e in patch.boundary {
                let [a,b]=e.ends.map(node);
                let (a,b)=(a?,b?);
                let curve=match e.original_edge {
                    Some(edge)=>MixedShellCurve::Original{operand:0,edge},
                    None=>{
                        let &edge=sections.get(&(a.min(b),a.max(b))).ok_or_else(||unproven("Exterior wall cut misses selected cap edge"))?;
                        let line=&self.target_model.edges[edge].curve;
                        let wall=&self.source_model.faces[patch.source_face].surface;
                        if !(0..3).filter(|&k|k!=axis).any(|k|wall.control_points.iter().flatten().all(|p|p[k]==wall.control_points[0][0][k])
                            && line.control_points.iter().all(|p|p[k]==wall.control_points[0][0][k] && p[axis]==surface.control_points[0][0][axis])) {
                            return Err(unproven("Cap rim differs from wall section line"));
                        }
                        MixedShellCurve::Original{operand:1,edge}
                    }
                };
                w.push(MixedShellSegment{curve,nodes:[a,b]});
            }
            faces.push(source_face(patch.source_face,vec![w])?);
        }
        MixedTrimmedShell::qualify(faces)
    }

    pub fn sew_union_shell(
        &self, primary: &MixedDaughterFaces<'_>, cap: &MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64;3]], limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedTrimmedShell> {
        let caps = [self.primary_face,self.opposite_ports[0].face];
        let exterior = self.sew_source_difference_shell(primary,cap,target,directions,limits)?;
        let slab_exterior = self.sew_target_difference_shell(primary,cap,target,directions,limits)?;
        let overlap = self.sew_intersection_shell(primary,cap,target,directions,limits)?;
        let mut faces = exterior.faces;
        faces.retain(|f|f.operand==0);
        faces.extend(slab_exterior.faces.into_iter().filter(|f|f.operand==1));
        // The slab footprint coincides with the graph column. Its side walls
        // stay on the exterior, including the parts shared with the graph.
        faces.extend(overlap.faces.into_iter().filter(|f|f.operand==1 && !caps.contains(&f.face)));
        let models=[self.source_model,self.target_model];
        if models.iter().any(|m| m.bodies.len()!=1 || m.shells.len()!=1) {
            return Err(unproven("Union component ownership requires two connected original solids"));
        }
        let mut shell=MixedTrimmedShell::qualify(faces)?;
        // The admitted connected solids overlap in positive volume. Their
        // union has one material body. Locate its outer boundary via a full
        // face in a supporting plane of both control hulls.
        let extent: [[f64;2];3]=std::array::from_fn(|k|models.iter().flat_map(|m|&m.faces)
            .flat_map(|f|f.surface.control_points.iter().flatten()).fold([f64::INFINITY,f64::NEG_INFINITY],
                |[lo,hi],p|[lo.min(p[k]),hi.max(p[k])]));
        let mut outer=shell.components.iter().enumerate().filter(|(_,ids)|ids.iter().any(|&id|{
            let f=&shell.faces[id];
            let carrier=&models[f.operand].faces[f.face].surface;
            (0..3).any(|k|extent[k].iter().any(|&z|carrier.control_points.iter().flatten().all(|p|p[k]==z)))
        }));
        let id=outer.next().filter(|_|outer.next().is_none()).map(|(id,_)|id)
            .ok_or_else(||unproven("Union lacks a unique outer supporting shell"))?;
        shell.union_outer_component=Some(id);
        Ok(shell)
    }

    pub fn sew_xor_shells(
        &self, primary: &MixedDaughterFaces<'_>, cap: &MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64;3]], limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedTrimmedShell> {
        let mut graph = self.sew_source_difference_shell(primary,cap,target,directions,limits)?;
        let slab = self.sew_target_difference_shell(primary,cap,target,directions,limits)?;
        // Components of regularized XOR may meet at section curves. Incidence
        // belongs to each separate material component at such a curve.
        let offset=graph.faces.len();
        graph.components.extend(slab.components.into_iter().map(|ids|ids.into_iter().map(|id|id+offset).collect()));
        graph.faces.extend(slab.faces);
        graph.vertex_count+=slab.vertex_count;
        graph.edge_count+=slab.edge_count;
        Ok(graph)
    }

    fn sew_slab_material(
        &self,
        primary: &MixedDaughterFaces<'_>,
        cap: &MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
        outside: bool,
    ) -> Result<MixedTrimmedShell> {
        if !std::ptr::eq(primary.contours.rim().model, self.target_model)
            || primary.contours.source_face != self.primary_face
        {
            return Err(invalid("Shell needs the original primary cap arrangement"));
        }
        let strip = self.intersection_roof_strip(cap, target, directions, limits)?;
        let annulus = self.intersection_roof_annulus(cap, target, directions, limits)?;
        let extra = self.uncut_intersection_walls(4096)?;
        let n = [
            annulus.regions.wires()[0].edges().len(),
            cap.oval.edges().len(),
        ];
        let mut faces = Vec::new();
        let target_face = |face: usize,
                           mut loops: Vec<Vec<MixedShellSegment>>|
         -> Result<MixedTrimmedShellFace> {
            let mut uses = self
                .target_model
                .shells
                .iter()
                .flat_map(|s| &s.faces)
                .filter(|u| u.face == face);
            let fu = uses
                .next()
                .ok_or_else(|| unproven("Missing retained target face use"))?;
            if uses.next().is_some() {
                return Err(unproven("Repeated retained target face use"));
            }
            if fu.reversed {
                for w in &mut loops {
                    flip(w);
                }
            }
            Ok(MixedTrimmedShellFace {
                operand: 1,
                face,
                loops,
            })
        };
        for (_, d) in primary
            .faces
            .iter()
            .enumerate()
            .filter(|(i, _)| self.cap_inside[*i] != outside)
        {
            let loops = std::iter::once(&d.outer)
                .chain(&d.holes)
                .map(|w| {
                    w.iter()
                        .map(|u| match u.edge {
                            MixedBoundaryEdge::OpenArc => arc(false, 0, u.reversed),
                            MixedBoundaryEdge::Oval(k) => oval_edge(false, k, n[0], u.reversed),
                            MixedBoundaryEdge::Rim { walk, fragment } => {
                                let f = &primary.contours.rim().walks[walk][fragment];
                                MixedShellSegment {
                                    curve: MixedShellCurve::Original {
                                        operand: 1,
                                        edge: f.edge,
                                    },
                                    nodes: f.ends.map(|v| match v {
                                        MixedRimNode::Vertex(id) => vertex(id),
                                        MixedRimNode::Port(end) => station(end, false),
                                    }),
                                }
                            }
                        })
                        .collect()
                })
                .collect();
            faces.push(target_face(self.primary_face, loops)?);
        }
        let lower = self.opposite_ports[0].face;
        let path = cap.retained_path ^ usize::from(outside);
        let mut rim = self.opposite_rim[path]
            .iter()
            .map(|e| MixedShellSegment {
                curve: MixedShellCurve::Original {
                    operand: 1,
                    edge: e.edge,
                },
                nodes: e.nodes.map(|v| match v {
                    WallNode::Vertex(id) => vertex(id),
                    WallNode::Crossing(end) => station(end, true),
                }),
            })
            .collect::<Vec<_>>();
        rim.push(arc(true, 1 - path, false));
        let mut loops = vec![rim];
        if cap.hole_in_path == path {
            loops.push(oval_loop(true, n[1], cap.reverse_hole));
        }
        faces.push(target_face(lower, loops)?);
        if cap.retain_disk != outside {
            faces.push(target_face(
                lower,
                vec![oval_loop(true, n[1], !cap.reverse_hole)],
            )?);
        }
        for (wall, w) in self.walls.iter().enumerate() {
            let walk = &w.loops[usize::from(w.inside_source_face[0] == outside)];
            let rim = walk
                .iter()
                .map(|e| MixedShellSegment {
                    curve: MixedShellCurve::Original {
                        operand: e.operand,
                        edge: e.edge,
                    },
                    nodes: e.nodes.map(|v| match v {
                        WallNode::Vertex(id) => vertex(id),
                        WallNode::Crossing(k) => station(wall, k != w.branch_station),
                    }),
                })
                .collect();
            faces.push(target_face(w.target_face, vec![rim])?);
        }
        for w in extra.iter().filter(|w| w.retained != outside) {
            let f = &self.target_model.faces[w.target_face];
            let loops = std::iter::once(f.outer)
                .chain(f.holes.iter().copied())
                .map(|id| {
                    self.target_model.loops[id]
                        .coedges
                        .iter()
                        .map(|c| {
                            let mut nodes = self.target_model.edges[c.edge].vertices.map(vertex);
                            if c.reversed {
                                nodes.swap(0, 1);
                            }
                            MixedShellSegment {
                                curve: MixedShellCurve::Original {
                                    operand: 1,
                                    edge: c.edge,
                                },
                                nodes,
                            }
                        })
                        .collect()
                })
                .collect();
            faces.push(target_face(w.target_face, loops)?);
        }
        let roof = strip
            .boundary
            .iter()
            .map(|e| match *e {
                MixedRoofEdge::CapArc { opposite, reversed } => arc(
                    opposite,
                    if opposite { cap.wall_ends[0] } else { 0 },
                    reversed,
                ),
                MixedRoofEdge::OriginalRim {
                    wall,
                    edge,
                    reversed,
                } => {
                    let mut nodes =
                        [0, 1].map(|i| station(wall, i != self.walls[wall].branch_station));
                    if reversed {
                        nodes.swap(0, 1);
                    }
                    MixedShellSegment {
                        curve: MixedShellCurve::Original { operand: 0, edge },
                        nodes,
                    }
                }
            })
            .collect();
        faces.push(MixedTrimmedShellFace {
            operand: 0,
            face: self.source_face,
            loops: vec![roof],
        });
        faces.push(MixedTrimmedShellFace {
            operand: 0,
            face: self.source_face,
            loops: vec![
                oval_loop(annulus.outer == 1, n[annulus.outer], annulus.reverse_outer),
                oval_loop(annulus.hole == 1, n[annulus.hole], annulus.reverse_hole),
            ],
        });
        if outside {
            for face in faces.iter_mut().filter(|f| f.operand == 0) {
                for w in &mut face.loops { flip(w); }
            }
        }
        let result = MixedTrimmedShell::qualify(faces)?;
        if !outside && result.components.len() != 1 {
            return Err(unproven("Expected one connected intersection shell"));
        }
        Ok(result)
    }
}

impl MixedTrimmedShell {
    fn qualify(faces: Vec<MixedTrimmedShellFace>) -> Result<Self> {
        let mut uses = BTreeMap::new();
        let mut vertices = BTreeSet::new();
        for (fi, f) in faces.iter().enumerate() {
            for w in &f.loops {
                if w.is_empty() {
                    return Err(unproven("Empty sewn intersection loop"));
                }
                for (i, e) in w.iter().enumerate() {
                    let [a, b] = e.nodes;
                    if a == b || b != w[(i + 1) % w.len()].nodes[0] {
                        return Err(unproven("Disconnected sewn intersection loop"));
                    }
                    vertices.insert(a);
                    uses.entry((e.curve, a.min(b), a.max(b)))
                        .or_insert_with(Vec::new)
                        .push((fi, a < b));
                }
            }
        }
        // Around each vertex, consecutive edges in a face are adjacent in
        // the vertex link. Two sheets pinched at a point have two cycles.
        let key = |e: &MixedShellSegment| {
            (
                e.curve,
                e.nodes[0].min(e.nodes[1]),
                e.nodes[0].max(e.nodes[1]),
            )
        };
        let mut links = BTreeMap::new();
        for f in &faces {
            for w in &f.loops {
                for (i, e) in w.iter().enumerate() {
                    let next = &w[(i + 1) % w.len()];
                    let graph = links.entry(e.nodes[1]).or_insert_with(BTreeMap::new);
                    graph.entry(key(e)).or_insert_with(Vec::new).push(key(next));
                    graph.entry(key(next)).or_insert_with(Vec::new).push(key(e));
                }
            }
        }
        for graph in links.values() {
            if graph.values().any(|n| n.len() != 2) {
                return Err(unproven("Intersection vertex link is not two-regular"));
            }
            let mut seen = BTreeSet::new();
            let mut pending = vec![*graph.keys().next().unwrap()];
            while let Some(edge) = pending.pop() {
                if seen.insert(edge) {
                    pending.extend(graph[&edge].iter().copied());
                }
            }
            if seen.len() != graph.len() {
                return Err(unproven("Pinched intersection vertex"));
            }
        }
        let mut adjacent = vec![Vec::new(); faces.len()];
        for (key, owners) in &uses {
            let [(f, a), (g, b)] = owners.as_slice() else {
                return Err(unproven(&format!("Unpaired intersection edge {key:?}")));
            };
            if f == g || a == b {
                return Err(unproven(&format!(
                    "Inconsistent intersection edge orientation {key:?}"
                )));
            }
            adjacent[*f].push(*g);
            adjacent[*g].push(*f);
        }
        let mut seen = BTreeSet::new();
        let mut components = Vec::new();
        for start in 0..faces.len() {
            if seen.contains(&start) { continue; }
            let mut component = Vec::new();
            let mut pending = vec![start];
            while let Some(f) = pending.pop() {
                if seen.insert(f) {
                    component.push(f);
                    pending.extend(adjacent[f].iter().copied());
                }
            }
            components.push(component);
        }
        Ok(Self {
            components,
            union_outer_component: None,
            edge_count: uses.len(),
            vertex_count: vertices.len(),
            faces,
        })
    }
}
