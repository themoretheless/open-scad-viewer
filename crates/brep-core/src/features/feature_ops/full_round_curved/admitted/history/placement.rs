//! A Euclidean similarity preserves the defining circular contacts. The
//! transformed source is still subject to full rational reconstruction.
use super::*;

impl History {
    /// Regenerate every stored revision in the new coordinate frame,
    /// including revisions beyond the current cursor. Any unsupported
    /// orientation or failed material proof leaves the original unchanged.
    pub fn placed(&self, matrix: [[f64; 4]; 4]) -> Result<Self> {
        let scale = matrix[0][0].hypot(matrix[0][1]).hypot(matrix[0][2]);
        if !(scale > 0. && scale.is_finite()) {
            return Err(error("Full Round placement needs a nonzero uniform scale"));
        }
        let mut orthogonal = matrix;
        for row in &mut orthogonal[..3] {
            for x in &mut row[..3] {
                *x /= scale;
            }
        }
        if !crate::transform::is_proper_rigid_placement(orthogonal) {
            for row in &mut orthogonal[..3] {
                row[0] *= -1.;
            }
            if !crate::transform::is_proper_rigid_placement(orthogonal) {
                return Err(error(
                    "Exact Full Round placement requires a similarity transform",
                ));
            }
        }
        let mut placed = History {
            revisions: Vec::with_capacity(self.revisions.len()),
            cursor: self.cursor,
            budget: self.budget,
            work: Work::default(),
        };
        for row in &self.revisions {
            let source = crate::transform::affine(row.body().source(), matrix)?;
            let selected = resolve(&source, ids(row.body()))?;
            let body = build_admitted(&source, selected, placed.budget.remaining(placed.work)?)?;
            placed.work = add(placed.work, used(&body))?;
            placed.budget.remaining(placed.work)?;
            placed.revisions.push(Revision {
                edit: row.edit,
                body: Arc::new(body),
            });
        }
        placed.check_storage()?;
        Ok(placed)
    }
}
