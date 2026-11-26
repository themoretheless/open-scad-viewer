//! A complete implicit trim when every transverse Bernstein slice has one simple root.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::intersection::ss_intersection) struct GraphStripArc {
    // Outer index increases along the solved coordinate, inner along the clock.
    rows: Net,
    solved: usize,
    physical: Cell,
    native_to_xy: [[Q; 2]; 4],
}

impl AffineGraphExclusion {
    pub(in crate::intersection::ss_intersection) fn strip_arc(
        &self,
        domain: Box4,
        solved: usize,
    ) -> Result<Option<GraphStripArc>> {
        let Some((net, physical)) = self.aligned_gap(domain)? else {
            return Ok(None);
        };
        if physical.iter().any(|r| r[0] >= r[1]) {
            return Ok(None);
        }
        let rows: Net = if solved == 0 {
            net
        } else {
            (0..net[0].len())
                .map(|j| net.iter().map(|row| row[j].clone()).collect())
                .collect()
        };
        // Each coefficient of a transverse slice is itself a Bernstein
        // polynomial of the clock. Uniform row signs hold at both clock
        // endpoints too. One sign change implies precisely one simple root
        // in (0,1) by Descartes after t=s/(1+s).
        let first = &rows[0];
        let last = &rows[rows.len() - 1];
        let negative_first =
            first.iter().all(Signed::is_negative) && last.iter().all(Signed::is_positive);
        let positive_first =
            first.iter().all(Signed::is_positive) && last.iter().all(Signed::is_negative);
        if !negative_first && !positive_first {
            return Ok(None);
        }
        // At most one transition coefficient may have unknown sign. Either
        // sign, or an exact zero, then gives exactly one variation per slice.
        let mut switched = false;
        for row in &rows {
            if row.iter().all(Zero::is_zero) {
                continue;
            }
            let has_first = row.iter().any(|v| {
                if negative_first {
                    v.is_negative()
                } else {
                    v.is_positive()
                }
            });
            let has_last = row.iter().any(|v| {
                if negative_first {
                    v.is_positive()
                } else {
                    v.is_negative()
                }
            });
            if switched && has_first {
                return Ok(None);
            }
            switched |= has_last;
        }
        Ok(Some(GraphStripArc {
            rows,
            solved,
            physical,
            native_to_xy: self.native_to_xy.clone(),
        }))
    }
}

fn evaluate(row: &[Q], at: &Q) -> Q {
    let mut work = row.to_vec();
    for n in (1..row.len()).rev() {
        for i in 0..n {
            work[i] = &work[i] + at * (&work[i + 1] - &work[i]);
        }
    }
    work.swap_remove(0)
}

impl GraphStripArc {
    pub(in crate::intersection::ss_intersection) fn station(
        &self,
        t: &Q,
        refinements: usize,
    ) -> [[Q; 2]; 4] {
        let slice: Vec<_> = self.rows.iter().map(|row| evaluate(row, t)).collect();
        let mut range = [Q::zero(), Q::from_integer(1.into())];
        for _ in 0..refinements {
            let mid = (&range[0] + &range[1]) / Q::from_integer(2.into());
            let value = evaluate(&slice, &mid);
            if value.is_zero() {
                range = [mid.clone(), mid];
                break;
            }
            if value.is_positive() == slice[0].is_positive() {
                range[0] = mid
            } else {
                range[1] = mid
            }
        }
        std::array::from_fn(|k| {
            let axis = k % 2;
            let [lo, hi] = &self.physical[axis];
            let [scale, offset] = &self.native_to_xy[k];
            let mut pair = std::array::from_fn(|end| {
                let v = if axis == self.solved { &range[end] } else { t };
                (lo + (hi - lo) * v - offset) / scale
            });
            pair.sort();
            pair
        })
    }
}
