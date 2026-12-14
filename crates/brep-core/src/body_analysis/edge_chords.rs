//! Two-sided curve-to-polyline bounds with the actual stored end vertices.
//! Rounded sample parameters partition each complete 3D edge. On a cell,
//! comparing C(t) with the affine interpolant at the same parameter gives
//! witnesses in both directions. No face-interior claim follows from this.
mod coarsen;
use crate::{Error, Model, Result};
use nurbs_core::{curve::CurveSampler, interval_eval::AffineChordBound};
use std::collections::BTreeMap;

const LIMIT: usize = 512;
const CELL_LIMIT: usize = 1_000_000;
const POINT_LIMIT: usize = 480_000;

#[derive(Clone, Debug)]
pub struct EdgeChords {
    pub points: Vec<[f64; 3]>,
    pub parameters: Vec<f64>,
    /// Empty for uniform sampling. Otherwise maps retained indices to
    /// the original uniform grid, whose denominator is the last entry.
    pub grid: Vec<usize>,
    pub upper_mm: f64,
}
#[derive(Clone, Debug)]
pub struct ChordPlan {
    pub edges: Vec<EdgeChords>,
    pub upper_mm: f64,
    pub cells: usize,
}
fn fail(message: &'static str) -> Error {
    Error::new("BREP_EDGE_CHORD_UNPROVEN", message)
}

fn root(links: &mut [usize], mut i: usize) -> usize {
    while links[i] != i {
        links[i] = links[links[i]];
        i = links[i]
    }
    i
}
fn groups(n: usize, pairs: &[[usize; 2]]) -> Result<Vec<Vec<usize>>> {
    let mut links: Vec<_> = (0..n).collect();
    for &[a, b] in pairs {
        if a >= n || b >= n {
            return Err(fail("Unknown opposite edge"));
        }
        let i = root(&mut links, a);
        let j = root(&mut links, b);
        links[i.max(j)] = i.min(j);
    }
    let mut map = BTreeMap::<usize, Vec<_>>::new();
    for i in 0..n {
        map.entry(root(&mut links, i)).or_default().push(i);
    }
    Ok(map.into_values().collect())
}

enum Probe {
    Certified(EdgeChords),
    Refine(usize),
}
fn probe(m: &Model, i: usize, n: usize, tol: f64, left: &mut usize) -> Result<Probe> {
    let edge = &m.edges[i];
    let [a, b] = edge.curve.domain();
    let sampler = CurveSampler::new(&edge.curve)?;
    let mut oracle = AffineChordBound::new(&edge.curve)?;
    let [start, end] = edge.vertices.map(|v| m.vertices[v].point);
    if edge.degenerate && edge.vertices[0] != edge.vertices[1] {
        return Err(fail("A collapsed edge must have one shared vertex"));
    }
    let mut points = Vec::with_capacity(n + 1);
    let mut parameters = Vec::with_capacity(n + 1);
    let mut upper_mm = 0_f64;
    points.push(start);
    parameters.push(a);
    for j in 1..=n {
        let t = if j == n {
            b
        } else {
            a + (b - a) * j as f64 / n as f64
        };
        let lo = parameters[j - 1];
        if !(t.is_finite() && t > lo && t <= b) {
            return Err(fail("Edge parameters collapse at this resolution"));
        }
        let p = if edge.degenerate {
            start
        } else if j == n {
            end
        } else {
            sampler.point3(t)?
        };
        let (bound, used) = oracle.enclose([lo, t], [points[j - 1], p], (*left).min(100_000))?;
        *left -= used;
        let upper = bound.ok_or_else(|| fail("Edge chord proof exhausted its knot span budget"))?;
        upper_mm = upper_mm.max(upper);
        if upper > 4. * tol {
            break;
        }
        points.push(p);
        parameters.push(t);
    }
    if upper_mm > tol {
        // Quadratic convergence predicts a trial count only. Knots and
        // variable weights may spoil that rate. Always verify every interval.
        let scale = (upper_mm / tol).sqrt().clamp(1.02, 2.);
        return Ok(Probe::Refine(
            ((n as f64 * scale).ceil() as usize).max(n + 1),
        ));
    }
    Ok(Probe::Certified(EdgeChords {
        grid: Vec::new(),
        points,
        parameters,
        upper_mm,
    }))
}

/// Subdivide all edges. Opposite sides of a tensor grid can be constrained
/// to the same count even when only one of them has significant curvature.
/// Increasing a count is not treated as a proof. Recheck the new chords.
pub fn plan_edge_chords(
    m: &Model,
    minimum: &[usize],
    pairs: &[[usize; 2]],
    tolerance_mm: f64,
    max_cells: usize,
) -> Result<ChordPlan> {
    if m.edges.is_empty()
        || m.edges.len() != minimum.len()
        || minimum.iter().any(|n| !(1..=LIMIT).contains(n))
        || !(1..=CELL_LIMIT).contains(&max_cells)
        || !tolerance_mm.is_finite()
        || tolerance_mm <= 0.
    {
        return Err(fail(
            "Use a positive tolerance, 1 to 512 divisions per edge and a bounded cell budget",
        ));
    }
    m.validate_structural()?;
    let mut left = max_cells;
    let mut total = 0usize;
    let mut upper_mm = 0_f64;
    let mut out = vec![None; m.edges.len()];
    let groups = groups(m.edges.len(), pairs)?;
    for group in &groups {
        let mut n = group
            .iter()
            .map(|&i| {
                let edge = &m.edges[i];
                if !edge.degenerate && edge.vertices[0] == edge.vertices[1] {
                    let spans = edge.curve.knots.windows(2).filter(|v| v[0] < v[1]).count();
                    minimum[i].max(4).max(spans)
                } else {
                    minimum[i]
                }
            })
            .max()
            .ok_or_else(|| fail("Missing edge group"))?;
        loop {
            if n > LIMIT || total.saturating_add(group.len().saturating_mul(n + 1)) > POINT_LIMIT {
                return Err(fail("Edge chord plan exceeds the sampling budget"));
            }
            let mut next = n;
            let mut upper = 0_f64;
            for &i in group {
                let row = match probe(m, i, n, tolerance_mm, &mut left)? {
                    Probe::Certified(row) => row,
                    Probe::Refine(candidate) => {
                        next = candidate;
                        break;
                    }
                };
                upper = upper.max(row.upper_mm);
                out[i] = Some(row);
            }
            if n == next {
                upper_mm = upper_mm.max(upper);
                total += group.len() * (n + 1);
                break;
            }
            if n == LIMIT {
                return Err(fail("No verified edge sampling within 512 divisions"));
            }
            n = next.min(LIMIT);
        }
    }
    let mut edges = out
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| fail("Missing edge samples"))?;
    for group in &groups {
        coarsen::join(m, group, &mut edges, minimum, tolerance_mm, &mut left)?;
    }
    for e in &edges {
        upper_mm = upper_mm.max(e.upper_mm);
    }
    Ok(ChordPlan {
        edges,
        upper_mm,
        cells: max_cells - left,
    })
}
