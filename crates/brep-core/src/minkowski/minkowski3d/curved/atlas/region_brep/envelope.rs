//! Exact vertical material intervals and their boundary over a graph arrangement.
//! A roof change glues two original cap traces on the zero set of their
//! homogeneous height difference. No rational curve is fitted to that trace.
use super::*;
use brep_topology::{Body, Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvelopeFace {
    Cap { cell: usize, carrier: u8 },
    Wall { edge: usize, caps: [u8; 2] },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum EnvelopeEdge {
    Rail { edge: usize, carrier: u8 },
    Pillar { vertex: u32, caps: [u8; 2] },
}
pub type EnvelopeTopology =
    brep_topology::Model<EnvelopeEdge, EnvelopeFace, EnvelopeEdge, (u32, u8)>;
#[derive(Clone, Debug)]
pub struct GraphEnvelope {
    stock: [Surface; 2],
    tool: GraphSlab,
    partition: domains::DomainPartition,
    topology: EnvelopeTopology,
    cells: Vec<Cell>,
    powers: [[Bi; 4]; 4],
}
impl GraphEnvelope {
    pub fn stock(&self) -> &[Surface; 2] {
        &self.stock
    }
    pub fn tool(&self) -> &GraphSlab {
        &self.tool
    }
    pub fn topology(&self) -> &EnvelopeTopology {
        &self.topology
    }
    pub fn partition(&self) -> &domains::DomainPartition {
        &self.partition
    }
    /// Closed vertical intervals of the regularized material, including walls.
    pub fn columns(&self, u: &ExactRatio, v: &ExactRatio) -> Result<Vec<[ExactRatio; 2]>> {
        let u = roots::decode(u)?;
        let v = roots::decode(v)?;
        if u < Q::zero() || v < Q::zero() || &u + &v > Q::one() {
            return Ok(vec![]);
        }
        let loc = domains::locate(&self.partition, &u, &v)?;
        let height = |c: u8| {
            let h = &self.powers[c as usize];
            at(&h[2], &u, &v) / at(&h[3], &u, &v)
        };
        let mut intervals = Vec::new();
        for (index, f) in self.partition.faces.iter().enumerate() {
            let incident = match loc {
                DomainLocation::Face(i) => index == i as usize,
                DomainLocation::Edge(i) => f.boundary.iter().any(|e| e.unsigned_abs() == i + 1),
                DomainLocation::Vertex(i) => f.boundary.iter().any(|e| {
                    self.partition.edges[e.unsigned_abs() as usize - 1]
                        .endpoints
                        .contains(&i)
                }),
            };
            if incident {
                for (lo, hi) in self.cells[index].bands() {
                    intervals.push([height(lo), height(hi)]);
                }
            }
        }
        intervals.sort();
        let mut merged: Vec<[Q; 2]> = vec![];
        for [lo, hi] in intervals {
            if let Some(last) = merged.last_mut()
                && lo <= last[1]
            {
                if hi > last[1] {
                    last[1] = hi;
                }
            } else {
                merged.push([lo, hi]);
            }
        }
        Ok(merged
            .iter()
            .map(|r| r.each_ref().map(roots::ratio))
            .collect())
    }
    pub(crate) fn difference(
        stock: [&Surface; 2],
        tool: &GraphSlab,
        tolerance: f64,
    ) -> Result<Self> {
        let mut w = Work::default();
        let base = align(stock[1], stock[0], &mut w)?;
        let lo = align_for_overlay(stock[1], tool.lower(), &mut w, false)?;
        let hi = align_for_overlay(stock[1], tool.upper(), &mut w, false)?;
        // The polynomial extensions only subdivide the stock chart. Material
        // ownership is restricted to the three original tool half-planes.
        for cap in [&lo, &hi] {
            if !polynomial::positive(&cap.powers[1][3], &mut w)? {
                return Err(fail("Tool denominator not separated over overlay"));
            }
        }
        let affine = |r: &[Q; 3]| trim(vec![vec![r[0].clone(), r[1].clone()], vec![r[2].clone()]]);
        let [u, v] = hi.maps[1].each_ref().map(affine);
        let diag = sum(&vec![vec![Q::one()]], &scale(&sum(&u, &v)?, &-Q::one()))?;
        let flip =
            (&base.xy[0][1] * &base.xy[1][2] - &base.xy[0][2] * &base.xy[1][1]).is_negative();
        let [top, bottom] = base.powers;
        let [_, floor] = lo.powers;
        let [_, ceiling] = hi.powers;
        let powers = [bottom, top, floor, ceiling];
        let mut cuts = Vec::new();
        let mut comparisons = Vec::new();
        for i in 0..4u8 {
            for j in i + 1..4 {
                let gap =
                    graph_slabs::difference(&powers[i as usize], &powers[j as usize], &mut w)?;
                let sign = if gap.is_empty() {
                    Sign::Fixed(0)
                } else if polynomial::positive(&gap, &mut w)? {
                    Sign::Fixed(1)
                } else if polynomial::positive(&scale(&gap, &-Q::one()), &mut w)? {
                    Sign::Fixed(-1)
                } else {
                    let id = cuts.len();
                    cuts.push(encode(&gap));
                    Sign::Cut(id)
                };
                comparisons.push((i, j, sign, gap));
            }
        }
        let footprint = cuts.len();
        for line in [u, v, diag] {
            let corners = [
                at(&line, &Q::zero(), &Q::zero()),
                at(&line, &Q::one(), &Q::zero()),
                at(&line, &Q::zero(), &Q::one()),
            ];
            if corners.iter().all(|q| q <= &Q::zero()) {
                cuts.push(encode(&vec![vec![-Q::one()]]));
                break;
            }
            if corners.iter().any(Q::is_negative) {
                cuts.push(encode(&line));
            }
        }
        let partition = domains::partition_overlay(&cuts)?;
        let cells = partition
            .faces
            .iter()
            .map(|f| {
                let mut cmp = [[0i8; 4]; 4];
                for (a, b, sign, _) in &comparisons {
                    let v = match sign {
                        Sign::Cut(i) => f.signs[*i],
                        Sign::Fixed(s) => *s,
                    };
                    cmp[*a as usize][*b as usize] = v;
                    cmp[*b as usize][*a as usize] = -v;
                }
                let mut levels = vec![0u8, 1, 2, 3];
                levels.sort_by_key(|&a| cmp[a as usize].iter().filter(|&&v| v > 0).count());
                levels.dedup_by(|a, b| cmp[*a as usize][*b as usize] == 0);
                let inside = f.signs[footprint..].iter().all(|s| *s >= 0);
                let material = levels
                    .windows(2)
                    .map(|pair| {
                        let lo = pair[0] as usize;
                        let stock = cmp[lo][0] >= 0 && cmp[lo][1] < 0;
                        let tool = inside && cmp[lo][2] >= 0 && cmp[lo][3] < 0;
                        stock && !tool
                    })
                    .collect();
                Cell { levels, material }
            })
            .collect::<Vec<_>>();
        let topology = sew(&partition, &cells, flip, tolerance, &comparisons)?;
        Ok(Self {
            stock: [stock[0].clone(), stock[1].clone()],
            tool: tool.clone(),
            partition,
            topology,
            cells,
            powers,
        })
    }
}
#[derive(Clone, Debug)]
struct Cell {
    levels: Vec<u8>,
    material: Vec<bool>,
}
impl Cell {
    fn bands(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        self.levels
            .windows(2)
            .zip(&self.material)
            .filter_map(|(w, &keep)| keep.then_some((w[0], w[1])))
    }
}
enum Sign {
    Fixed(i8),
    Cut(usize),
}
fn decode_range(range: &[ExactRatio; 2]) -> Result<[Q; 2]> {
    Ok([roots::decode(&range[0])?, roots::decode(&range[1])?])
}
fn univariate(p: &Bi, u: &Q) -> Vec<Q> {
    let mut f = p
        .iter()
        .map(|r| r.iter().rev().fold(Q::zero(), |a, c| a * u + c))
        .collect::<Vec<_>>();
    while f.last().is_some_and(Q::is_zero) {
        f.pop();
    }
    f
}
struct Equality<'a> {
    gap: &'a Bi,
    relation: &'a Bi,
    projection: &'a Vec<Q>,
    partition: &'a domains::DomainPartition,
}
impl Equality<'_> {
    fn node(&self, v: u32) -> Result<bool> {
        let node = &self.partition.vertices[v as usize];
        let c = &self.partition.arrangement.cuts[node.cut];
        let x = decode_range(&c.parameter)?;
        let y = decode_range(&c.fibers[node.rank])?;
        if x[0] == x[1] && y[0] == y[1] {
            return Ok(at(self.gap, &x[0], &y[0]).is_zero());
        }
        roots::arrangement_node_zero(self.gap, &self.relation, &self.projection, &x, &y)
    }
    fn arc(&self, id: usize) -> Result<bool> {
        match self.partition.edges[id].kind {
            domains::DomainEdgeKind::Section { slab, rank } => {
                let s = &self.partition.arrangement.slabs[slab];
                let u = roots::decode(&s.sample)?;
                Ok(roots::arrangement_sign(
                    &univariate(self.gap, &u),
                    &univariate(&self.relation, &u),
                    &decode_range(&s.roots[rank])?,
                )? == 0)
            }
            domains::DomainEdgeKind::Fiber { cut, rank } => {
                let c = &self.partition.arrangement.cuts[cut];
                let lower = roots::decode(&c.fibers[rank][1])?;
                let upper = roots::decode(&c.fibers[rank + 1][0])?;
                if lower >= upper {
                    return Err(fail(
                        "Open critical-fiber edge needs separated endpoint isolators",
                    ));
                }
                let y = (lower + upper) / integer(2);
                let n = self.gap.iter().map(Vec::len).max().unwrap_or(0);
                let mut f = (0..n)
                    .map(|i| {
                        self.gap.iter().rev().fold(Q::zero(), |a, r| {
                            a * &y + r.get(i).cloned().unwrap_or_default()
                        })
                    })
                    .collect::<Vec<_>>();
                while f.last().is_some_and(Q::is_zero) {
                    f.pop();
                }
                Ok(
                    roots::arrangement_sign(&f, &self.projection, &decode_range(&c.parameter)?)?
                        == 0,
                )
            }
        }
    }
}
fn sew(
    p: &domains::DomainPartition,
    cells: &[Cell],
    flip: bool,
    tolerance_mm: f64,
    comparisons: &[(u8, u8, Sign, Bi)],
) -> Result<EnvelopeTopology> {
    let mut t = EnvelopeTopology {
        vertices: vec![],
        edges: vec![],
        faces: vec![],
        loops: vec![],
        shells: vec![],
        bodies: vec![],
        tolerance_mm,
    };
    let mut node_ids = vec![[0u8, 1, 2, 3]; p.vertices.len()];
    let mut arc_ids = vec![[0u8, 1, 2, 3]; p.edges.len()];
    let relation = p
        .arrangement
        .fiber_relation
        .iter()
        .map(|r| r.iter().map(roots::decode).collect())
        .collect::<Result<Bi>>()?;
    let projection = roots::arrangement_polynomial(&p.arrangement.projection)?;
    for (a, b, sign, gap) in comparisons {
        if matches!(sign, Sign::Fixed(-1 | 1)) {
            continue;
        }
        let eq = Equality {
            gap,
            partition: p,
            projection: &projection,
            relation: &relation,
        };
        for (v, ids) in node_ids.iter_mut().enumerate() {
            if matches!(sign, Sign::Fixed(0)) || eq.node(v as u32)? {
                merge(ids, *a, *b);
            }
        }
        for (e, ids) in arc_ids.iter_mut().enumerate() {
            if matches!(sign, Sign::Fixed(0)) || eq.arc(e)? {
                merge(ids, *a, *b);
            }
        }
    }
    // Opposite side uses cancel exactly when adjacent open cells retain the
    // same interval on their common CAD edge. A collapsed interval has no wall.
    let mut neighbors = vec![Vec::new(); 4 * cells.len()];
    let mut walls = BTreeMap::new();
    let mut faces = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        let f = &p.faces[i];
        for (j, &c) in cell.levels.iter().enumerate() {
            let below = j > 0 && cell.material[j - 1];
            let above = cell.material.get(j) == Some(&true);
            if below && above {
                let owner = 4 * i + j;
                neighbors[owner].push(owner - 1);
                neighbors[owner - 1].push(owner);
            }
            if below == above {
                continue;
            }
            let mut cycle = f
                .boundary
                .iter()
                .map(|signed| {
                    let e = signed.unsigned_abs() as usize - 1;
                    (
                        EnvelopeEdge::Rail {
                            edge: e,
                            carrier: arc_ids[e][c as usize],
                        },
                        *signed < 0,
                    )
                })
                .collect::<Vec<_>>();
            if above {
                cycle.reverse();
                for (_, r) in &mut cycle {
                    *r = !*r;
                }
            }
            faces.push((
                EnvelopeFace::Cap {
                    cell: i,
                    carrier: c,
                },
                cycle,
                4 * i + if above { j } else { j - 1 },
            ));
        }
        for (j, pair) in cell.levels.windows(2).enumerate() {
            if !cell.material[j] {
                continue;
            }
            let (a, b) = (pair[0], pair[1]);
            let owner = 4 * i + j;
            for &signed in &f.boundary {
                let e = signed.unsigned_abs() as usize - 1;
                let lo = arc_ids[e][a as usize];
                let hi = arc_ids[e][b as usize];
                if lo == hi {
                    continue;
                }
                let key = (e, lo, hi);
                if let Some((previous, other)) = walls.remove(&key) {
                    neighbors[owner].push(other);
                    neighbors[other].push(owner);
                    if previous == (signed < 0) {
                        return Err(fail("Overlapping material cells"));
                    }
                } else {
                    walls.insert(key, (signed < 0, owner));
                }
            }
        }
    }
    for ((edge, lo, hi), (r, owner)) in walls {
        let mut ends = p.edges[edge].endpoints;
        if r {
            ends.swap(0, 1);
        }
        let pillar = |vertex: u32| {
            let ids = node_ids[vertex as usize];
            let caps = [ids[lo as usize], ids[hi as usize]];
            (caps[0] != caps[1]).then_some(EnvelopeEdge::Pillar { vertex, caps })
        };
        let mut cycle = vec![(EnvelopeEdge::Rail { edge, carrier: lo }, r)];
        if let Some(e) = pillar(ends[1]) {
            cycle.push((e, false));
        }
        cycle.push((EnvelopeEdge::Rail { edge, carrier: hi }, !r));
        if let Some(e) = pillar(ends[0]) {
            cycle.push((e, true));
        }
        faces.push((
            EnvelopeFace::Wall {
                edge,
                caps: [lo, hi],
            },
            cycle,
            owner,
        ));
    }
    let mut vertices = BTreeMap::new();
    let mut edges = BTreeMap::new();
    let mut owners = Vec::new();
    for (face, cycle, owner) in faces {
        owners.push(owner);
        let mut boundary = Vec::new();
        for (curve, r) in cycle {
            let index = *edges.entry(curve).or_insert_with(|| {
                let endpoints = match curve {
                    EnvelopeEdge::Pillar { vertex, caps } => caps.map(|c| (vertex, c)),
                    EnvelopeEdge::Rail { edge, carrier } => p.edges[edge]
                        .endpoints
                        .map(|v| (v, node_ids[v as usize][carrier as usize])),
                };
                let indices = endpoints.map(|point| {
                    *vertices.entry(point).or_insert_with(|| {
                        let i = t.vertices.len();
                        t.vertices.push(Vertex { point });
                        i
                    })
                });
                let i = t.edges.len();
                t.edges.push(Edge {
                    curve,
                    vertices: indices,
                    degenerate: false,
                });
                i
            });
            boundary.push((index, r));
        }
        add_face(&mut t, face, boundary);
    }
    assemble_shells(&mut t, p, &neighbors, &owners, flip)?;
    t.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(t)
}
/// A material component is connected across open facets only. Its unique
/// outer shell reaches its least source-u cut; compact, disjoint cavity
/// shells have strictly greater least u. Touching shells are refused.
fn assemble_shells(
    t: &mut EnvelopeTopology,
    p: &domains::DomainPartition,
    neighbors: &[Vec<usize>],
    owners: &[usize],
    flip: bool,
) -> Result<()> {
    let mut component = vec![usize::MAX; neighbors.len()];
    for &owner in owners {
        if component[owner] != usize::MAX {
            continue;
        }
        let mut todo = vec![owner];
        while let Some(i) = todo.pop() {
            if component[i] == usize::MAX {
                component[i] = owner;
                todo.extend(&neighbors[i]);
            }
        }
    }
    let mut uses = vec![Vec::new(); t.edges.len()];
    for (i, f) in t.faces.iter().enumerate() {
        for e in &t.loops[f.outer].coedges {
            uses[e.edge].push(i);
        }
    }
    let mut by_material = BTreeMap::<usize, Vec<(usize, usize)>>::new();
    let mut seen = vec![false; t.faces.len()];
    let mut vertex_shell = vec![usize::MAX; t.vertices.len()];
    for start in 0..t.faces.len() {
        if seen[start] {
            continue;
        }
        let shell = t.shells.len();
        let material = component[owners[start]];
        let mut todo = vec![start];
        let mut faces = Vec::new();
        let mut first_cut = usize::MAX;
        while let Some(i) = todo.pop() {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            if component[owners[i]] != material {
                return Err(fail(
                    "Boundary vertex or edge joins distinct material components",
                ));
            }
            faces.push(FaceUse {
                face: i,
                reversed: flip,
            });
            for e in &t.loops[t.faces[i].outer].coedges {
                todo.extend(&uses[e.edge]);
                for v in t.edges[e.edge].vertices {
                    if vertex_shell[v] != usize::MAX && vertex_shell[v] != shell {
                        return Err(fail("Distinct shells touch at a vertex"));
                    }
                    vertex_shell[v] = shell;
                    first_cut = first_cut.min(p.vertices[t.vertices[v].point.0 as usize].cut);
                }
            }
        }
        t.shells.push(Shell {
            closed: true,
            faces,
        });
        by_material
            .entry(material)
            .or_default()
            .push((first_cut, shell));
    }
    for mut shells in by_material.into_values() {
        shells.sort_unstable();
        if shells.get(1).is_some_and(|next| next.0 == shells[0].0) {
            return Err(fail("Outer boundary is not separated from its cavity"));
        }
        t.bodies.push(Body {
            outer_shell: shells[0].1,
            inner_shells: shells[1..].iter().map(|s| s.1).collect(),
        });
    }
    Ok(())
}
fn merge(ids: &mut [u8; 4], a: u8, b: u8) {
    let x = ids[a as usize];
    let y = ids[b as usize];
    for id in ids {
        if *id == x || *id == y {
            *id = x.min(y);
        }
    }
}
fn add_face(t: &mut EnvelopeTopology, surface: EnvelopeFace, boundary: Vec<(usize, bool)>) {
    let outer = t.loops.len();
    t.loops.push(Loop {
        coedges: boundary
            .into_iter()
            .map(|(e, r)| Coedge::new(e, r, t.edges[e].curve))
            .collect(),
    });
    t.faces.push(Face {
        surface,
        outer,
        holes: vec![],
    });
}
