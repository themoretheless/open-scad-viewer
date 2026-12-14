//! A tight bend near a tip should not force the same spacing along a flat
//! flank. Try joining two intervals at a time, in mirror pairs. The end
//! samples are fixed so the existing certified cusp order still applies.
use super::*;

/// Only run after all mandatory proofs succeeded. A rejected or unfinished
/// proposal leaves the complete group at its verified uniform spacing.
pub(super) fn join(
    m: &Model,
    group: &[usize],
    rows: &mut [EdgeChords],
    minimum: &[usize],
    tol: f64,
    left: &mut usize,
) -> Result<()> {
    let n = rows[group[0]].points.len() - 1;
    if n < 8 || *left == 0 || !group.iter().any(|&i| m.edges[i].curve.degree > 2) {
        return Ok(());
    }
    let floor = group
        .iter()
        .map(|&i| {
            let e = &m.edges[i];
            if e.vertices[0] == e.vertices[1] {
                minimum[i]
                    .max(4)
                    .max(e.curve.knots.windows(2).filter(|w| w[0] < w[1]).count())
            } else {
                minimum[i]
            }
        })
        .max()
        .unwrap_or(n);
    if n.saturating_sub(floor) < 2 {
        return Ok(());
    }
    // Indices j and n-j disappear together. In either traversal direction
    // the tensor product then has exactly the same ordered parameter grid.
    let candidates: Vec<_> = (2..n / 2).step_by(2).take((n - floor) / 2).collect();
    let mut valid = vec![true; candidates.len()];
    let mut upper = vec![0_f64; group.len()];
    for (k, &id) in group.iter().enumerate() {
        let row = &rows[id];
        let mut oracle = AffineChordBound::new(&m.edges[id].curve)?;
        for (ok, &j) in valid.iter_mut().zip(&candidates) {
            if !*ok {
                continue;
            }
            for i in [j, n - j] {
                if *left == 0 {
                    return Ok(());
                }
                let (bound, used) = oracle.enclose(
                    [row.parameters[i - 1], row.parameters[i + 1]],
                    [row.points[i - 1], row.points[i + 1]],
                    (*left).min(100_000),
                )?;
                *left -= used;
                let Some(error) = bound.filter(|&err| err <= tol) else {
                    *ok = false;
                    break;
                };
                upper[k] = upper[k].max(error);
            }
        }
        if !valid.iter().any(|&ok| ok) {
            return Ok(());
        }
    }
    let mut keep = vec![true; n + 1];
    for (&ok, &j) in valid.iter().zip(&candidates) {
        if ok {
            keep[j] = false;
            keep[n - j] = false;
        }
    }
    let indices: Vec<_> = (0..=n).filter(|&i| keep[i]).collect();
    for (&id, bound) in group.iter().zip(upper) {
        let row = &mut rows[id];
        row.points = indices.iter().map(|&j| row.points[j]).collect();
        row.parameters = indices.iter().map(|&j| row.parameters[j]).collect();
        row.grid = indices.clone();
        row.upper_mm = row.upper_mm.max(bound);
    }
    Ok(())
}
