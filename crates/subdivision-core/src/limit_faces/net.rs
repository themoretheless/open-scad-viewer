//! A quad mesh that remembers which base quad each cell came from: every base quad holds a
//! square grid of vertex numbers, so refining keeps the places of all points.
use super::*;

pub(super) struct Net {
    pub points: Vec<Point>,
    /// Cells along a side of each base quad.
    pub n: usize,
    /// `(n + 1)²` vertex numbers per base quad, u first.
    pub grids: Vec<Vec<usize>>,
    pub sharp: FxHashSet<(usize, usize)>,
    pub corner: Vec<bool>,
}

impl Net {
    pub fn from_cage(cage: &Cage, sharp: &Sharp) -> Result<(Self, Vec<usize>)> {
        let edges = cage.topology()?;
        let mut kept: FxHashSet<(usize, usize)> = edges
            .iter()
            .filter(|(_, uses)| uses.len() == 1)
            .map(|(&key, _)| key)
            .collect();
        for &[a, b] in &sharp.edges {
            if !edges.contains_key(&edge(a, b)) {
                return Err(error("A sharp edge is not an edge of the cage"));
            }
            kept.insert(edge(a, b));
        }
        let mut corner = vec![false; cage.vertices.len()];
        for &v in &sharp.corners {
            *corner
                .get_mut(v)
                .ok_or_else(|| error("A sharp corner is not a vertex of the cage"))? = true;
        }
        let mut around = vec![Vec::new(); corner.len()];
        for (f, face) in cage.faces.iter().enumerate() {
            face.iter().for_each(|&v| around[v].push(f));
        }
        loop {
            let mut ends = vec![0; corner.len()];
            kept.iter().for_each(|&(a, b)| {
                ends[a] += 1;
                ends[b] += 1;
            });
            for v in 0..corner.len() {
                corner[v] |= around[v].len() == 1 || ends[v] >= 3;
            }
            let before = kept.len();
            for v in (0..corner.len()).filter(|&v| corner[v] && ends[v] >= 2) {
                keep_inward(cage, v, &around[v], &mut kept);
            }
            if kept.len() == before {
                break;
            }
        }
        if cage.faces.iter().all(|f| f.len() == 4) {
            let grids = cage
                .faces
                .iter()
                .map(|f| vec![f[0], f[1], f[3], f[2]])
                .collect();
            let net = Self {
                points: cage.vertices.clone(),
                n: 1,
                grids,
                sharp: kept,
                corner,
            };
            return Ok((net, (0..cage.faces.len()).collect()));
        }
        // One step turns faces with any number of corners into quads.
        let centres: Vec<Point> = cage
            .faces
            .iter()
            .map(|f| avg(f.iter().map(|&v| cage.vertices[v]), f.len()))
            .collect();
        let around = Around::new(cage.vertices.len(), &edges, &cage.faces);
        let mut points: Vec<Point> = (0..cage.vertices.len())
            .map(|v| around.moved(v, &cage.vertices, &centres, &kept, corner[v]))
            .collect();
        let mut middle = FxHashMap::default();
        let mut halves = FxHashSet::default();
        // The order of new points must not depend on the hashing.
        let mut order: Vec<_> = edges.iter().collect();
        order.sort_unstable_by_key(|(key, _)| **key);
        for (&(a, b), uses) in order {
            let at = points.len();
            middle.insert((a, b), at);
            let ends = [cage.vertices[a], cage.vertices[b]];
            if kept.contains(&(a, b)) {
                points.push(avg(ends.into_iter(), 2));
                halves.extend([edge(a, at), edge(b, at)]);
            } else {
                let all = [ends[0], ends[1], centres[uses[0].0], centres[uses[1].0]];
                points.push(avg(all.into_iter(), 4));
            }
        }
        let first = points.len();
        points.extend(&centres);
        let (mut grids, mut sources) = (Vec::new(), Vec::new());
        for (f, face) in cage.faces.iter().enumerate() {
            for (i, &v) in face.iter().enumerate() {
                let next = middle[&edge(v, face[(i + 1) % face.len()])];
                let before = middle[&edge(face[(i + face.len() - 1) % face.len()], v)];
                grids.push(vec![v, next, before, first + f]);
                sources.push(f);
            }
        }
        corner.resize(points.len(), false);
        let net = Self {
            points,
            n: 1,
            grids,
            sharp: halves,
            corner,
        };
        Ok((net, sources))
    }

    pub fn at(&self, grid: usize, i: usize, j: usize) -> usize {
        self.grids[grid][i + j * (self.n + 1)]
    }

    /// Corners of a cell, counter-clockwise from its lower left one.
    pub fn cell(&self, grid: usize, i: usize, j: usize) -> [usize; 4] {
        [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| self.at(grid, i, j))
    }

    pub fn refine(&self) -> Self {
        let mesh = Mesh::new(self);
        let cells = mesh.cells.len();
        let centres: Vec<Point> = mesh
            .cells
            .iter()
            .map(|c| avg(c.iter().map(|&v| self.points[v]), 4))
            .collect();
        let mut points: Vec<Point> = (0..self.points.len())
            .map(|v| {
                mesh.around
                    .moved(v, &self.points, &centres, &self.sharp, self.corner[v])
            })
            .collect();
        let mut middle = FxHashMap::with_capacity_and_hasher(mesh.sides.len(), Default::default());
        let mut sharp = FxHashSet::default();
        let first_middle = points.len();
        for (f, cell) in mesh.cells.iter().enumerate() {
            for k in 0..4 {
                let key = edge(cell[k], cell[(k + 1) % 4]);
                let uses = &mesh.sides[&key];
                if uses[0] != f {
                    continue;
                }
                let at = points.len();
                middle.insert(key, at);
                let ends = [self.points[key.0], self.points[key.1]];
                if self.sharp.contains(&key) || uses[1] == NONE {
                    points.push(avg(ends.into_iter(), 2));
                    sharp.extend([edge(key.0, at), edge(key.1, at)]);
                } else {
                    let all = [ends[0], ends[1], centres[uses[0]], centres[uses[1]]];
                    points.push(avg(all.into_iter(), 4));
                }
            }
        }
        debug_assert_eq!(points.len() - first_middle, mesh.sides.len());
        let first = points.len();
        points.extend(&centres);
        let (n, m) = (self.n, 2 * self.n);
        let grids = (0..self.grids.len())
            .map(|g| {
                let mut out = Vec::with_capacity((m + 1) * (m + 1));
                for j in 0..=m {
                    for i in 0..=m {
                        let (a, b) = (i / 2, j / 2);
                        let here = self.at(g, a, b);
                        out.push(match (i % 2, j % 2) {
                            (0, 0) => here,
                            (1, 0) => middle[&edge(here, self.at(g, a + 1, b))],
                            (0, 1) => middle[&edge(here, self.at(g, a, b + 1))],
                            _ => first + g * n * n + a + b * n,
                        });
                    }
                }
                out
            })
            .collect();
        debug_assert_eq!(cells, self.grids.len() * n * n);
        let mut corner = self.corner.clone();
        corner.resize(points.len(), false);
        Self {
            points,
            n: m,
            grids,
            sharp,
            corner,
        }
    }
}

/// The rules draw the edges inside a sharp corner to the middle of its sharp edges, and in a
/// corner that turns inwards the middle is outside. There the inner edges stay sharp as well.
fn keep_inward(cage: &Cage, v: usize, around: &[usize], kept: &mut FxHashSet<(usize, usize)>) {
    let ends = |f: usize| {
        let face = &cage.faces[f];
        let k = face.iter().position(|&x| x == v).unwrap_or(0);
        [
            face[(k + 1) % face.len()],
            face[(k + face.len() - 1) % face.len()],
        ]
    };
    for &first in around {
        let mut at = ends(first);
        if !kept.contains(&edge(v, at[0])) {
            continue;
        }
        let (mut angle, mut inner) = (0., Vec::new());
        for _ in 0..around.len() {
            let [a, b] = at.map(|x| math_core::sub(cage.vertices[x], cage.vertices[v]));
            angle += math_core::norm(math_core::cross(a, b)).atan2(math_core::dot(a, b));
            if kept.contains(&edge(v, at[1])) {
                break;
            }
            inner.push(edge(v, at[1]));
            let Some(next) = around.iter().map(|&f| ends(f)).find(|e| e[0] == at[1]) else {
                break;
            };
            at = next;
        }
        if angle > 190_f64.to_radians() {
            kept.extend(inner);
        }
    }
}

pub(super) const NONE: usize = usize::MAX;

/// Faces and neighbours of every vertex.
pub(super) struct Around {
    pub faces: Vec<Vec<usize>>,
    pub next: Vec<Vec<usize>>,
}

impl Around {
    fn new(count: usize, edges: &crate::Edges, faces: &[Vec<usize>]) -> Self {
        let mut out = Self {
            faces: vec![Vec::new(); count],
            next: vec![Vec::new(); count],
        };
        for (f, face) in faces.iter().enumerate() {
            face.iter().for_each(|&v| out.faces[v].push(f));
        }
        let mut order: Vec<_> = edges.keys().collect();
        order.sort_unstable();
        for &(a, b) in order {
            out.next[a].push(b);
            out.next[b].push(a);
        }
        out
    }

    /// Place of an old vertex after one step.
    fn moved(
        &self,
        v: usize,
        points: &[Point],
        centres: &[Point],
        sharp: &FxHashSet<(usize, usize)>,
        corner: bool,
    ) -> Point {
        let p = points[v];
        if corner {
            return p;
        }
        let next = &self.next[v];
        let kept: Vec<usize> = next
            .iter()
            .copied()
            .filter(|&b| sharp.contains(&edge(v, b)))
            .collect();
        if let [a, b] = kept[..] {
            return std::array::from_fn(|k| (6. * p[k] + points[a][k] + points[b][k]) / 8.);
        }
        let n = next.len() as f64;
        let f = avg(
            self.faces[v].iter().map(|&f| centres[f]),
            self.faces[v].len(),
        );
        let r = avg(next.iter().map(|&b| points[b]), next.len());
        // The middles of the edges are halfway between the vertex and its neighbours.
        std::array::from_fn(|k| (f[k] + r[k] + p[k] + (n - 3.) * p[k]) / n)
    }
}

/// Neighbours of the cells of a net.
pub(super) struct Mesh<'a> {
    pub net: &'a Net,
    pub cells: Vec<[usize; 4]>,
    pub sides: FxHashMap<(usize, usize), [usize; 2]>,
    pub around: Around,
}

impl<'a> Mesh<'a> {
    pub fn new(net: &'a Net) -> Self {
        let n = net.n;
        let cells: Vec<[usize; 4]> = (0..net.grids.len())
            .flat_map(|g| (0..n * n).map(move |c| (g, c)))
            .map(|(g, c)| net.cell(g, c % n, c / n))
            .collect();
        let mut sides: FxHashMap<(usize, usize), [usize; 2]> =
            FxHashMap::with_capacity_and_hasher(2 * cells.len(), Default::default());
        let mut around = Around {
            faces: vec![Vec::new(); net.points.len()],
            next: vec![Vec::new(); net.points.len()],
        };
        for (f, cell) in cells.iter().enumerate() {
            for k in 0..4 {
                let (a, b) = (cell[k], cell[(k + 1) % 4]);
                around.faces[a].push(f);
                match sides.entry(edge(a, b)) {
                    std::collections::hash_map::Entry::Occupied(mut at) => at.get_mut()[1] = f,
                    std::collections::hash_map::Entry::Vacant(at) => {
                        at.insert([f, NONE]);
                        around.next[a].push(b);
                        around.next[b].push(a);
                    }
                }
            }
        }
        Self {
            net,
            cells,
            sides,
            around,
        }
    }

    pub fn is_sharp(&self, a: usize, b: usize) -> bool {
        self.net.sharp.contains(&edge(a, b)) || self.sides[&edge(a, b)][1] == NONE
    }

    /// The cell on the other side of a smooth edge.
    fn across(&self, cell: usize, a: usize, b: usize) -> Option<usize> {
        if self.is_sharp(a, b) {
            return None;
        }
        let uses = self.sides[&edge(a, b)];
        Some(if uses[0] == cell { uses[1] } else { uses[0] })
    }

    /// The two vertices of a cell after `a`, `b`, the one beside `a` first.
    fn beyond(&self, cell: usize, a: usize, b: usize) -> Option<[usize; 2]> {
        let c = self.cells[cell];
        let k = c.iter().position(|&v| v == a)?;
        if c[(k + 1) % 4] == b {
            Some([c[(k + 3) % 4], c[(k + 2) % 4]])
        } else if c[(k + 3) % 4] == b {
            Some([c[(k + 1) % 4], c[(k + 2) % 4]])
        } else {
            None
        }
    }

    /// The exact patch of a cell, or nothing beside an irregular corner.
    pub fn regular(&self, grid: usize, i: usize, j: usize) -> Option<Bezier> {
        let n = self.net.n;
        let cell = grid * n * n + i + j * n;
        let c = self.cells[cell];
        let points = &self.net.points;
        // Sides: below, right, above, left. The row of vertices behind each.
        let mut behind = [None; 4];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            if let Some(other) = self.across(cell, a, b) {
                behind[k] = Some((other, self.beyond(other, a, b)?));
            }
        }
        for k in 0..4 {
            if !self.corner_is_regular(c[k], behind[k], behind[(k + 3) % 4]) {
                return None;
            }
        }
        // Controls of the uniform spline, the cell itself at 1..=2. A sharp edge continues
        // the row behind it so that the edge is a spline of its own vertices.
        let mut q = [[[0.; 3]; 4]; 4];
        let inside = [(1, 1), (2, 1), (2, 2), (1, 2)];
        for k in 0..4 {
            q[inside[k].0][inside[k].1] = points[c[k]];
        }
        let mirrored = |edge: Point, inner: Point| -> Point {
            std::array::from_fn(|k| 2. * edge[k] - inner[k])
        };
        let outside = [
            [(1, 0), (2, 0)],
            [(3, 1), (3, 2)],
            [(2, 3), (1, 3)],
            [(0, 2), (0, 1)],
        ];
        for k in 0..4 {
            let inner = [inside[(k + 3) % 4], inside[(k + 2) % 4]];
            for side in 0..2 {
                let (at, on) = (outside[k][side], inside[(k + side) % 4]);
                q[at.0][at.1] = match behind[k] {
                    Some((_, row)) => points[row[side]],
                    None => mirrored(q[on.0][on.1], q[inner[side].0][inner[side].1]),
                };
            }
        }
        for k in 0..4 {
            let (ci, cj) = [(0, 0), (3, 0), (3, 3), (0, 3)][k];
            let step = |x: usize| if x == 0 { [1, 2] } else { [2, 1] };
            q[ci][cj] = match (behind[k], behind[(k + 3) % 4]) {
                (Some((below, _)), Some((left, _))) => {
                    let f = *self.around.faces[c[k]]
                        .iter()
                        .find(|&&f| f != cell && f != below && f != left)?;
                    let at = self.cells[f].iter().position(|&v| v == c[k])?;
                    points[self.cells[f][(at + 2) % 4]]
                }
                // The side `k` runs along u for the first and the third side.
                (below, _) => {
                    let along_v = (k % 2 == 0) == below.is_none();
                    if along_v {
                        let [a, b] = step(cj);
                        mirrored(q[ci][a], q[ci][b])
                    } else {
                        let [a, b] = step(ci);
                        mirrored(q[a][cj], q[b][cj])
                    }
                }
            };
        }
        Some(to_bezier(&q))
    }

    /// Whether the cell sees nothing but a regular grid around one of its vertices, given
    /// the cells behind the two sides that meet there.
    fn corner_is_regular(
        &self,
        v: usize,
        after: Option<(usize, [usize; 2])>,
        before: Option<(usize, [usize; 2])>,
    ) -> bool {
        let sharp = self.around.next[v]
            .iter()
            .filter(|&&b| self.is_sharp(v, b))
            .count();
        let corner = self.net.corner[v];
        // The side after starts at the vertex, the side before ends there.
        match (after, before) {
            (Some(_), Some(_)) => sharp == 0 && !corner && self.around.faces[v].len() == 4,
            (None, None) => corner,
            (Some((_, row)), None) => sharp == 2 && !corner && self.is_sharp(v, row[0]),
            (None, Some((_, row))) => sharp == 2 && !corner && self.is_sharp(v, row[1]),
        }
    }

    /// Sides of the base quads that are sharp, by the numbers of their end vertices.
    pub fn sharp_sides(&self) -> Vec<[usize; 2]> {
        let (net, n) = (self.net, self.net.n);
        let mut out: Vec<[usize; 2]> = (0..net.grids.len())
            .flat_map(|g| {
                [
                    ([(0, 0), (1, 0)], (n, 0)),
                    ([(n, 0), (n, 1)], (n, n)),
                    ([(0, n), (1, n)], (n, n)),
                    ([(0, 0), (0, 1)], (0, n)),
                ]
                .map(|(first, last)| {
                    let [a, b] = first.map(|(i, j)| net.at(g, i, j));
                    (a, b, net.at(g, last.0, last.1))
                })
            })
            .filter(|&(a, b, _)| self.is_sharp(a, b))
            .map(|(a, _, end)| [a.min(end), a.max(end)])
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

fn to_bezier(q: &Bezier) -> Bezier {
    let row = |p: [Point; 4]| -> [Point; 4] {
        let mix = |w: [f64; 4]| -> Point {
            std::array::from_fn(|k| (0..4).map(|i| w[i] * p[i][k]).sum::<f64>() / 6.)
        };
        [
            mix([1., 4., 1., 0.]),
            mix([0., 4., 2., 0.]),
            mix([0., 2., 4., 0.]),
            mix([0., 1., 4., 1.]),
        ]
    };
    let along_v = q.map(row);
    let mut out = [[[0.; 3]; 4]; 4];
    for j in 0..4 {
        let column = row(std::array::from_fn(|i| along_v[i][j]));
        for i in 0..4 {
            out[i][j] = column[i];
        }
    }
    out
}
