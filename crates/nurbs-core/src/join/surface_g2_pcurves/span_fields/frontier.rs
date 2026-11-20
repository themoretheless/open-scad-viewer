use super::Cell;
use std::{cmp::Ordering, collections::BinaryHeap};

#[derive(Clone, Copy)]
struct Entry {
    bound: f64,
    width: f64,
    id: usize,
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.bound
            .total_cmp(&other.bound)
            .then_with(|| self.width.total_cmp(&other.width))
            .then_with(|| self.id.cmp(&other.id))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Entry {}

/// The live cells always cover the original interval. Each maximum is
/// updated lazily when its former cell has been replaced by two children.
#[derive(Default)]
pub(super) struct Frontier {
    cells: Vec<Option<Cell>>,
    fields: [[BinaryHeap<Entry>; 2]; 2],
    unknown: BinaryHeap<Entry>,
}

impl Frontier {
    pub(super) fn push(&mut self, cell: Cell) {
        let id = self.cells.len();
        let width = cell.t[1] - cell.t[0];
        if let Some(upper) = cell.upper {
            for (branch, bounds) in self.fields.iter_mut().zip(upper) {
                for (heap, bound) in branch.iter_mut().zip(bounds) {
                    heap.push(Entry { bound, width, id });
                }
            }
        } else {
            self.unknown.push(Entry {
                bound: 0.,
                width,
                id,
            });
        }
        self.cells.push(Some(cell));
    }

    fn first(heap: &mut BinaryHeap<Entry>, cells: &[Option<Cell>]) -> Option<Entry> {
        while let Some(&entry) = heap.peek() {
            if cells[entry.id].is_some() {
                return Some(entry);
            }
            heap.pop();
        }
        None
    }

    pub(super) fn maxima(&mut self) -> Option<[[f64; 2]; 2]> {
        if Self::first(&mut self.unknown, &self.cells).is_some() {
            return None;
        }
        let mut upper = [[0.; 2]; 2];
        for (row, branch) in upper.iter_mut().zip(&mut self.fields) {
            for (bound, heap) in row.iter_mut().zip(branch) {
                *bound = Self::first(heap, &self.cells)?.bound;
            }
        }
        Some(upper)
    }

    pub(super) fn next(
        &mut self,
        upper: Option<[[f64; 2]; 2]>,
        failed: [bool; 2],
        tol: [f64; 2],
    ) -> usize {
        let Some(upper) = upper else {
            return Self::first(&mut self.unknown, &self.cells).unwrap().id;
        };
        let ratio = |bound: f64, tol: f64| if bound == 0. { 0. } else { bound / tol };
        let score =
            |branch: usize| ratio(upper[branch][0], tol[0]).max(ratio(upper[branch][1], tol[1]));
        let target = (0..2)
            .filter(|&k| !failed[k])
            .min_by(|&a, &b| score(a).total_cmp(&score(b)))
            .unwrap();
        self.fields[target]
            .iter_mut()
            .zip(tol)
            .map(|(heap, tolerance)| {
                let mut entry = Self::first(heap, &self.cells).unwrap();
                entry.bound = ratio(entry.bound, tolerance);
                entry
            })
            .max()
            .unwrap()
            .id
    }

    pub(super) fn get(&self, id: usize) -> &Cell {
        self.cells[id].as_ref().unwrap()
    }

    pub(super) fn replace(&mut self, id: usize, left: Cell, right: Cell) {
        self.cells[id] = None;
        self.push(left);
        self.push(right);
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Cell> {
        self.cells.iter().flatten()
    }
}
