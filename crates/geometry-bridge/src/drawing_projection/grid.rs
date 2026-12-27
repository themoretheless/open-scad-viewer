//! What is near a place of the sheet.
use super::silhouettes::SAGITTA;

type Flat = [f64; 2];
/// Which lines, or boxes given by two corners, are near a place: the sheet in square-ish cells, each with those
/// whose box meets it.
pub(super) struct Grid {
    low: Flat,
    size: Flat,
    side: usize,
    pub cells: Vec<Vec<usize>>,
}
impl Grid {
    pub(super) fn new<'a>(lines: impl Iterator<Item = &'a [Flat; 2]> + Clone) -> Self {
        let side = (lines.clone().count() as f64).sqrt().ceil().clamp(1., 128.) as usize;
        let ends = || lines.clone().flatten();
        let low: Flat = std::array::from_fn(|k| ends().map(|p| p[k]).fold(f64::INFINITY, f64::min));
        let high: Flat = std::array::from_fn(|k| ends().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
        let size = std::array::from_fn(|k| ((high[k] - low[k]) / side as f64).max(SAGITTA));
        let mut grid = Self { low, size, side, cells: vec![vec![]; side * side] };
        for (index, line) in lines.enumerate() {
            for cell in grid.under(line) {
                grid.cells[cell].push(index);
            }
        }
        grid
    }
    /// Cells under the box of a segment, widened by the distance at which lines still touch.
    fn under(&self, line: &[Flat; 2]) -> Vec<usize> {
        let [columns, rows] = std::array::from_fn(|k| {
            let cell = |x: f64| ((x - self.low[k]) / self.size[k]).clamp(0., (self.side - 1) as f64) as usize;
            cell(line[0][k].min(line[1][k]) - SAGITTA)..=cell(line[0][k].max(line[1][k]) + SAGITTA)
        });
        columns.flat_map(|i| rows.clone().map(move |j| i * self.side + j)).collect()
    }
    pub(super) fn near(&self, line: &[Flat; 2]) -> Vec<usize> {
        let mut found: Vec<usize> = self.under(line).into_iter().flat_map(|cell| self.cells[cell].iter().copied()).collect();
        found.sort_unstable();
        found.dedup();
        found
    }
}

#[cfg(test)]
#[path = "tests/grid.rs"]
mod tests;
