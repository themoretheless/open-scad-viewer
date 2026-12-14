//! Regularized material on either side of an exact freeform seam.
//! Cells that meet only along the crossing edge have disjoint open
//! interiors. Keep separate shells in that case, including for XOR.
use super::*;
pub use nurbs_intersect::{RuledFootprint, RuledPolygon};
use nurbs_intersect::{RuledPartition, partition_ruled_footprints, partition_ruled_surfaces};
mod regions;
mod section;
pub use regions::{Rule, Side, build_regions, build_trimmed_regions};
mod shell;
pub(crate) use section::slice_retained;
pub use section::{Region, Slice, slice_regions, slice_solid, slice_trimmed_regions};

#[derive(Clone, Debug)]
pub struct PartitionOutcome {
    pub model: Model,
    pub partition: RuledPartition,
    /// Pairs of level indices in the respective open panels.
    pub intervals: Vec<Vec<[usize; 2]>>,
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    side: usize,
    range: [usize; 2],
}
fn components(intervals: &[Vec<[usize; 2]>], p: &RuledPartition) -> Vec<Vec<Cell>> {
    let mut visited = intervals
        .iter()
        .map(|v| vec![false; v.len()])
        .collect::<Vec<_>>();
    let mut out = vec![];
    for (i, ranges) in intervals.iter().enumerate() {
        for (j, _) in ranges.iter().enumerate() {
            if visited[i][j] {
                continue;
            }
            visited[i][j] = true;
            let mut todo = vec![(i, j)];
            let mut members = vec![];
            while let Some((side, id)) = todo.pop() {
                let range = intervals[side][id];
                members.push(Cell { side, range });
                for arc in p.rims(side) {
                    let Some(next) = arc.adjacent_panel else {
                        continue;
                    };
                    // Project both materials onto the common trace. Strict
                    // overlap, not a single vertex/edge contact, joins solids.
                    let project =
                        |side: usize, r: [usize; 2]| r.map(|k| arc.ranks[p.levels[side][k][0]]);
                    let x = project(side, range);
                    for (j, &other) in intervals[next].iter().enumerate() {
                        if visited[next][j] {
                            continue;
                        }
                        let y = project(next, other);
                        if x[0].max(y[0]) < x[1].min(y[1]) {
                            visited[next][j] = true;
                            todo.push((next, j));
                        }
                    }
                }
            }
            out.push(members);
        }
    }
    out
}

fn validate_operands(operands: &[&Model], tol: f64) -> Result<()> {
    for &m in operands {
        let caps = m
            .faces
            .chunks_exact(6)
            .flat_map(|f| [&f[0].surface, &f[1].surface])
            .collect::<Vec<_>>();
        let stack = inspect_ruled_stack(&caps, tol, 100_000)?;
        let mut ranks = vec![0; caps.len()];
        for (k, level) in stack.levels.iter().enumerate() {
            for &i in level {
                ranks[i] = k;
            }
        }
        replay(m, &ranks, stack.orientation)?;
    }
    Ok(())
}

/// Split the material of freeform solids on a common projection.
/// Every retained cap uses the original NURBS and native UV domain.
/// Intersecting branches and coincident subregions can change the number
/// of solid components. No wall is created on an artificial column cut.
pub fn partition_boolean(
    operands: &[&Model],
    operation: &str,
    max_work: usize,
) -> Result<PartitionOutcome> {
    if !(2..=8).contains(&operands.len()) {
        return Err(refuse("Expected 2..8 solids for a crossing partition"));
    }
    let tol = operands[0].tolerance_mm;
    check_tolerance(tol)?;
    let mut sheets = vec![];
    for &m in operands {
        if !counts(m) || m.tolerance_mm != tol {
            return Err(refuse("Expected ruled solids with a common tolerance"));
        }
        m.validate()?;
        for f in m.faces.chunks_exact(6) {
            sheets.extend([&f[0].surface, &f[1].surface]);
        }
    }
    validate_operands(operands, tol)?;
    let partition = partition_ruled_surfaces(&sheets, max_work)?;
    let index = |groups: &[Vec<usize>]| {
        let mut r = vec![0; sheets.len()];
        for (k, g) in groups.iter().enumerate() {
            for &id in g {
                r[id] = k;
            }
        }
        r
    };
    let mut intervals = vec![];
    for order in &partition.levels {
        let r = index(order);
        let mut offset = 0;
        let mut inputs = vec![];
        for &m in operands {
            let end = offset + 2 * m.bodies.len();
            inputs.push(
                r[offset..end]
                    .chunks_exact(2)
                    .map(|s| [s[0].min(s[1]), s[0].max(s[1])])
                    .collect(),
            );
            offset = end;
        }
        intervals.push(material(&inputs, operation, order.len())?);
    }
    let model = construct(&sheets, &partition, &intervals, operands, tol)?;
    Ok(PartitionOutcome {
        model,
        partition,
        intervals,
    })
}

fn construct(
    sheets: &[&Surface],
    partition: &RuledPartition,
    intervals: &[Vec<[usize; 2]>],
    operands: &[&Model],
    tol: f64,
) -> Result<Model> {
    if intervals.iter().flatten().count() > 256 {
        return Err(refuse("Too many material cells"));
    }
    let mut raw = None;
    for component in components(intervals, partition) {
        let mut shell = shell::Builder::new(tol)?;
        for c in component {
            shell.add(c, sheets, partition, intervals)?;
        }
        stage(&mut raw, shell.model(true));
    }
    finish(
        match raw {
            Some(m) => m,
            None => Model::empty(tol)?,
        },
        operands,
    )
}
