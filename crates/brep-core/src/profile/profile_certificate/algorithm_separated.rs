//! profile certificate algorithm: separated.
use super::*;
/// The answer of `separated` when outward float bounds already decide it.
fn quickly_separated(a: &Piece, b: &Piece, n: &[Q; 2], shared: bool) -> Option<bool> {
    let n = [float_bounds(&n[0]), float_bounds(&n[1])];
    // An unbounded coordinate times zero would vanish from the products below.
    let known = |x: &[[f64; 2]; 2]| x.iter().flatten().all(|x| x.is_finite());
    if !known(&n) || !a.near.iter().chain(&b.near).all(known) {
        return None;
    }
    let product = |x: [f64; 2], y: [f64; 2]| {
        let all = [x[0] * y[0], x[0] * y[1], x[1] * y[0], x[1] * y[1]];
        [
            all.into_iter().fold(f64::INFINITY, f64::min).next_down(),
            all.into_iter().fold(f64::NEG_INFINITY, f64::max).next_up(),
        ]
    };
    // Outward bounds of the least and of the largest projection.
    let reach = |piece: &Piece| {
        let mut least = [f64::INFINITY; 2];
        let mut largest = [f64::NEG_INFINITY; 2];
        for p in &piece.near {
            let (x, y) = (product(p[0], n[0]), product(p[1], n[1]));
            let ends = [(x[0] + y[0]).next_down(), (x[1] + y[1]).next_up()];
            for k in 0..2 {
                least[k] = least[k].min(ends[k]);
                largest[k] = largest[k].max(ends[k]);
            }
        }
        [least, largest]
    };
    let (x, y) = (reach(a), reach(b));
    if !known(&x) || !known(&y) {
        return None;
    }
    let below = |low: &[[f64; 2]; 2], high: &[[f64; 2]; 2]| low[1][1] < high[0][0];
    let above = |low: &[[f64; 2]; 2], high: &[[f64; 2]; 2]| low[1][0] > high[0][1];
    if below(&x, &y) || below(&y, &x) {
        return Some(!shared);
    }
    (above(&x, &y) && above(&y, &x)).then_some(false)
}
pub fn separated(a: &Piece, b: &Piece, n: &[Q; 2], shared: bool) -> bool {
    if let Some(answer) = quickly_separated(a, b, n, shared) {
        return answer;
    }
    let project = |p: &[Q; 2]| &p[0] * &n[0] + &p[1] * &n[1];
    let x: Vec<_> = a.points.iter().map(project).collect();
    let y: Vec<_> = b.points.iter().map(project).collect();
    fn ordered(a: &Piece, b: &Piece, x: &[Q], y: &[Q], shared: bool) -> bool {
        let hi = x.iter().max().unwrap();
        let lo = y.iter().min().unwrap();
        if hi < lo {
            return !shared;
        }
        if !shared || hi != lo {
            return false;
        }
        let ae = [&a.points[0], a.points.last().unwrap()];
        let be = [&b.points[0], b.points.last().unwrap()];
        let common = ae
            .iter()
            .flat_map(|p| be.iter().map(move |q| (*p, *q)))
            .filter(|(p, q)| p == q)
            .count();
        if common == 0 || common > 2 {
            return false;
        }
        let flat_a = x.iter().all(|q| q == hi);
        let flat_b = y.iter().all(|q| q == lo);
        if flat_a && flat_b {
            return false;
        }
        // A flat span occupies the plane. The other span must have only its
        // common endpoint on it; a nonshared endpoint might otherwise hit it.
        if flat_a {
            for (p, q) in [(be[0], &y[0]), (be[1], y.last().unwrap())] {
                if !ae.contains(&p) && q == lo {
                    return false;
                }
            }
        }
        if flat_b {
            for (p, q) in [(ae[0], &x[0]), (ae[1], x.last().unwrap())] {
                if !be.contains(&p) && q == hi {
                    return false;
                }
            }
        }
        true
    }
    ordered(a, b, &x, &y, shared) || ordered(b, a, &y, &x, shared)
}
