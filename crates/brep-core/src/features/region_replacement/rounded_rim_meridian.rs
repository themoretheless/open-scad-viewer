//! Exact endpoint jets of two quadratic angular charts along a shared meridian.
use num_rational::BigRational as Q;
use num_traits::Zero;
use nurbs_core::surface::Surface;

fn jet(surface: &Surface, end: usize, column: usize, axis: usize) -> [Q; 3] {
    let weights: [Q; 3] =
        std::array::from_fn(|i| Q::from_float(surface.weights[i][column]).unwrap());
    let h: [Q; 3] = std::array::from_fn(|i| {
        &weights[i] * Q::from_float(surface.control_points[i][column][axis]).unwrap()
    });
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
    [value, d1, d2]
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
            let [p, d, dd] = jet(a, a_end, column, axis);
            let [q, e, ee] = jet(b, b_end, column, axis);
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
