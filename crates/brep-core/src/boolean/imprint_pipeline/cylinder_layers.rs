//! Exact circular profiles for two finite parallel cylinders.
//!
//! A CCW span separates two cells of the disk arrangement. Bits 0 and 1 of
//! a cell index are membership in A and B. Between consecutive cap planes
//! each cell is either entirely kept or entirely discarded. A vertical wall
//! separates unlike cells. A cap separates unlike layers of the same cell.
//! This also handles a shared cap, a blind bore and a stepped shoulder
//! without leaving a coincident face inside the result.
use super::*;
use std::f64::consts::TAU;
mod boundary;

#[derive(Clone, Copy)]
pub(crate) enum SectionKind {
    Same,
    InsideA,
    InsideB,
    Cross([[f64; 2]; 2]),
}

#[derive(Clone, Copy)]
struct Span {
    arc: CircleArc,
    ends: [usize; 2],
    left: u8,
    right: u8,
}

#[derive(Default)]
pub(crate) struct CircularPartition {
    nodes: Vec<[f64; 2]>,
    spans: Vec<Span>,
}

impl CircularPartition {
    fn node(&mut self, p: [f64; 2]) -> usize {
        let id = self.nodes.len();
        self.nodes.push(p);
        id
    }

    fn append(&mut self, arc: CircleArc, ends: [usize; 2], left: u8, right: u8) {
        let pieces = split_arc(arc);
        let mut start = ends[0];
        for (i, &piece) in pieces.iter().enumerate() {
            let end = if i + 1 == pieces.len() {
                ends[1]
            } else {
                let [x, y, _] = arc_point(piece, 1., 0.);
                self.node([x, y])
            };
            self.spans.push(Span {
                arc: piece,
                ends: [start, end],
                left,
                right,
            });
            start = end;
        }
    }

    fn full(&mut self, center: [f64; 2], radius: f64, left: u8, right: u8) {
        let node = self.node([center[0] + radius, center[1]]);
        self.append(
            CircleArc {
                center,
                radius,
                start: 0.,
                sweep: TAU,
            },
            [node; 2],
            left,
            right,
        );
    }

    pub(crate) fn new(
        centers: [[f64; 2]; 2],
        radii: [f64; 2],
        kind: SectionKind,
        guard: f64,
    ) -> Result<Self> {
        let mut net = Self::default();
        match kind {
            SectionKind::Same => net.full(centers[0], radii[0], 3, 0),
            SectionKind::InsideA => {
                net.full(centers[0], radii[0], 1, 0);
                net.full(centers[1], radii[1], 3, 1);
            }
            SectionKind::InsideB => {
                net.full(centers[1], radii[1], 2, 0);
                net.full(centers[0], radii[0], 3, 2);
            }
            SectionKind::Cross(points) => {
                net.nodes.extend(points);
                for owner in 0..2 {
                    let other = 1 - owner;
                    let center = centers[owner];
                    let radius = radii[owner];
                    let angles = points.map(|p| (p[1] - center[1]).atan2(p[0] - center[0]));
                    let mut inside = 0;
                    for i in 0..2 {
                        let start = angles[i];
                        let sweep = (angles[1 - i] - start).rem_euclid(TAU);
                        let arc = CircleArc {
                            center,
                            radius,
                            start,
                            sweep,
                        };
                        let [x, y, _] = arc_point(arc, 0.5, 0.);
                        let clearance =
                            (x - centers[other][0]).hypot(y - centers[other][1]) - radii[other];
                        if !clearance.is_finite()
                            || clearance.abs() <= guard
                            || sweep * radius <= guard
                        {
                            return Err(refuse(
                                "Cannot separate a circular span from its companion wall",
                            ));
                        }
                        let right = if clearance < 0. {
                            inside += 1;
                            1 << other
                        } else {
                            0
                        };
                        net.append(arc, [i, 1 - i], right | (1 << owner), right);
                    }
                    if inside != 1 {
                        return Err(refuse(
                            "A transverse wall requires one internal and one external arc",
                        ));
                    }
                }
            }
        }
        Ok(net)
    }

    // Select boundary half-edges with kept material on the left.
    fn rim(&self, kept: u8) -> Vec<(usize, bool)> {
        self.spans
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let left = kept & (1 << s.left) != 0;
                let right = kept & (1 << s.right) != 0;
                (left != right).then_some((i, right))
            })
            .collect()
    }

    fn rings(&self, kept: u8) -> Result<Vec<Vec<(usize, bool)>>> {
        let mut next = BTreeMap::new();
        for (i, reverse) in self.rim(kept) {
            let ends = self.spans[i].ends;
            if next
                .insert(
                    ends[reverse as usize],
                    (i, reverse, ends[!reverse as usize]),
                )
                .is_some()
            {
                return Err(refuse("Cap regions meet at an ambiguous vertex"));
            }
        }
        let mut rings = vec![];
        while let Some((&first, _)) = next.first_key_value() {
            let mut vertex = first;
            let mut ring = vec![];
            loop {
                let (i, reverse, end) = next
                    .remove(&vertex)
                    .ok_or_else(|| refuse("Open cap loop"))?;
                ring.push((i, reverse));
                vertex = end;
                if vertex == first {
                    break;
                }
            }
            if ring.iter().all(|&(_, r)| r) {
                rings.push(ring);
            } else {
                rings.insert(0, ring);
            }
        }
        // Two disks give a single connected cap, optionally with one hole.
        if rings.len() > 2
            || rings.first().is_some_and(|r| r.iter().all(|&(_, rev)| rev))
            || rings.get(1).is_some_and(|r| r.iter().any(|&(_, rev)| !rev))
        {
            return Err(refuse("Cap loops do not delimit one circular region"));
        }
        Ok(rings)
    }

    pub(crate) fn assemble(
        &self,
        ranges: [[f64; 2]; 2],
        operation: &str,
        tolerance: f64,
    ) -> Result<Model> {
        let mut levels: Vec<_> = ranges.into_iter().flatten().collect();
        levels.sort_by(f64::total_cmp);
        levels.dedup();
        let mut builder = boundary::Boundary::new(self, &levels, tolerance);
        let mut below = 0;
        for (k, &z) in levels.iter().enumerate() {
            let active = ranges.map(|[lo, hi]| lo <= z && z < hi);
            let mut above = 0;
            for cell in 1..=3 {
                let a = active[0] && cell & 1 != 0;
                let b = active[1] && cell & 2 != 0;
                let keep = match operation {
                    "union" => a || b,
                    "difference" => a && !b,
                    "intersection" => a && b,
                    "xor" => a ^ b,
                    _ => return Err(refuse("Unknown circular section operation")),
                };
                if keep {
                    above |= 1 << cell;
                }
            }
            for (span, rev) in self.rim(above) {
                builder.wall(span, k, rev)?;
            }
            for (region, down) in [(below & !above, false), (above & !below, true)] {
                let rings = self.rings(region)?;
                if !rings.is_empty() {
                    builder.cap(k, rings, down)?;
                }
            }
            below = above;
        }
        builder.finish()
    }
}
