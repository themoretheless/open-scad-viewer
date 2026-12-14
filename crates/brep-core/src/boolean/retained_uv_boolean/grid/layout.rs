//! Recover the tensor layout from oriented uses of original 3D edges.
//! Every side has one complete use. A cycle is a cut at the chart
//! boundary, so both uses of that edge stay on the new outer wire.
use super::*;

const CORNERS: [[usize; 2]; 4] = [[0, 0], [1, 0], [1, 1], [0, 1]];
type Adjacency = [Option<(usize, usize)>; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Frame {
    pub swap: bool,
    pub flip: [bool; 2],
}

impl Frame {
    pub fn negative(self) -> bool {
        self.swap ^ self.flip[0] ^ self.flip[1]
    }
    fn corner(self, index: usize) -> [usize; 2] {
        let uv = CORNERS[index % 4];
        std::array::from_fn(|axis| uv[axis ^ usize::from(self.swap)] ^ usize::from(self.flip[axis]))
    }
    // Coedges run counterclockwise after normalization to a common
    // material normal. A reflection exchanges the two ends of each side.
    pub fn side(self, local: usize) -> usize {
        let start = self.corner(local + usize::from(self.negative()));
        CORNERS.iter().position(|&p| p == start).unwrap_or(4)
    }
    fn oriented(local: usize, target: usize, negative: bool) -> Result<Self> {
        (0..8)
            .map(|i| Self {
                swap: i & 4 != 0,
                flip: [i & 1 != 0, i & 2 != 0],
            })
            .find(|f| f.side(local) == target && f.negative() == negative)
            .ok_or_else(|| refused("No consistent orientation for a tensor face"))
    }
}

pub(super) struct Tile {
    pub frame: Frame,
    pub face: usize,
    pub sides: [usize; 4],
}
pub(super) struct Layout {
    pub tiles: Vec<Tile>,
    pub cols: usize,
    pub rows: usize,
    pub closed: [bool; 2],
    pub sense: bool,
    pub shell: usize,
}

fn sides(m: &Model, index: usize) -> Result<[usize; 4]> {
    let f = &m.faces[index];
    let domain = surface_uv_domains(&f.surface);
    let w = &m.loops[f.outer].coedges;
    let mut ids = [usize::MAX; 4];
    let corner = |i: usize| [domain[0][CORNERS[i % 4][0]], domain[1][CORNERS[i % 4][1]]];
    if w.len() != 4 || f.surface.periodic_u || f.surface.periodic_v {
        return Err(refused(
            "A grid tile must have four complete sides on a clamped chart",
        ));
    }
    for (slot, c) in w.iter().enumerate() {
        let p = &c.pcurve;
        if !cancellation::whole_use(m, c)
            || p.periodic
            || p.degree != 1
            || p.control_points.len() != 2
            || p.weights[0] != p.weights[1]
        {
            return Err(refused("Grid sides must have whole, affine pcurves"));
        }
        let i = (0..4)
            .find(|&i| p.control_points[0] == corner(i) && p.control_points[1] == corner(i + 1))
            .ok_or_else(|| {
                refused("Grid side must follow one complete counterclockwise domain edge")
            })?;
        if ids[i] != usize::MAX {
            return Err(refused("Two grid sides occupy one chart boundary"));
        }
        ids[i] = slot;
    }
    for axis in 0..2 {
        let k = if axis == 0 {
            &f.surface.knots_u
        } else {
            &f.surface.knots_v
        };
        if k[0] != domain[axis][0] || k.last() != Some(&domain[axis][1]) {
            return Err(refused("Grid support must be clamped"));
        }
    }
    Ok(ids)
}

struct Graph {
    links: BTreeMap<usize, Adjacency>,
    sides: BTreeMap<usize, [usize; 4]>,
}
impl Graph {
    fn new(m: &Model, selected: &BTreeSet<usize>) -> Result<Self> {
        let mut links = BTreeMap::new();
        let mut slots = BTreeMap::new();
        let mut uses = BTreeMap::<usize, Vec<(usize, usize, bool)>>::new();
        for &i in selected {
            let face = &m.faces[i];
            let indices = sides(m, i)?;
            slots.insert(i, indices);
            links.insert(i, [None; 4]);
            for (local, slot) in indices.into_iter().enumerate() {
                let c = &m.loops[face.outer].coedges[slot];
                if !m.edges[c.edge].degenerate {
                    uses.entry(c.edge).or_default().push((
                        i,
                        local,
                        c.reversed ^ sole_face_use(m, i)?.reversed,
                    ));
                }
            }
        }
        for refs in uses.values() {
            match refs[..] {
                [_] => {}
                [(i, a, s), (j, b, t)] if i != j && s != t => {
                    if let Some(row) = links.get_mut(&i) {
                        row[a] = Some((j, b))
                    }
                    if let Some(row) = links.get_mut(&j) {
                        row[b] = Some((i, a))
                    }
                }
                _ => {
                    return Err(refused(
                        "Ambiguous incidence or same-sense use at a grid seam",
                    ));
                }
            }
        }
        Ok(Self {
            links,
            sides: slots,
        })
    }

    fn component(&self, m: &Model, seed: usize) -> Result<Layout> {
        let sense = sole_face_use(m, seed)?.reversed;
        let shell = m
            .shells
            .iter()
            .position(|s| s.faces.iter().any(|u| u.face == seed))
            .ok_or_else(|| refused("No shell owns the first grid face"))?;
        let mut frames = BTreeMap::from([(seed, Frame::default())]);
        let mut todo = vec![seed];
        let mut neighbors = BTreeMap::<usize, [Option<usize>; 4]>::new();
        while let Some(i) = todo.pop() {
            let mut row = [None; 4];
            for (a, link) in self.links[&i].iter().enumerate() {
                let Some((j, b)) = *link else { continue };
                if !m.shells[shell].faces.iter().any(|u| u.face == j) {
                    return Err(refused("Grid cannot connect different shells"));
                }
                let side = frames[&i].side(a);
                let frame =
                    Frame::oriented(b, (side + 2) % 4, sole_face_use(m, j)?.reversed ^ sense)?;
                if let Some(old) = frames.insert(j, frame) {
                    if frame != old {
                        return Err(refused("The proposed grid has inconsistent local axes"));
                    }
                } else {
                    todo.push(j)
                }
                row[side] = Some(j);
            }
            neighbors.insert(i, row);
        }
        if frames.len() < 2 {
            return Err(refused("Each grid face needs a selected neighbor"));
        }
        let closed = [3, 0].map(|side| neighbors.values().all(|row| row[side].is_some()));
        let start = *neighbors
            .iter()
            .find(|(_, n)| (closed[0] || n[3].is_none()) && (closed[1] || n[0].is_none()))
            .ok_or_else(|| refused("A rectangular grid needs a common chart corner"))?
            .0;
        let count = |side: usize| -> Result<usize> {
            let mut k = start;
            for n in 1..=frames.len() {
                match neighbors[&k][side] {
                    None => return Ok(n),
                    Some(i) if i == start => return Ok(n),
                    Some(i) => k = i,
                }
            }
            Err(refused("Open chain enters an unrelated grid cycle"))
        };
        let (cols, rows) = (count(1)?, count(2)?);
        if cols * rows != frames.len() {
            return Err(refused("Selected faces do not fill a rectangular grid"));
        }
        let mut tiles = vec![];
        let mut seen = BTreeSet::new();
        let mut row = start;
        for y in 0..rows {
            let mut i = row;
            for x in 0..cols {
                if !seen.insert(i) {
                    return Err(refused("Grid visits a face twice"));
                }
                tiles.push(Tile {
                    face: i,
                    frame: frames[&i],
                    sides: self.sides[&i],
                });
                if x + 1 < cols {
                    i = neighbors[&i][1].ok_or_else(|| refused("Missing grid column"))?
                }
            }
            if y + 1 < rows {
                row = neighbors[&row][2].ok_or_else(|| refused("Missing grid row"))?
            }
        }
        for (k, tile) in tiles.iter().enumerate() {
            let (x, y) = (k % cols, k / cols);
            let at = |x: usize, y: usize| tiles[y * cols + x].face;
            let expected = [
                (y > 0 || closed[1]).then(|| at(x, (y + rows - 1) % rows)),
                (x + 1 < cols || closed[0]).then(|| at((x + 1) % cols, y)),
                (y + 1 < rows || closed[1]).then(|| at(x, (y + 1) % rows)),
                (x > 0 || closed[0]).then(|| at((x + cols - 1) % cols, y)),
            ];
            if neighbors[&tile.face] != expected {
                return Err(refused(
                    "Grid adjacency or seam shift does not agree with the layout",
                ));
            }
        }
        Ok(Layout {
            tiles,
            cols,
            rows,
            closed,
            shell,
            sense,
        })
    }
}

pub(super) fn recover(m: &Model, mut selected: BTreeSet<usize>) -> Result<Vec<Layout>> {
    let graph = Graph::new(m, &selected)?;
    let mut layouts = Vec::new();
    while let Some(seed) = selected.pop_first() {
        let layout = graph.component(m, seed)?;
        for tile in &layout.tiles {
            selected.remove(&tile.face);
        }
        layouts.push(layout);
    }
    Ok(layouts)
}
