//! Rectangle selection for the same outward flux integrator.
use super::*;
use std::collections::BinaryHeap;

type Rect = [[f64; 2]; 2];
type CellBound = (Location, I);

#[derive(Clone, Copy)]
pub(super) enum Sampling {
    Uniform(usize),
    Adaptive(usize),
}

impl Sampling {
    pub(super) fn visit(
        self,
        chart: Rect,
        evaluate: impl Fn(Rect) -> Result<CellBound>,
        mut accept: impl FnMut(CellBound) -> Result<()>,
    ) -> Result<()> {
        match self {
            Self::Uniform(n) => {
                let [xs, ys] = chart.map(|[a, b]| super::super::volume::stations(a, b, n));
                let ys = ys?;
                for x in xs?.windows(2) {
                    for y in ys.windows(2) {
                        accept(evaluate([[x[0], x[1]], [y[0], y[1]]])?)?;
                    }
                }
            }
            Self::Adaptive(limit) => {
                let mut queue = BinaryHeap::new();
                let mut leaves = Vec::new();
                let insert = |rect: Rect,
                              queue: &mut BinaryHeap<(u64, usize)>,
                              leaves: &mut Vec<(Rect, CellBound)>|
                 -> Result<()> {
                    let result = evaluate(rect)?;
                    let bound = result.1;
                    let width = bound.hi - bound.lo;
                    // Only the scheduling heuristic uses ordinary floating point.
                    // Every accepted interval and its sum retain outward rounding.
                    if width > 32. * f64::EPSILON * bound.lo.abs().max(bound.hi.abs()).max(1.) {
                        queue.push((width.to_bits(), leaves.len()));
                    }
                    leaves.push((rect, result));
                    Ok(())
                };
                insert(chart, &mut queue, &mut leaves)?;
                while leaves.len() + 4 <= limit {
                    let Some((_, index)) = queue.pop() else {
                        break;
                    };
                    let rect = leaves[index].0;
                    let mid = rect.map(|[a, b]| 0.5 * a + 0.5 * b);
                    if (0..2).any(|k| !(rect[k][0] < mid[k] && mid[k] < rect[k][1])) {
                        continue;
                    }
                    leaves[index].1 = (Location::Outside, I::point(0.));
                    for x in [[rect[0][0], mid[0]], [mid[0], rect[0][1]]] {
                        for y in [[rect[1][0], mid[1]], [mid[1], rect[1][1]]] {
                            insert([x, y], &mut queue, &mut leaves)?;
                        }
                    }
                }
                for (_, bound) in leaves {
                    accept(bound)?;
                }
            }
        }
        Ok(())
    }
}
