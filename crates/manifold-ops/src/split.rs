//! Split one closed mesh by another, with the volume the two parts account for.
use crate::{BooleanError, BooleanOp, BooleanOptions, BooleanOutcome, boolean_manifold_with_options};
use polygon_core::Mesh;

/// `A` as its part outside `B` and its part inside `B`; either part may be empty.
#[derive(Debug, Clone)]
pub struct SplitOutcome {
    pub outside: BooleanOutcome,
    pub inside: BooleanOutcome,
    /// Volume of `A` before the split.
    pub volume: f64,
}

impl SplitOutcome {
    /// Volume of `A` missing from the parts; negative when they hold more than `A`.
    pub fn volume_loss(&self) -> f64 {
        self.volume - self.outside.volume() - self.inside.volume()
    }
}

/// Split `a` by `b` into `A - B` and `A & B`. The operands are never repaired:
/// the volume report would otherwise compare the parts with another solid.
pub fn split_manifold(
    a: (&[f64], &[usize]),
    b: (&[f64], &[usize]),
    options: BooleanOptions,
) -> Result<SplitOutcome, BooleanError> {
    let options = BooleanOptions { strict: true, ..options };
    let run = |op| boolean_manifold_with_options(a.0, a.1, b.0, b.1, op, options);
    let volume = Mesh { positions: a.0.to_vec(), indices: a.1.to_vec(), uv: None };
    let (outside, inside) = (run(BooleanOp::Difference)?, run(BooleanOp::Intersection)?);
    Ok(SplitOutcome { outside, inside, volume: volume.volume() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(origin: [f64; 3], size: f64) -> (Vec<f64>, Vec<usize>) {
        let positions = (0..8)
            .flat_map(|i| [0, 1, 2].map(|k| origin[k] + if i >> k & 1 == 1 { size } else { 0. }))
            .collect();
        #[rustfmt::skip]
        let indices = vec![
            0, 2, 3, 0, 3, 1, 4, 5, 7, 4, 7, 6, 0, 1, 5, 0, 5, 4,
            2, 6, 7, 2, 7, 3, 1, 3, 7, 1, 7, 5, 0, 4, 6, 0, 6, 2,
        ];
        (positions, indices)
    }

    #[test]
    fn the_two_parts_account_for_the_whole_volume() {
        let (a, b) = (cube([0.; 3], 2.), cube([1.; 3], 2.));
        let out = split_manifold((&a.0, &a.1), (&b.0, &b.1), BooleanOptions::default()).unwrap();
        assert!((out.volume - 8.).abs() < 1e-12);
        assert!((out.inside.volume() - 1.).abs() < 1e-9);
        assert!((out.outside.volume() - 7.).abs() < 1e-9);
        assert!(out.volume_loss().abs() < 1e-9);
    }

    #[test]
    fn separate_solids_leave_the_inside_empty() {
        let (a, b) = (cube([0.; 3], 1.), cube([5.; 3], 1.));
        let out = split_manifold((&a.0, &a.1), (&b.0, &b.1), BooleanOptions::default()).unwrap();
        assert!(out.inside.indices.is_empty());
        assert!((out.outside.volume() - 1.).abs() < 1e-12);
    }

    #[test]
    fn strict_mode_names_the_operand_that_needs_a_repair() {
        let (a, mut b) = (cube([0.; 3], 2.), cube([1.; 3], 2.));
        b.1.truncate(33);
        let strict = BooleanOptions { strict: true, ..BooleanOptions::default() };
        let run = |options| boolean_manifold_with_options(&a.0, &a.1, &b.0, &b.1, BooleanOp::Union, options);
        assert!(run(BooleanOptions::default()).unwrap().operand_repairs[1].is_some());
        assert!(matches!(run(strict), Err(BooleanError::RepairRequired { operand: 1, .. })));
        assert!(split_manifold((&a.0, &a.1), (&b.0, &b.1), BooleanOptions::default()).is_err());
        // An inside-out solid would have to be turned over.
        let (mut inverted, whole) = (cube([1.; 3], 2.), cube([0.; 3], 2.));
        inverted.1.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(0, 1));
        let refused = boolean_manifold_with_options(&inverted.0, &inverted.1, &whole.0, &whole.1, BooleanOp::Union, strict);
        assert!(matches!(refused, Err(BooleanError::RepairRequired { operand: 0, .. })));
    }
}
