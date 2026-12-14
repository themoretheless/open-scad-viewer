//! Construct complex material from one arrangement instead of guessing
//! the untrimmed inputs of intermediate Boolean results. A shared result
//! can feed several subsequent steps. All references are zero-based.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Above,
    Below,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rule {
    /// Two surface indices. Optionally keep only the specified side of
    /// the first surface, with respect to its own native Su x Sv.
    Between(usize, usize, Option<Side>),
    /// An earlier step and a cutting surface.
    Clip(usize, usize, Side),
    /// Retain an earlier step within a finite native UV footprint.
    Trim(usize, usize),
    /// Two earlier steps.
    Union(usize, usize),
    Intersection(usize, usize),
    Difference(usize, usize),
    Xor(usize, usize),
}

fn invalid() -> Error {
    Error::new(
        "BREP_RULED_PROGRAM",
        "Expected 1..64 region steps referring to existing surfaces, footprints and earlier steps",
    )
}

impl Rule {
    fn valid(self, k: usize, n: usize, footprints: usize) -> bool {
        match self {
            Self::Between(a, b, _) => a < n && b < n,
            Self::Clip(a, b, _) => a < k && b < n,
            Self::Trim(a, b) => a < k && b < footprints,
            Self::Union(a, b)
            | Self::Intersection(a, b)
            | Self::Difference(a, b)
            | Self::Xor(a, b) => a < k && b < k,
        }
    }
}

pub(super) fn intervals(rules: &[Rule], p: &RuledPartition, panel: usize) -> Vec<[usize; 2]> {
    let groups = &p.levels[panel];
    // At most sixteen levels give at most fifteen open bands. Perform
    // all operations on bands, then coalesce before constructing topology.
    let lower = |n: usize| (1u16 << n) - 1;
    let all = lower(groups.len() - 1);
    let mut under = [0u16; 16];
    for (i, group) in groups.iter().enumerate() {
        for &k in group {
            under[k] = lower(i);
        }
    }
    let half = |i: usize, side: Side| {
        let up = (p.orientation > 0) ^ p.maps[i].opposite_normals;
        if up == (side == Side::Above) {
            all ^ under[i]
        } else {
            under[i]
        }
    };
    let mut result = [0u16; 64];
    for (k, &item) in rules.iter().enumerate() {
        result[k] = match item {
            Rule::Between(a, b, side) => (under[a] ^ under[b]) & side.map_or(all, |s| half(a, s)),
            Rule::Clip(a, b, side) => result[a] & half(b, side),
            Rule::Trim(a, b) => {
                if p.footprints[panel].contains(&b) {
                    result[a]
                } else {
                    0
                }
            }
            Rule::Union(a, b) => result[a] | result[b],
            Rule::Intersection(a, b) => result[a] & result[b],
            Rule::Difference(a, b) => result[a] & !result[b],
            Rule::Xor(a, b) => result[a] ^ result[b],
        };
    }
    let mut occupied = result[rules.len() - 1];
    let mut intervals = Vec::new();
    while occupied != 0 {
        let first = occupied.trailing_zeros() as usize;
        let next = first + (occupied >> first).trailing_ones() as usize;
        intervals.push([first, next]);
        occupied &= !lower(next);
    }
    intervals
}

/// The last step selects the final material. Intermediate shapes need not
/// be reconstructed from a tessellation or re-intersected after rounding.
pub fn build_regions(
    sheets: &[&Surface],
    rules: &[Rule],
    tolerance_mm: f64,
    max_work: usize,
) -> Result<PartitionOutcome> {
    build_trimmed_regions(sheets, rules, &[], tolerance_mm, max_work)
}

/// Cut finite windows, through holes and stepped pockets on freeform stock.
/// Trim operands and section curves participate in one exact decomposition.
pub fn build_trimmed_regions(
    sheets: &[&Surface],
    rules: &[Rule],
    footprints: &[RuledFootprint],
    tolerance_mm: f64,
    max_work: usize,
) -> Result<PartitionOutcome> {
    validate(sheets.len(), rules, footprints.len(), tolerance_mm)?;
    let partition = partition_ruled_footprints(sheets, footprints, max_work)?;
    let intervals = (0..partition.levels.len())
        .map(|i| intervals(rules, &partition, i))
        .collect::<Vec<_>>();
    let model = construct(sheets, &partition, &intervals, &[], tolerance_mm)?;
    Ok(PartitionOutcome {
        model,
        intervals,
        partition,
    })
}

pub(super) fn validate(
    count: usize,
    rules: &[Rule],
    footprint_count: usize,
    tolerance_mm: f64,
) -> Result<()> {
    check_tolerance(tolerance_mm)?;
    if !(1..=64).contains(&rules.len())
        || rules
            .iter()
            .enumerate()
            .any(|(i, r)| !r.valid(i, count, footprint_count))
    {
        return Err(invalid());
    }
    Ok(())
}
