//! The radius of the ball along the chain.
use super::spine::Spine;
use super::*;

/// Share of the largest radius below which the new face runs out.
const TIP: f64 = 1e-3;

/// One radius, or one that changes along one edge of the chain. The edges that go on
/// smoothly from it keep the radius it has there, and it comes to that one evenly.
pub(super) struct Law {
    start: f64,
    length: f64,
    sizes: Uv,
    /// Slopes at both ends of a cubic from 0 to 1.
    slopes: Uv,
}

impl Law {
    pub(super) fn new(spine: &Spine, edge: usize, finish: Finish) -> Result<Self> {
        let [least, size] = finish.sizes();
        let (from_mm, to_mm) = match finish {
            Finish::Taper { from_mm, to_mm } | Finish::Smooth { from_mm, to_mm }
                if least < size =>
            {
                (from_mm, to_mm)
            }
            _ => {
                return Ok(Self {
                    start: 0.,
                    length: spine.total,
                    sizes: [size; 2],
                    slopes: [1.; 2],
                });
            }
        };
        let (at, link) = (spine.links.iter().enumerate())
            .find(|(_, l)| l.edge == edge)
            .ok_or_else(|| refused("Choose an edge of the body"))?;
        if spine.closed {
            return Err(refused(if spine.links.len() == 1 {
                "A radius that changes needs an edge with two ends"
            } else {
                "The edges go around smoothly from one end of the chosen edge to the other; they need one radius"
            }));
        }
        let mut sizes = [from_mm, to_mm];
        if !link.forward {
            sizes.reverse();
        }
        let open = |end: bool| f64::from(u8::from(end));
        Ok(Self {
            start: link.start,
            length: link.length,
            sizes,
            slopes: [open(at == 0), open(at + 1 == spine.links.len())],
        })
    }

    /// Radius at a clock.
    pub(super) fn size(&self, s: f64) -> Result<f64> {
        let [a, b] = self.sizes;
        if a == b {
            return Ok(a);
        }
        let x = (s - self.start) / self.length;
        let [m, n] = self.slopes;
        let share = if x <= 0. {
            m * x
        } else if x >= 1. {
            1. + n * (x - 1.)
        } else {
            x * (m + x * ((3. - 2. * m - n) + x * (m + n - 2.)))
        };
        let size = a + (b - a) * share;
        if size < TIP * a.max(b) {
            return Err(refused(
                "The radius runs out at the end of the edge; choose a smaller difference",
            ));
        }
        Ok(size)
    }

    pub(super) fn even(&self) -> bool {
        self.sizes[0] == self.sizes[1]
    }
}
