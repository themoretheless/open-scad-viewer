//! Material intervals over an exact XY arrangement. Each operand has one
//! floor and one polynomial roof; their rectangles need not agree. All
//! charts are retained. The common normalized clock is for predicates only.
use super::*;
type Bounds = [[Q; 2]; 2];

pub(super) struct Tile {
    pub polygon: Polygon,
    pub low: usize,
    pub high: usize,
}

// Substitute t = start + length*s independently along each direction.
fn substitute(mut p: Poly, clock: &Bounds) -> Poly {
    for (axis, [a, b]) in clock.iter().enumerate() {
        for i in 0..3 {
            let read = |k: usize| {
                if axis == 0 {
                    p[k][i].clone()
                } else {
                    p[i][k].clone()
                }
            };
            let [c, l, h] = [0, 1, 2].map(read);
            let powers = [c + a * (&l + a * &h), b * (&l + (a + a) * &h), b * b * h];
            for (k, value) in powers.into_iter().enumerate() {
                if axis == 0 {
                    p[k][i] = value
                } else {
                    p[i][k] = value
                }
            }
        }
    }
    p
}

fn graph<'a>(s: &'a Support, rect: &Bounds, world: &Bounds) -> Result<Graph<'a>> {
    let mut g = Graph::new(s)?;
    let [x, dx, y, dy] = s.xy_frame();
    for (i, (start, delta)) in [(x, dx), (y, dy)].into_iter().enumerate() {
        let a = q(start)?;
        let b = &a + q(delta)?;
        let mut endpoints = [a, b];
        endpoints.sort();
        let [lo, hi] = &world[i];
        let limits = endpoints.map(|v| (v - lo) / (hi - lo));
        require(limits == rect[i], "Inexact common graph footprint")?;
    }
    let clock = rect
        .clone()
        .map(|[lo, hi]| [-&lo / (&hi - &lo), Q::one() / (hi - lo)]);
    g.poly = substitute(g.poly, &clock);
    g.window = rect.clone();
    Ok(g)
}

/// Strict sign in the open rectangle by the nonnegative Bernstein basis.
/// The closure may include equal endpoints or complete equal edges.
fn ordered(poly: &Poly, overlap: &Bounds) -> bool {
    let mut b = substitute(
        poly.clone(),
        &overlap.clone().map(|[lo, hi]| [lo.clone(), hi - lo]),
    );
    for axis in 0..2 {
        for i in 0..3 {
            let read = |k: usize| {
                if axis == 0 {
                    b[k][i].clone()
                } else {
                    b[i][k].clone()
                }
            };
            let [c, l, h] = [0, 1, 2].map(read);
            let controls = [c.clone(), &c + &l / (Q::one() + Q::one()), c + l + h];
            for (k, x) in controls.into_iter().enumerate() {
                if axis == 0 { b[k][i] = x } else { b[i][k] = x }
            }
        }
    }
    !b.iter().flatten().any(Signed::is_negative) || !b.iter().flatten().any(Signed::is_positive)
}

fn cuts(graphs: &[Graph<'_>; 4], rect: &[Bounds; 2], overlap: &Bounds) -> Result<Vec<Line>> {
    let mut lines = vec![];
    for r in rect {
        for (axis, sides) in r.iter().enumerate() {
            for t in sides {
                if t.is_zero() || t.is_one() {
                    continue;
                }
                let mut line = [Q::zero(), Q::zero(), -t];
                line[axis] = Q::one();
                lines.push(Line(line));
            }
        }
    }
    // Own roof > floor was already certified by the source-body proof.
    // For every other pair, prove fixed order or divide the *entire*
    // difference into lines and a certified root-free remainder.
    for a in &graphs[..2] {
        for b in &graphs[2..] {
            let d = std::array::from_fn(|i| std::array::from_fn(|j| &a.poly[i][j] - &b.poly[i][j]));
            if ordered(&d, overlap) {
                continue;
            }
            for line in factors::lines(d)? {
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
    }
    Ok(lines)
}

fn material(op: Op, z: &Q, heights: &[Q; 4], inside: [bool; 2]) -> bool {
    let [a, b] = [0, 1].map(|k| inside[k] && &heights[2 * k] < z && z < &heights[2 * k + 1]);
    match op {
        Op::Union => a || b,
        Op::Intersection => a && b,
        Op::Difference { minuend: 0 } => a && !b,
        Op::Difference { .. } => b && !a,
    }
}

fn intervals(
    graphs: &[Graph<'_>; 4],
    poly: Polygon,
    rect: &[Bounds; 2],
    op: Op,
    out: &mut Vec<Tile>,
) -> Result<()> {
    require(poly.len() >= 3, "Collapsed XY arrangement cell")?;
    let mid = std::array::from_fn(|k| {
        poly.iter().map(|p| &p[k]).sum::<Q>() / Q::from_integer(poly.len().into())
    });
    let inside = [0, 1].map(|i| (0..2).all(|k| rect[i][k][0] < mid[k] && mid[k] < rect[i][k][1]));
    let z = [0, 1, 2, 3].map(|i| evaluate(&graphs[i].poly, &mid));
    let mut levels = (0..4).filter(|&i| inside[i / 2]).collect::<Vec<usize>>();
    levels.sort_by(|&i, &j| z[i].cmp(&z[j]));
    for pair in levels.windows(2) {
        let [i, j] = [pair[0], pair[1]];
        require(
            z[i] != z[j] || graphs[i].poly == graphs[j].poly,
            "Unresolved graph order in an open cell",
        )?;
    }
    levels.dedup_by(|i, j| z[*i] == z[*j]);
    let mut start = None;
    // Bottom to top. The first tile of a connected component therefore
    // begins on its exterior shell, including when cavities are present.
    for (pos, &i) in levels.iter().enumerate() {
        let after = levels.get(pos + 1).is_some_and(|&j| {
            let t = (&z[i] + &z[j]) / (Q::one() + Q::one());
            material(op, &t, &z, inside)
        });
        if after {
            start.get_or_insert(i);
        } else if let Some(low) = start.take() {
            out.push(Tile {
                polygon: poly.clone(),
                low,
                high: i,
            });
        }
    }
    Ok(())
}

pub(crate) fn overlay_columns(bodies: [&Body<'_>; 2], op: Op) -> Result<Model> {
    let tol = bodies[0].source().tolerance_mm;
    let [a, b] = bodies.map(Body::footprint);
    if (0..2).any(|k| a[k][1] < b[k][0] || b[k][1] < a[k][0]) {
        return match op {
            Op::Intersection => Model::empty(tol),
            Op::Union => {
                crate::boolean_support::separated_union(bodies[0].source(), bodies[1].source())
            }
            Op::Difference { minuend } => Ok(bodies[minuend].source().clone()),
        };
    }
    let range = std::array::from_fn(|k| [a[k][0].min(b[k][0]), a[k][1].max(b[k][1])]);
    let exact = |f: [[f64; 2]; 2]| -> Result<Bounds> {
        Ok([[q(f[0][0])?, q(f[0][1])?], [q(f[1][0])?, q(f[1][1])?]])
    };
    let world = exact(range)?;
    let normalize = |f: Bounds| {
        std::array::from_fn(|k| {
            f[k].clone()
                .map(|x| (x - &world[k][0]) / (&world[k][1] - &world[k][0]))
        })
    };
    let rect = [normalize(exact(a)?), normalize(exact(b)?)];
    let overlap = std::array::from_fn(|k| {
        [
            rect[0][k][0].clone().max(rect[1][k][0].clone()),
            rect[0][k][1].clone().min(rect[1][k][1].clone()),
        ]
    });
    let graphs = [
        graph(bodies[0].floor_support(), &rect[0], &world)?,
        graph(bodies[0].roof_support(), &rect[0], &world)?,
        graph(bodies[1].floor_support(), &rect[1], &world)?,
        graph(bodies[1].roof_support(), &rect[1], &world)?,
    ];
    let square = [[0, 0], [1, 0], [1, 1], [0, 1]]
        .map(|pt| pt.map(|x| Q::from_integer(x.into())))
        .to_vec();
    let mut cells = vec![square];
    for line in cuts(&graphs, &rect, &overlap)? {
        cells = cells
            .into_iter()
            .flat_map(|cell| line.split(cell))
            .collect();
        require(cells.len() <= 256, "Graph overlay exceeds the cell budget")?;
    }
    let mut tiles = vec![];
    for cell in cells {
        intervals(&graphs, cell, &rect, op, &mut tiles)?;
    }
    shell::sew(&graphs, &tiles, range, tol)
}
