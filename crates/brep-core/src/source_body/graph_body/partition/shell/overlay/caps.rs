//! Cancel complete shared sides of cells on the same original graph before
//! creating B-rep edges. Distinct open components remain separate. A disk
//! with holes has one positive outer cycle and negative interior cycles.
use super::*;

type Directed = (Point, Point);

pub(super) fn add(builder: &mut Builder, graphs: &[Graph<'_>; 4], tiles: &[&Tile]) -> Result<()> {
    // Insertion order matters. The first lower boundary locates the
    // exterior component even if this material contains cavities.
    let mut groups = Groups::new(tiles.len() * 2);
    let mut sides = BTreeMap::<(usize, bool, Directed), usize>::new();
    for (i, tile) in tiles.iter().enumerate() {
        let poly = &tile.polygon;
        for (index, graph, bottom) in [(2 * i, tile.low, true), (2 * i + 1, tile.high, false)] {
            for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
                if let Some(other) = sides.remove(&(graph, bottom, (b.clone(), a.clone()))) {
                    groups.join(index, other);
                } else {
                    let key = (graph, bottom, (a.clone(), b.clone()));
                    require(
                        sides.insert(key, index).is_none(),
                        "Overlapping caps have the same oriented rim",
                    )?;
                }
            }
        }
    }
    let mut rims = BTreeMap::<(usize, usize, bool), BTreeMap<Point, Point>>::new();
    for ((graph, bottom, (a, b)), index) in sides {
        let edges = rims.entry((groups.root(index), graph, bottom)).or_default();
        require(
            edges.insert(a, b).is_none(),
            "A graph cap rim is pinched at one of its vertices",
        )?;
    }
    for ((_, graph, bottom), edges) in rims {
        region(builder, &graphs[graph], bottom, edges)?;
    }
    Ok(())
}

fn region(
    builder: &mut Builder,
    graph: &Graph<'_>,
    bottom: bool,
    mut edges: BTreeMap<Point, Point>,
) -> Result<()> {
    let mut outer = None;
    let mut holes = vec![];
    while let Some((start, mut next)) = edges.pop_first() {
        let mut ring = vec![start];
        while next != ring[0] {
            let end = edges
                .remove(&next)
                .ok_or_else(|| error("Graph cap boundary is not closed"))?;
            ring.push(next);
            next = end;
        }
        let twice = ring
            .iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| &a[0] * &b[1] - &a[1] * &b[0])
            .sum::<Q>();
        require(!twice.is_zero(), "A graph cap has a collapsed rim")?;
        if twice.is_positive() {
            require(
                outer.replace(ring).is_none(),
                "Connected graph cap has more than one exterior",
            )?;
        } else {
            holes.push(ring);
        }
    }
    let ring = outer.ok_or_else(|| error("A graph cap lacks an outer cycle"))?;
    let face = builder.result.faces.len();
    builder.cap(&ring, graph, bottom)?;
    for hole in holes {
        let coedges = builder.cap_wire(&hole, graph)?;
        let id = builder.result.loops.len();
        builder.result.0.loops.push(Loop { coedges });
        builder.result.0.faces[face].holes.push(id);
    }
    Ok(())
}
