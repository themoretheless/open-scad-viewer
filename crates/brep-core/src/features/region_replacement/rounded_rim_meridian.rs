//! Exact endpoint jets of two quadratic angular charts along a shared meridian.
use num_rational::BigRational as Q;
use num_traits::Zero;
use nurbs_core::surface::Surface;

fn jet(surface: &Surface, end: usize, column: usize, axis: usize) -> Option<[Q; 3]> {
    let [w0, w1, w2] = [0, 1, 2].map(|i| Q::from_float(surface.weights[i][column]));
    let weights: [Q; 3] = [w0?, w1?, w2?];
    let [h0, h1, h2] = [0, 1, 2]
        .map(|i| Some(&weights[i] * Q::from_float(surface.control_points[i][column][axis])?));
    let h: [Q; 3] = [h0?, h1?, h2?];
    let derivatives = |x: &[Q; 3]| {
        let d = &x[end + 1] - &x[end];
        let d2 = &x[0] + &x[2] - &x[1] - &x[1];
        (d.clone() + d, d2.clone() + d2)
    };
    let w = &weights[2 * end];
    let value = &h[2 * end] / w;
    let (dw, ddw) = derivatives(&weights);
    let (dh, ddh) = derivatives(&h);
    let d1 = (dh - &value * dw.clone()) / w;
    let cross = &d1 * dw;
    let d2 = (ddh - &value * ddw - &cross - cross) / w;
    Some([value, d1, d2])
}

/// Both patches have the same polynomial meridian basis and row-constant weights.
/// One constant tangential correction reconciles all second-derivative coefficients.
pub(super) fn matches(a: &Surface, a_end: usize, b: &Surface, b_end: usize) -> bool {
    if a_end == b_end {
        return false;
    }
    let mut correction = None;
    for column in 0..5 {
        for axis in 0..3 {
            let (Some([p, d, dd]), Some([q, e, ee])) =
                (jet(a, a_end, column, axis), jet(b, b_end, column, axis))
            else {
                return false;
            };
            if p != q || d != e {
                return false;
            }
            let difference = dd - ee;
            if d.is_zero() {
                if !difference.is_zero() {
                    return false;
                }
            } else {
                let ratio = difference / d;
                if correction.as_ref().is_some_and(|x| *x != ratio) {
                    return false;
                }
                correction = Some(ratio);
            }
        }
    }
    correction.is_some()
}
