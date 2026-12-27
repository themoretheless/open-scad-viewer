//! Booleans of any number of solids in as few pairwise ones as possible.
//!
//! Solids with separate bounds never meet, so they are one operand together: a hundred posts on
//! a plate are two operands, and so are a plate and a hundred holes.
use super::*;
use crate::pause;
use crate::solid::primitives::{empty, join, join_refs};

type Bounds = Option<(Point, Point)>;

/// Splits solids into operands whose members are apart from each other.
fn apart(solids: impl IntoIterator<Item = usize>, boxes: &[Bounds], pad: f64) -> Vec<Vec<usize>> {
    let mut operands: Vec<Vec<usize>> = vec![];
    for i in solids {
        let free = |members: &&mut Vec<usize>| {
            members
                .iter()
                .all(|&j| !bounds_touch(boxes[i], boxes[j], pad))
        };
        match operands.iter_mut().find(free) {
            Some(members) => members.push(i),
            None => operands.push(vec![i]),
        }
    }
    operands
}

/// The pairwise operations behind a Boolean of many solids. One call and a job in steps follow
/// the same plan.
pub struct Plan {
    operation: Operation,
    /// Operands to combine from the first to the last; the results of the chains are apart.
    chains: Vec<Vec<Vec<usize>>>,
}

impl Plan {
    /// A difference takes the other solids away from the first one.
    pub fn new(solids: &[&Mesh], operation: Operation) -> Self {
        let boxes: Vec<_> = solids.iter().map(|m| bounds(m)).collect();
        let pad = bounds_pad(&boxes);
        let chains = match operation {
            _ if solids.is_empty() => vec![],
            Operation::Union => connected_groups(&boxes, pad)
                .into_iter()
                .map(|group| apart(group, &boxes, pad))
                .collect(),
            Operation::Difference => {
                let cutters = (1..solids.len()).filter(|&i| bounds_touch(boxes[0], boxes[i], pad));
                vec![[vec![vec![0]], apart(cutters, &boxes, pad)].concat()]
            }
            Operation::Intersection => vec![(0..solids.len()).map(|i| vec![i]).collect()],
        };
        Self { operation, chains }
    }

    /// How many pairwise operations there are if none is refused.
    pub fn steps(&self) -> usize {
        self.chains.iter().map(|chain| chain.len() - 1).sum()
    }

    /// Follows the plan over the solids it was made for.
    pub async fn run(
        &self,
        solids: &[&Mesh],
        mut pairwise: impl AsyncFnMut(&Mesh, &Mesh) -> Result<Mesh>,
    ) -> Result<Mesh> {
        let together =
            |members: &[usize]| join_refs(&members.iter().map(|&i| solids[i]).collect::<Vec<_>>());
        let mut parts = vec![];
        for chain in &self.chains {
            let mut whole = match &chain[0][..] {
                [only] => solids[*only].clone(),
                members => together(members)?,
            };
            for members in &chain[1..] {
                if whole.indices.is_empty() && self.operation != Operation::Union {
                    break;
                }
                let combined = match (&members[..], together(members)) {
                    ([only], _) => pairwise(&whole, solids[*only]).await,
                    (_, Ok(operand)) => pairwise(&whole, &operand).await,
                    (_, Err(refusal)) => Err(refusal),
                };
                whole = match combined {
                    // Together they may ask for more than one operation is allowed to spend.
                    Err(_) if members.len() > 1 => {
                        for &i in members {
                            whole = pairwise(&whole, solids[i]).await?;
                        }
                        whole
                    }
                    combined => combined?,
                };
            }
            parts.push(whole);
        }
        match parts.len() {
            0 => Ok(empty()),
            1 => Ok(parts.remove(0)),
            _ => join(&parts),
        }
    }
}

/// Union or intersection of all solids, or the first one minus the others; `pairwise` combines
/// two solids whose bounds meet.
pub fn boolean_many(
    solids: &[&Mesh],
    operation: Operation,
    pairwise: &mut dyn FnMut(&Mesh, &Mesh) -> Result<Mesh>,
) -> Result<Mesh> {
    let plan = Plan::new(solids, operation);
    pause::complete(plan.run(solids, async |a: &Mesh, b: &Mesh| pairwise(a, b)))
}

/// Connectivity tolerance for operand bounds: relative to the overall extent
/// like the BSP tolerance, so a scaled model behaves like the original.
fn bounds_pad(boxes: &[Bounds]) -> f64 {
    let extent = boxes
        .iter()
        .flatten()
        .flat_map(|(lo, hi)| (0..3).map(move |k| hi[k] - lo[k]))
        .fold(0., f64::max);
    default_tolerance() * 8. * extent.max(1.)
}
/// Groups of operands whose bounds are transitively connected, in first-index
/// order; every operand appears in exactly one group.
fn connected_groups(boxes: &[Bounds], pad: f64) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..boxes.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            if bounds_touch(boxes[i], boxes[j], pad) {
                let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                if ri != rj {
                    parent[rj.max(ri)] = rj.min(ri);
                }
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut slot = vec![usize::MAX; boxes.len()];
    for i in 0..boxes.len() {
        let r = root(&mut parent, i);
        if slot[r] == usize::MAX {
            slot[r] = groups.len();
            groups.push(Vec::new());
        }
        groups[slot[r]].push(i);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::super::tests::cube;
    use super::*;
    use std::cell::Cell;

    /// Volume of the result and the number of pairwise operations behind it. `most` is what one
    /// operation accepts, in triangles of its second operand.
    fn run(solids: &[&Mesh], operation: Operation, most: usize) -> (f64, usize) {
        let calls = Cell::new(0);
        let made = boolean_many(solids, operation, &mut |a, b| {
            calls.set(calls.get() + 1);
            if b.indices.len() / 3 > most {
                return Err(limit());
            }
            Ok(boolean(a, b, operation, &Options::default())?.mesh)
        })
        .unwrap();
        let report = made.inspect().unwrap();
        if !made.indices.is_empty() {
            assert!(report.closed);
            vertex_manifold(&made).unwrap();
        }
        (report.signed_volume_mm3, calls.get())
    }
    fn close((volume, calls): (f64, usize), expected: (f64, usize)) {
        assert!(
            (volume - expected.0).abs() < 1e-8,
            "{volume} instead of {}",
            expected.0
        );
        assert_eq!(calls, expected.1);
    }

    #[test]
    fn a_union_takes_solids_that_are_apart_together() {
        let a = cube([0.; 3], [1.; 3]);
        let overlapping = cube([0.5, 0., 0.], [1.5, 1., 1.]);
        let far = cube([5.; 3], [6.; 3]);
        close(
            run(&[&a, &far, &overlapping], Operation::Union, 12),
            (2.5, 1),
        );
        // Contact is connectivity, never separation.
        let touching = cube([1., 0., 0.], [2., 1., 1.]);
        close(run(&[&a, &touching], Operation::Union, 12), (2., 1));
        close(run(&[&a], Operation::Union, 12), (1., 0));
        close(run(&[], Operation::Union, 12), (0., 0));
        // A row of overlapping cubes: every second one is apart from the others.
        let row: Vec<_> = (0..9)
            .map(|i| cube([f64::from(i), 0., 0.], [f64::from(i) + 1.5, 1., 1.]))
            .collect();
        let row: Vec<_> = row.iter().collect();
        close(run(&row, Operation::Union, 100), (9.5, 1));
        assert_eq!(Plan::new(&row, Operation::Union).steps(), 1);
        // Four cubes at once are too many here, so they come one by one.
        close(run(&row, Operation::Union, 12), (9.5, 1 + 4));
    }

    #[test]
    fn a_difference_takes_separate_cutters_away_together() {
        let plate = cube([0., 0., 0.], [8., 8., 1.]);
        let mut cutters: Vec<Mesh> = (0..16)
            .map(|i| [1. + 2. * f64::from(i % 4), 1. + 2. * f64::from(i / 4)])
            .map(|[x, y]| cube([x, y, -1.], [x + 1., y + 1., 2.]))
            .collect();
        cutters.push(cube([20.; 3], [21.; 3]));
        let solids: Vec<_> = [&plate].into_iter().chain(&cutters).collect();
        close(run(&solids, Operation::Difference, 1000), (48., 1));
        close(run(&solids, Operation::Difference, 12), (48., 1 + 16));
        close(run(&[&plate], Operation::Difference, 12), (64., 0));
        // Overlapping cutters are never one operand.
        let (one, other) = (
            cube([1., 1., -1.], [3., 3., 2.]),
            cube([2., 2., -1.], [4., 4., 2.]),
        );
        close(
            run(&[&plate, &one, &other], Operation::Difference, 12),
            (57., 2),
        );
        // Nothing is left to cut after the first cutter.
        let all = cube([-1.; 3], [9.; 3]);
        close(
            run(&[&plate, &all, &one], Operation::Difference, 12),
            (0., 1),
        );
        close(run(&[&empty(), &one], Operation::Difference, 12), (0., 0));
    }

    #[test]
    fn an_intersection_ends_when_nothing_is_left() {
        let a = cube([0.; 3], [2.; 3]);
        let b = cube([1.; 3], [3.; 3]);
        let c = cube([1.; 3], [1.5; 3]);
        close(run(&[&a, &b, &c], Operation::Intersection, 12), (0.125, 2));
        let far = cube([5.; 3], [6.; 3]);
        close(
            run(&[&a, &far, &b, &c], Operation::Intersection, 12),
            (0., 1),
        );
    }
}
