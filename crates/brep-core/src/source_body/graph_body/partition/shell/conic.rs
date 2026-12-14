//! Cut the oriented outer rectangle along each certified open arc. Since
//! a nondegenerate conic is simple, paired endpoints split one disk into
//! two disks. Rim signs determine the material in every resulting cell.
use super::super::{Op, evaluate};
use super::{Builder, Coedge, Edge, Graph, Model, Point, Poly, Q, Result, error, number, require};
use num_traits::{One, Signed, Zero};
use nurbs_core::ss_intersection::{self as ss, OpenGraphConic};
use std::collections::BTreeSet;

#[derive(Clone)]
struct Side {
    a: Point,
    b: Point,
    arc: Option<(usize, bool)>,
}
impl Side {
    fn reverse(&self) -> Self {
        Self {
            a: self.b.clone(),
            b: self.a.clone(),
            arc: self.arc.map(|(index, r)| (index, !r)),
        }
    }
}
type Cell = Vec<Side>;

fn order([x, y]: &Point) -> Q {
    if y.is_zero() {
        x.clone()
    } else if x.is_one() {
        Q::one() + y
    } else if y.is_one() {
        number(3) - x
    } else {
        number(4) - y
    }
}

fn outer(cuts: &[Cell]) -> Cell {
    let mut vertices = BTreeSet::from([[0, 0], [1, 0], [1, 1], [0, 1]].map(|p| p.map(number)));
    for cut in cuts {
        vertices.insert(cut[0].a.clone());
        vertices.insert(cut[cut.len() - 1].b.clone());
    }
    let mut ring = vertices.into_iter().collect::<Vec<_>>();
    ring.sort_by_cached_key(order);
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| Side {
            a: a.clone(),
            b: b.clone(),
            arc: None,
        })
        .collect()
}

fn split(cells: &mut Vec<Cell>, cut: Cell) -> Result<()> {
    let a = &cut[0].a;
    let b = &cut[cut.len() - 1].b;
    let (which, i, j) = cells
        .iter()
        .enumerate()
        .find_map(|(k, cell)| {
            let i = cell.iter().position(|e| e.a == *a)?;
            let j = cell.iter().position(|e| e.a == *b)?;
            Some((k, i, j))
        })
        .ok_or_else(|| error("Conic endpoints interleave another branch"))?;
    let mut before = cells.remove(which);
    require(i != j, "Collapsed conic cut")?;
    before.rotate_left(i);
    let mut after = before.split_off((j + before.len() - i) % before.len());
    before.extend(cut.iter().rev().map(Side::reverse));
    after.extend(cut);
    cells.extend([before, after]);
    Ok(())
}

fn high(cell: &Cell, d: &Poly) -> Result<usize> {
    let mut result = None;
    for s in cell.iter().filter(|s| s.arc.is_none()) {
        let m = std::array::from_fn(|k| (&s.a[k] + &s.b[k]) / number(2));
        let sign = evaluate(d, &m);
        let owner = usize::from(sign.is_negative());
        require(
            !sign.is_zero() && result.is_none_or(|v| v == owner),
            "Inconsistent graph signs within one conic cell",
        )?;
        result = Some(owner);
    }
    result.ok_or_else(|| error("Missing conic rim interval"))
}

struct Partition<'a, 'b> {
    conic: &'a OpenGraphConic,
    graphs: &'a [Graph<'b>; 2],
}

impl Builder {
    fn conic_cap(
        &mut self,
        partition: &Partition<'_, '_>,
        cell: &Cell,
        owner: usize,
        bottom: bool,
    ) -> Result<()> {
        let graph = &partition.graphs[owner];
        let mut coedges = Vec::with_capacity(cell.len());
        for i in 0..cell.len() {
            let side = if graph.negative() {
                cell[cell.len() - 1 - i].reverse()
            } else {
                cell[i].clone()
            };
            let (a, b) = (side.a, side.b);
            let Some((k, reversed)) = side.arc else {
                coedges.push(self.edge(self.arc(graph, &a, &b), graph.uv(&a)?, graph.uv(&b)?)?);
                continue;
            };
            let curves = &partition.conic.edges[k];
            let pcurve = &curves.pcurves[owner];
            let pcurve = if reversed {
                pcurve.reverse()?
            } else {
                pcurve.clone()
            };
            let edge = if let Some(i) = self.conic_edges.get(&k) {
                *i
            } else {
                let [first, last] = partition.conic.endpoints[k];
                let start = &partition.conic.normalized[first];
                let end = &partition.conic.normalized[last];
                let points = self.arc(graph, start, end);
                let vertices = [self.vertex(&points[0])?, self.vertex(&points[4])?];
                let index = self.result.edges.len();
                self.result.0.edges.push(Edge {
                    vertices,
                    curve: curves.world.clone(),
                    degenerate: false,
                });
                self.conic_edges.insert(k, index);
                index
            };
            coedges.push(Coedge::new(edge, reversed, pcurve));
        }
        self.push(
            graph.support.source().clone(),
            coedges,
            graph.negative() ^ bottom,
        );
        Ok(())
    }
    fn conic_walls(&mut self, cell: &Cell, upper: &Graph<'_>, lower: &Graph<'_>) -> Result<()> {
        for side in cell.iter().filter(|s| s.arc.is_none()) {
            self.wall(
                self.arc(lower, &side.a, &side.b),
                self.arc(upper, &side.a, &side.b),
            )?;
        }
        Ok(())
    }
}

pub(in super::super) fn assemble(
    graphs: &[Graph<'_>; 2],
    floor: &Graph<'_>,
    d: &Poly,
    xy: [[f64; 2]; 2],
    tol: f64,
    op: Op,
) -> Result<Model> {
    let conic = ss::qualify_open_graph_conic(
        graphs[0].support.source(),
        graphs[1].support.source(),
        ss::GraphCurveTolerances {
            world: tol / 16.,
            uv: 1e-10,
        },
        ss::QuadraticGraphSSLimits {
            max_operations: 4096,
        },
        ss::GraphCurveBuildLimits {
            max_operations: 100_000,
        },
    )?;
    let cuts = conic
        .branches
        .iter()
        .map(|branch| {
            branch
                .edges
                .iter()
                .map(|&k| {
                    let [a, b] = conic.endpoints[k];
                    Side {
                        a: conic.normalized[a].clone(),
                        b: conic.normalized[b].clone(),
                        arc: Some((k, false)),
                    }
                })
                .collect::<Cell>()
        })
        .collect::<Vec<_>>();
    let rim = outer(&cuts);
    let mut cells = vec![rim.clone()];
    for cut in cuts {
        split(&mut cells, cut)?;
    }
    let part = Partition {
        conic: &conic,
        graphs,
    };
    if let Op::Difference { minuend } = op {
        let mut result = None;
        for cell in cells {
            if high(&cell, d)? != minuend {
                continue;
            }
            let mut b = Builder::new(xy, tol)?;
            b.conic_cap(&part, &cell, minuend, false)?;
            b.conic_cap(&part, &cell, 1 - minuend, true)?;
            b.conic_walls(&cell, &graphs[minuend], &graphs[1 - minuend])?;
            let m = b.finish()?;
            result = Some(match result {
                None => m,
                Some(prev) => crate::boolean_support::concatenate_bodies(&prev, &m)?,
            });
        }
        return result.map_or_else(|| Model::empty(tol), Ok);
    }
    let mut result = Builder::new(xy, tol)?;
    result.cap(&rim.into_iter().map(|e| e.a).collect(), floor, true)?;
    for cell in cells {
        let upper = high(&cell, d)?;
        let index = if op == Op::Union { upper } else { 1 - upper };
        result.conic_cap(&part, &cell, index, false)?;
        result.conic_walls(&cell, &graphs[index], floor)?;
    }
    result.finish()
}
