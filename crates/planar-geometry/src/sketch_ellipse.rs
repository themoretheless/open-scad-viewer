//! Arc of an ellipse as a sketch curve: display samples and exact rational spans.
//!
//! `start` and `sweep` are angles of the ellipse parameter, counted from the first
//! radius: a parameter of 90° is the end of the second radius.
use crate::sketch_shapes::{self, CurveKind, arc_direction};
use math_core::{Error, Result};

type P = [f64; 2];

fn fail(message: &str) -> Error {
    Error::new("GEOMETRY_INVALID_INPUT", message)
}

/// One rational quadratic of the arc: three control points and the middle weight.
pub type Span = ([P; 3], f64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EllipseArc {
    pub center: P,
    pub radii: P,
    pub rotation: f64,
    pub start: f64,
    pub sweep: f64,
}

impl EllipseArc {
    pub fn validate(&self) -> Result<()> {
        let numbers = [self.rotation, self.start, self.sweep];
        if self
            .center
            .iter()
            .chain(&self.radii)
            .chain(&numbers)
            .all(|x| x.is_finite() && x.abs() <= 1e6)
            && self.radii.iter().all(|r| *r >= 0.01)
            && (0.1..360.).contains(&self.sweep.abs())
        {
            Ok(())
        } else {
            Err(fail("Invalid ellipse arc parameters."))
        }
    }

    /// Image of a point of the unit circle's plane.
    fn place(&self, [x, y]: P) -> P {
        let [c, s] = arc_direction(self.rotation);
        let (x, y) = (x * self.radii[0], y * self.radii[1]);
        [
            self.center[0] + x * c - y * s,
            self.center[1] + x * s + y * c,
        ]
    }

    pub fn sample(&self) -> Result<Vec<P>> {
        self.validate()?;
        let unit = sketch_shapes::sample(CurveKind::Arc, [0.; 2], 1., self.start, self.sweep)?;
        Ok(unit.into_iter().map(|p| self.place(p)).collect())
    }

    /// Exact spans of at most a quarter turn, each starting at the end of the one before.
    pub fn spans(&self) -> Result<Vec<Span>> {
        self.validate()?;
        let count = (self.sweep.abs() / 90.).ceil().max(1.);
        let weight = (self.sweep.to_radians() / count / 2.).cos();
        let at = |part: f64| arc_direction(self.start + self.sweep * (part / count));
        Ok((0..count as usize)
            .map(|i| {
                let i = i as f64;
                let middle = at(i + 0.5).map(|x| x / weight);
                ([at(i), middle, at(i + 1.)].map(|p| self.place(p)), weight)
            })
            .collect())
    }

    /// The same arc after a similarity that takes the centre to `center`.
    pub fn moved(&self, center: P, angle: f64, scale: f64) -> Self {
        Self {
            center,
            radii: self.radii.map(|r| r * scale),
            rotation: (self.rotation + angle) % 360.,
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ARC: EllipseArc = EllipseArc {
        center: [3., -2.],
        radii: [8., 5.],
        rotation: 30.,
        start: 20.,
        sweep: -230.,
    };

    /// Distance of `p` from the ellipse in units of its radii.
    fn defect(arc: &EllipseArc, p: P) -> f64 {
        let (s, c) = arc.rotation.to_radians().sin_cos();
        let d = [p[0] - arc.center[0], p[1] - arc.center[1]];
        let q = [
            (d[0] * c + d[1] * s) / arc.radii[0],
            (d[1] * c - d[0] * s) / arc.radii[1],
        ];
        (q[0].hypot(q[1]) - 1.).abs()
    }

    #[test]
    fn samples_and_spans_lie_on_one_ellipse() {
        let points = ARC.sample().unwrap();
        assert!(points.iter().all(|p| defect(&ARC, *p) < 1e-14));
        let spans = ARC.spans().unwrap();
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].0[0], points[0]);
        assert_eq!(Some(&spans[2].0[2]), points.last());
        assert!(spans.windows(2).all(|w| w[0].0[2] == w[1].0[0]));
        for (p, w) in &spans {
            for i in 0..=16 {
                let t = i as f64 / 16.;
                let b = [(1. - t) * (1. - t), 2. * t * (1. - t) * w, t * t];
                let total: f64 = b.iter().sum();
                let q = [0, 1].map(|k| (0..3).map(|j| b[j] * p[j][k]).sum::<f64>() / total);
                assert!(defect(&ARC, q) < 1e-14);
            }
        }
    }

    #[test]
    fn a_similarity_moves_the_samples_with_the_arc() {
        let moved = ARC.moved([1., 1.], 90., 2.);
        assert_eq!((moved.radii, moved.rotation), ([16., 10.], 120.));
        for (p, q) in ARC.sample().unwrap().iter().zip(moved.sample().unwrap()) {
            let d = [p[0] - ARC.center[0], p[1] - ARC.center[1]];
            assert!((q[0] - (1. - 2. * d[1])).hypot(q[1] - (1. + 2. * d[0])) < 1e-12);
        }
    }

    #[test]
    fn closed_flat_and_infinite_arcs_are_refused() {
        for bad in [
            EllipseArc { sweep: 360., ..ARC },
            EllipseArc { sweep: 0.05, ..ARC },
            EllipseArc {
                radii: [8., 0.],
                ..ARC
            },
            EllipseArc {
                rotation: f64::NAN,
                ..ARC
            },
        ] {
            assert!(bad.sample().is_err() && bad.spans().is_err());
        }
    }
}
