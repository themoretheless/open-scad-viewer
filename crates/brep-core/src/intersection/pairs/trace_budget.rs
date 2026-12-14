//! One budget for the traced spans, all subdivisions (including discarded
//! fits), and the two sets of chart boxes. The fixed seed lattice and the
//! bounded predictor operate on points, not on parameter boxes.
use nurbs_intersect::UnresolvedReason;

pub(super) struct TraceBudget {
    pub(super) remaining: usize,
    pub(super) depth: usize,
    pub(super) excluded: usize,
    pub(super) reason: UnresolvedReason,
}

impl TraceBudget {
    pub(super) fn new(remaining: usize, depth: usize) -> Self {
        Self {
            remaining,
            depth: depth.min(18),
            excluded: 0,
            reason: UnresolvedReason::UnsupportedSurface,
        }
    }
    pub(super) fn standard() -> Self {
        Self::new(400_000, 18)
    }
    pub(super) fn visit(&mut self) -> bool {
        if self.remaining == 0 {
            self.exhausted();
            return false;
        }
        self.remaining -= 1;
        true
    }
    pub(super) fn exhausted(&mut self) {
        self.reason = UnresolvedReason::BudgetExceeded;
    }
}
