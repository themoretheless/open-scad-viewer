//! Join volume cells across the relative interiors of their vertical
//! interfaces. A common edge or vertex alone never joins two interiors.
use super::super::overlay::Tile;
use super::*;
use std::collections::BTreeSet;
mod caps;
mod walls;
type Heights = BTreeMap<[Q; 2], BTreeSet<Q>>;

struct Groups(Vec<usize>);
impl Groups {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }
    fn root(&self, mut i: usize) -> usize {
        while self.0[i] != i {
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let i = self.root(a);
        let j = self.root(b);
        self.0[i.max(j)] = i.min(j);
    }
}
struct Side {
    tile: usize,
    forward: bool,
    low: Arc,
    high: Arc,
}
struct Wall {
    owner: usize,
    low: Arc,
    high: Arc,
}

fn sides(
    builder: &Builder,
    graphs: &[Graph<'_>; 4],
    tiles: &[Tile],
) -> BTreeMap<[Point; 2], Vec<Side>> {
    let mut by_edge = BTreeMap::<_, Vec<Side>>::new();
    for (index, tile) in tiles.iter().enumerate() {
        let poly = &tile.polygon;
        for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
            let forward = a < b;
            let (a, b) = if forward { (a, b) } else { (b, a) };
            let low = builder.arc(&graphs[tile.low], a, b);
            let high = builder.arc(&graphs[tile.high], a, b);
            if low == high {
                continue;
            }
            by_edge
                .entry([a.clone(), b.clone()])
                .or_default()
                .push(Side {
                    tile: index,
                    forward,
                    low,
                    high,
                });
        }
    }
    by_edge
}

fn interfaces(group: &mut Groups, sides: Vec<Side>, walls: &mut Vec<Wall>) -> Result<()> {
    let mut levels = sides
        .iter()
        .flat_map(|s| [&s.low, &s.high])
        .collect::<Vec<_>>();
    // The sum orders the candidates. Require the complete Bernstein proof
    // below (the strict order of endpoints would not suffice).
    levels.sort_by_cached_key(|arc| arc.iter().map(|p| &p[2]).sum::<Q>());
    levels.dedup();
    for pair in levels.windows(2) {
        require(
            pair[0].iter().zip(pair[1]).all(|(a, b)| a[2] <= b[2]),
            "The order of a graph wall is not established on the entire rim",
        )?;
    }
    let mut owners = vec![[None; 2]; levels.len() - 1];
    for side in &sides {
        let index = |target: &Arc| {
            levels
                .iter()
                .position(|&arc| arc == target)
                .ok_or_else(|| error("Missing graph rim"))
        };
        let (lo, hi) = (index(&side.low)?, index(&side.high)?);
        require(lo < hi, "Reversed vertical graph interval")?;
        for row in &mut owners[lo..hi] {
            require(
                row[usize::from(side.forward)].replace(side.tile).is_none(),
                "Overlapping graph tiles on one side of a rim",
            )?;
        }
    }
    for (i, pair) in owners.into_iter().enumerate() {
        match pair {
            [Some(a), Some(b)] => group.join(a, b),
            [None, Some(owner)] => walls.push(Wall {
                owner,
                low: levels[i].clone(),
                high: levels[i + 1].clone(),
            }),
            [Some(owner), None] => walls.push(Wall {
                owner,
                low: reversed(levels[i]),
                high: reversed(levels[i + 1]),
            }),
            [None, None] => {}
        }
    }
    Ok(())
}

fn complete(builder: Builder) -> Result<Model> {
    // A connected cell component may still have several boundary shells.
    // Each noncollapsed edge must have exactly two opposite uses. The first
    // lower cap in bottom-to-top order faces the exterior. A disconnected
    // boundary of this same connected solid bounds an interior void.
    let mut faces = Groups::new(builder.uses.len());
    let mut seen = vec![None; builder.result.edges.len()];
    let mut closed = vec![false; builder.result.edges.len()];
    for use_ in &builder.uses {
        let face = &builder.result.faces[use_.face];
        let sides = std::iter::once(&face.outer)
            .chain(&face.holes)
            .flat_map(|&wire| &builder.result.loops[wire].coedges);
        for side in sides {
            let dir = use_.reversed ^ side.reversed;
            if let Some((opposite, other)) = seen[side.edge] {
                require(
                    !closed[side.edge] && dir != opposite && other != use_.face,
                    "Non-manifold graph edge",
                )?;
                closed[side.edge] = true;
                faces.join(use_.face, other);
            } else {
                seen[side.edge] = Some((dir, use_.face));
            }
        }
    }
    require(
        closed.iter().all(|&x| x)
            && crate::sweep_smoothness::complete::vertex_links(&builder.result),
        "Unclosed or pinched graph boundary",
    )?;
    let mut shells = BTreeMap::<_, Vec<FaceUse>>::new();
    for u in builder.uses {
        shells.entry(faces.root(u.face)).or_default().push(u);
    }
    let mut model = builder.result;
    for uses in shells.into_values() {
        model.0.shells.push(Shell {
            closed: true,
            faces: uses,
        });
    }
    let inner_shells = (1..model.shells.len()).collect();
    model.0.bodies.push(Body {
        outer_shell: 0,
        inner_shells,
    });
    model.rebuild_topology_ids();
    model.validate()?;
    Ok(model)
}

pub(in crate::source_body::graph_body::partition) fn sew(
    graphs: &[Graph<'_>; 4],
    tiles: &[Tile],
    range: [[f64; 2]; 2],
    tol: f64,
) -> Result<Model> {
    if tiles.is_empty() {
        return Model::empty(tol);
    }
    let probe = Builder::new(range, tol)?;
    let mut group = Groups::new(tiles.len());
    let mut walls = Vec::new();
    for list in sides(&probe, graphs, tiles).into_values() {
        interfaces(&mut group, list, &mut walls)?;
    }
    let mut builders = BTreeMap::new();
    let mut components = BTreeMap::<_, Vec<&Tile>>::new();
    for (i, tile) in tiles.iter().enumerate() {
        components.entry(group.root(i)).or_default().push(tile);
    }
    for (root, tiles) in components {
        let mut builder = Builder::new(range, tol)?;
        caps::add(&mut builder, graphs, &tiles)?;
        builders.insert(root, (builder, Heights::new()));
    }
    // Split every vertical edge at all incident wall heights, including the
    // hidden endpoint of a shorter neighbouring strip. No geometric welding.
    for wall in &walls {
        let Some((_, cuts)) = builders.get_mut(&group.root(wall.owner)) else {
            return Err(error("Missing graph wall owner"));
        };
        for arc in [&wall.low, &wall.high] {
            for [x, y, z] in [&arc[0], &arc[4]] {
                cuts.entry([x.clone(), y.clone()])
                    .or_default()
                    .insert(z.clone());
            }
        }
    }
    for wall in walls {
        let Some((builder, cuts)) = builders.get_mut(&group.root(wall.owner)) else {
            return Err(error("Missing graph wall owner"));
        };
        walls::add(builder, wall, cuts)?;
    }
    let mut result = None;
    for (builder, _) in builders.into_values() {
        let model = complete(builder)?;
        result = Some(match result {
            None => model,
            Some(previous) => crate::boolean_support::concatenate_bodies(&previous, &model)?,
        });
    }
    result.ok_or_else(|| error("Missing graph cell boundary"))
}
