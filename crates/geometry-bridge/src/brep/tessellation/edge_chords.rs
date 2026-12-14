//! Every incident face refers to the same verified chain. Rebuild after
//! cusp handling, which is allowed to change an entire parallel class.
use super::*;
use brep_core::body_analysis::edge_chords::{ChordPlan, plan_edge_chords};
impl EdgeSamplingRegistry {
    pub(in crate::brep) fn nonuniform(&self, c: &brep_core::Coedge) -> bool {
        self.grids.get(c.edge).is_some_and(|v| !v.is_empty())
    }
    pub(in crate::brep) fn grid_sample(&self, c: &brep_core::Coedge, i: usize) -> (usize, usize) {
        if let Some(grid) = self.grids.get(c.edge).filter(|v| !v.is_empty()) {
            (grid[i], grid[grid.len() - 1])
        } else {
            (i, self.divisions(c))
        }
    }

    pub(in crate::brep) fn bounded(
        model: &brep_core::Model,
        segments: usize,
        tolerance_mm: f64,
        max_cells: usize,
    ) -> Result<(Self, ChordPlan)> {
        let (mut minimum, pairs) = Self::layout(model, segments, true)?;
        let mut left = max_cells;
        loop {
            let mut plan = plan_edge_chords(model, &minimum, &pairs, tolerance_mm, left)?;
            left -= plan.cells;
            // Coarsening never changes the first or last interval. Check
            // the actual endpoint order on the original uniform lattice.
            let uniform = |row: &brep_core::body_analysis::edge_chords::EdgeChords| {
                row.grid.last().copied().unwrap_or(row.points.len() - 1)
            };
            let mut schedule: Vec<_> = plan.edges.iter().map(uniform).collect();
            cusp_sampling::refine(model, &mut schedule, &pairs)?;
            if schedule
                .iter()
                .zip(&plan.edges)
                .all(|(&n, row)| n == uniform(row))
            {
                let counts = plan.edges.iter().map(|r| r.points.len() - 1).collect();
                let registry = Self::allocate(model, counts, Some(&plan))?;
                plan.cells = max_cells - left;
                return Ok((registry, plan));
            }
            if schedule
                .iter()
                .zip(&plan.edges)
                .any(|(&n, row)| n < uniform(row))
            {
                return Err(input("Cusp refinement reduced a verified edge schedule"));
            }
            minimum = schedule;
        }
    }
}
