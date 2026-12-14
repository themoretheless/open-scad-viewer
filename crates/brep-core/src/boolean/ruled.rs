//! Regularized CSG of ordered freeform sections, without assuming a planar
//! floor or an axis-aligned projection. Every operand and result is a union
//! of closed slabs of one proven embedded chart. No tessellation is involved.
mod boundary;
mod partition;
use crate::{Error, Model, Result, boolean_support::stage_bodies};
use nurbs_core::surface::Surface;
use nurbs_intersect::{RuledStack, inspect_ruled_stack};
pub(crate) use partition::slice_retained;
pub use partition::{
    PartitionOutcome, Region, Rule, RuledFootprint, RuledPolygon, Side, Slice, build_regions,
    build_trimmed_regions, partition_boolean, slice_regions, slice_solid, slice_trimmed_regions,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub model: Model,
    pub stack: RuledStack,
    /// Surviving closed intervals indexed by levels in the stack.
    pub intervals: Vec<[usize; 2]>,
}

fn refuse(message: &str) -> Error {
    Error::new("BREP_RULED_UNPROVED", message)
}

fn check_tolerance(t: f64) -> Result<()> {
    if !(1e-10..=1e-2).contains(&t) {
        return Err(Error::new(
            "BREP_RULED_INPUT",
            "Tolerance must be in 1e-10..1e-2 mm",
        ));
    }
    Ok(())
}

fn finish(mut model: Model, sources: &[&Model]) -> Result<Model> {
    if let Some(&source) = sources.iter().find(|s| s.0 == model.0) {
        return Ok(source.clone());
    }
    if !model.is_empty() {
        model.inherit_topology_ids(sources);
        model.validate_continuous(200_000)?;
    }
    model.validate()?;
    Ok(model)
}

/// Construct a watertight body between two rational tensor surfaces. Both
/// caps keep their original (u,v) domains, weights and control nets. Positive
/// and negative parameter orientation are inferred from the actual map.
pub fn make_solid(
    source: &Surface,
    cap: &Surface,
    tolerance_mm: f64,
    max_cells: usize,
) -> Result<Outcome> {
    check_tolerance(tolerance_mm)?;
    let stack = inspect_ruled_stack(&[source, cap], tolerance_mm, max_cells)?;
    let sign = if stack.levels[0][0] == 0 {
        stack.orientation
    } else {
        -stack.orientation
    };
    let model = finish(boundary::cell(source, cap, sign, tolerance_mm), &[])?;
    Ok(Outcome {
        model,
        stack,
        intervals: vec![[0, 1]],
    })
}

fn counts(s: &Model) -> bool {
    let n = s.bodies.len();
    (1..=16).contains(&n)
        && s.shells.len() == n
        && s.faces.len() == 6 * n
        && s.loops.len() == 6 * n
        && s.edges.len() == 12 * n
        && s.vertices.len() == 8 * n
        && s.1.local_tolerances_mm.is_empty()
}

fn stage(aggregate: &mut Option<Model>, cell: Model) {
    *aggregate = Some(if let Some(existing) = aggregate.take() {
        stage_bodies(&existing, &cell)
    } else {
        cell
    });
}

// Rebuild the entire source on the proved chart, including trims, orientation,
// incidence, vertex coordinates and all four side walls. Face numbers identify
// candidates only. A missing or modified wall cannot pass this comparison.
fn replay(model: &Model, ranks: &[usize], sign: i8) -> Result<Vec<[usize; 2]>> {
    let mut intervals = Vec::new();
    let mut regenerated = None;
    for (faces, pair) in model.faces.chunks_exact(6).zip(ranks.chunks_exact(2)) {
        let mut range = [pair[0], pair[1]];
        if range[0] == range[1] {
            return Err(refuse("A ruled body has no interior"));
        }
        let orientation = if range[0] < range[1] { sign } else { -sign };
        range.sort_unstable();
        intervals.push(range);
        stage(
            &mut regenerated,
            boundary::cell(
                &faces[0].surface,
                &faces[1].surface,
                orientation,
                model.tolerance_mm,
            ),
        );
    }
    intervals.sort_unstable();
    if intervals.windows(2).any(|w| w[0][1] >= w[1][0])
        || regenerated.as_ref().is_none_or(|m| m.0 != model.0)
    {
        return Err(refuse(
            "Operand is not a disjoint union of complete ruled cells",
        ));
    }
    model.validate_continuous(200_000)?;
    Ok(intervals)
}

fn material(operands: &[Vec<[usize; 2]>], operation: &str, n: usize) -> Result<Vec<[usize; 2]>> {
    let mut ranges = Vec::<[usize; 2]>::new();
    for k in 0..n - 1 {
        let active = |spans: &Vec<[usize; 2]>| spans.iter().any(|&[i, j]| i <= k && k < j);
        let count = operands.iter().filter(|parts| active(parts)).count();
        let keep = match operation {
            "union" => count != 0,
            "intersection" => count == operands.len(),
            "difference" => count == 1 && active(&operands[0]),
            "xor" => count % 2 == 1,
            _ => {
                return Err(Error::new(
                    "BREP_RULED_INPUT",
                    "Choose union, intersection, difference or xor",
                ));
            }
        };
        if keep {
            if let Some(last) = ranges.last_mut()
                && last[1] == k
            {
                last[1] = k + 1;
            } else {
                ranges.push([k, k + 1]);
            }
        }
    }
    Ok(ranges)
}

/// Regularized operations on 2..16 operands, at most sixteen input bodies
/// total. Difference removes all following operands from the first. XOR
/// keeps odd occupancy. Adjacent material coalesces across identical caps.
/// Results with multiple components can be used in a subsequent operation.
pub fn boolean(operands: &[&Model], operation: &str, max_cells: usize) -> Result<Outcome> {
    if !(2..=16).contains(&operands.len()) {
        return Err(Error::new("BREP_RULED_INPUT", "Expected 2..16 operands"));
    }
    let tolerance = operands[0].tolerance_mm;
    check_tolerance(tolerance)?;
    let mut surfaces = vec![];
    for &s in operands {
        if !counts(s) || s.tolerance_mm != tolerance {
            return Err(refuse(
                "Expected complete ruled cells with the same model tolerance",
            ));
        }
        s.validate()?;
        for f in s.faces.chunks_exact(6) {
            surfaces.extend([&f[0].surface, &f[1].surface]);
        }
    }
    let stack = inspect_ruled_stack(&surfaces, tolerance, max_cells)?;
    let mut ranks = vec![0; surfaces.len()];
    for (level, indices) in stack.levels.iter().enumerate() {
        for &i in indices {
            ranks[i] = level;
        }
    }
    let mut offset = 0;
    let mut solids = vec![];
    for &s in operands {
        let end = offset + 2 * s.bodies.len();
        solids.push(replay(s, &ranks[offset..end], stack.orientation)?);
        offset = end;
    }
    let intervals = material(&solids, operation, stack.levels.len())?;
    let mut aggregate = None;
    for &[i, j] in &intervals {
        let sheet = |k: usize| surfaces[stack.levels[k][0]];
        stage(
            &mut aggregate,
            boundary::cell(sheet(i), sheet(j), stack.orientation, tolerance),
        );
    }
    let raw = match aggregate {
        Some(m) => m,
        None => Model::empty(tolerance)?,
    };
    Ok(Outcome {
        model: finish(raw, operands)?,
        stack,
        intervals,
    })
}

pub(crate) fn try_ruled(a: &Model, b: &Model, op: &str) -> Option<Model> {
    // Most six-face solids are not our hexahedra. Avoid running the
    // embedding proof for primitives with different native wall clocks.
    for s in [a, b] {
        if !counts(s)
            || s.edges[..4]
                .iter()
                .map(|e| e.vertices)
                .ne([[0, 1], [1, 2], [3, 2], [0, 3]])
            || s.faces
                .chunks_exact(6)
                .any(|f| f[2..].iter().any(|w| w.surface.degree_v != 1))
            || s.edges
                .chunks_exact(12)
                .any(|e| e[8..].iter().any(|r| r.curve.degree != 1))
        {
            return None;
        }
    }
    boolean(&[a, b], op, 100_000)
        .map(|o| o.model)
        .or_else(|_| partition_boolean(&[a, b], op, 250_000).map(|o| o.model))
        .ok()
}
