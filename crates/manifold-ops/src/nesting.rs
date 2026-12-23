//! Nesting of closed planar contours that do not cross each other.

use std::cmp::Ordering;

use manifold_core::orient2d;

/// Place of one contour among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContourNode {
    /// Smallest contour around this one.
    pub parent: Option<usize>,
    /// Number of contours around this one: 0 for an outline, 1 for its hole, 2 for an island in it.
    pub depth: usize,
}

impl ContourNode {
    /// An odd number of contours around it means that the material is outside this one.
    pub fn is_hole(&self) -> bool {
        self.depth % 2 == 1
    }
}

/// Nest contours by position alone; their direction does not matter.
///
/// The contours must not cross, as the contours of one mesh section never do. They may touch.
pub fn contour_nesting(contours: &[Vec<[f64; 2]>]) -> Vec<ContourNode> {
    let boxes: Vec<[[f64; 2]; 2]> = contours.iter().map(|c| bounds(c)).collect();
    let around: Vec<Vec<usize>> = (0..contours.len())
        .map(|i| {
            (0..contours.len())
                .filter(|&j| {
                    let ([low, high], [outer_low, outer_high]) = (boxes[i], boxes[j]);
                    let fits = (0..2).all(|k| outer_low[k] <= low[k] && high[k] <= outer_high[k]);
                    j != i && fits && lies_inside(&contours[i], &contours[j])
                })
                .collect()
        })
        .collect();
    around
        .iter()
        .map(|outer| ContourNode {
            // Contours around one contour are nested in each other, so the innermost is the deepest.
            parent: outer.iter().copied().max_by_key(|&j| around[j].len()),
            depth: outer.len(),
        })
        .collect()
}

fn bounds(contour: &[[f64; 2]]) -> [[f64; 2]; 2] {
    contour.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[low, high], p| {
        [[low[0].min(p[0]), low[1].min(p[1])], [high[0].max(p[0]), high[1].max(p[1])]]
    })
}

/// The first point of `inner` that is not on `outer` decides, because the contours do not cross.
fn lies_inside(inner: &[[f64; 2]], outer: &[[f64; 2]]) -> bool {
    let middles = (0..inner.len()).map(|k| {
        let (a, b) = (inner[k], inner[(k + 1) % inner.len()]);
        [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])]
    });
    inner.iter().copied().chain(middles).find_map(|p| side(p, outer)).unwrap_or(false)
}

/// Whether the point is inside the contour, or `None` when it is on it.
fn side(p: [f64; 2], contour: &[[f64; 2]]) -> Option<bool> {
    let mut inside = false;
    for k in 0..contour.len() {
        let (a, b) = (contour[k], contour[(k + 1) % contour.len()]);
        let turn = orient2d([a[0], a[1], 0.0], [b[0], b[1], 0.0], [p[0], p[1], 0.0], 2);
        let within = |i: usize| a[i].min(b[i]) <= p[i] && p[i] <= a[i].max(b[i]);
        if turn == Ordering::Equal && within(0) && within(1) {
            return None;
        }
        if (a[1] <= p[1]) != (b[1] <= p[1]) && (turn == Ordering::Greater) == (b[1] > a[1]) {
            inside = !inside;
        }
    }
    Some(inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(low: [f64; 2], size: f64) -> Vec<[f64; 2]> {
        let [x, y] = low;
        vec![[x, y], [x + size, y], [x + size, y + size], [x, y + size]]
    }
    fn node(parent: impl Into<Option<usize>>, depth: usize) -> ContourNode {
        ContourNode { parent: parent.into(), depth }
    }

    #[test]
    fn holes_and_islands_alternate_in_any_order_and_direction() {
        let mut contours = vec![
            square([3.0, 3.0], 1.0),
            square([0.0, 0.0], 10.0),
            square([2.0, 2.0], 4.0),
            square([20.0, 0.0], 5.0),
            square([7.0, 7.0], 1.0),
        ];
        let expected = [node(2, 2), node(None, 0), node(1, 1), node(None, 0), node(1, 1)];
        assert_eq!(contour_nesting(&contours), expected);
        contours.iter_mut().step_by(2).for_each(|c| c.reverse());
        assert_eq!(contour_nesting(&contours), expected);
        assert!(expected[2].is_hole() && !expected[0].is_hole());
    }

    #[test]
    fn a_notch_does_not_contain_what_stands_in_it() {
        // The bounding box and the centre of the C are around the square, the C itself is not.
        let c = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [2.0, 2.0], [2.0, 8.0], [10.0, 8.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(contour_nesting(&[c, square([4.0, 4.0], 2.0)]), [node(None, 0); 2]);
    }

    #[test]
    fn touching_contours_are_decided_away_from_the_contact() {
        // The hole starts on the corner of its outline, the neighbour shares a side.
        let hole = vec![[0.0, 0.0], [4.0, 1.0], [1.0, 4.0]];
        let nodes = contour_nesting(&[square([0.0, 0.0], 10.0), hole, square([10.0, 0.0], 10.0)]);
        assert_eq!(nodes, [node(None, 0), node(0, 1), node(None, 0)]);
        assert!(contour_nesting(&[]).is_empty());
    }
}
