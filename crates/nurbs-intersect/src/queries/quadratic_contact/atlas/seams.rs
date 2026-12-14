//! A point can be isolated on one closed cell and incident to a branch
//! on its neighbor. An interior edge has two owners and a knot vertex up
//! to four. Publish a point only if *all* owners find it isolated. Edges
//! where the scalar equation vanishes identically are divided out first,
//! counted once and never confused with a cloud of zero-dimensional roots.
use super::super::events::{Classified, Location};
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Edge {
    axis: usize,
    fixed: Q,
    varying: [Q; 2],
}
fn owners(x: &Q) -> usize {
    if x.is_zero() || x.is_one() { 1 } else { 2 }
}
impl Edge {
    fn new(rect: &Rect, axis: usize, side: usize) -> Self {
        Self {
            axis,
            fixed: rect[axis][side].clone(),
            varying: rect[1 - axis].clone(),
        }
    }
    fn end(&self, side: usize) -> [Q; 2] {
        let mut p = [self.fixed.clone(), self.varying[side].clone()];
        if self.axis == 1 {
            p.swap(0, 1);
        }
        p
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Site {
    Corner([Q; 2]),
    // All cells use the same solved axis. On a fixed x side y is rational.
    // On a fixed y side x may be algebraic, but the rank is invariant.
    Ordinate(Edge, Q),
    Ranked(Edge, usize),
}
impl Site {
    fn owners(&self) -> usize {
        match self {
            Self::Corner(p) => owners(&p[0]) * owners(&p[1]),
            Self::Ordinate(e, _) | Self::Ranked(e, _) => owners(&e.fixed),
        }
    }
}

#[derive(Default)]
pub(super) struct Ledger {
    lines: BTreeMap<Edge, (usize, u32)>,
    corners: BTreeSet<[Q; 2]>,
    isolated: BTreeMap<Site, (usize, QuadraticPoint)>,
}

impl Ledger {
    pub fn take_edges(&mut self, cell: &mut ScalarCell) {
        for axis in 0..2 {
            for side in 0..2 {
                let cut = &cell.rect[axis][side];
                let order = cell.f.take_line(axis, cut);
                if order == 0 {
                    continue;
                }
                self.line(&cell.rect, axis, side, order);
            }
        }
    }
    pub fn line(&mut self, rect: &Rect, axis: usize, side: usize, order: u32) {
        let edge = Edge::new(rect, axis, side);
        self.corners.insert(edge.end(0));
        self.corners.insert(edge.end(1));
        let (count, m) = self.lines.entry(edge).or_insert((0, order));
        *count += 1;
        *m = (*m).min(order);
    }
    pub fn record(&mut self, r: Classified, rect: &Rect, out: &mut QuadraticSection) -> Option<()> {
        out.branches.extend(r.section.branches);
        let y_axis = r.section.axis;
        let x_axis = 1 - y_axis;
        for (point, location) in r.section.points.into_iter().zip(r.locations) {
            let site = match location {
                Location::Interior => {
                    out.points.push(point);
                    continue;
                }
                Location::FixedY { side, rank } => {
                    let edge = Edge::new(rect, y_axis, side);
                    if self.lines.contains_key(&edge) {
                        continue;
                    }
                    Site::Ranked(edge, rank)
                }
                Location::FixedX { side, y } => {
                    let edge = Edge::new(rect, x_axis, side);
                    if self.lines.contains_key(&edge) {
                        continue;
                    }
                    if y.is_zero() || y.is_one() {
                        let uv = edge.end(usize::from(y.is_one()));
                        if self.corners.contains(&uv) {
                            continue;
                        }
                        Site::Corner(uv)
                    } else {
                        if y.is_negative() || y > Q::one() {
                            return None;
                        }
                        Site::Ordinate(edge, y)
                    }
                }
            };
            let (count, saved) = self
                .isolated
                .entry(site)
                .or_insert_with(|| (0, point.clone()));
            *count += 1;
            saved.multiplicity = saved.multiplicity.min(point.multiplicity);
        }
        Some(())
    }
    pub fn finish(
        self,
        store: &storage::Storage,
        out: &mut QuadraticSection,
        work: &mut Work,
    ) -> Option<()> {
        for (site, (n, point)) in self.isolated {
            if n > site.owners() {
                return None;
            }
            if n == site.owners() {
                out.points.push(point);
            }
        }
        for (edge, (n, order)) in self.lines {
            if n != owners(&edge.fixed) {
                return None;
            }
            work.charge(1)?;
            let controls = [0, 1]
                .into_iter()
                .map(|side| {
                    let [u, v] = edge.end(side);
                    [u, v, Q::one()]
                })
                .collect();
            let mut line = store.materialize(controls, Q::zero(), 1, order)?;
            line.axis = edge.axis;
            let valid =
                |c: &Curve| c.validate().is_ok() && c.control_points[0] != c.control_points[1];
            if !valid(&line.first) || line.second.as_ref().is_some_and(|c| !valid(c)) {
                return None;
            }
            out.branches.push(line);
        }
        if out.points.len() + out.branches.len() > 1024 {
            return None;
        }
        // Separate physical roots must remain representable in both clocks.
        for (i, point) in out.points.iter().enumerate() {
            if out.points[..i]
                .iter()
                .any(|p| p.first == point.first || (p.second.is_some() && p.second == point.second))
            {
                return None;
            }
        }
        for (i, arc) in out.branches.iter().enumerate() {
            if out.branches[..i]
                .iter()
                .any(|p| p.first == arc.first || (p.second.is_some() && p.second == arc.second))
            {
                return None;
            }
        }
        out.boxes_visited = work.used;
        Some(())
    }
}
