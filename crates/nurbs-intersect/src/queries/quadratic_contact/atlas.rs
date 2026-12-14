//! Exact contact reduction on unequal NURBS grids. Carry each nonempty
//! span in a single clock normalized over the original active axis. Verify
//! the *polynomials*, including all weights, before calling the univariate
//! root isolator. Neither matching control counts nor a common knot
//! insertion sequence is required.
use super::*;
mod polynomial;
mod projection;
mod regular;
mod ruled;
mod partitioning;
pub use partitioning::{RuledFootprint, RuledPolygon, RuledPartition, RuledRim, partition_ruled_footprints, partition_ruled_surfaces};
pub use ruled::{RuledStack,inspect_ruled_stack};
mod seams;
use polynomial::Grid;

type Rect = [[Q; 2]; 2];
type Vector = [Q; 3];

fn int(n: usize) -> Q {
    Q::from_integer(n.into())
}
fn full() -> Rect {
    std::array::from_fn(|_| [Q::zero(), Q::one()])
}
struct Work {
    used: usize,
    limit: usize,
}
impl Work {
    fn charge(&mut self, n: usize) -> Option<()> {
        self.used = self.used.saturating_add(n);
        (self.used < self.limit).then_some(())
    }
}

struct Piece {
    rect: Rect,
    h: [Grid; 4],
}

impl Piece {
    fn map(&self, m: UvEquivalence) -> Self {
        let mut rect = self.rect.clone();
        if m.transpose {
            rect.swap(0, 1);
        }
        for (axis, reverse) in [m.reverse_u, m.reverse_v].into_iter().enumerate() {
            if reverse {
                rect[axis] = [Q::one() - &rect[axis][1], Q::one() - &rect[axis][0]];
            }
        }
        Self {
            rect,
            h: self.h.each_ref().map(|g| g.map(m)),
        }
    }
    fn overlap(&self, b: &Self) -> Option<Rect> {
        let rect: Rect = std::array::from_fn(|i| {
            [
                std::cmp::max(&self.rect[i][0], &b.rect[i][0]).clone(),
                std::cmp::min(&self.rect[i][1], &b.rect[i][1]).clone(),
            ]
        });
        rect.iter().all(|[lo, hi]| lo < hi).then_some(rect)
    }
}

fn atlas(s: &Surface, work: &mut Work) -> Option<Vec<Piece>> {
    if s.periodic_u || s.periodic_v || s.degree_u.max(s.degree_v) > 12 {
        return None;
    }
    let spans = |k: &[f64], p: usize| k[p..k.len() - p].windows(2).filter(|t| t[0] < t[1]).count();
    let cells = spans(&s.knots_u, s.degree_u) * spans(&s.knots_v, s.degree_v);
    let count = (s.degree_u + 1) * (s.degree_v + 1);
    if cells > 256 || cells * count * count > 262144 {
        return None;
    }
    work.charge(cells * count)?;
    polynomial::pieces(s)
}

#[derive(Clone)]
struct ScalarCell {
    rect: Rect,
    f: Grid,
}

fn residual(a: &Piece, b: &Piece, dir: &mut Option<Vector>) -> Option<Grid> {
    // If the weights agree up to a scale, remove the common denominator
    // before multiplication. Otherwise form X1 W2 - X2 W1 exactly.
    let aw = &a.h[3];
    let bw = &b.h[3];
    let scale = aw.ratio(bw);
    let d: [Grid; 3] = std::array::from_fn(|i| {
        if let Some(s) = &scale {
            a.h[i].clone().minus(&b.h[i].scaled(s))
        } else {
            a.h[i].mul(bw).minus(&b.h[i].mul(aw))
        }
    });
    let k = d.iter().position(|g| g.first().is_some())?;
    let (i, j, x) = d[k].first()?;
    let ray: Vector = std::array::from_fn(|axis| {
        d[axis]
            .0
            .get(i)
            .and_then(|row| row.get(j))
            .map_or_else(Q::zero, |z| z / x)
    });
    if dir.as_ref().is_some_and(|v| v != &ray) {
        return None;
    }
    for l in 0..3 {
        if l != k && d[l] != d[k].scaled(&ray[l]) {
            return None;
        }
    }
    *dir = Some(ray);
    Some(d[k].clone())
}

fn overlay(a: &[Piece], b: &[Piece], m: UvEquivalence, work: &mut Work) -> Option<Vec<ScalarCell>> {
    let mut dir = None;
    let mut cells = Vec::new();
    for raw in b {
        let t = raw.map(m);
        for s in a {
            let Some(rect) = s.overlap(&t) else { continue };
            work.charge(1)?;
            let f = residual(s, &t, &mut dir)?;
            work.charge(f.0.len() * f.0[0].len())?;
            cells.push(ScalarCell { rect, f });
        }
    }
    projection::prove(a, &dir?, work)?;
    Some(cells)
}

pub(super) fn pair(a: &Surface, b: &Surface, o: Options) -> Result<Option<QuadraticSection>> {
    let mut work = Work {
        used: 0,
        limit: o.max_boxes,
    };
    let (Some(first), Some(second)) = (atlas(a, &mut work), atlas(b, &mut work)) else {
        return Ok(None);
    };
    for transpose in [false, true] {
        for reverse_u in [false, true] {
            for reverse_v in [false, true] {
                let map = UvEquivalence {
                    transpose,
                    reverse_u,
                    reverse_v,
                    opposite_normals: transpose ^ reverse_u ^ reverse_v,
                };
                if let Some(cells) = overlay(&first, &second, map, &mut work) {
                    return section(a, Some((b, map)), cells, o, work, false);
                }
                if work.used >= work.limit {
                    return Ok(None);
                }
            }
        }
    }
    Ok(None)
}

pub(super) fn plane(
    s: &Surface,
    n: Vector,
    offset: Q,
    options: Options,
    ruled_first: bool,
) -> Result<Option<QuadraticSection>> {
    let mut work = Work {
        used: 0,
        limit: options.max_boxes,
    };
    let Some(pieces) = atlas(s, &mut work) else {
        return Ok(None);
    };
    let cells = pieces
        .into_iter()
        .map(|piece| {
            let mut f = projection::linear(&piece.h, &n);
            f.add_scaled(&piece.h[3], &(-&offset));
            ScalarCell {
                rect: piece.rect,
                f: f.compact(),
            }
        })
        .collect();
    section(s, None, cells, options, work, ruled_first)
}

fn section(
    a: &Surface,
    b: Option<(&Surface, UvEquivalence)>,
    cells: Vec<ScalarCell>,
    o: Options,
    work: Work,
    ruled_first: bool,
) -> Result<Option<QuadraticSection>> {
    let Some(cell) = cells.first() else {
        return Ok(None);
    };
    if cell.f.first().is_none() {
        return Ok(None);
    }
    let Some(storage) = storage::Storage::new(a, b, o) else {
        return Ok(None);
    };
    // Adjacent knot spans may only differ by a nonzero homogeneous scale.
    // If so, solve on the entire square once. This preserves multiplicities
    // on an inserted knot and eliminates artificial split points.
    if !cells
        .iter()
        .skip(1)
        .all(|other| other.f.ratio(&cell.f).is_some())
    {
        return piecewise(cells, storage, o, work);
    }
    let degree = cell.f.size().map(|n| (n - 1).max(1));
    if degree.iter().any(|&p| p > 12) {
        return Ok(None);
    }
    solve_net(
        &cell.f.controls(&full(), degree),
        storage,
        o,
        work.used,
        ruled_first,
    )
}

/// Keep a common solved direction over the entire partition. Relative ranks
/// on an edge are then canonical even when its crossing is irrational.
fn piecewise(
    cells: Vec<ScalarCell>,
    storage: storage::Storage,
    o: Options,
    mut work: Work,
) -> Result<Option<QuadraticSection>> {
    let mut ledger = seams::Ledger::default();
    let mut panels = Vec::new();
    for mut cell in cells.iter().cloned() {
        if cell.f.first().is_none() {
            return Ok(None);
        }
        ledger.take_edges(&mut cell);
        let degree = cell.f.size().map(|n| (n - 1).max(1));
        if degree.iter().any(|&d| d > 12)
            || work.charge((degree[0] + 1) * (degree[1] + 1)).is_none()
        {
            return Ok(None);
        }
        let net = cell.f.controls(&cell.rect, degree);
        if net.iter().flatten().all(Signed::is_positive)
            || net.iter().flatten().all(Signed::is_negative)
        {
            continue;
        }
        panels.push((cell.rect.clone(), net));
    }
    let mut selected = None;
    for axis in [1, 0] {
        let mut eqs = Vec::new();
        for (_, net) in &panels {
            if work.charge(net.len() * net[0].len()).is_none() {
                return Ok(None);
            }
            let Some(eq) = equation::ruled(net, axis).or_else(|| equation::build(net, axis)) else {
                break;
            };
            eqs.push(eq);
        }
        if eqs.len() == panels.len() {
            let rational = eqs.iter().all(|eq| !eq.laws.is_empty());
            if selected.is_none() || rational {
                selected = Some((axis, eqs));
            }
            if rational {
                break;
            }
        }
    }
    let Some((axis, eqs)) = selected else {
        return regular::partition(cells, storage, o, work);
    };
    let mut out = QuadraticSection {
        axis,
        points: Vec::new(),
        branches: Vec::new(),
        boxes_visited: work.used,
    };
    for ((rect, _), eq) in panels.into_iter().zip(eqs) {
        if work.used >= o.max_boxes {
            return Ok(None);
        }
        let Some(result) = events::resolve(axis, eq, storage.restricted(&rect), o, work.used)?
        else {
            return Ok(None);
        };
        work.used = result.section.boxes_visited;
        if ledger.record(result, &rect, &mut out).is_none()
            || out.points.len() + out.branches.len() > 1024
        {
            return Ok(None);
        }
    }
    if ledger.finish(&storage, &mut out, &mut work).is_none() {
        return Ok(None);
    }
    Ok(Some(out))
}

pub(super) fn regular_square(
    net: &[Poly],
    storage: storage::Storage,
    o: Options,
    used: usize,
) -> Result<Option<QuadraticSection>> {
    regular::square(
        net,
        storage,
        o,
        Work {
            used,
            limit: o.max_boxes,
        },
    )
}
