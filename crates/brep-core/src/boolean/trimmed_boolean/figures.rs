//! The plane, sphere, cylinder, cone or torus a face lies on. A patch of it ends, the figure
//! does not: an edge or a face beyond the end of a patch still lies on its carrier.
use super::*;
use crate::operations::{implicit, implicit_gradient, primitive_mismatch};
use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive, certify_primitive, recognize_analytic_surface,
};
use nurbs_core::surface::Surface;

/// The most poles of a surface that is looked at.
const POLES: usize = 256;

#[derive(Clone, Copy)]
pub(super) struct Figure {
    primitive: AnalyticPrimitive,
    /// Whether the solid lies on the side of the negative distances.
    within: bool,
}

/// The bound of a deviation grows with rounding on large figures, where it may pass
/// the reach of a contact; it stays within the tolerance of the model.
fn slack(size: f64, snap: f64) -> f64 {
    snap.max((8e-9 * size).min(5. * snap))
}

impl Site {
    /// The figure of a face; none for a free surface.
    pub(super) fn figure(&self, surface: &Surface, snap: f64) -> Result<Option<Figure>> {
        if let Some(found) = self.figure.get() {
            return Ok(*found);
        }
        let poles = surface.control_points.len() * surface.control_points[0].len();
        let found = if poles > POLES {
            None
        } else {
            recognize_analytic_surface(surface, 0.5 * slack(self.size(), snap)).unwrap_or(None)
        };
        let found = match found.map(|r| r.primitive) {
            None => None,
            Some(primitive) => {
                let uv = self.patches[0].middle();
                let step = 1e-6 * self.size();
                let up = implicit_gradient(&primitive, self.carrier.point(uv)?, step);
                let turn = dot(up, self.outward(uv)?);
                (turn.abs() > 0.5).then_some(Figure {
                    primitive,
                    within: turn > 0.,
                })
            }
        };
        Ok(*self.figure.get_or_init(|| found))
    }
}

impl Figure {
    pub(super) fn primitive(&self) -> AnalyticPrimitive {
        self.primitive
    }

    /// Whether a whole curve lies on the figure.
    pub(super) fn carries(&self, curve: &Curve, snap: f64) -> Result<bool> {
        let [a, b] = curve.domain();
        let steps = (4 * curve.control_points.len()).max(16);
        for k in 0..=steps {
            let p = piece_of(curve, a + (b - a) * k as f64 / steps as f64)?;
            if implicit(&self.primitive, p).abs() > snap {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether two faces lie on one figure, and then whether their solids lie on one
    /// side of it. Each surface is measured against the figure of the other.
    pub(super) fn shared(
        &self,
        other: &Self,
        [own, theirs]: [&Surface; 2],
        size: f64,
        snap: f64,
    ) -> Result<Option<bool>> {
        let near = primitive_mismatch(&self.primitive, &other.primitive, size)
            .is_some_and(|d| d <= 4. * snap);
        if !near {
            return Ok(None);
        }
        for (surface, figure) in [(own, other), (theirs, self)] {
            if !figure.holds(surface, slack(size, snap))? {
                return Ok(None);
            }
        }
        Ok(Some(self.within == other.within))
    }

    fn holds(&self, surface: &Surface, slack: f64) -> Result<bool> {
        Ok(certify_primitive(surface, &self.primitive)?.is_some_and(|d| d <= slack))
    }

    /// The same for a face too small to tell its figure from its own surface: it lies on
    /// the figure of a larger face, whatever its own looks like.
    pub(super) fn takes(
        &self,
        small: &Site,
        surface: &Surface,
        size: f64,
        snap: f64,
    ) -> Result<Option<bool>> {
        let slack = slack(size, snap);
        let [[a, b], [c, d]] = small.carrier.native;
        let middle = [a.midpoint(b), c.midpoint(d)];
        for uv in [middle, [a, c], [b, d], [a, d], [b, c]] {
            if implicit(&self.primitive, small.carrier.point(uv)?).abs() > slack {
                return Ok(None);
            }
        }
        if !self.holds(surface, slack)? {
            return Ok(None);
        }
        let up = implicit_gradient(
            &self.primitive,
            small.carrier.point(middle)?,
            1e-6 * small.size(),
        );
        let turn = dot(up, small.outward(middle)?);
        Ok((turn.abs() > 0.5).then_some(self.within == (turn > 0.)))
    }
}
