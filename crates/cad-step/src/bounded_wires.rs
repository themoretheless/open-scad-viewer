//! Shared by STEP and IGES. Only the copy submitted to the planar
//! nesting proof is split. The original boundary retains its own clock.
use nurbs_core::{
    Result,
    curve::Curve,
    editing::exact_knot_insertion::{PartitionReport, partition},
};

pub(crate) fn split_closed(curve: &Curve, remaining: usize) -> Result<PartitionReport> {
    let [lo, hi] = curve.domain();
    let mut cuts: Vec<_> = curve
        .knots
        .iter()
        .copied()
        .filter(|t| lo < *t && *t < hi)
        .collect();
    cuts.dedup();
    if cuts.len() < 2 {
        let mid = lo.midpoint(hi);
        cuts.extend([lo.midpoint(mid), mid, mid.midpoint(hi)]);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
    }
    partition(curve, &cuts, remaining.min(1_000_000) as u64)
}
