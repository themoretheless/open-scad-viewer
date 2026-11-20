//! Broad phase for within-face intersections on a single polynomial Bezier span.
use super::*;

/// Indices use u-major order: cell (i,j) has index i*resolution+j.
/// Every diagonal pair remains a candidate for the local injectivity proof.
#[derive(Debug)]
pub struct BoxPairs {
    pub separated: usize,
    pub candidates: Vec<[usize; 2]>,
    /// Coordinate-hull candidates separated by the stated strict projection.
    pub pole_witnesses: Vec<([usize; 2], usize, [f64; 3])>,
    pub leg_pairs: Vec<([usize; 2], usize, [[f64; 3]; 2])>,
    pub plane_witnesses: Vec<([usize; 2], [f64; 3])>,
}

impl BoxPairs {
    // Each candidate is processed once; the two plane methods and the L-shaped
    // path are mutually exclusive. A pole shared by another side does not
    // establish injectivity modulo the caller's declared boundary.
    pub(super) fn covers_declared_side(&self, side: usize) -> bool {
        self.candidates.len()
            == self.plane_witnesses.len() + self.pole_witnesses.len() + self.leg_pairs.len()
            && self.pole_witnesses.iter().all(|w| w.1 == side)
            && self.leg_pairs.iter().all(|w| w.1 == side)
    }
}

type Point = [f64; 3];
type Control = [I; 3];

fn dot(a: Point, b: Point) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn projection(p: Control, n: Point) -> Result<I> {
    let mut sum = I::point(0.);
    for k in 0..3 {
        sum = add(sum, mul(p[k], I::point(n[k]))?)?;
    }
    Ok(sum)
}

// Approximate closest point of the difference hull by conditional gradients.
// Only the final strict outward interval inequality admits a plane.
fn strict_plane(a: &[Control], b: &[Control], am: &[Point], bm: &[Point]) -> Result<Option<Point>> {
    let mean =
        |points: &[Point], k: usize| points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64;
    let mut n = std::array::from_fn(|k| mean(am, k) - mean(bm, k));
    for _ in 0..96 {
        let extreme = |points: &[Point], sign: f64| {
            let mut best = points[0];
            let mut score = sign * dot(best, n);
            for &point in &points[1..] {
                let candidate = sign * dot(point, n);
                if candidate < score {
                    best = point;
                    score = candidate;
                }
            }
            best
        };
        let x = extreme(am, 1.);
        let y = extreme(bm, -1.);
        if dot(x, n) > dot(y, n) {
            let mut lower = f64::INFINITY;
            let mut upper = f64::NEG_INFINITY;
            for &p in a {
                lower = lower.min(projection(p, n)?.lo);
            }
            for &p in b {
                upper = upper.max(projection(p, n)?.hi);
            }
            return Ok((lower > upper).then_some(n));
        }
        let delta = std::array::from_fn(|k| x[k] - y[k] - n[k]);
        let length = dot(delta, delta);
        if length == 0. || !length.is_finite() {
            break;
        }
        let step = (-dot(n, delta) / length).clamp(0., 1.);
        if step == 0. || !step.is_finite() {
            break;
        }
        for k in 0..3 {
            n[k] += step * delta[k];
        }
    }
    Ok(None)
}

// A complete constant side is the same pole for both patches. Every
// coefficient off that side must project strictly to its own half-space.
fn pole_plane(
    a: &[Control],
    b: &[Control],
    side: usize,
    degree: [usize; 2],
    pole: Point,
) -> Result<Option<Point>> {
    let mut samples = Vec::new();
    let mut intervals = Vec::new();
    for (points, sign) in [(a, 1.), (b, -1.)] {
        for (index, p) in points.iter().enumerate() {
            let uv = [index / (degree[1] + 1), index % (degree[1] + 1)];
            let axis = side / 2;
            if uv[axis] == (side % 2) * degree[axis] {
                continue;
            }
            let mut delta = [I::point(0.); 3];
            for k in 0..3 {
                delta[k] = mul(p[k].sub(I::point(pole[k]))?, I::point(sign))?;
            }
            let mid = delta.map(|x| 0.5 * x.lo + 0.5 * x.hi);
            let norm = dot(mid, mid).sqrt();
            if norm == 0. || !norm.is_finite() {
                return Ok(None);
            }
            samples.push(mid.map(|x| x / norm));
            intervals.push(delta);
        }
    }
    let frame = super::direction_cones::propose(&samples);
    for delta in intervals {
        if projection(delta, frame)?.lo <= 0. {
            return Ok(None);
        }
    }
    Ok(Some(frame))
}

fn polynomial_span(s: &Surface) -> bool {
    let clamped = |k: &[f64], d: usize| {
        k.len() == 2 * (d + 1)
            && k[..=d].iter().all(|x| *x == k[0])
            && k[d + 1..].iter().all(|x| *x == k[d + 1])
            && k[d] < k[d + 1]
    };
    !(s.periodic_u
        || s.periodic_v
        || s.degree_u > 16
        || s.degree_v > 16
        || !clamped(&s.knots_u, s.degree_u)
        || !clamped(&s.knots_v, s.degree_v)
        || s.control_points[0][0].len() != 3
        || !s
            .weights
            .iter()
            .flatten()
            .all(|&w| w > 0. && w == s.weights[0][0]))
}

/// Restrict the original Bernstein coefficients using outward interval
/// arithmetic. Closed hulls are separable only by a strict coordinate gap.
/// None denotes an unsupported surface, never an empty candidate set.
pub fn polynomial_box_pairs(s: &Surface, resolution: usize) -> Result<Option<BoxPairs>> {
    s.validate()?;
    check(
        (1..=8).contains(&resolution),
        "Choose 1..8 cells per parameter",
    )?;
    if !polynomial_span(s) {
        return Ok(None);
    }
    let degree = [s.degree_u, s.degree_v];
    let mut poles = Vec::new();
    for side in 0..4 {
        let axis = side / 2;
        let mut line = (0..=degree[1 - axis]).map(|t| {
            let end = (side % 2) * degree[axis];
            let (i, j) = if axis == 0 { (end, t) } else { (t, end) };
            &s.control_points[i][j]
        });
        let first = line.next().unwrap();
        if line.all(|p| p == first) {
            poles.push((side, [first[0], first[1], first[2]]));
        }
    }
    let coords: [Poly; 3] = std::array::from_fn(|k| {
        s.control_points
            .iter()
            .map(|row| row.iter().map(|p| I::point(p[k])).collect())
            .collect()
    });
    let mut bounds = Vec::with_capacity(resolution * resolution);
    let mut controls = Vec::new();
    let mut midpoints = Vec::new();
    let band = |i| {
        [
            i as f64 / resolution as f64,
            (i + 1) as f64 / resolution as f64,
        ]
    };
    for i in 0..resolution {
        let strip = coords
            .iter()
            .map(|net| restrict(net, [band(i), [0., 1.]]))
            .collect::<Result<Vec<_>>>()?;
        for j in 0..resolution {
            let mut cell = [I::point(0.); 3];
            let mut points = vec![[I::point(0.); 3]; (s.degree_u + 1) * (s.degree_v + 1)];
            for k in 0..3 {
                let restricted = restrict(&strip[k], [[0., 1.], band(j)])?;
                cell[k] = bound(&restricted);
                for (point, &coefficient) in points.iter_mut().zip(restricted.iter().flatten()) {
                    point[k] = coefficient;
                }
            }
            midpoints.push(
                points
                    .iter()
                    .map(|p| p.map(|c| 0.5 * c.lo + 0.5 * c.hi))
                    .collect::<Vec<_>>(),
            );
            controls.push(points);
            bounds.push(cell);
        }
    }
    let mut result = BoxPairs {
        separated: 0,
        candidates: Vec::new(),
        leg_pairs: Vec::new(),
        plane_witnesses: Vec::new(),
        pole_witnesses: Vec::new(),
    };
    for (i, a) in bounds.iter().enumerate() {
        for (j, b) in bounds.iter().enumerate().skip(i) {
            if (0..3).any(|k| a[k].hi < b[k].lo || b[k].hi < a[k].lo) {
                result.separated += 1;
            } else {
                result.candidates.push([i, j]);
                // Neighboring parameter cells share actual surface points.
                if ((i / resolution).abs_diff(j / resolution) > 1
                    || (i % resolution).abs_diff(j % resolution) > 1)
                    && let Some(n) =
                        strict_plane(&controls[i], &controls[j], &midpoints[i], &midpoints[j])?
                {
                    result.plane_witnesses.push(([i, j], n));
                } else if (i / resolution).abs_diff(j / resolution) > 1
                    || (i % resolution).abs_diff(j % resolution) > 1
                {
                    for &(side, pole) in &poles {
                        let on_side = |k| {
                            [k / resolution, k % resolution][side / 2]
                                == (side % 2) * (resolution - 1)
                        };
                        if on_side(i)
                            && on_side(j)
                            && let Some(n) =
                                pole_plane(&controls[i], &controls[j], side, degree, pole)?
                        {
                            result.pole_witnesses.push(([i, j], side, n));
                            break;
                        }
                    }
                }
            }
        }
    }
    if let Some(&(side, _)) = poles.first() {
        let separated: std::collections::BTreeSet<_> = result
            .plane_witnesses
            .iter()
            .map(|w| w.0)
            .chain(result.pole_witnesses.iter().map(|w| w.0))
            .collect();
        for &pair in &result.candidates {
            if separated.contains(&pair) {
                continue;
            }
            for cells in [pair, [pair[1], pair[0]]] {
                if let Some(frames) = propose_leg_frames(s, resolution, cells, side)?
                    && certify_box_legs(s, resolution, cells, side, frames, 256)?
                {
                    result.leg_pairs.push((cells, side, frames));
                    break;
                }
                if pair[0] == pair[1] {
                    break;
                }
            }
        }
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_complete_grid_only_certifies_its_own_pole_side() {
        let mut s = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
            control_points: vec![
                vec![vec![0.; 3]; 2],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
        };
        let report = polynomial_box_pairs(&s, 2).unwrap().unwrap();
        assert!(report.covers_declared_side(0));
        for side in 1..4 {
            assert!(!report.covers_declared_side(side));
        }
        s.control_points[1][1] = s.control_points[1][0].clone();
        assert!(
            !polynomial_box_pairs(&s, 2)
                .unwrap()
                .unwrap()
                .covers_declared_side(0)
        );
    }
    #[test]
    fn crossed_cells_require_opposite_angular_signs_and_a_real_pole() {
        let s = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
            control_points: vec![
                vec![vec![0.; 3]; 2],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
        };
        let frames = [[2., 1., 0.], [2., -1., 0.]];
        for pair in [[0, 0], [0, 3], [3, 0], [1, 2]] {
            assert!(certify_box_legs(&s, 2, pair, 0, frames, 64).unwrap());
            assert!(!certify_box_legs(&s, 2, pair, 0, [frames[0]; 2], 64).unwrap());
            assert!(!certify_box_legs(&s, 2, pair, 1, frames, 64).unwrap());
            assert!(!certify_box_legs(&s, 2, pair, 0, frames, 1).unwrap());
        }
    }
    #[test]
    fn pole_half_spaces_allow_only_the_shared_constant_side() {
        let cell = |y: f64| {
            [[0., 0., 0.], [0., 0., 0.], [1., y, 0.], [1., 2. * y, 0.]].map(|p| p.map(I::point))
        };
        let a = cell(1.);
        let b = cell(-1.);
        assert!(pole_plane(&a, &b, 0, [1, 1], [0.; 3]).unwrap().is_some());
        assert!(pole_plane(&a, &a, 0, [1, 1], [0.; 3]).unwrap().is_none());
    }
    #[test]
    fn tilted_strips_have_a_strict_plane_but_touching_strips_do_not() {
        let a = [[0., 0., 0.], [2., 2., 0.]];
        let b = [[0., 1., 0.], [2., 3., 0.]];
        let hull = |p: [Point; 2]| p.map(|v| v.map(I::point));
        assert!(strict_plane(&hull(a), &hull(b), &a, &b).unwrap().is_some());
        let b = [a[0], [0., 1., 0.]];
        assert!(strict_plane(&hull(a), &hull(b), &a, &b).unwrap().is_none());
    }
    #[test]
    fn closed_neighbors_and_diagonals_survive_coordinate_filter() {
        let mut s = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let r = polynomial_box_pairs(&s, 4).unwrap().unwrap();
        for i in 0..16 {
            for j in i..16 {
                assert_eq!(
                    r.candidates.contains(&[i, j]),
                    (i / 4).abs_diff(j / 4) <= 1 && (i % 4).abs_diff(j % 4) <= 1
                );
            }
        }
        assert_eq!(r.candidates.len() + r.separated, 136);
        s.weights[0][0] = 2.;
        assert!(polynomial_box_pairs(&s, 4).unwrap().is_none());
    }
}

/// Verify an L-path certificate for two closed cells, in source u-major order.
/// The radial leg uses the first cell's fixed angle and the angular leg the
/// second cell's fixed radius. Only an exactly constant side may be identified.
pub fn certify_box_legs(
    s: &Surface,
    resolution: usize,
    cells: [usize; 2],
    side: usize,
    frames: [[f64; 3]; 2],
    max_cells: usize,
) -> Result<bool> {
    s.validate()?;
    check(
        (1..=8).contains(&resolution)
            && cells.iter().all(|&c| c < resolution * resolution)
            && side < 4
            && frames.iter().flatten().all(|x| x.is_finite())
            && max_cells <= 100000,
        "Choose valid pole, grid cells, projections and work budget",
    )?;
    if !polynomial_span(s) {
        return Ok(false);
    }
    let axis = side / 2;
    let degree = [s.degree_u, s.degree_v];
    let (p, q) = (degree[axis], degree[1 - axis]);
    let point = |r: usize, a: usize| {
        let r = if side % 2 == 0 { r } else { p - r };
        let (i, j) = if axis == 0 { (r, a) } else { (a, r) };
        &s.control_points[i][j]
    };
    if !(0..=q).all(|j| point(0, j) == point(0, 0)) {
        return Ok(false);
    }
    let index = |cell| {
        let uv = [cell / resolution, cell % resolution];
        let r = if side % 2 == 0 {
            uv[axis]
        } else {
            resolution - 1 - uv[axis]
        };
        [r, uv[1 - axis]]
    };
    let [a, b] = cells.map(index);
    let interval = |i: usize, j: usize| {
        [
            i.min(j) as f64 / resolution as f64,
            (i.max(j) + 1) as f64 / resolution as f64,
        ]
    };
    let mut work = 0;
    for (n, frame) in frames.iter().enumerate() {
        for angular in [false, true] {
            let (rows, cols, domain) = if angular {
                (q, p + 1, [interval(a[1], b[1]), interval(b[0], b[0])])
            } else {
                (p, q + 1, [interval(a[0], b[0]), interval(a[1], a[1])])
            };
            let mut net = vec![vec![I::point(0.); cols]; rows];
            for (i, row) in net.iter_mut().enumerate() {
                for (j, c) in row.iter_mut().enumerate() {
                    let (from, to) = if angular {
                        (point(j, i), point(j, i + 1))
                    } else {
                        (point(i, j), point(i + 1, j))
                    };
                    for k in 0..3 {
                        if from[k] != to[k] {
                            let w = if angular && n == 1 {
                                -frame[k]
                            } else {
                                frame[k]
                            };
                            *c = add(
                                *c,
                                mul(I::point(to[k]).sub(I::point(from[k]))?, I::point(w))?,
                            )?;
                        }
                    }
                }
            }
            if !super::direction_cones::positive(
                &restrict(&net, domain)?,
                4,
                angular && b[0] == 0,
                &mut work,
                max_cells,
            )? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn propose_leg_frames(
    s: &Surface,
    resolution: usize,
    cells: [usize; 2],
    side: usize,
) -> Result<Option<[[f64; 3]; 2]>> {
    let axis = side / 2;
    let ij = cells.map(|c| [c / resolution, c % resolution]);
    let mut directions = [Vec::new(), Vec::new()];
    for (leg, samples) in directions.iter_mut().enumerate() {
        let varying = if leg == 0 { axis } else { 1 - axis };
        for i in 0..9 {
            for j in 0..9 {
                let uv = std::array::from_fn::<_, 2, _>(|k| {
                    let (lo, hi) = if k == varying {
                        (ij[0][k].min(ij[1][k]), ij[0][k].max(ij[1][k]) + 1)
                    } else {
                        (ij[leg][k], ij[leg][k] + 1)
                    };
                    let fraction = (lo as f64
                        + (hi - lo) as f64 * (0.01 + 0.98 * [i, j][k] as f64 / 8.))
                        / resolution as f64;
                    let (knots, d) = if k == 0 {
                        (&s.knots_u, s.degree_u)
                    } else {
                        (&s.knots_v, s.degree_v)
                    };
                    knots[d] + (knots[d + 1] - knots[d]) * fraction
                });
                let jets = s.derivatives(uv[0], uv[1], 1)?;
                let v = if varying == 0 { jets[1][0] } else { jets[0][1] };
                let norm = dot(v, v).sqrt();
                if !norm.is_finite() || norm == 0. {
                    return Ok(None);
                }
                let sign = if leg == 0 && side % 2 == 1 { -1. } else { 1. };
                samples.push(v.map(|x| sign * x / norm));
            }
        }
    }
    Ok(Some([1., -1.].map(|sign| {
        let mut points = directions[0].clone();
        points.extend(directions[1].iter().map(|v| v.map(|x| sign * x)));
        super::direction_cones::propose(&points)
    })))
}
