//! Regular implicit sections in a common projection. Each retained rectangle
//! must have a strictly sign-definite partial derivative on its entire closed
//! domain. A uniform dyadic level on the nonempty set keeps edge root ranks
//! meaningful, including at a change of solved direction. No polyline or
//! sampled sign is used to decide topology.
use super::super::events::{Classified, Location};
use super::*;
mod bounds;
mod fit;
mod partitioning;
use std::cmp::Ordering;

pub(super) fn square(
    net: &[Poly],
    storage: storage::Storage,
    o: Options,
    work: Work,
) -> Result<Option<QuadraticSection>> {
    run(
        vec![Panel {
            rect: full(),
            net: net.to_vec(),
        }],
        storage,
        o,
        work,
    )
}

pub(super) fn partition(
    cells: Vec<ScalarCell>,
    storage: storage::Storage,
    o: Options,
    mut work: Work,
) -> Result<Option<QuadraticSection>> {
    let mut initial = Vec::new();
    for cell in cells {
        let degree = cell.f.size().map(|n| (n - 1).max(1));
        if degree.iter().any(|&p| p > 12)
            || work.charge((degree[0] + 1) * (degree[1] + 1)).is_none()
        {
            return Ok(None);
        }
        let net = cell.f.controls(&cell.rect, degree);
        initial.push(Panel {
            net,
            rect: cell.rect,
        });
    }
    run(initial, storage, o, work)
}

struct Panel {
    net: Vec<Poly>,
    rect: Rect,
}

struct Strip {
    rect: Rect,
    /// Layout is [free x][solved y], with F_y >= min_y > 0.
    net: Vec<Poly>,
    axis: usize,
    min_y: Q,
    max_x: Q,
}

fn empty(axis: usize, used: usize) -> QuadraticSection {
    QuadraticSection {
        axis,
        boxes_visited: used,
        points: Vec::new(),
        branches: Vec::new(),
    }
}

fn run(
    initial: Vec<Panel>,
    storage: storage::Storage,
    o: Options,
    mut work: Work,
) -> Result<Option<QuadraticSection>> {
    let Some(strips) = partitioning::refine(initial, o, &mut work) else {
        return Ok(None);
    };
    let mut out = empty(strips.first().map_or(1, |s| s.axis), work.used);
    let mut ledger = seams::Ledger::default();
    let mut pending = Vec::new();
    for s in strips {
        // Strict monotonicity makes an entire zero side the only solution
        // of that closed rectangle. Register both owners before any points.
        if let Some(side) = (0..=1).find(|&j| s.net.iter().all(|r| r[j * (r.len() - 1)].is_zero()))
        {
            ledger.line(&s.rect, s.axis, side, 1);
        } else {
            pending.push(s);
        }
    }
    for s in pending {
        let Some(census) = s.resolve(&storage.restricted(&s.rect), o, &mut work)? else {
            return Ok(None);
        };
        if ledger.record(census, &s.rect, &mut out).is_none()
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

impl Strip {
    fn resolve(
        &self,
        store: &storage::Storage,
        o: Options,
        work: &mut Work,
    ) -> Result<Option<Classified>> {
        if work.charge(1).is_none() {
            return Ok(None);
        }
        let mut chart = Chart::default();
        chart.add(vec![Q::zero(), Q::one()]);
        chart.add(vec![-Q::one(), Q::one()]);
        let rims = [0, 1].map(|side| {
            let edge = self
                .net
                .iter()
                .map(|row| row[side * (row.len() - 1)].clone())
                .collect();
            chart.add(equation::power(edge))
        });
        let remaining = Options {
            max_boxes: work.limit - work.used,
            ..o
        };
        let Some(m) = chart.isolate([Q::zero(), Q::one()], remaining)? else {
            return Ok(None);
        };
        if work.charge(m.work).is_none()
            || m.coordinates.len() < 2
            || !m.coordinates[0].is_zero()
            || !m.coordinates.last().is_some_and(One::is_one)
        {
            return Ok(None);
        }
        Ok(self.census(&m, rims, store, o, work))
    }
    fn census(
        &self,
        m: &Marks,
        rims: [usize; 2],
        store: &storage::Storage,
        o: Options,
        work: &mut Work,
    ) -> Option<Classified> {
        let inside = |row: &[Ordering]| !row[rims[0]].is_gt() && !row[rims[1]].is_lt();
        let accepted: Vec<bool> = m.spans.iter().map(|row| inside(row)).collect();
        let mut locations = Vec::new();
        let mut out = empty(self.axis, work.used);
        let radius = |i: usize| &m.coordinates[i] - &m.bounds[i][0];
        for (i, row) in m.vertices.iter().enumerate() {
            if !inside(row) || (i > 0 && accepted[i - 1]) || accepted.get(i) == Some(&true) {
                continue;
            }
            // An isolated root with a nonzero partial derivative must lie
            // on the boundary. Fixed-x roots interior in y always continue.
            work.charge(1)?;
            let side = rims.iter().position(|&k| row[k].is_eq())?;
            let y = int(side);
            let x = &m.coordinates[i];
            let p = store.materialize(
                vec![[x.clone(), y.clone(), Q::one()]],
                radius(i),
                self.axis,
                1,
            )?;
            let uv = |c: Curve| [c.control_points[0][0], c.control_points[0][1]];
            out.points.push(QuadraticPoint {
                first: uv(p.first),
                second: p.second.map(uv),
                multiplicity: 1,
                uv_error_upper: p.uv_error_upper,
                image_error_upper: p.image_error_upper,
            });
            locations.push(if i == 0 || i + 1 == m.vertices.len() {
                Location::FixedX {
                    side: usize::from(i > 0),
                    y,
                }
            } else {
                let rank = m.vertices[1..i]
                    .iter()
                    .filter(|r| r[rims[side]].is_eq())
                    .count();
                Location::FixedY { side, rank }
            });
        }
        if accepted.contains(&true) {
            let f = bounds::Exact::new(&self.net)?;
            for (i, &exists) in accepted.iter().enumerate() {
                if !exists {
                    continue;
                }
                if !inside(&m.vertices[i]) || !inside(&m.vertices[i + 1]) {
                    return None;
                }
                let span = fit::Span {
                    lo: m.coordinates[i].clone(),
                    hi: m.coordinates[i + 1].clone(),
                    rim: [i, i + 1].map(|j| rims.iter().position(|&k| m.vertices[j][k].is_eq())),
                    radius: radius(i).max(radius(i + 1)),
                };
                let mut path = fit::Path::new(self, &f, store, &mut out, work, o);
                path.add(span, 0)?;
                path.flush()?;
            }
        }
        out.boxes_visited = work.used;
        Some(Classified {
            section: out,
            locations,
        })
    }
}
