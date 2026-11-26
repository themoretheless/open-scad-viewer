//! Implicitize a nonplanar bilinear patch in its own affine frame.
//! Its surface coordinates in the basis (E,F,G) are (u,v,u*v).
use super::*;
use crate::numerics::{bernstein_tensor, distance_bounds::Interval};

fn enclosure(lo: &Q, hi: &Q) -> Option<Interval> {
    Interval::new(outward_scalar(lo, false).ok()?, outward_scalar(hi, true).ok()?).ok()
}

type Vector = [Q; 3];
fn det(a: &Vector, b: &Vector, c: &Vector) -> Q {
    &a[0] * (&b[1] * &c[2] - &b[2] * &c[1])
        + &a[1] * (&b[2] * &c[0] - &b[0] * &c[2])
        + &a[2] * (&b[0] * &c[1] - &b[1] * &c[0])
}
pub(in crate::intersection::ss_intersection) struct BilinearExclusion {
    side: usize,
    domain: [[f64; 2]; 2],
    net: Net,
    gap_bounds: Option<bernstein_tensor::Net>,
    patch_domain: [[f64; 2]; 2],
    parameters: [Net; 2],
    denominator: Net,
}
impl BilinearExclusion {
    pub(in crate::intersection::ss_intersection) fn new(source: &FiberSources) -> Option<Self> {
        let surfaces = [source.first(), source.second()];
        for side in 0..2 {
            let patch = surfaces[1 - side];
            let other = surfaces[side];
            if (patch.degree_u, patch.degree_v) != (1, 1)
                || !constant_weights(patch)
                || admit(patch).is_err()
                || admit(other).is_err()
            {
                continue;
            }
            let p = &patch.control_points;
            let corner = |i: usize, j: usize| -> Vector {
                std::array::from_fn(|k| Q::from_float(p[i][j][k]).unwrap())
            };
            let o = corner(0, 0);
            let sub = |a: &Vector, b: &Vector| -> Vector { std::array::from_fn(|k| &a[k] - &b[k]) };
            let e = sub(&corner(1, 0), &o);
            let f = sub(&corner(0, 1), &o);
            let g = sub(&sub(&sub(&corner(1, 1), &o), &e), &f);
            let d = det(&e, &f, &g);
            if d.is_zero() {
                continue;
            }
            let w = rational::weight_net(other).ok()?;
            let coord = |axis: usize| -> Net {
                other
                    .control_points
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        row.iter()
                            .enumerate()
                            .map(|(j, p)| {
                                let r = std::array::from_fn(|k| {
                                    (Q::from_float(p[k]).unwrap() - &o[k]) * &w[i][j]
                                });
                                match axis {
                                    0 => det(&r, &f, &g),
                                    1 => det(&e, &r, &g),
                                    _ => det(&e, &f, &r),
                                }
                            })
                            .collect()
                    })
                    .collect()
            };
            let parameters = [coord(0), coord(1)];
            let mut net = rational::product(&coord(2), &w);
            for (r, s) in net
                .iter_mut()
                .zip(rational::product(&parameters[0], &parameters[1]))
            {
                for (p, q) in r.iter_mut().zip(s) {
                    *p = &*p * &d - q;
                }
            }
            let domain = [
                [
                    other.knots_u[other.degree_u],
                    other.knots_u[other.degree_u + 1],
                ],
                [
                    other.knots_v[other.degree_v],
                    other.knots_v[other.degree_v + 1],
                ],
            ];
            let patch_domain = [
                [patch.knots_u[1], patch.knots_u[2]],
                [patch.knots_v[1], patch.knots_v[2]],
            ];
            let denominator = w
                .into_iter()
                .map(|row| row.into_iter().map(|value| value * &d).collect())
                .collect();
            let gap_bounds = net.iter().map(|row| {
                row.iter().map(|value| enclosure(value, value)).collect()
            }).collect();
            return Some(Self {
                gap_bounds,
                side,
                domain,
                net,
                patch_domain,
                parameters,
                denominator,
            });
        }
        None
    }
    /// Signed side of the oriented bilinear patch at the affine projection of
    /// a source point. The query is local to the two carrier rectangles.
    pub(in crate::intersection::ss_intersection) fn oriented_side(
        &self, support: usize, uv: [f64; 2],
    ) -> Option<std::cmp::Ordering> {
        if support != self.side { return None; }
        let mut cell = [[0.; 2]; 4];
        for k in 0..2 { cell[2*support+k] = [uv[k]; 2]; }
        let ranges = self.normalized(cell)?;
        let value = |net: &Net| {
            let mut restricted = net.clone();
            for (k, r) in ranges.iter().enumerate() {
                restrict_affine_net(&mut restricted, k, &r[0], &r[0]);
            }
            restricted[0][0].clone()
        };
        let denominator = value(&self.denominator);
        for coord in &self.parameters {
            let t = value(coord) / &denominator;
            if t < Q::zero() || t > Q::from_integer(1.into()) { return None; }
        }
        // P=O+uE+vF+uvG. With d=det(E,F,G), the implicit gap is
        // d² W² times the displacement along G, and (P_u × P_v)·G=d.
        let gap = value(&self.net);
        Some(if denominator.is_positive() { gap.cmp(&Q::zero()) } else { Q::zero().cmp(&gap) })
    }

    /// Count transverse intersections along a closed isoparametric segment.
    /// A strict full-patch projection certificate excludes clipping by the
    /// second carrier. End contacts and unresolved multiple roots refuse.
    pub(in crate::intersection::ss_intersection) fn segment_count(
        &self, support: usize, from: [f64; 2], to: [f64; 2],
    ) -> Option<usize> {
        if self.side != support || !self.projects_inside_patch() { return None; }
        let fixed = match [from[0] == to[0], from[1] == to[1]] {
            [true, false] => 0,
            [false, true] => 1,
            _ => return None,
        };
        let mut cell = [[0.; 2]; 4];
        for k in 0..2 {
            if !from[k].is_finite() || !to[k].is_finite() { return None; }
            cell[2*support+k] = [from[k].min(to[k]), from[k].max(to[k])];
        }
        let mut net = self.net.clone();
        for (k, range) in self.normalized(cell)?.iter().enumerate() {
            restrict_affine_net(&mut net, k, &range[0], &range[1]);
        }
        if fixed == 0 { edge_root_count(&net[0], 8) } else {
            edge_root_count(&net.iter().map(|row| row[0].clone()).collect::<Vec<_>>(), 8)
        }
    }

    fn projects_inside_patch(&self) -> bool {
        self.parameters.iter().all(|coordinate| coordinate.iter().flatten()
            .zip(self.denominator.iter().flatten()).all(|(n,d)| {
                let t = n/d;
                t > Q::zero() && t < Q::from_integer(1.into())
            }))
    }

    /// Census on all eight native parameter shores when the entire rational
    /// patch projects strictly inside the bilinear carrier's parameter square.
    pub(in crate::intersection::ss_intersection) fn boundary_counts(&self) -> Option<[[usize; 2]; 4]> {
        if !self.projects_inside_patch() { return None; }
        let mut counts = [[0; 2]; 4];
        for upper in [false, true] {
            let i = if upper { self.net.len() - 1 } else { 0 };
            let j = if upper { self.net[0].len() - 1 } else { 0 };
            counts[2*self.side][usize::from(upper)] = edge_root_count(&self.net[i], 8)?;
            let column: Vec<_> = self.net.iter().map(|row| row[j].clone()).collect();
            counts[2*self.side+1][usize::from(upper)] = edge_root_count(&column, 8)?;
        }
        Some(counts)
    }

    /// The closed slabs cover everything outside the chart. Including each
    /// cut plane makes a contact there conservative and replayable.
    pub(in crate::intersection::ss_intersection) fn roots_inside(
        &self, mut cell: Box4, chart: Box4,
    ) -> bool {
        if (0..4).any(|k| cell[k][1] < chart[k][0] || chart[k][1] < cell[k][0]) {
            return false;
        }
        for k in 0..4 {
            if cell[k][0] < chart[k][0] {
                let mut slab = cell;
                slab[k][1] = chart[k][0];
                if !self.excludes(slab) { return false; }
                cell[k][0] = chart[k][0];
            }
            if chart[k][1] < cell[k][1] {
                let mut slab = cell;
                slab[k][0] = chart[k][1];
                if !self.excludes(slab) { return false; }
                cell[k][1] = chart[k][1];
            }
        }
        true
    }
    fn normalized(&self, cell: Box4) -> Option<Vec<[Q; 2]>> {
        let q = |v| Q::from_float(v).unwrap();
        let mut ranges = Vec::with_capacity(2);
        for axis in 0..2 {
            let [lo, hi] = self.domain[axis];
            let [a, b] = cell[2 * self.side + axis];
            if !(lo <= a && a <= b && b <= hi && lo < hi) {
                return None;
            }
            let size = q(hi) - q(lo);
            ranges.push([(q(a) - q(lo)) / &size, (q(b) - q(lo)) / size]);
        }
        Some(ranges)
    }

    fn gap_excludes(&self, ranges: &[[Q; 2]]) -> Option<bool> {
        let uv = |axis: usize| enclosure(&ranges[axis][0], &ranges[axis][1]);
        let gap = bernstein_tensor::restricted_tensor_hull(self.gap_bounds.as_ref()?, [uv(0)?, uv(1)?]).ok()?;
        Some(gap.lo > 0. || gap.hi < 0.)
    }

    pub(in crate::intersection::ss_intersection) fn excludes_by_gap(&self, cell: Box4) -> bool {
        self.normalized(cell).is_some_and(|ranges| self.gap_excludes(&ranges) == Some(true))
    }

    pub(in crate::intersection::ss_intersection) fn excludes(&self, cell: Box4) -> bool {
        let q = |v| Q::from_float(v).unwrap();
        let Some(ranges) = self.normalized(cell) else { return false };
        if self.gap_excludes(&ranges) == Some(true) {
            return true;
        }
        let restrict = |mut net: Net| {
            for (axis, [lo, hi]) in ranges.iter().enumerate() {
                restrict_affine_net(&mut net, axis, lo, hi);
            }
            net
        };
        let net = restrict(self.net.clone());
        if excluded(&net) {
            return true;
        }
        // With one-signed weights, each rational coordinate lies in the
        // convex hull of the restricted homogeneous control ratios.
        let denominator = restrict(self.denominator.clone());
        for axis in 0..2 {
            let [lo, hi] = self.patch_domain[axis];
            let [a, b] = cell[2 * (1 - self.side) + axis];
            if !(lo <= a && a <= b && b <= hi && lo < hi) {
                continue;
            }
            let size = q(hi) - q(lo);
            let lower = (q(a) - q(lo)) / &size;
            let upper = (q(b) - q(lo)) / size;
            let numerator = restrict(self.parameters[axis].clone());
            let mut below = true;
            let mut above = true;
            for (n, d) in numerator.iter().flatten().zip(denominator.iter().flatten()) {
                let value = n / d;
                below &= value < lower;
                above &= value > upper;
                if !below && !above {
                    break;
                }
            }
            if below || above {
                return true;
            }
        }
        false
    }
}

// Count simple roots strictly inside the edge. Refuse roots at chart corners.
fn edge_root_count(row: &[Q], depth: usize) -> Option<usize> {
    if row.first()?.is_zero() || row.last()?.is_zero() { return None; }
    fn interior(row: &[Q], depth: usize) -> Option<usize> {
        let signs: Vec<_> = row.iter().filter(|x| !x.is_zero()).map(|x| x.is_positive()).collect();
        if signs.is_empty() { return None; }
        let variations = signs.windows(2).filter(|pair| pair[0] != pair[1]).count();
        if variations <= 1 { return Some(variations); }
        if depth == 0 { return None; }
        let mut level = row.to_vec();
        let mut left = vec![level[0].clone()];
        let mut right = vec![level.last()?.clone()];
        let half = Q::new(1.into(), 2.into());
        while level.len() > 1 {
            level = level.windows(2).map(|p| (&p[0] + &p[1]) * &half).collect();
            left.push(level[0].clone());
            right.push(level.last()?.clone());
        }
        right.reverse();
        let middle = usize::from(level[0].is_zero());
        if middle == 1 && right[1].is_zero() { return None; }
        Some(interior(&left, depth-1)? + middle + interior(&right, depth-1)?)
    }
    interior(row, depth)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simple_edge_census_refuses_tangencies_and_corners() {
        let controls = |values: &[i32]| values.iter().map(|&x| Q::from_integer(x.into())).collect::<Vec<_>>();
        assert_eq!(edge_root_count(&controls(&[0, 1]), 4), None);
        assert_eq!(edge_root_count(&controls(&[1, -1, 1]), 4), None);
        assert_eq!(edge_root_count(&controls(&[-1, 1, -1, 1]), 4), None);
        assert_eq!(edge_root_count(&controls(&[3, -5, 3]), 4), Some(2));
        assert_eq!(edge_root_count(&controls(&[3, -5, 3]), 0), None);
    }

    #[test]
    fn excludes_the_uncovered_cell_of_the_rational_stock_cut() {
        let sources = crate::intersection::ss_intersection::rational_stock_fixture::sources();
        let proof = BilinearExclusion::new(&sources).unwrap();
        assert!(!proof.excludes([[0., 1.]; 4]));
        assert!(proof.excludes([
            [0.4872373483919391, 0.4887021921419391],
            [0.18521647511236863, 0.1877087604695396],
            [0.3708846198700213, 0.37271785265891905],
            [0.39716484943425895, 0.397556926996615]
        ]));
    }
    #[test]
    fn restricted_rational_chart_misses_or_crosses_the_same_saddle() {
        let make = |p: Vec<Vec<Vec<f64>>>| Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            periodic_u: false,
            periodic_v: false,
            weights: vec![vec![1.; 2]; 2],
            control_points: p,
        };
        let saddle = make(vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 1.]],
        ]);
        let mut patch = saddle.clone();
        for row in &mut patch.control_points {
            for p in row {
                p[2] = 0.25;
            }
        }
        patch.weights[1][1] = 2.;
        for (a, b, side) in [(&patch, &saddle, 0), (&saddle, &patch, 1)] {
            let source = FiberSources::new(a, b).unwrap();
            let proof = BilinearExclusion::new(&source).unwrap();
            let mut cell = [[0., 1.]; 4];
            assert!(!proof.excludes(cell));
            cell[2 * side] = [0., 0.0625];
            assert!(proof.excludes(cell));
            cell[2 * side] = [1., 1.];
            cell[2 * side + 1] = [1. / 8., 1. / 4.];
            assert!(!proof.excludes(cell));
            // The spatial branch meets this first window at x=1.
            cell[2 * (1 - side)] = [0., 0.5];
            assert!(proof.excludes(cell));
        }
    }
}
