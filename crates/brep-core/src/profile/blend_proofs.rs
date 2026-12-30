//! Proofs about plane pieces and their blends: ruled walls between two sections
//! do not meet, and two curves stay apart.
use nurbs_core::{Error, Result, curve::Curve};

pub(crate) type P2 = [f64; 2];
/// Control points of a piece as x w, y w, w.
pub(crate) type Piece = Vec<[f64; 3]>;

pub(crate) fn side(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
pub(crate) fn difference(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub(crate) fn refused(message: &str) -> Error {
    Error::new("BREP_UNSUPPORTED_LOFT", message)
}

/// The same curve with unit weights at both ends, so that neighbouring faces
/// agree on the ruling between them.
pub(crate) fn standard(curve: &Curve) -> Piece {
    let w = &curve.weights;
    let degree = curve.degree;
    let ratio = (w[0] / w[degree]).powf(1. / degree as f64);
    curve
        .control_points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let weight = if i == 0 || i == degree {
                1.
            } else {
                w[i] / w[0] * ratio.powi(i as i32)
            };
            [p[0] * weight, p[1] * weight, weight]
        })
        .collect()
}

pub(crate) fn halves<const N: usize>(points: &[[f64; N]]) -> [Vec<[f64; N]>; 2] {
    let mut row = points.to_vec();
    let mut left = Vec::with_capacity(row.len());
    let mut right = Vec::with_capacity(row.len());
    while !row.is_empty() {
        left.push(row[0]);
        right.push(row[row.len() - 1]);
        for i in 1..row.len() {
            row[i - 1] = std::array::from_fn(|k| (row[i - 1][k] + row[i][k]) / 2.);
        }
        row.pop();
    }
    right.reverse();
    [left, right]
}

fn binomials(n: usize) -> Vec<f64> {
    let mut row = vec![1.];
    for k in 0..n {
        row.push(row[k] * (n - k) as f64 / (k + 1) as f64);
    }
    row
}

/// Product of two polynomials in Bernstein form.
fn product(a: &[f64], b: &[f64]) -> Vec<f64> {
    let (n, m) = (a.len() - 1, b.len() - 1);
    let (ca, cb, c) = (binomials(n), binomials(m), binomials(n + m));
    let mut result = vec![0.; n + m + 1];
    for i in 0..=n {
        for j in 0..=m {
            result[i + j] += ca[i] * a[i] * cb[j] * b[j];
        }
    }
    for (value, binomial) in result.iter_mut().zip(c) {
        *value /= binomial;
    }
    result
}

fn combine(a: &[f64], b: &[f64], factor: f64) -> Vec<f64> {
    a.iter().zip(b).map(|(a, b)| a + factor * b).collect()
}

/// A piece about a centre, with its derivative, as polynomials.
struct Polynomials {
    value: [Vec<f64>; 3],
    slope: [Vec<f64>; 3],
}

impl Polynomials {
    fn new(piece: &Piece, centre: P2) -> Self {
        let value: [Vec<f64>; 3] = std::array::from_fn(|k| {
            let c = if k < 2 { centre[k] } else { 0. };
            piece.iter().map(|p| p[k] - c * p[2]).collect()
        });
        let slope = std::array::from_fn(|k| {
            let v = &value[k];
            v.windows(2)
                .map(|p| (p[1] - p[0]) * (v.len() - 1) as f64)
                .collect()
        });
        Self { value, slope }
    }

    /// Cross product of the point with its direction of travel, times w^2.
    fn turning(&self) -> Vec<f64> {
        combine(
            &product(&self.value[0], &self.slope[1]),
            &product(&self.value[1], &self.slope[0]),
            -1.,
        )
    }

    /// Cross product of this point with the travel of the other, times this w
    /// and the square of the other.
    fn turning_with(&self, other: &Self) -> Vec<f64> {
        let travel = |k: usize| {
            combine(
                &product(&other.slope[k], &other.value[2]),
                &product(&other.value[k], &other.slope[2]),
                -1.,
            )
        };
        combine(
            &product(&self.value[0], &travel(1)),
            &product(&self.value[1], &travel(0)),
            -1.,
        )
    }
}

/// Prove that every blend of two pieces turns counterclockwise about the blend
/// of the centres.
pub(crate) fn turns_one_way(a: &Piece, ca: P2, b: &Piece, cb: P2, cells: &mut usize) -> Result<()> {
    let (a, b) = (Polynomials::new(a, ca), Polynomials::new(b, cb));
    let (wa, wb) = (&a.value[2], &b.value[2]);
    // (1-t)^2 low + 2t(1-t) middle + t^2 high, over a common positive factor.
    let low = product(&a.turning(), &product(wb, wb));
    let high = product(&b.turning(), &product(wa, wa));
    let middle = combine(
        &product(&a.turning_with(&b), wa),
        &product(&b.turning_with(&a), wb),
        1.,
    );
    let rows: Vec<[f64; 3]> = low
        .iter()
        .zip(&middle)
        .zip(&high)
        .map(|((l, m), h)| [*l, m / 2., *h])
        .collect();
    let scale: [f64; 3] =
        std::array::from_fn(|k| rows.iter().fold(0_f64, |s, r| s.max(r[k].abs())));
    let mut stack = vec![rows];
    while let Some(rows) = stack.pop() {
        // The margin covers the rounding of the products.
        let least: [f64; 3] = std::array::from_fn(|k| {
            rows.iter().fold(f64::INFINITY, |s, r| s.min(r[k])) - 1e-12 * scale[k]
        });
        if least[0] > 0.
            && least[2] > 0.
            && (least[1] >= 0. || least[1] * least[1] < least[0] * least[2] * (1. - 1e-12))
        {
            continue;
        }
        let ends = [rows[0], rows[rows.len() - 1]];
        if *cells == 0 || ends.iter().any(|r| r[0] <= 0. || r[2] <= 0.) {
            return Err(refused(
                "A section between two loft stations could cross itself",
            ));
        }
        *cells -= 1;
        stack.extend(halves(&rows));
    }
    Ok(())
}

/// Extent of a blended piece along the axes and the diagonals.
pub(crate) fn extent(a: &Piece, b: &Piece, t: [f64; 2]) -> [[f64; 2]; 4] {
    const AXES: [P2; 4] = [[1., 0.], [0., 1.], [1., 1.], [1., -1.]];
    AXES.map(|n| {
        let range = |piece: &Piece| {
            piece
                .iter()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |r, p| {
                    let x = (n[0] * p[0] + n[1] * p[1]) / p[2];
                    [r[0].min(x), r[1].max(x)]
                })
        };
        let (a, b) = (range(a), range(b));
        let at = |k: usize| t.map(|t| (1. - t) * a[k] + t * b[k]);
        let (low, high) = (at(0), at(1));
        [low[0].min(low[1]), high[0].max(high[1])]
    })
}

/// Prove that two blended pieces never meet.
pub(crate) fn stay_apart(a: [&Piece; 2], b: [&Piece; 2], cells: &mut usize) -> Result<()> {
    let own = |p: [&Piece; 2]| p.map(Clone::clone);
    let mut stack = vec![(own(a), own(b), [0., 1.])];
    while let Some((a, b, t)) = stack.pop() {
        // Extents move evenly with t: pieces apart one way at both ends are so between.
        let [first, last] = t.map(|t| {
            let (ea, eb) = (extent(&a[0], &a[1], [t, t]), extent(&b[0], &b[1], [t, t]));
            let below = std::array::from_fn::<_, 4, _>(|k| ea[k][1] + 1e-6 < eb[k][0]);
            let above = std::array::from_fn::<_, 4, _>(|k| eb[k][1] + 1e-6 < ea[k][0]);
            [below, above]
        });
        if (0..2).any(|way| (0..4).any(|k| first[way][k] && last[way][k])) {
            continue;
        }
        if *cells == 0 {
            return Err(refused(
                "Two boundaries could touch each other between two loft stations",
            ));
        }
        *cells -= 1;
        let width = |p: &[Piece; 2]| {
            let e = extent(&p[0], &p[1], [t[0], t[0]]);
            (e[0][1] - e[0][0]).max(e[1][1] - e[1][0])
        };
        let shift = {
            let [early, late] = [t[0], t[1]].map(|t| extent(&a[0], &a[1], [t, t]));
            let [first, last] = [t[0], t[1]].map(|t| extent(&b[0], &b[1], [t, t]));
            (0..2)
                .map(|k| ((late[k][0] - early[k][0]) - (last[k][0] - first[k][0])).abs())
                .fold(0., f64::max)
        };
        let (wa, wb) = (width(&a), width(&b));
        if shift >= wa.max(wb) {
            let middle = (t[0] + t[1]) / 2.;
            stack.push((a.clone(), b.clone(), [t[0], middle]));
            stack.push((a, b, [middle, t[1]]));
        } else if wa >= wb {
            let ([a0, a1], [b0, b1]) = (halves(&a[0]), halves(&a[1]));
            stack.push(([a0, b0], b.clone(), t));
            stack.push(([a1, b1], b, t));
        } else {
            let ([a0, a1], [b0, b1]) = (halves(&b[0]), halves(&b[1]));
            stack.push((a.clone(), [a0, b0], t));
            stack.push((a, [a1, b1], t));
        }
    }
    Ok(())
}

/// Directions of travel of a piece, as the control points of w^2 times its
/// derivative.
pub(crate) fn directions(piece: &Piece) -> Vec<P2> {
    let p = Polynomials::new(piece, [0., 0.]);
    let along = |k: usize| {
        combine(
            &product(&p.slope[k], &p.value[2]),
            &product(&p.value[k], &p.slope[2]),
            -1.,
        )
    };
    along(0)
        .into_iter()
        .zip(along(1))
        .map(|(x, y)| [x, y])
        .collect()
}

/// Whether all blends of the pieces, given by their two ends, run along one
/// common direction. A curve that does cannot meet itself.
fn run_one_way(pieces: &[&[Piece; 2]]) -> bool {
    let steps: Vec<P2> = pieces
        .iter()
        .flat_map(|ends| ends.iter().flat_map(directions))
        .collect();
    let longest = steps.iter().fold(0_f64, |s, d| s.max(d[0].hypot(d[1])));
    let mut sum = [0.; 2];
    for d in &steps {
        let length = d[0].hypot(d[1]);
        if length.is_nan() || length <= 1e-9 * longest {
            return false;
        }
        sum = [sum[0] + d[0] / length, sum[1] + d[1] / length];
    }
    // The middle of the outermost directions, seen from their mean.
    let turn = |d: &P2| side(sum, *d).atan2(sum[0] * d[0] + sum[1] * d[1]);
    let (low, high) = steps.iter().fold((0_f64, 0_f64), |(low, high), d| {
        (low.min(turn(d)), high.max(turn(d)))
    });
    high - low < std::f64::consts::PI - 1e-6
}

fn split(ends: &[Piece; 2]) -> [[Piece; 2]; 2] {
    let ([a0, a1], [b0, b1]) = (halves(&ends[0]), halves(&ends[1]));
    [[a0, b0], [a1, b1]]
}

/// Prove that the blends of two pieces that follow each other meet nowhere
/// but at their joint.
pub(crate) fn meet_at_joint(a: [Piece; 2], b: [Piece; 2], cells: &mut usize) -> Result<()> {
    let (mut a, mut b) = (a, b);
    for _ in 0..24 {
        if run_one_way(&[&a, &b]) {
            return Ok(());
        }
        let [[a0, a1], [b0, b1]] = [split(&a), split(&b)];
        for (x, y) in [(&a0, &b0), (&a0, &b1), (&a1, &b1)] {
            stay_apart([&x[0], &x[1]], [&y[0], &y[1]], cells)?;
        }
        (a, b) = (a1, b0);
    }
    Err(refused("A corner between two loft stations turns back"))
}

/// Prove that the blends of one piece do not meet themselves.
fn is_simple(piece: [Piece; 2], depth: u8, cells: &mut usize) -> Result<()> {
    if run_one_way(&[&piece]) {
        return Ok(());
    }
    if depth == 0 {
        return Err(refused("A loft section turns back between two stations"));
    }
    let [first, last] = split(&piece);
    is_simple(first.clone(), depth - 1, cells)?;
    is_simple(last.clone(), depth - 1, cells)?;
    meet_at_joint(first, last, cells)
}

/// Prove every blend of two closed boundaries simple without a common centre.
pub(crate) fn stays_simple(a: &[Piece], b: &[Piece], cells: &mut usize) -> Result<()> {
    let ends = |i: usize| [a[i].clone(), b[i].clone()];
    let count = a.len();
    for i in 0..count {
        is_simple(ends(i), 12, cells)?;
        meet_at_joint(ends(i), ends((i + 1) % count), cells)?;
        for j in i + 2..count {
            if (j + 1) % count != i {
                stay_apart([&a[i], &b[i]], [&a[j], &b[j]], cells)?;
            }
        }
    }
    Ok(())
}
