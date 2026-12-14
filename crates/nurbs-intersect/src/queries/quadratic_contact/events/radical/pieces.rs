//! Consecutive Bezier restrictions use a shared rational endpoint. A knot
//! of full degree preserves each local parameterization and coefficient
//! bound exactly. Split a long output at the public curve size limit.
use super::*;

#[derive(Default)]
pub(super) struct Chain {
    pieces: Vec<storage::Piece>,
}

impl Chain {
    pub fn add(
        &mut self,
        b: &mut Builder<'_>,
        bounds: &fit::Bounds,
        span: fit::Interval,
        sign: Ordering,
        depth: usize,
        work: &mut usize,
    ) -> Option<()> {
        b.charge()?;
        *work += 1;
        if *work > 512 {
            return None;
        }
        if let Some(piece) = bounds.propose(b, &span, sign)
            && b.storage
                .materialize(piece.poles.clone(), piece.error.clone(), b.out.axis, 1)
                .is_some()
        {
            if let Some(prev) = self.pieces.last() {
                if prev.poles.last() != piece.poles.first() {
                    return None;
                }
                if (self.pieces.len() + 1) * (piece.poles.len() - 1) >= 256 {
                    self.flush(b)?;
                }
            }
            self.pieces.push(piece);
            return Some(());
        }
        if depth >= b.options.max_depth.min(12) {
            return None;
        }
        for child in span.split() {
            self.add(b, bounds, child, sign, depth + 1, work)?;
        }
        Some(())
    }

    pub fn flush(&mut self, b: &mut Builder<'_>) -> Option<()> {
        storage::publish(&self.pieces, &b.storage, &mut b.out)?;
        self.pieces.clear();
        Some(())
    }
}
