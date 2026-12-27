//! Signs of 3x3 determinants of point differences, decided exactly.
//!
//! The second operand is displaced symbolically: its vertex `v` stands at
//! `v + n ε + x ε² + y ε³ + z ε⁴` for an infinitesimal `ε > 0`, where `n` points
//! out of the solid (or into it). A determinant is then a polynomial in `ε`, and
//! its sign is the sign of its lowest nonzero coefficient. Every decision is one
//! about the same displaced solids, so the decisions never contradict each other,
//! and coplanar or touching faces need no special cases.
use super::super::Point;

/// A point with its displacement `n`; `None` for the operand that stays in place.
#[derive(Clone, Copy)]
pub(super) struct Moved {
    pub at: Point,
    pub shift: Option<Point>,
}

/// Sign of a determinant with the power of `ε` that decides it and the approximate coefficient.
#[derive(Clone, Copy)]
pub(super) struct Signed {
    pub positive: bool,
    pub order: usize,
    pub value: f64,
}

/// A displacement has powers 1 to 4, so three factors reach power 12.
const POWERS: usize = 5;
const ORDERS: usize = 3 * (POWERS - 1) + 1;
/// Relative rounding of a sum of products of three rounded differences, with a wide margin.
const FILTER: f64 = 64. * f64::EPSILON;

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let sum = a + b;
    let t = sum - a;
    (sum, (a - (sum - t)) + (b - t))
}
fn two_product(a: f64, b: f64) -> (f64, f64) {
    let product = a * b;
    // Dekker's splitting: `mul_add` is a slow library call where the target has no fused instruction.
    let split = |x: f64| {
        let c = 134_217_729. * x;
        let high = c - (c - x);
        (high, x - high)
    };
    let ((ah, al), (bh, bl)) = (split(a), split(b));
    (
        product,
        al * bl - (((product - ah * bh) - al * bh) - ah * bl),
    )
}

/// Nonoverlapping sum of doubles, smallest first; the last term carries the sign.
#[derive(Default)]
struct Expansion(Vec<f64>);
impl Expansion {
    fn add(&mut self, mut x: f64) {
        let mut kept = 0;
        for i in 0..self.0.len() {
            let (sum, error) = two_sum(x, self.0[i]);
            x = sum;
            if error != 0. {
                self.0[kept] = error;
                kept += 1;
            }
        }
        self.0.truncate(kept);
        if x != 0. {
            self.0.push(x);
        }
    }
}

/// One matrix entry: for every power of `ε` an exact sum of two doubles.
type Entry = [(f64, f64); POWERS];

fn difference(p: &Moved, q: &Moved) -> [Entry; 3] {
    std::array::from_fn(|axis| {
        let mut entry = [(0., 0.); POWERS];
        entry[0] = two_sum(p.at[axis], -q.at[axis]);
        let shift = |m: &Moved| m.shift.map_or(0., |n| n[axis]);
        entry[1] = two_sum(shift(p), -shift(q));
        // The common translation cancels between two displaced points.
        entry[2 + axis].0 =
            f64::from(u8::from(p.shift.is_some())) - f64::from(u8::from(q.shift.is_some()));
        entry
    })
}

const TERMS: [([usize; 3], f64); 6] = [
    ([0, 1, 2], 1.),
    ([1, 2, 0], 1.),
    ([2, 0, 1], 1.),
    ([0, 2, 1], -1.),
    ([1, 0, 2], -1.),
    ([2, 1, 0], -1.),
];

fn coefficient_exact(rows: &[[Entry; 3]; 3], order: usize) -> f64 {
    let mut sum = Expansion::default();
    each_product(rows, order, |factors, sign| {
        let parts = |(high, low): (f64, f64)| [high, low];
        for a in parts(factors[0]).into_iter().filter(|x| *x != 0.) {
            for b in parts(factors[1]).into_iter().filter(|x| *x != 0.) {
                let (ab, ab_error) = two_product(a, b);
                for c in parts(factors[2]).into_iter().filter(|x| *x != 0.) {
                    for x in [ab, ab_error] {
                        let (product, error) = two_product(x, c);
                        sum.add(sign * error);
                        sum.add(sign * product);
                    }
                }
            }
        }
    });
    sum.0.last().copied().unwrap_or(0.)
}

fn each_product(rows: &[[Entry; 3]; 3], order: usize, mut visit: impl FnMut([(f64, f64); 3], f64)) {
    for i in 0..POWERS.min(order + 1) {
        for j in 0..POWERS.min(order - i + 1) {
            let k = order - i - j;
            if k >= POWERS {
                continue;
            }
            for (columns, sign) in TERMS {
                let factors = [
                    rows[0][columns[0]][i],
                    rows[1][columns[1]][j],
                    rows[2][columns[2]][k],
                ];
                if factors.iter().all(|f| f.0 != 0.) {
                    visit(factors, sign);
                }
            }
        }
    }
}

/// Sign of `det [b - a, c - a, d - a]`: positive when `d` lies on the side the normal of the
/// triangle `a, b, c` points to. `None` when the displaced points are coplanar too.
pub(super) fn orient(a: &Moved, b: &Moved, c: &Moved, d: &Moved) -> Option<Signed> {
    let row = |p: &Moved| -> [f64; 3] { std::array::from_fn(|k| p.at[k] - a.at[k]) };
    let (u, v, w) = (row(b), row(c), row(d));
    let minors = [
        (v[1] * w[2], v[2] * w[1]),
        (v[2] * w[0], v[0] * w[2]),
        (v[0] * w[1], v[1] * w[0]),
    ];
    let mut value = 0.;
    let mut size = 0.;
    for k in 0..3 {
        value += u[k] * (minors[k].0 - minors[k].1);
        size += u[k].abs() * (minors[k].0.abs() + minors[k].1.abs());
    }
    if value.abs() > FILTER * size {
        return Some(Signed {
            positive: value > 0.,
            order: 0,
            value,
        });
    }
    let rows = [difference(b, a), difference(c, a), difference(d, a)];
    let moved = [a, b, c, d].iter().any(|p| p.shift.is_some());
    for order in 0..if moved { ORDERS } else { 1 } {
        let (mut value, mut size) = (0., 0.);
        each_product(&rows, order, |f, sign| {
            let product = f[0].0 * f[1].0 * f[2].0;
            value += sign * product;
            size += product.abs();
        });
        if size == 0. {
            continue;
        }
        if value.abs() <= FILTER * size {
            value = coefficient_exact(&rows, order);
        }
        if value != 0. {
            return Some(Signed {
                positive: value > 0.,
                order,
                value,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixed(at: Point) -> Moved {
        Moved { at, shift: None }
    }

    #[test]
    fn decides_differences_far_below_rounding() {
        let (a, b, c) = (
            fixed([0.1, 0.1, 0.1]),
            fixed([0.4, 0.1, 0.1]),
            fixed([0.1, 0.4, 0.1]),
        );
        let above = 0.1 + 0.1 * f64::EPSILON;
        assert!(above > 0.1);
        assert!(
            orient(&a, &b, &c, &fixed([0.3, 0.3, above]))
                .unwrap()
                .positive
        );
        assert!(
            !orient(&a, &c, &b, &fixed([0.3, 0.3, above]))
                .unwrap()
                .positive
        );
        assert!(orient(&a, &b, &c, &fixed([0.2, 0.3, 0.1])).is_none());
    }

    #[test]
    fn a_tilted_plane_agrees_with_integer_arithmetic() {
        // Small integers times a power of two, so the same determinant is exact in i128.
        let mut state = 1_u64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((state >> 40) % 7) as i64 - 3
        };
        for _ in 0..20_000 {
            let p: [[i64; 3]; 4] = std::array::from_fn(|_| std::array::from_fn(|_| next()));
            let d = |i: usize, k: usize| p[i][k] - p[0][k];
            let det = d(1, 0) * (d(2, 1) * d(3, 2) - d(2, 2) * d(3, 1))
                - d(1, 1) * (d(2, 0) * d(3, 2) - d(2, 2) * d(3, 0))
                + d(1, 2) * (d(2, 0) * d(3, 1) - d(2, 1) * d(3, 0));
            let q = p.map(|p| fixed(p.map(|x| x as f64 * 0.1)));
            let scaled = p.map(|p| fixed(p.map(|x| x as f64 / 1024.)));
            let sign = orient(&scaled[0], &scaled[1], &scaled[2], &scaled[3]).map(|s| s.positive);
            assert_eq!(sign, (det != 0).then_some(det > 0));
            // Tenths are rounded: only a determinant away from zero must keep its sign.
            if det != 0 {
                assert_eq!(
                    orient(&q[0], &q[1], &q[2], &q[3]).unwrap().positive,
                    det > 0
                );
            }
        }
    }

    #[test]
    fn the_displacement_decides_coplanar_points() {
        let shift = Some([0., 0., 1.]);
        let (a, b, c) = (
            fixed([0., 0., 0.]),
            fixed([1., 0., 0.]),
            fixed([0., 1., 0.]),
        );
        let above = Moved {
            at: [0.25, 0.25, 0.],
            shift,
        };
        let sign = orient(&a, &b, &c, &above).unwrap();
        assert!(sign.positive && sign.order == 1);
        let below = Moved {
            shift: Some([0., 0., -1.]),
            ..above
        };
        assert!(!orient(&a, &b, &c, &below).unwrap().positive);
        // Without a displacement across the plane the translation along z decides.
        let along = Moved {
            shift: Some([1., 0., 0.]),
            ..above
        };
        assert_eq!(orient(&a, &b, &c, &along).unwrap().order, 4);
    }
}
