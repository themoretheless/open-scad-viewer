//! Questions asked of a surface for every cell of a grid, without a look at every triangle.
use super::{Surface, V, closest_on_triangle, dot, sub};

impl Surface {
    /// Whether the middle of each cell of a grid is inside, `x` running first.
    ///
    /// Counts the triangles over each column of cells. An edge gives the same
    /// answer to both of its triangles, so a closed surface has no gaps.
    pub(crate) fn inside_grid(&self, origin: V, step: V, dims: [usize; 3]) -> Vec<bool> {
        let [nx, ny, nz] = dims;
        let place = |k: usize, i: usize| origin[k] + (i as f64 + 0.5) * step[k];
        // Turns of the surface that start below each cell.
        let mut turns = vec![0i32; nx * ny * nz];
        let span = |k: usize, low: f64, high: f64| {
            let from = ((low - origin[k]) / step[k] - 0.5).ceil().max(0.) as usize;
            let to = ((high - origin[k]) / step[k] - 0.5).floor() + 1.;
            from..(to.max(0.) as usize).min(dims[k])
        };
        for t in 0..self.triangles.len() {
            let ids = self.triangles[t];
            let p = self.tri(t);
            let low = |k: usize| p[0][k].min(p[1][k]).min(p[2][k]);
            let high = |k: usize| p[0][k].max(p[1][k]).max(p[2][k]);
            for j in span(1, low(1), high(1)) {
                for i in span(0, low(0), high(0)) {
                    let at = [place(0, i), place(1, j)];
                    let sides = [0, 1, 2].map(|k| {
                        let (a, b) = (ids[k], ids[(k + 1) % 3]);
                        let own = left(self.vertices_mm[a.min(b)], self.vertices_mm[a.max(b)], at);
                        own == (a < b)
                    });
                    if sides[0] != sides[1] || sides[1] != sides[2] {
                        continue;
                    }
                    let (u, v) = (sub(p[1], p[0]), sub(p[2], p[0]));
                    let area = u[0] * v[1] - u[1] * v[0];
                    if area == 0. {
                        continue;
                    }
                    let (dx, dy) = (at[0] - p[0][0], at[1] - p[0][1]);
                    let height = p[0][2]
                        + ((dx * v[1] - dy * v[0]) * u[2] + (u[0] * dy - u[1] * dx) * v[2]) / area;
                    let first = ((height.clamp(low(2), high(2)) - origin[2]) / step[2] - 0.5)
                        .ceil()
                        .max(0.);
                    if first < nz as f64 {
                        // The surface looks down where the body starts.
                        turns[i + nx * (j + ny * first as usize)] += if sides[0] { -1 } else { 1 };
                    }
                }
            }
        }
        for i in nx * ny..turns.len() {
            turns[i] += turns[i - nx * ny];
        }
        turns.into_iter().map(|t| t > 0).collect()
    }
}

/// Whether a point is on the left of a line in the plane; never undecided.
fn left(a: V, b: V, p: [f64; 2]) -> bool {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let side = x * (p[1] - a[1]) - y * (p[0] - a[0]);
    // On the line, the answer is that of a point a little aside.
    if side != 0. {
        side > 0.
    } else if y != 0. {
        y < 0.
    } else {
        x > 0.
    }
}

struct Box3 {
    low: V,
    high: V,
    /// Triangles of a leaf as a part of the order, or the two halves of a branch.
    from: usize,
    to: usize,
    leaf: bool,
}

/// The nearest point of a surface.
pub(crate) struct Nearest<'a> {
    surface: &'a Surface,
    order: Vec<usize>,
    boxes: Vec<Box3>,
}

impl<'a> Nearest<'a> {
    pub(crate) fn new(surface: &'a Surface) -> Self {
        let mut out = Self {
            surface,
            order: (0..surface.triangles.len()).collect(),
            boxes: Vec::new(),
        };
        out.split(0, surface.triangles.len());
        out
    }

    fn split(&mut self, from: usize, to: usize) -> usize {
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &t in &self.order[from..to] {
            for p in self.surface.tri(t) {
                for k in 0..3 {
                    low[k] = low[k].min(p[k]);
                    high[k] = high[k].max(p[k]);
                }
            }
        }
        let own = self.boxes.len();
        let leaf = to - from <= 4;
        self.boxes.push(Box3 {
            low,
            high,
            from,
            to,
            leaf,
        });
        if !leaf {
            let size = |k: usize| high[k] - low[k];
            let k = (0..3)
                .max_by(|&a, &b| size(a).total_cmp(&size(b)))
                .unwrap_or(0);
            let surface = self.surface;
            let middle = |t: usize| surface.tri(t).iter().map(|p| p[k]).sum::<f64>();
            let half = (to - from) / 2;
            self.order[from..to]
                .select_nth_unstable_by(half, |&a, &b| middle(a).total_cmp(&middle(b)));
            let first = self.split(from, from + half);
            let second = self.split(from + half, to);
            self.boxes[own].from = first;
            self.boxes[own].to = second;
        }
        own
    }

    fn away(&self, b: usize, p: V) -> f64 {
        let b = &self.boxes[b];
        (0..3)
            .map(|k| (b.low[k] - p[k]).max(p[k] - b.high[k]).max(0.).powi(2))
            .sum()
    }

    /// The nearest point and its triangle, the first of equally near ones.
    pub(crate) fn point(&self, p: V) -> (V, usize) {
        let mut best = (p, 0, f64::INFINITY);
        let mut open = vec![(self.away(0, p), 0)];
        while let Some((away, b)) = open.pop() {
            // A little more than rounding can add, so that equal ones are all seen.
            if away > best.2 * (1. + 1e-9) + 1e-24 {
                continue;
            }
            let Box3 { from, to, leaf, .. } = self.boxes[b];
            if leaf {
                for &t in &self.order[from..to] {
                    let [a, b, c] = self.surface.tri(t);
                    let q = closest_on_triangle(p, a, b, c);
                    let d = dot(sub(q, p), sub(q, p));
                    if d < best.2 || (d == best.2 && t < best.1) {
                        best = (q, t, d);
                    }
                }
            } else {
                let mut two = [from, to].map(|b| (self.away(b, p), b));
                if two[0].0 < two[1].0 {
                    two.swap(0, 1);
                }
                open.extend(two);
            }
        }
        (best.0, best.1)
    }
}

#[cfg(test)]
mod tests {
    use super::super::shapes::*;
    use super::*;

    /// A tilted tube, so that no face lies along the grid.
    fn tilted() -> Surface {
        let mut s = extrude(&regular_polygon(10., 37), 0, 30.);
        for p in &mut s.vertices_mm {
            let [x, y, z] = *p;
            let (x, z) = (0.8 * x + 0.6 * z, 0.8 * z - 0.6 * x);
            *p = [x, 0.96 * y + 0.28 * z, 0.96 * z - 0.28 * y];
        }
        s
    }

    #[test]
    fn a_grid_agrees_with_the_winding_number() {
        let l = [
            [0., 0.],
            [20., 0.],
            [20., 5.],
            [5., 5.],
            [5., 20.],
            [0., 20.],
        ];
        // The second grid has its middles on the edges and corners of the body.
        for (s, origin, step) in [
            (tilted(), [-12., -12., -12.], [1.1, 0.9, 1.3]),
            (extrude(&l, 3, 8.), [-1.25, -1.25, -1.7], [2.5, 2.5, 1.]),
        ] {
            let dims = [31, 27, 33];
            let tree = Nearest::new(&s);
            let inside = s.inside_grid(origin, step, dims);
            let mut seen = 0;
            for (i, inside) in inside.iter().enumerate() {
                let c = [i % 31, i / 31 % 27, i / (31 * 27)];
                let p = std::array::from_fn(|k| origin[k] + (c[k] as f64 + 0.5) * step[k]);
                let gap = sub(tree.point(p).0, p);
                // On the surface itself either answer is right.
                if dot(gap, gap) > 1e-18 {
                    let turns = s.winding_number(p);
                    assert_eq!(*inside, turns > 0.5, "{p:?} {turns}");
                    seen += usize::from(*inside);
                }
            }
            assert!(seen > 20, "{seen}");
        }
    }

    #[test]
    fn the_tree_finds_what_a_look_at_every_triangle_finds() {
        let s = tilted();
        let tree = Nearest::new(&s);
        for i in 0..2000 {
            let p = std::array::from_fn(|k| ((i * [37, 91, 53][k] + 11) % 101) as f64 * 0.5 - 20.);
            assert_eq!(tree.point(p), s.closest_point(p), "{p:?}");
        }
    }
}
