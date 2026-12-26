//! Refusals of contour operations that name where they stopped.
use super::{Curve, Error, refused};

/// A refusal that names its place; the interface reads the coordinates back.
pub(super) fn refused_at(message: &str, place: &[f64]) -> Error {
    match place {
        // Adding zero turns a negative zero into zero.
        [x, y, ..] => refused(&format!(
            "{message} near ({:.3}, {:.3}) mm",
            (x * 1e3).round() / 1e3 + 0.,
            (y * 1e3).round() / 1e3 + 0.
        )),
        _ => refused(message),
    }
}

/// Middle of the box that the control hulls of two curves share, or of the gap
/// between them.
pub(super) fn between(a: &Curve, b: &Curve) -> [f64; 2] {
    std::array::from_fn(|axis| {
        let range = |c: &Curve| {
            let values = c.control_points.iter().map(|p| p[axis]);
            [
                values.clone().fold(f64::INFINITY, f64::min),
                values.fold(f64::NEG_INFINITY, f64::max),
            ]
        };
        let (a, b) = (range(a), range(b));
        (a[0].max(b[0]) + a[1].min(b[1])) * 0.5
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_refusal_names_its_place_in_plain_numbers() {
        let error = super::refused_at("Boundary traversal is nonmanifold", &[-0.0001, 12.34567]);
        assert_eq!(
            error.message,
            "Boundary traversal is nonmanifold near (0.000, 12.346) mm"
        );
    }
}
